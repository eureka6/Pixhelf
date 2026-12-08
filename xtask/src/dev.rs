use anyhow::{Context, Result, ensure};
use clap::Args;
use pixhelf_build::{files, process};
use std::{
    ffi::OsString,
    fs,
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::Duration,
};

const DEFAULT_WEB_PORT: u16 = 5173;
#[cfg(windows)]
const PREVIEW_DATA_DIRECTORY: &str = ".pixhelf-preview";
const DEFAULT_HOST: &str = "0.0.0.0";

#[derive(Args)]
pub struct Options {
    #[arg(long, default_value = DEFAULT_HOST)]
    host: String,
    /// Backend API port.
    #[arg(long, default_value_t = 3002)]
    port: u16,
    /// Vite frontend port.
    #[arg(long, default_value_t = DEFAULT_WEB_PORT)]
    web_port: u16,
    /// Reuse an existing external-frontend backend build.
    #[arg(long)]
    no_build: bool,
    /// Disable Vite file watching.
    #[arg(long)]
    no_watch: bool,
    /// Use an existing external-frontend executable.
    #[arg(long)]
    binary: Option<PathBuf>,
    /// Arguments passed to Pixhelf after --.
    #[arg(last = true, allow_hyphen_values = true)]
    arguments: Vec<OsString>,
}

#[cfg(windows)]
#[derive(Args)]
pub struct PreviewOptions {
    /// Address for the preview page. Use 127.0.0.1 for this computer only.
    #[arg(long, default_value = DEFAULT_HOST, value_parser = [DEFAULT_HOST, "127.0.0.1"])]
    host: String,
    /// Start the server without opening a browser.
    #[arg(long)]
    no_open: bool,
}

#[cfg(windows)]
fn preview_lock(path: &Path) -> Result<fs::File> {
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)?;
    match lock.try_lock() {
        Ok(()) => Ok(lock),
        Err(fs::TryLockError::WouldBlock) => {
            anyhow::bail!("实机测试已经在运行，请使用已打开的页面。")
        }
        Err(fs::TryLockError::Error(error)) => Err(error.into()),
    }
}

#[cfg(windows)]
fn preview_data(root: &Path) -> Result<PathBuf> {
    let data = root.join(PREVIEW_DATA_DIRECTORY);
    let legacy = root.join("target/dev/preview");
    if data.try_exists()? {
        ensure!(data.is_dir(), "实机测试数据目录无效：{}", data.display());
    } else if legacy.try_exists()? {
        let resolved_root = root.canonicalize()?;
        ensure!(
            legacy.is_dir()
                && legacy.canonicalize()? == resolved_root.join("target/dev/preview")
                && files::absolute(&data)? == resolved_root.join(PREVIEW_DATA_DIRECTORY),
            "实机测试数据必须位于项目目录内：{}",
            legacy.display()
        );
        // Check older launchers before renaming the entire data directory.
        drop(preview_lock(&legacy.join("launcher.lock"))?);
        fs::rename(&legacy, &data).with_context(|| {
            format!("无法迁移实机测试数据，请先关闭旧实例：{}", legacy.display())
        })?;
    }
    Ok(data)
}

#[cfg(windows)]
pub fn preview(root: &Path, options: PreviewOptions) -> Result<()> {
    let _lock = preview_lock(&root.join(".pixhelf-preview.lock"))?;
    let data = preview_data(root)?;

    let frontend = root.join("frontend");
    if !frontend.join("node_modules/vite/bin/vite.js").is_file() {
        println!("首次启动，正在安装 Pixhelf 依赖。");
        process::run(Command::new("npm.cmd").current_dir(&frontend).args([
            "ci",
            "--no-audit",
            "--no-fund",
        ]))?;
    }

    let gallery = data.join("gallery");
    fs::create_dir_all(&gallery)?;
    let initialized = data.join("samples-installed");
    if !initialized.is_file() {
        if fs::read_dir(&gallery)?.next().transpose()?.is_none() {
            seed_gallery(root, &gallery)?;
        }
        fs::write(initialized, b"")?;
    }
    println!("实机测试数据：{}", data.display());
    println!("正在启动 Pixhelf。关闭此窗口即可结束测试。");
    run_dev(
        root,
        Options {
            host: options.host,
            port: 0,
            web_port: DEFAULT_WEB_PORT,
            no_build: false,
            no_watch: false,
            binary: None,
            arguments: vec![
                "--gallery-dir".into(),
                gallery.into_os_string(),
                "--cache-dir".into(),
                data.join("cache").into_os_string(),
                "--text-search-model".into(),
                "false".into(),
            ],
        },
        Some(!options.no_open),
    )
}

