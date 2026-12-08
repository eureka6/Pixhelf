use std::{
    fs,
    io::Cursor,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use clap::Args;
use flate2::{Compression, write::GzEncoder};
use pixhelf_build::{files, process};
use sha2::{Digest, Sha256};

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
    "frontend/.env.example",
    "frontend/tsconfig.json",
    "frontend/tsconfig.app.json",
    "frontend/vite.config.ts",
    "frontend/index.html",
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
    "frontend/scripts",
    "xtask/src",
];

#[derive(Args)]
pub struct Options {
    /// Archive filename (default: dist/pixhelf-source.tar.gz).
    #[arg(long)]
    output: Option<PathBuf>,
    /// Also copy the current browser checks, without installed dependencies.
    #[arg(long)]
    include_local_tests: bool,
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

fn inputs(root: &Path, local_tests: bool) -> Result<Vec<PathBuf>> {
    let mut selected = Vec::new();
    for name in FILES.iter().chain(TREES) {
        collect(&root.join(name), &mut selected)
            .with_context(|| format!("source input: {name}"))?;
    }
    let forgejo = root.join(".forgejo");
    if forgejo.try_exists()? {
        collect(&forgejo, &mut selected).context("source input: .forgejo")?;
    }
    for name in ["LICENSE", "LICENSE.md", "LICENSE.txt", "COPYING"] {
        let path = root.join(name);
        if path.exists() {
            collect(&path, &mut selected)?;
        }
    }
    if local_tests {
        collect(&root.join("frontend/.local-tests/react"), &mut selected)?;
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
    let selected = inputs(root, options.include_local_tests)?;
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
        process::check_cancelled()?;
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
    process::check_cancelled()?;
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

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        for name in TREES {
            fs::create_dir_all(root.path().join(name)).unwrap();
        }
        for name in FILES {
            let path = root.path().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "source\n").unwrap();
        }
        root
    }

    #[test]
    fn archives_working_sources_and_optional_tests_without_private_or_generated_files() {
        let root = fixture();
        for name in [
            "src/uncommitted.rs",
            ".pixhelf-data/settings/openlist.json",
            "pic/photo.jpg",
            "target/debug/pixhelf",
            "pix.zip",
            ".env",
            "frontend/.local-tests/react/tests/check.mjs",
            "frontend/.local-tests/react/tests/node_modules/large.js",
        ] {
            let path = root.path().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, name).unwrap();
        }
        let selected = inputs(root.path(), false).unwrap();
        assert!(selected.contains(&root.path().join("src/uncommitted.rs")));
        assert!(
            !selected
                .iter()
                .any(|p| p.to_string_lossy().contains(".local-tests"))
        );
        run(
            root.path(),
            Options {
                output: None,
                include_local_tests: true,
            },
        )
        .unwrap();
        let tar = flate2::read::GzDecoder::new(
            fs::File::open(root.path().join("dist/pixhelf-source.tar.gz")).unwrap(),
        );
        let mut archive = tar::Archive::new(tar);
        let unpacked = tempfile::tempdir().unwrap();
        archive.unpack(unpacked.path()).unwrap();
        let unpacked = unpacked.path().join("pixhelf");
        assert!(
            unpacked
                .join("frontend/.local-tests/react/tests/check.mjs")
                .is_file()
        );
        for name in [
            ".pixhelf-data",
            "pic",
            "target",
            "pix.zip",
            ".env",
            "frontend/.local-tests/react/tests/node_modules",
        ] {
            assert!(!unpacked.join(name).exists(), "{name}");
        }
        let manifest = fs::read_to_string(unpacked.join("SOURCE-MANIFEST.sha256")).unwrap();
        assert!(manifest.contains("src/uncommitted.rs"));
    }

    #[test]
    #[cfg(unix)]
    fn rejects_symlinks_to_files_outside_source() {
        let root = fixture();
        std::os::unix::fs::symlink("/etc/passwd", root.path().join("src/leak")).unwrap();
        assert!(
            inputs(root.path(), false)
                .unwrap_err()
                .to_string()
                .contains("source input")
        );
    }
}
