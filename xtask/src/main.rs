mod dev;
mod package;
mod source;

use std::{
    path::{Path, PathBuf},
    process::ExitCode,
};

use anyhow::Result;
use clap::{Args, Parser, Subcommand};
use pixhelf_build::{frontend, process};

#[derive(Parser)]
#[command(
    name = "cargo xtask",
    about = "Build, develop and package Pixhelf with Rust"
)]
struct Cli {
    #[command(subcommand)]
    command: Task,
}

#[derive(Subcommand)]
enum Task {
    /// Build the React frontend and its resource manifest.
    Frontend(FrontendArgs),
    /// Start Pixhelf and watch frontend changes on one HTTP origin.
    Dev(dev::Options),
    /// Open a local Pixhelf session with sample media and live updates.
    #[cfg(windows)]
    Preview(dev::PreviewOptions),
    /// Build a test bundle, or just its web update archive.
    Package(package::Options),
    /// Archive the current source tree without galleries, credentials or build output.
    Source(source::Options),
}

#[derive(Args)]
struct FrontendArgs {
    /// Build React without minification.
    #[arg(long)]
    dev: bool,
    /// Reuse the current frontend/dist bundle.
    #[arg(long, conflicts_with = "styles_only")]
    assets_only: bool,
    /// Update the main stylesheet and manifest without compiling TypeScript.
    #[arg(long)]
    styles_only: bool,
    /// Web output directory (default: frontend/dist).
    #[arg(long)]
    output: Option<PathBuf>,
}

fn execute(root: &Path, task: Task) -> Result<()> {
    match task {
        Task::Frontend(options) => frontend::build(
            root,
            &frontend::BuildOptions {
                dev: options.dev,
                assets_only: options.assets_only,
                styles_only: options.styles_only,
                output: options.output,
            },
        ),
        Task::Dev(options) => dev::run(root, options),
        #[cfg(windows)]
        Task::Preview(options) => dev::preview(root, options),
        Task::Package(options) => package::run(root, options),
        Task::Source(options) => source::run(root, options),
    }
}

async fn shutdown_signal() -> Result<()> {
    #[cfg(unix)]
    {
        let mut terminate =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
        tokio::select! {
            result = tokio::signal::ctrl_c() => result?,
            _ = terminate.recv() => {},
        }
    }
    #[cfg(not(unix))]
    tokio::signal::ctrl_c().await?;
    Ok(())
}

async fn run() -> Result<()> {
    let cli = Cli::parse();
    #[cfg(windows)]
    let preview_window = matches!(&cli.command, Task::Preview(_))
        && std::env::var_os("PIXHELF_PREVIEW_WINDOW").is_some_and(|value| value == "1");
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("project directory")
        .to_owned();
    let mut task = tokio::task::spawn_blocking(move || execute(&root, cli.command));
    tokio::select! {
        biased;
        signal = shutdown_signal() => {
            process::cancel();
            let _ = task.await;
            #[cfg(windows)]
            if preview_window && signal.is_ok() {
                println!("实机测试已停止，窗口将在 2 秒后关闭。");
                std::thread::sleep(std::time::Duration::from_secs(2));
            }
            signal
        },
        result = &mut task => result?,
    }
}

#[tokio::main(worker_threads = 2)]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error:#}");
            ExitCode::FAILURE
        }
    }
}