#[cfg(windows)]
fn seed_gallery(root: &Path, gallery: &Path) -> Result<()> {
    let album = gallery.join("Pixhelf 样片");
    fs::create_dir_all(&album)?;
    for (source, name) in [
        ("readme.webp", "海岸.webp"),
        ("frontend/scripts/fixtures/animated.gif", "animated.gif"),
        ("frontend/scripts/fixtures/heif-vui.heic", "heif-vui.heic"),
        ("frontend/scripts/fixtures/live-photo.jpg", "live-photo.jpg"),
        ("frontend/scripts/fixtures/live-photo.mp4", "live-photo.mp4"),
        (
            "frontend/scripts/fixtures/portrait-video.mp4",
            "portrait-video.mp4",
        ),
    ] {
        fs::copy(root.join(source), album.join(name))
            .with_context(|| format!("准备样片 {name}"))?;
    }
    Ok(())
}

fn existing_binary(root: &Path) -> PathBuf {
    let mut target = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("target"));
    if target.is_relative() {
        target = root.join(target);
    }
    if let Some(triple) = std::env::var_os("CARGO_BUILD_TARGET") {
        target.push(triple);
    }
    target.join(if cfg!(windows) {
        "debug/pixhelf.exe"
    } else {
        "debug/pixhelf"
    })
}
pub fn run(root: &Path, options: Options) -> Result<()> {
    run_dev(root, options, None)
}

fn run_dev(root: &Path, mut options: Options, preview_open: Option<bool>) -> Result<()> {
    let preview = preview_open.is_some();
    ensure!(
        !options
            .arguments
            .iter()
            .any(|arg| arg == "--frontend-dir" || arg == "--listen"),
        "use --host/--port for the API server; Vite serves the frontend"
    );
    ensure!(
        options.port != options.web_port,
        "API and frontend need different ports"
    );
    ensure!(
        root.join("frontend/node_modules/vite").is_dir(),
        "install frontend dependencies first: npm --prefix frontend ci"
    );
    let binary = match options.binary {
        Some(path) => files::absolute(&path)?,
        None if options.no_build => existing_binary(root),
        None => process::build_backend(root, false)?,
    };
    for (flag, value, env_name) in [
        (
            "--gallery-dir",
            root.join("target/dev/gallery").into_os_string(),
            "PIXHELF_GALLERY_DIR",
        ),
        (
            "--cache-dir",
            root.join("target/dev/cache").into_os_string(),
            "PIXHELF_CACHE_DIR",
        ),
        (
            "--text-search-model",
            "false".into(),
            "PIXHELF_TEXT_SEARCH_MODEL",
        ),
    ] {
        if !options.arguments.iter().any(|arg| arg == flag) && std::env::var_os(env_name).is_none()
        {
            if flag == "--gallery-dir" {
                fs::create_dir_all(Path::new(&value))?;
            }
            options.arguments.extend([flag.into(), value]);
        }
    }
    let host = if options.host.contains(':') {
        format!("[{}]", options.host)
    } else {
        options.host.clone()
    };
    let proxy_host = match options.host.as_str() {
        "0.0.0.0" => "127.0.0.1",
        "::" => "[::1]",
        _ => &host,
    };
    let frontend_dir = root.join("frontend");
    let mut command = if cfg!(windows) {
        process::run(
            Command::new("node.exe")
                .current_dir(&frontend_dir)
                .arg("scripts/prepare-libmedia.mjs"),
        )?;
        // Own the Vite process directly so stopping the launcher releases its port.
        let mut command = Command::new("node.exe");
        command.arg("node_modules/vite/bin/vite.js");
        command
    } else {
        let mut command = Command::new("npm");
        command.args(["run", "dev", "--"]);
        command
    };
    if let Some(open) = preview_open {
        let web = TcpListener::bind((options.host.as_str(), options.web_port))
            .or_else(|_| TcpListener::bind((options.host.as_str(), 0)))
            .context("无法为实机测试分配监听端口")?;
        options.web_port = web.local_addr()?.port();
        options.port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?
            .local_addr()?
            .port();
        if open {
            command.arg("--open");
        }
        command
            .args(["--logLevel", "warn"])
            .env("PIXHELF_PREVIEW_LOCAL_SETUP", "1");
    }
    let backend_host = if preview { proxy_host } else { &host };
    let address = format!("{backend_host}:{}", options.port);
    let mut backend = Command::new(&binary);
    backend
        .current_dir(root)
        .args(["--api-only", "--listen", &address])
        .args(options.arguments);
    if preview {
        backend
            .env("PIXHELF_AUTH_ENABLED", "true")
            .env_remove("PIXHELF_AUTH_PASSWORD_HASH")
            .env_remove("PIXHELF_AUTH_PASSWORD_HASH_FILE")
            .env_remove("PIXHELF_PUBLIC_URL")
            .env_remove("PIXHELF_TRUSTED_PROXIES")
            .env_remove("PIXHELF_TEXT_SEARCH_VOCAB")
            .env("RUST_LOG", "error");
    }
    let mut server = process::ManagedChild::spawn(&mut backend)?;
    if preview {
        wait_for_listener(&mut server, (Ipv4Addr::LOCALHOST, options.port).into())?;
    }
    command
        .current_dir(&frontend_dir)
        .args([
            "--host",
            &options.host,
            "--port",
            &options.web_port.to_string(),
        ])
        .env(
            "PIXHELF_API_TARGET",
            format!("http://{proxy_host}:{}", options.port),
        );
    if options.no_watch {
        command.env("PIXHELF_DEV_NO_WATCH", "1");
    }
    let mut frontend = process::ManagedChild::spawn(&mut command)?;
    if preview {
        wait_for_listener(
            &mut frontend,
            (Ipv4Addr::LOCALHOST, options.web_port).into(),
        )?;
        println!("Pixhelf 正在监听 {host}:{}", options.web_port);
    } else {
        println!(
            "React: http://{proxy_host}:{}; API: http://{address}. Vite updates TSX/CSS immediately.",
            options.web_port
        );
    }
    loop {
        if process::cancelled() {
            return Ok(());
        }
        for (name, child) in [("API", &mut server), ("Vite", &mut frontend)] {
            if let Some(status) = child.poll()? {
                ensure!(status.success(), "{name} exited: {status}");
                return Ok(());
            }
        }
        thread::sleep(Duration::from_millis(250));
    }
}

