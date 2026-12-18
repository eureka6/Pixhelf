//! Compressed, static media tools carried inside the application. Linux executes
//! sealed anonymous memory files; there is no PATH lookup or executable cache.
use std::{
    fs::File,
    io::{Read, Write},
    ops::{Deref, DerefMut},
    os::fd::AsRawFd,
    process::Command,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, ensure};
use rustix::fs::{MemfdFlags, SealFlags, fcntl_add_seals, memfd_create};
use sha2::{Digest, Sha256};

use super::Tool;

include!(concat!(env!("OUT_DIR"), "/media_runtime.rs"));

struct Runtime {
    ffmpeg: File,
    ffprobe: File,
}

static RUNTIME: Mutex<Option<(Arc<Runtime>, Instant)>> = Mutex::new(None);

// Keep both sealed descriptors alive through spawn, even during idle cleanup.
pub(crate) struct MediaCommand {
    command: Command,
    _runtime: Arc<Runtime>,
}

impl Deref for MediaCommand {
    type Target = Command;
    fn deref(&self) -> &Command {
        &self.command
    }
}

impl DerefMut for MediaCommand {
    fn deref_mut(&mut self) -> &mut Command {
        &mut self.command
    }
}

pub(crate) fn command(tool: Tool) -> Result<MediaCommand> {
    let mut slot = crate::support::mutex_lock(&RUNTIME);
    if slot.is_none() {
        *slot = Some((
            Arc::new(unpack().context("cannot load embedded media runtime")?),
            Instant::now(),
        ));
    }
    let (runtime, used) = slot.as_mut().expect("runtime was initialized");
    *used = Instant::now();
    let file = match tool {
        Tool::Ffmpeg => &runtime.ffmpeg,
        Tool::Ffprobe => &runtime.ffprobe,
    };
    Ok(MediaCommand {
        command: Command::new(format!("/proc/self/fd/{}", file.as_raw_fd())),
        _runtime: Arc::clone(runtime),
    })
}

pub(crate) fn release_idle(timeout: Duration) {
    if let Ok(mut slot) = RUNTIME.try_lock()
        && slot.as_ref().is_some_and(|(runtime, used)| {
            Arc::strong_count(runtime) == 1 && used.elapsed() >= timeout
        })
    {
        *slot = None;
    }
}

fn unpack() -> Result<Runtime> {
    let mut decoder = brotli::Decompressor::new(PACKED, 64 * 1024);
    let mut digest = Sha256::new();
    let mut executable = |name: &str, length: usize| -> Result<File> {
        let flags = MemfdFlags::CLOEXEC | MemfdFlags::ALLOW_SEALING;
        let fd = memfd_create(name, flags | MemfdFlags::EXEC).or_else(|error| {
            // MFD_EXEC was introduced in Linux 6.3; older kernels allow exec by default.
            if error == rustix::io::Errno::INVAL {
                memfd_create(name, flags)
            } else {
                Err(error)
            }
        })?;
        let mut file = File::from(fd);
        let mut buffer = [0u8; 64 * 1024];
        let mut remaining = length;
        while remaining > 0 {
            let count = remaining.min(buffer.len());
            decoder.read_exact(&mut buffer[..count])?;
            digest.update(&buffer[..count]);
            file.write_all(&buffer[..count])?;
            remaining -= count;
        }
        fcntl_add_seals(
            &file,
            SealFlags::WRITE | SealFlags::GROW | SealFlags::SHRINK | SealFlags::SEAL,
        )?;
        Ok(file)
    };
    let ffmpeg = executable("pixhelf-ffmpeg", LENGTHS[0]).context("unpack ffmpeg")?;
    let ffprobe = executable("pixhelf-ffprobe", LENGTHS[1]).context("unpack ffprobe")?;
    ensure!(
        decoder.read(&mut [0])? == 0,
        "media runtime has trailing data"
    );
    let actual: [u8; 32] = digest.finalize().into();
    ensure!(actual == SHA256, "media runtime checksum mismatch");
    Ok(Runtime { ffmpeg, ffprobe })
}
