use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context, Result, ensure};
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::{files, process};

pub const STYLES: &[&str] = &[
    "base.css",
    "auth.css",
    "styles.css",
    "timeline.css",
    "photoCardActions.css",
    "selection.css",
    "directories.css",
    "PhotoInformation.css",
    "search.css",
    "imageSearch.css",
    "video.css",
    "mobileOverlays.css",
    "albums.css",
    "mobileNavigation.css",
    "sidebar.css",
    "settings.css",
];

#[derive(Clone, Debug, Default)]
pub struct BuildOptions {
    pub dev: bool,
    pub assets_only: bool,
    pub styles_only: bool,
    pub output: Option<PathBuf>,
}

pub fn build(root: &Path, options: &BuildOptions) -> Result<()> {
    let frontend = root.join("frontend");
    let destination = files::output_directory(
        root,
        &options
            .output
            .clone()
            .unwrap_or_else(|| frontend.join("dist")),
    )?;
    let _lock = files::lock(&root.join("target/frontend-cache/build.lock"))?;
    let stylesheet = STYLES
        .iter()
        .map(|name| fs::read_to_string(frontend.join("src").join(name)))
        .collect::<std::io::Result<Vec<_>>>()?
        .join("\n");
    if options.styles_only {
        ensure!(
            destination.join("manifest.json").is_file(),
            "build the frontend once before using --styles-only"
        );
        files::write_atomic(&destination.join("assets/app.css"), stylesheet.as_bytes())?;
        write_manifest(&destination)?;
        println!("Styles updated in {}", destination.display());
        return Ok(());
    }

    let staging = files::sibling(&destination, ".next")?;
    files::remove_directory(&staging)?;
    if options.assets_only {
        files::copy_tree(&frontend.join("dist"), &staging)?;
    } else {
        let npm = if cfg!(windows) { "npm.cmd" } else { "npm" };
        process::run(
            Command::new(npm)
                .current_dir(&frontend)
                .args(["run", "typecheck"]),
        )?;
        process::run(
            Command::new(npm)
                .current_dir(&frontend)
                .args(["run", "prebuild"]),
        )?;
        let mut command = Command::new(npm);
        command
            .current_dir(&frontend)
            .args(["exec", "--", "vite", "build", "--outDir"])
            .arg(&staging);
        if options.dev {
            command.args(["--mode", "development", "--minify", "false"]);
        }
        process::run(&mut command)?;
    }
    write_manifest(&staging)?;
    process::check_cancelled()?;
    files::publish(&staging, &destination)?;
    println!("React client built in {}", destination.display());
    Ok(())
}

#[derive(Serialize)]
struct Manifest {
    version: u32,
    app: String,
    css: String,
    files: BTreeMap<String, String>,
}

pub fn write_manifest(directory: &Path) -> Result<()> {
    let mut paths = files::collect(&directory.join("assets"))?;
    paths.push(directory.join("index.html"));
    let mut files = BTreeMap::new();
    for path in paths {
        process::check_cancelled()?;
        let name = path
            .strip_prefix(directory)?
            .to_str()
            .context("asset path must be UTF-8")?
            .replace('\\', "/");
        files.insert(name, format!("{:x}", Sha256::digest(fs::read(path)?)));
    }
    let mut app = Sha256::new();
    for (name, digest) in &files {
        if name != "assets/app.css" {
            app.update(format!("{name}\0{digest}\n"));
        }
    }
    let manifest = Manifest {
        version: 1,
        app: format!("{:x}", app.finalize())[..16].to_owned(),
        css: files.get("assets/app.css").context("missing app.css")?[..16].to_owned(),
        files,
    };
    let mut json = serde_json::to_vec_pretty(&manifest)?;
    json.push(b'\n');
    files::write_atomic(&directory.join("manifest.json"), &json)
}

#[cfg(test)]
mod tests;