fn wait_for_listener(child: &mut process::ManagedChild, address: SocketAddr) -> Result<()> {
    let retry = Duration::from_millis(50);
    for _ in 0..200 {
        process::check_cancelled()?;
        if let Some(status) = child.poll()? {
            anyhow::bail!("Pixhelf 启动失败 ({status})");
        }
        if TcpStream::connect_timeout(&address, retry).is_ok() {
            return Ok(());
        }
        thread::sleep(retry);
    }
    anyhow::bail!("Pixhelf 启动超时")
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn migrates_and_reuses_the_entire_preview_directory() {
        let root = tempfile::tempdir().unwrap();
        let legacy = root.path().join("target/dev/preview");
        let files = [
            "gallery/album/photo.jpg",
            "cache/auth/account.json",
            "cache/720-webp-q82-v1/photo.webp",
            "cache/settings/openlist.json",
            "cache/settings/openlist-library/library.json",
            "cache/settings/openlist-library/previews/photo.jpg",
            "samples-installed",
        ];
        for name in files {
            let path = legacy.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, name).unwrap();
        }
        let original = fs::metadata(legacy.join(files[0]))
            .unwrap()
            .modified()
            .unwrap();
        let lock = preview_lock(&legacy.join("launcher.lock")).unwrap();
        assert!(preview_data(root.path()).is_err());
        drop(lock);

        let data = preview_data(root.path()).unwrap();
        assert_eq!(data, root.path().join(PREVIEW_DATA_DIRECTORY));
        assert!(!legacy.exists());
        for name in files {
            assert_eq!(fs::read_to_string(data.join(name)).unwrap(), name);
        }
        assert_eq!(
            fs::metadata(data.join(files[0]))
                .unwrap()
                .modified()
                .unwrap(),
            original
        );
        assert_eq!(preview_data(root.path()).unwrap(), data);
    }
}
