use std::{
    fs::{self, File, OpenOptions, TryLockError},
    path::{Component, Path, PathBuf},
    thread,
    time::Duration,
};

use anyhow::{Context, Result, ensure};

use crate::process;

pub fn lock(path: &Path) -> Result<File> {
    fs::create_dir_all(path.parent().context("lock directory")?)?;
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)?;
    loop {
        process::check_cancelled()?;
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(TryLockError::WouldBlock) => thread::sleep(Duration::from_millis(50)),
            Err(TryLockError::Error(error)) => return Err(error.into()),
        }
    }
}

/// Resolve existing ancestors too, so a symlink cannot redirect output into source.
pub fn absolute(path: &Path) -> Result<PathBuf> {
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
        "frontend/src",
        "frontend/scripts",
        "frontend/bridge",
        "src",
        "shared",
        "dev",
        "packaging",
        "xtask",
        "docs",
        ".git",
        ".cargo",
        ".pixhelf-preview",
        "target/dev/preview",
        "target/frontend-tests",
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

pub fn remove_directory(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            fs::remove_file(path)?;
        }
        Ok(_) => {
            fs::remove_dir_all(path)?;
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    Ok(())
}

pub fn collect(directory: &Path) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for entry in fs::read_dir(directory).with_context(|| format!("read {}", directory.display()))? {
        let entry = entry?;
        let kind = entry.file_type()?;
        ensure!(
            !kind.is_symlink(),
            "symlink in build input: {}",
            entry.path().display()
        );
        if kind.is_dir() {
            files.extend(collect(&entry.path())?);
        } else if kind.is_file() {
            files.push(entry.path());
        }
    }
    files.sort();
    Ok(files)
}

pub fn copy_tree(source: &Path, destination: &Path) -> Result<()> {
    fs::create_dir_all(destination)?;
    for path in collect(source)? {
        process::check_cancelled()?;
        let target = destination.join(path.strip_prefix(source)?);
        fs::create_dir_all(target.parent().context("asset directory")?)?;
        fs::copy(path, target)?;
    }
    Ok(())
}

pub fn publish(staging: &Path, destination: &Path) -> Result<()> {
    let previous = sibling(destination, ".previous")?;
    remove_directory(&previous)?;
    if destination.exists() {
        fs::rename(destination, &previous)
            .with_context(|| format!("move previous bundle {}", destination.display()))?;
    }
    if let Err(error) = fs::rename(staging, destination) {
        if previous.exists() {
            let _ = fs::rename(&previous, destination);
        }
        return Err(error).with_context(|| {
            format!("publish {} to {}", staging.display(), destination.display())
        });
    }
    remove_directory(&previous)
}

#[cfg(test)]
mod tests;
