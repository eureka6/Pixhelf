use std::{
    ffi::OsString,
    io::{ErrorKind, Read},
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context, Result, bail};
use reqwest::{Client, StatusCode, header::RANGE};
use sha2::{Digest, Sha256};
use tokio::{fs, io::AsyncWriteExt};
use tracing::{debug, info, warn};

use crate::config::TextSearchFiles;

const MODEL_REVISION: &str = "75de2d55ec2d0b4efc50b3e9ad70dba96a7b2fa2";
const MODEL_BASE_URL: &str = "https://huggingface.co/google/siglip2-base-patch16-224/resolve";
const MEBIBYTE: u64 = 1024 * 1024;
const PROGRESS_INTERVAL: u64 = 64 * MEBIBYTE;
const DOWNLOAD_ATTEMPTS: usize = 5;

const ARTIFACTS: [Artifact; 2] = [
    Artifact {
        kind: ArtifactKind::Model,
        filename: "model.safetensors",
        sha256: "612923381c76ec5a9bed335d1c48827e3f2e506ac31b044b63b2031fadee6a0b",
        size: 1_500_800_904,
    },
    Artifact {
        kind: ArtifactKind::Tokenizer,
        filename: "tokenizer.json",
        sha256: "cb9140fae3ac5122c972d37adf83e1248471a38147ad76f8215c8872c6fd8322",
        size: 34_363_039,
    },
];

#[derive(Clone, Copy)]
struct Artifact {
    kind: ArtifactKind,
    filename: &'static str,
    sha256: &'static str,
    size: u64,
}

#[derive(Clone, Copy)]
enum ArtifactKind {
    Model,
    Tokenizer,
}

impl Artifact {
    fn destination<'a>(&self, files: &'a TextSearchFiles) -> &'a Path {
        match self.kind {
            ArtifactKind::Model => &files.model,
            ArtifactKind::Tokenizer => &files.tokenizer,
        }
    }

    fn url(&self) -> String {
        format!("{MODEL_BASE_URL}/{MODEL_REVISION}/{}", self.filename)
    }
}

pub(crate) async fn ensure_automatic_model(files: &TextSearchFiles) -> Result<()> {
    let mut missing = Vec::new();
    for artifact in ARTIFACTS {
        let destination = artifact.destination(files);
        if cached_artifact_is_valid(destination, artifact).await? {
            debug!(file = %destination.display(), "复用已校验的模型缓存");
        } else {
            missing.push(artifact);
        }
    }

    if missing.is_empty() {
        return Ok(());
    }

    for destination in [&files.model, &files.tokenizer] {
        let parent = destination.parent().with_context(|| {
            format!("model cache path has no parent: {}", destination.display())
        })?;
        fs::create_dir_all(parent)
            .await
            .with_context(|| format!("cannot create model cache: {}", parent.display()))?;
    }

    let client = Client::builder()
        .connect_timeout(Duration::from_secs(30))
        .user_agent(concat!("pixhelf/", env!("CARGO_PKG_VERSION")))
        .build()
        .context("cannot initialise the model downloader")?;
    for artifact in missing {
        let url = artifact.url();
        download_artifact(&client, artifact.destination(files), artifact, &url).await?;
    }

    debug!(
        directory = %files.model.parent().unwrap_or(&files.model).display(),
        "文字搜图模型下载完成，校验通过"
    );
    Ok(())
}

async fn download_artifact(
    client: &Client,
    destination: &Path,
    artifact: Artifact,
    url: &str,
) -> Result<()> {
    for attempt in 1..=DOWNLOAD_ATTEMPTS {
        let result = download_artifact_once(client, destination, artifact, url).await;
        if result.is_ok() || attempt == DOWNLOAD_ATTEMPTS {
            return result.with_context(|| {
                format!(
                    "failed to download {} after {attempt} attempts",
                    artifact.filename
                )
            });
        }

        let error = result.expect_err("failed download must contain an error");
        let retry_seconds = 1_u64 << (attempt - 1);
        warn!(
            file = artifact.filename,
            attempt,
            retry_seconds,
            error = %format!("{error:#}"),
            "模型下载失败，稍后重试"
        );
        tokio::time::sleep(Duration::from_secs(retry_seconds)).await;
    }
    unreachable!("download attempt loop always returns")
}

