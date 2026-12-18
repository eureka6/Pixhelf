#[cfg(not(target_os = "linux"))]
use std::process::Command;
use std::time::Duration;

use anyhow::{Context, Result};

#[cfg(target_os = "linux")]
mod linux;

#[cfg(target_os = "linux")]
pub(crate) use linux::LICENSES;
#[cfg(not(target_os = "linux"))]
pub(crate) const LICENSES: &str = "Pixhelf uses an external FFmpeg installation. See the license distributed with that installation.\n";

#[derive(Clone, Copy, Debug)]
pub(crate) enum Tool {
    Ffmpeg,
    Ffprobe,
}

#[cfg(target_os = "linux")]
pub(crate) use linux::{command, release_idle};

#[cfg(not(target_os = "linux"))]
pub(crate) fn command(tool: Tool) -> Result<Command> {
    use std::{env, path::PathBuf};

    let name = match tool {
        Tool::Ffmpeg => "ffmpeg",
        Tool::Ffprobe => "ffprobe",
    };
    let executable = format!("{name}{}", env::consts::EXE_SUFFIX);
    if let Some(directory) = env::var_os("PIXHELF_FFMPEG_DIR") {
        let path = PathBuf::from(directory).join(&executable);
        anyhow::ensure!(path.is_file(), "media tool not found: {}", path.display());
        return Ok(Command::new(path.canonicalize()?));
    }
    let sibling = env::current_exe()?.with_file_name(&executable);
    let search_path = env::var_os("PATH");
    let path = std::iter::once(sibling)
        .chain(
            search_path
                .iter()
                .flat_map(env::split_paths)
                .filter(|directory| directory.is_absolute())
                .map(|directory| directory.join(&executable)),
        )
        .find(|path| path.is_file())
        .with_context(|| {
            format!("install {executable} beside Pixhelf, on PATH, or in PIXHELF_FFMPEG_DIR")
        })?;
    Ok(Command::new(path))
}

pub(crate) fn check() -> Result<()> {
    for tool in [Tool::Ffmpeg, Tool::Ffprobe] {
        let mut command = command(tool)?;
        command.arg("-version");
        let output = crate::video::run_cancellable(
            &mut command,
            64 * 1024,
            Duration::from_secs(30),
            &|| false,
        )
        .with_context(|| format!("run {tool:?} -version"))?;
        println!(
            "{}",
            String::from_utf8_lossy(&output)
                .lines()
                .next()
                .unwrap_or_default()
        );
    }
    println!("HEIC: heic-rs 0.1.1 (Rust)");
    Ok(())
}
