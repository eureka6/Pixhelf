use std::{
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use clap::Args;
use flate2::{Compression, write::GzEncoder};
use pixhelf_build::{
    files,
    frontend::{self, BuildOptions},
    process,
};

#[derive(Args)]
pub struct Options {
    /// Bundle directory (default: dist/pixhelf-test).
    #[arg(long)]
    output: Option<PathBuf>,
    /// Use Cargo's development backend profile for a faster local build.
    #[arg(long)]
    debug: bool,
    /// Update web/ and create a web-only archive; leave the executable untouched.
    #[arg(long)]
    frontend_only: bool,
    /// Package the existing frontend/dist bundle without rebuilding.
    #[arg(long)]
    assets_only: bool,
}

pub fn run(root: &Path, options: Options) -> Result<()> {
    let executable = format!("pixhelf{}", std::env::consts::EXE_SUFFIX);
    let destination = files::output_directory(
        root,
        &options
            .output
            .unwrap_or_else(|| root.join("dist/pixhelf-test")),
    )?;
    ensure!(
        !options.frontend_only || destination.join(&executable).is_file(),
        "--frontend-only requires an existing test bundle"
    );
    frontend::build(
        root,
        &BuildOptions {
            output: Some(destination.join("web")),
            assets_only: options.assets_only,
            ..Default::default()
        },
    )?;
    let binary = if options.frontend_only {
        None
    } else {
        Some(process::build_backend(root, !options.debug)?)
    };
    // Keep the published directory stable throughout archiving, including concurrent builds.
    let _lock = files::lock(&root.join("target/frontend-cache/build.lock"))?;
    if let Some(binary) = binary {
        let temporary = destination.join(format!("{executable}.next"));
        fs::copy(binary, &temporary)?;
        fs::rename(temporary, destination.join(&executable))?;
    }
    let suffix = if options.frontend_only {
        "-web.tar.gz"
    } else {
        ".tar.gz"
    };
    let archive = files::sibling(&destination, suffix)?;
    let temporary = files::sibling(&archive, ".next")?;
    let output = GzEncoder::new(fs::File::create(&temporary)?, Compression::default());
    let mut package = tar::Builder::new(output);
    package.mode(tar::HeaderMode::Deterministic);
    package.follow_symlinks(false);
    // Never include galleries, credentials or caches created while testing.
    if options.frontend_only {
        package.append_dir_all("web", destination.join("web"))?;
    } else {
        let name = destination.file_name().context("bundle name")?;
        package.append_path_with_name(
            destination.join(&executable),
            Path::new(name).join(&executable),
        )?;
        package.append_dir_all(Path::new(name).join("web"), destination.join("web"))?;
    }
    package.into_inner()?.finish()?;
    process::check_cancelled()?;
    fs::rename(temporary, &archive)?;
    println!(
        "Test bundle: {}\nDownloadable archive: {}",
        destination.display(),
        archive.display()
    );
    println!("Run {executable} with your usual arguments. Keep web/ beside the executable.");
    Ok(())
}