async fn download_artifact_once(
    client: &Client,
    destination: &Path,
    artifact: Artifact,
    url: &str,
) -> Result<()> {
    let partial = suffixed_path(destination, ".part");
    let mut downloaded = file_size_or_zero(&partial).await?;

    if downloaded == artifact.size {
        if sha256_file(partial.clone()).await? == artifact.sha256 {
            install_artifact(&partial, destination, artifact.sha256).await?;
            return Ok(());
        }
        fs::remove_file(&partial)
            .await
            .with_context(|| format!("cannot remove invalid download: {}", partial.display()))?;
        downloaded = 0;
    } else if downloaded > artifact.size {
        fs::remove_file(&partial)
            .await
            .with_context(|| format!("cannot remove invalid download: {}", partial.display()))?;
        downloaded = 0;
    }

    let resumed_from = downloaded;
    let mut request = client.get(url);
    if resumed_from > 0 {
        request = request.header(RANGE, format!("bytes={resumed_from}-"));
    }

    info!(
        file = artifact.filename,
        "开始下载模型：{:.1} / {:.1} MiB",
        resumed_from as f64 / MEBIBYTE as f64,
        artifact.size as f64 / MEBIBYTE as f64
    );
    let mut response = request
        .send()
        .await
        .with_context(|| format!("cannot download {url}"))?;
    if resumed_from > 0 && response.status() != StatusCode::PARTIAL_CONTENT {
        info!(
            file = artifact.filename,
            "下载源不支持断点续传，将重新下载此文件"
        );
        response = client
            .get(url)
            .send()
            .await
            .with_context(|| format!("cannot restart download {url}"))?;
    }
    let status = response.status();
    if !status.is_success() {
        bail!("model download returned HTTP {status}: {url}");
    }

    let resuming = resumed_from > 0 && status == StatusCode::PARTIAL_CONTENT;
    if !resuming {
        downloaded = 0;
    }
    let mut options = fs::OpenOptions::new();
    options.create(true).write(true);
    if resuming {
        options.append(true);
    } else {
        options.truncate(true);
    }
    let mut output = options
        .open(&partial)
        .await
        .with_context(|| format!("cannot open model download: {}", partial.display()))?;
    let mut next_progress = downloaded.saturating_add(PROGRESS_INTERVAL);

    while let Some(chunk) = response
        .chunk()
        .await
        .with_context(|| format!("model download interrupted: {}", artifact.filename))?
    {
        output
            .write_all(&chunk)
            .await
            .with_context(|| format!("cannot write model download: {}", partial.display()))?;
        downloaded = downloaded.saturating_add(chunk.len() as u64);
        if downloaded > artifact.size {
            bail!(
                "downloaded {} is larger than expected ({} > {} bytes)",
                artifact.filename,
                downloaded,
                artifact.size
            );
        }
        if downloaded >= next_progress || downloaded == artifact.size {
            info!(
                file = artifact.filename,
                "模型下载进度：{:.1} / {:.1} MiB（{}%）",
                downloaded as f64 / MEBIBYTE as f64,
                artifact.size as f64 / MEBIBYTE as f64,
                downloaded.saturating_mul(100) / artifact.size
            );
            next_progress = downloaded.saturating_add(PROGRESS_INTERVAL);
        }
    }
    output
        .sync_all()
        .await
        .with_context(|| format!("cannot save model download: {}", partial.display()))?;
    drop(output);

    if downloaded != artifact.size {
        bail!(
            "downloaded {} has the wrong size ({} of {} bytes); restart Pixhelf to resume",
            artifact.filename,
            downloaded,
            artifact.size
        );
    }

    let checksum = sha256_file(partial.clone()).await?;
    if checksum != artifact.sha256 {
        fs::remove_file(&partial).await.with_context(|| {
            format!(
                "cannot remove checksum-mismatched file: {}",
                partial.display()
            )
        })?;
        bail!(
            "downloaded {} failed SHA-256 verification",
            artifact.filename
        );
    }

    install_artifact(&partial, destination, artifact.sha256).await
}

