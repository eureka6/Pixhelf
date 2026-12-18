use std::{
    fs,
    io::Cursor,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use clap::Args;
use flate2::{Compression, write::GzEncoder};
use sha2::{Digest, Sha256};

use crate::files;

const FILES: &[&str] = &[
    ".gitattributes",
    ".gitignore",
    ".dockerignore",
    ".node-version",
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    "build.rs",
    "README.md",
    "实机测试.cmd",
    "CHANGELOG.md",
    "readme.webp",
    "Dockerfile",
    "compose.yml",
    "frontend/package.json",
    "frontend/package-lock.json",
    "frontend/tsconfig.json",
    "frontend/tsconfig.app.json",
    "frontend/vite.config.ts",
    "frontend/index.html",
    "frontend/scripts/prepare-libmedia.mjs",
    "frontend/libmedia-assets.json",
    "xtask/Cargo.toml",
    "xtask/Cargo.lock",
];
const TREES: &[&str] = &[
    ".cargo",
    "src",
    "shared",
    "docs",
    "packaging",
    "dev",
    "frontend/src",
    "frontend/bridge",
    "xtask/src",
];

#[derive(Args)]
pub struct Options {
    /// Archive filename (default: dist/pixhelf-source.tar.gz).
    #[arg(long)]
    output: Option<PathBuf>,
}

fn collect(path: &Path, result: &mut Vec<PathBuf>) -> Result<()> {
    let meta = fs::symlink_metadata(path)?;
    ensure!(
        !meta.file_type().is_symlink(),
        "symlink in source: {}",
        path.display()
    );
    if meta.is_file() {
        result.push(path.to_owned());
    } else if meta.is_dir() {
        for entry in fs::read_dir(path)? {
            let entry = entry?;
            if !matches!(
                entry.file_name().to_str(),
                Some("node_modules" | "target" | "dist" | "results" | ".git" | "__pycache__")
            ) {
                collect(&entry.path(), result)?;
            }
        }
    } else {
        anyhow::bail!("unsupported source file: {}", path.display());
    }
    Ok(())
}

fn inputs(root: &Path) -> Result<Vec<PathBuf>> {
    let mut selected = Vec::new();
    for name in FILES.iter().chain(TREES) {
        collect(&root.join(name), &mut selected)
            .with_context(|| format!("source input: {name}"))?;
    }
    for name in [".github/workflows/release.yml", ".forgejo"] {
        let path = root.join(name);
        if path.try_exists()? {
            collect(&path, &mut selected).with_context(|| format!("source input: {name}"))?;
        }
    }
    for name in ["LICENSE", "LICENSE.md", "LICENSE.txt", "COPYING"] {
        let path = root.join(name);
        if path.exists() {
            collect(&path, &mut selected)?;
        }
    }
    selected.sort();
    selected.dedup();
    Ok(selected)
}

fn append<W: std::io::Write>(
    archive: &mut tar::Builder<W>,
    name: &Path,
    data: &[u8],
) -> Result<()> {
    let mut header = tar::Header::new_gnu();
    header.set_size(data.len() as u64);
    header.set_mode(if name.extension().is_some_and(|ext| ext == "sh") {
        0o755
    } else {
        0o644
    });
    header.set_uid(0);
    header.set_gid(0);
    header.set_mtime(0);
    header.set_cksum();
    archive.append_data(
        &mut header,
        Path::new("pixhelf").join(name),
        Cursor::new(data),
    )?;
    Ok(())
}

pub fn run(root: &Path, options: Options) -> Result<()> {
    let destination = files::output_directory(
        root,
        &options
            .output
            .unwrap_or_else(|| root.join("dist/pixhelf-source.tar.gz")),
    )?;
    ensure!(
        destination.to_string_lossy().ends_with(".tar.gz"),
        "source output must end with .tar.gz"
    );
    let selected = inputs(root)?;
    ensure!(
        !selected.contains(&destination),
        "output would overwrite source"
    );
    fs::create_dir_all(destination.parent().context("source output directory")?)?;
    let temporary = files::sibling(&destination, ".next")?;
    let mut archive = tar::Builder::new(GzEncoder::new(
        fs::File::create(&temporary)?,
        Compression::default(),
    ));
    let mut manifest = String::new();
    for path in &selected {
        let name = path.strip_prefix(root)?;
        let data = fs::read(path)?;
        let relative = name
            .to_str()
            .context("non-UTF-8 source filename")?
            .replace('\\', "/");
        ensure!(!relative.contains(['\n', '\r']), "invalid source filename");
        manifest.push_str(&format!("{:x}  {relative}\n", Sha256::digest(&data)));
        append(&mut archive, name, &data)?;
    }
    append(
        &mut archive,
        Path::new("SOURCE-MANIFEST.sha256"),
        manifest.as_bytes(),
    )?;
    archive.into_inner()?.finish()?;
    fs::rename(&temporary, &destination)?;
    let checksum = format!("{:x}", Sha256::digest(fs::read(&destination)?));
    let checksum_file = files::sibling(&destination, ".sha256")?;
    files::write_atomic(
        &checksum_file,
        format!(
            "{checksum}  {}\n",
            destination
                .file_name()
                .unwrap()
                .to_str()
                .context("archive filename")?
        )
        .as_bytes(),
    )?;
    println!(
        "Source archive: {}\nFiles: {}\nBytes: {}\nSHA-256: {checksum}",
        destination.display(),
        selected.len(),
        fs::metadata(&destination)?.len()
    );
    Ok(())
}
