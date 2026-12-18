use std::{
    env,
    ffi::{OsStr, OsString},
    net::SocketAddr,
    path::PathBuf,
    time::Duration,
};

use crate::auth::AuthConfig;
use anyhow::{Context, Result, anyhow, bail};

#[derive(Clone, Debug)]
pub struct Config {
    pub gallery_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub text_search: Option<TextSearchSource>,
    pub listen: SocketAddr,
    pub initial_batch: usize,
    pub workers: usize,
    pub scan_interval: Duration,
    pub auth: AuthConfig,
}

#[derive(Clone, Debug)]
pub struct TextSearchFiles {
    pub model: PathBuf,
    pub tokenizer: PathBuf,
}

#[derive(Clone, Debug)]
pub enum TextSearchSource {
    Local(TextSearchFiles),
    AutoDownload(TextSearchFiles),
}

#[derive(Clone, Debug)]
enum TextSearchModelInput {
    Local(PathBuf),
    AutoDownload,
    Disabled,
}

const TEXT_SEARCH_MODEL_FILENAME: &str = "model.safetensors";
const TEXT_SEARCH_TOKENIZER_FILENAME: &str = "tokenizer.json";
const TEXT_SEARCH_ENABLED_VALUE: &str = "true";
const TEXT_SEARCH_DISABLED_VALUE: &str = "false";
const TEXT_SEARCH_LEGACY_AUTO_VALUE: &str = "auto";
const TEXT_SEARCH_AUTO_CACHE_DIRECTORY: &str = "models/siglip2-base-patch16-224";

impl Config {
    pub fn from_env_and_args() -> Result<Self> {
        let cwd = env::current_dir().context("cannot determine the working directory")?;
        Self::from_sources(cwd, env::args().skip(1), |name| env::var_os(name))
    }

    fn from_sources(
        cwd: PathBuf,
        args: impl IntoIterator<Item = String>,
        get_env: impl Fn(&str) -> Option<OsString>,
    ) -> Result<Self> {
        let args = args.into_iter().collect::<Vec<_>>();
        let is_overridden = |flag: &str| args.iter().any(|arg| arg == flag);
        let mut gallery_dir = if is_overridden("--gallery-dir") {
            cwd.join("pic")
        } else {
            env_path(&get_env, "PIXHELF_GALLERY_DIR", &cwd)?.unwrap_or_else(|| cwd.join("pic"))
        };
        let configured_cache = if is_overridden("--cache-dir") {
            None
        } else {
            env_path(&get_env, "PIXHELF_CACHE_DIR", &cwd)?
        };
        let using_default_cache = configured_cache.is_none() && !is_overridden("--cache-dir");
        let mut cache_dir =
            configured_cache.unwrap_or_else(|| cwd.join(".pixhelf-data").join("thumbnails"));
        let mut text_search_model = if is_overridden("--text-search-model") {
            None
        } else {
            env_text_search_model(&get_env, &cwd)?.or(Some(TextSearchModelInput::AutoDownload))
        };
        let mut listen = match (!is_overridden("--listen"))
            .then(|| env_string(&get_env, "PIXHELF_LISTEN"))
            .transpose()?
            .flatten()
        {
            Some(raw) => raw
                .parse::<SocketAddr>()
                .with_context(|| "PIXHELF_LISTEN must be in HOST:PORT form")?,
            None => "0.0.0.0:3002".parse::<SocketAddr>()?,
        };
        let mut initial_batch = if is_overridden("--initial-batch") {
            60
        } else {
            env_number(&get_env, "PIXHELF_INITIAL_BATCH", 1, 500)?.unwrap_or(60)
        };
        let mut workers = if is_overridden("--workers") {
            default_worker_count()
        } else {
            env_number(&get_env, "PIXHELF_WORKERS", 1, 16)?.unwrap_or_else(default_worker_count)
        };
        let mut scan_interval = Duration::from_secs(if is_overridden("--scan-interval") {
            10
        } else {
            env_number(&get_env, "PIXHELF_SCAN_INTERVAL", 2, 3600)?.unwrap_or(10)
        } as u64);

        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--gallery-dir" => gallery_dir = path_value(&mut args, &arg, &cwd)?,
                "--cache-dir" => cache_dir = path_value(&mut args, &arg, &cwd)?,
                "--text-search-model" => {
                    text_search_model = Some(text_search_model_value(&mut args, &arg, &cwd)?);
                }
                "--listen" => {
                    listen = value(&mut args, &arg)?
                        .parse()
                        .with_context(|| "--listen must be in HOST:PORT form")?;
                }
                "--initial-batch" => {
                    initial_batch = number_value(&mut args, &arg, 1, 500)?;
                }
                "--workers" => workers = number_value(&mut args, &arg, 1, 16)?,
                "--scan-interval" => {
                    scan_interval =
                        Duration::from_secs(number_value(&mut args, &arg, 2, 3600)? as u64);
                }
                "-h" | "--help" => {
                    print_help();
                    std::process::exit(0);
                }
                unknown => bail!("unknown argument: {unknown}; run pixhelf --help for usage"),
            }
        }

        gallery_dir = canonical_directory(&gallery_dir, "gallery")?;
        if using_default_cache && !cache_dir.try_exists()? {
            let legacy = cwd.join(".pixhelf-cache");
            if legacy.try_exists()? {
                bail!(
                    "legacy data found at {}; stop Pixhelf and rename it to {}, or use --cache-dir {} to keep the existing data directory",
                    legacy.display(),
                    cwd.join(".pixhelf-data").display(),
                    legacy.join("thumbnails").display(),
                );
            }
        }
        std::fs::create_dir_all(&cache_dir)
            .with_context(|| format!("cannot create cache directory: {}", cache_dir.display()))?;
        cache_dir = canonical_directory(&cache_dir, "cache")?;
        ensure_cache_is_external(&gallery_dir, &cache_dir)?;
        let text_search = match text_search_model {
            Some(TextSearchModelInput::Local(model)) => {
                Some(TextSearchSource::Local(resolve_text_search_files(&model)?))
            }
            Some(TextSearchModelInput::AutoDownload) => {
                let directory = cache_dir.join(TEXT_SEARCH_AUTO_CACHE_DIRECTORY);
                Some(TextSearchSource::AutoDownload(TextSearchFiles {
                    model: directory.join(TEXT_SEARCH_MODEL_FILENAME),
                    tokenizer: directory.join(TEXT_SEARCH_TOKENIZER_FILENAME),
                }))
            }
            Some(TextSearchModelInput::Disabled) | None => None,
        };

        Ok(Self {
            auth: AuthConfig::from_sources(&cwd, &cache_dir, &get_env)?,
            gallery_dir,
            cache_dir,
            text_search,
            listen,
            initial_batch,
            workers,
            scan_interval,
        })
    }
}