async fn cached_artifact_is_valid(path: &Path, artifact: Artifact) -> Result<bool> {
    let metadata = match fs::metadata(path).await {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
        Err(error) => {
            return Err(error)
                .with_context(|| format!("cannot inspect cached model: {}", path.display()));
        }
    };
    if !metadata.is_file() || metadata.len() != artifact.size {
        return Ok(false);
    }

    let marker = checksum_marker(path);
    if let Ok(recorded) = fs::read_to_string(&marker).await
        && recorded.trim() == artifact.sha256
        && marker_is_current(&marker, &metadata).await
    {
        return Ok(true);
    }

    if sha256_file(path.to_path_buf()).await? != artifact.sha256 {
        return Ok(false);
    }
    write_checksum_marker(path, artifact.sha256).await?;
    Ok(true)
}

async fn marker_is_current(marker: &Path, artifact: &std::fs::Metadata) -> bool {
    let Ok(marker) = fs::metadata(marker).await else {
        return false;
    };
    match (marker.modified(), artifact.modified()) {
        (Ok(marker_time), Ok(artifact_time)) => marker_time >= artifact_time,
        _ => true,
    }
}

async fn file_size_or_zero(path: &Path) -> Result<u64> {
    match fs::metadata(path).await {
        Ok(metadata) if metadata.is_file() => Ok(metadata.len()),
        Ok(_) => bail!("model download path is not a file: {}", path.display()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(0),
        Err(error) => {
            Err(error).with_context(|| format!("cannot inspect download: {}", path.display()))
        }
    }
}

async fn sha256_file(path: PathBuf) -> Result<String> {
    let display = path.display().to_string();
    tokio::task::spawn_blocking(move || {
        let mut file = std::fs::File::open(&path)
            .with_context(|| format!("cannot open file for verification: {display}"))?;
        let mut hasher = Sha256::new();
        let mut buffer = vec![0_u8; 1024 * 1024];
        loop {
            let read = file
                .read(&mut buffer)
                .with_context(|| format!("cannot verify file: {display}"))?;
            if read == 0 {
                break;
            }
            hasher.update(&buffer[..read]);
        }
        Ok(format!("{:x}", hasher.finalize()))
    })
    .await
    .context("model verification task stopped")?
}

async fn install_artifact(partial: &Path, destination: &Path, checksum: &str) -> Result<()> {
    if fs::try_exists(destination).await.with_context(|| {
        format!(
            "cannot inspect model destination: {}",
            destination.display()
        )
    })? {
        fs::remove_file(destination)
            .await
            .with_context(|| format!("cannot replace cached model: {}", destination.display()))?;
    }
    fs::rename(partial, destination).await.with_context(|| {
        format!(
            "cannot install downloaded model: {} -> {}",
            partial.display(),
            destination.display()
        )
    })?;
    write_checksum_marker(destination, checksum).await
}

async fn write_checksum_marker(path: &Path, checksum: &str) -> Result<()> {
    let marker = checksum_marker(path);
    let temporary = suffixed_path(&marker, ".tmp");
    fs::write(&temporary, format!("{checksum}\n"))
        .await
        .with_context(|| format!("cannot write model checksum: {}", temporary.display()))?;
    if fs::try_exists(&marker)
        .await
        .with_context(|| format!("cannot inspect model checksum: {}", marker.display()))?
    {
        fs::remove_file(&marker)
            .await
            .with_context(|| format!("cannot replace model checksum: {}", marker.display()))?;
    }
    fs::rename(&temporary, &marker)
        .await
        .with_context(|| format!("cannot save model checksum: {}", marker.display()))
}

fn checksum_marker(path: &Path) -> PathBuf {
    suffixed_path(path, ".sha256")
}

fn suffixed_path(path: &Path, suffix: &str) -> PathBuf {
    let mut value = OsString::from(path.as_os_str());
    value.push(suffix);
    PathBuf::from(value)
}
