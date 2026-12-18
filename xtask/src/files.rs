use std::{
    fs,
    path::{Component, Path, PathBuf},
};

use anyhow::{Context, Result, ensure};

/// Resolve existing ancestors too, so a symlink cannot redirect output into source.
fn absolute(path: &Path) -> Result<PathBuf> {
    let absolute = std::path::absolute(path)?;
    let mut normalized = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::ParentDir => {
                normalized.pop();
            }
            Component::CurDir => {}
            component => normalized.push(component.as_os_str()),
        }
    }
    if normalized.try_exists()? {
        return normalized.canonicalize().map_err(Into::into);
    }
    let parent = absolute_parent(&normalized)?;
    Ok(parent.join(normalized.file_name().context("output filename")?))
}

fn absolute_parent(path: &Path) -> Result<PathBuf> {
    absolute(path.parent().context("output directory")?)
}

pub fn output_directory(root: &Path, path: &Path) -> Result<PathBuf> {
    let destination = absolute(path)?;
    let root = root.canonicalize()?;
    for source in [
        "frontend",
        "src",
        "shared",
        "dev",
        "packaging",
        "xtask",
        "docs",
        ".git",
        ".cargo",
        ".pixhelf-preview",
        ".github",
        ".forgejo",
        ".pixhelf-data",
        "pic",
        "target/xtask",
        "target/frontend-cache",
        "target/media",
    ] {
        let source = root.join(source);
        ensure!(
            !destination.starts_with(&source) && !source.starts_with(&destination),
            "choose a dedicated output directory outside source: {}",
            destination.display()
        );
    }
    Ok(destination)
}

pub fn sibling(path: &Path, suffix: &str) -> Result<PathBuf> {
    let mut name = path.file_name().context("output filename")?.to_os_string();
    name.push(suffix);
    Ok(path.with_file_name(name))
}

pub fn write_atomic(path: &Path, content: &[u8]) -> Result<()> {
    let temporary = sibling(path, ".next")?;
    fs::write(&temporary, content)?;
    fs::rename(temporary, path)?;
    Ok(())
}