fn canonical_directory(path: &std::path::Path, label: &str) -> Result<PathBuf> {
    if !path.is_dir() {
        bail!("{label} directory does not exist: {}", path.display());
    }
    std::fs::canonicalize(path)
        .with_context(|| format!("cannot resolve {label} directory: {}", path.display()))
}

fn canonical_file(path: &std::path::Path, label: &str) -> Result<PathBuf> {
    if !path.is_file() {
        bail!("{label} file does not exist: {}", path.display());
    }
    std::fs::canonicalize(path)
        .with_context(|| format!("cannot resolve {label} file: {}", path.display()))
}

fn resolve_text_search_files(model_or_directory: &std::path::Path) -> Result<TextSearchFiles> {
    let model = if model_or_directory.is_dir() {
        model_or_directory.join(TEXT_SEARCH_MODEL_FILENAME)
    } else {
        model_or_directory.to_path_buf()
    };
    let model = canonical_file(&model, "text-search model")?;
    let tokenizer = canonical_file(
        &model.with_file_name(TEXT_SEARCH_TOKENIZER_FILENAME),
        "SigLIP 2 tokenizer",
    )?;

    Ok(TextSearchFiles { model, tokenizer })
}

fn ensure_cache_is_external(
    gallery_dir: &std::path::Path,
    cache_dir: &std::path::Path,
) -> Result<()> {
    if cache_dir.starts_with(gallery_dir) {
        bail!(
            "cache directory must be outside the gallery directory: {}",
            cache_dir.display()
        );
    }
    Ok(())
}

fn value(args: &mut impl Iterator<Item = String>, flag: &str) -> Result<String> {
    args.next()
        .with_context(|| format!("{flag} requires a value"))
}

fn env_value(get_env: &impl Fn(&str) -> Option<OsString>, name: &str) -> Result<Option<OsString>> {
    let Some(value) = get_env(name) else {
        return Ok(None);
    };
    if value.is_empty() {
        bail!("{name} cannot be empty");
    }
    Ok(Some(value))
}

fn env_string(get_env: &impl Fn(&str) -> Option<OsString>, name: &str) -> Result<Option<String>> {
    env_value(get_env, name)?
        .map(|value| {
            value
                .into_string()
                .map_err(|_| anyhow!("{name} must be valid UTF-8"))
        })
        .transpose()
}

fn env_path(
    get_env: &impl Fn(&str) -> Option<OsString>,
    name: &str,
    cwd: &std::path::Path,
) -> Result<Option<PathBuf>> {
    Ok(env_value(get_env, name)?.map(|value| resolve_path(PathBuf::from(value), cwd)))
}

fn env_text_search_model(
    get_env: &impl Fn(&str) -> Option<OsString>,
    cwd: &std::path::Path,
) -> Result<Option<TextSearchModelInput>> {
    Ok(env_value(get_env, "PIXHELF_TEXT_SEARCH_MODEL")?
        .map(|value| parse_text_search_model(value, cwd)))
}

fn env_number(
    get_env: &impl Fn(&str) -> Option<OsString>,
    name: &str,
    min: usize,
    max: usize,
) -> Result<Option<usize>> {
    env_string(get_env, name)?
        .map(|raw| parse_number(&raw, name, min, max))
        .transpose()
}

fn path_value(
    args: &mut impl Iterator<Item = String>,
    flag: &str,
    cwd: &std::path::Path,
) -> Result<PathBuf> {
    Ok(resolve_path(PathBuf::from(value(args, flag)?), cwd))
}

fn text_search_model_value(
    args: &mut impl Iterator<Item = String>,
    flag: &str,
    cwd: &std::path::Path,
) -> Result<TextSearchModelInput> {
    Ok(parse_text_search_model(
        OsString::from(value(args, flag)?),
        cwd,
    ))
}

fn parse_text_search_model(value: OsString, cwd: &std::path::Path) -> TextSearchModelInput {
    if value == OsStr::new(TEXT_SEARCH_ENABLED_VALUE)
        || value == OsStr::new(TEXT_SEARCH_LEGACY_AUTO_VALUE)
    {
        TextSearchModelInput::AutoDownload
    } else if value == OsStr::new(TEXT_SEARCH_DISABLED_VALUE) {
        TextSearchModelInput::Disabled
    } else {
        TextSearchModelInput::Local(resolve_path(PathBuf::from(value), cwd))
    }
}

fn resolve_path(path: PathBuf, cwd: &std::path::Path) -> PathBuf {
    if path.is_absolute() {
        path
    } else {
        cwd.join(path)
    }
}

fn number_value(
    args: &mut impl Iterator<Item = String>,
    flag: &str,
    min: usize,
    max: usize,
) -> Result<usize> {
    let raw = value(args, flag)?;
    parse_number(&raw, flag, min, max)
}

fn parse_number(raw: &str, label: &str, min: usize, max: usize) -> Result<usize> {
    let parsed = raw
        .parse::<usize>()
        .with_context(|| format!("{label} must be a number"))?;
    if !(min..=max).contains(&parsed) {
        bail!("{label} must be between {min} and {max}");
    }
    Ok(parsed)
}

fn default_worker_count() -> usize {
    std::thread::available_parallelism()
        .map(|parallelism| parallelism.get().clamp(2, 4))
        .unwrap_or(2)
}

fn print_help() {
    println!(
        "pixhelf - a self-hosted image gallery\n\n\
Usage: pixhelf [OPTIONS]\n\n\
Options:\n  \
  --gallery-dir PATH     Gallery root (default: ./pic)\n  \
  --cache-dir PATH       Application data (default: ./.pixhelf-data/thumbnails)\n  \
  --text-search-model VALUE 'true', 'false', SigLIP 2 Base directory, or model file (default: true)\n  \
  --listen HOST:PORT     Listen address (default: 0.0.0.0:3002)\n  \
  --initial-batch N      Initial homepage thumbnail batch (default: 60)\n  \
  --workers N            Background thumbnail workers (default: 2-4, based on CPU)\n  \
  --scan-interval SEC    Gallery rescan interval (default: 10)\n  \
  --hash-password       Generate an Argon2id hash (hidden prompt or stdin)\n  \
  --check-media         Verify embedded media tools\n  \
  --media-licenses      Show embedded media component licenses\n  \
  -h, --help             Show this help\n\n\
Environment:\n  \
  PIXHELF_GALLERY_DIR, PIXHELF_CACHE_DIR, PIXHELF_TEXT_SEARCH_MODEL,\n  \
  PIXHELF_LISTEN,\n  \
  PIXHELF_INITIAL_BATCH, PIXHELF_WORKERS, PIXHELF_SCAN_INTERVAL,\n  \
  PIXHELF_AUTH_ENABLED (default: true), PIXHELF_AUTH_USERNAME (default: admin),\n  \
  PIXHELF_AUTH_PASSWORD_HASH, PIXHELF_AUTH_PASSWORD_HASH_FILE,\n  \
  PIXHELF_PUBLIC_URL (optional HTTP/HTTPS origin override), PIXHELF_TRUSTED_PROXIES (CIDRs)\n\n\
Without password environment variables, create the administrator in the web setup page.\n\
Setup and login support HTTP and HTTPS. Settings persist in CACHE_DIR/auth/.\n\n\
Command-line options override matching environment variables."
    );
}
