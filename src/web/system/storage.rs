use std::{
    collections::HashSet,
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use serde::Serialize;
use walkdir::WalkDir;

use crate::support::mutex_lock;

const REFRESH_INTERVAL: Duration = Duration::from_secs(30);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct DirectoryInfo {
    name: &'static str,
    path: String,
    size_bytes: Option<u64>,
    state: ScanStatus,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum ScanStatus {
    Scanning,
    Ready,
    Error,
}

#[derive(Default)]
struct ScanState {
    size_bytes: Option<u64>,
    completed: Option<Instant>,
    scanning: bool,
    failed: bool,
}

#[derive(Default)]
pub(super) struct DirectoryUsage {
    path: PathBuf,
    state: Arc<Mutex<ScanState>>,
}

impl DirectoryUsage {
    pub(super) fn snapshot(&mut self, name: &'static str, path: &Path) -> DirectoryInfo {
        if self.path != path {
            self.path = path.to_owned();
            // An old scan may still finish; keep its result attached to its own path.
            self.state = Arc::default();
        }
        let mut state = mutex_lock(&self.state);
        if !state.scanning
            && state
                .completed
                .is_none_or(|at| at.elapsed() >= REFRESH_INTERVAL)
        {
            state.scanning = true;
            let shared = Arc::clone(&self.state);
            let path = self.path.clone();
            // Only an active system page schedules scans. Concurrent requests share
            // one scan and keep reading the last complete result until it finishes.
            tokio::task::spawn_blocking(move || {
                let result = directory_size(&path);
                let mut state = mutex_lock(&shared);
                match result {
                    Ok(size) => {
                        state.size_bytes = Some(size);
                        state.failed = false;
                    }
                    Err(_) => state.failed = true,
                }
                state.completed = Some(Instant::now());
                state.scanning = false;
            });
        }
        DirectoryInfo {
            name,
            path: path.to_string_lossy().into_owned(),
            size_bytes: state.size_bytes,
            state: if state.failed {
                ScanStatus::Error
            } else if state.scanning {
                ScanStatus::Scanning
            } else {
                ScanStatus::Ready
            },
        }
    }
}

fn directory_size(path: &Path) -> io::Result<u64> {
    if !fs::symlink_metadata(path)?.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected a directory",
        ));
    }
    let mut bytes = 0_u64;
    let mut hard_links = HashSet::new();
    for entry in WalkDir::new(path)
        .follow_links(false)
        .follow_root_links(false)
    {
        let entry = match entry {
            Ok(entry) => entry,
            // Files can be removed while uploads, cache cleanup or management run.
            Err(error)
                if error.depth() > 0
                    && error
                        .io_error()
                        .is_some_and(|error| error.kind() == io::ErrorKind::NotFound) =>
            {
                continue;
            }
            Err(error) => return Err(error.into()),
        };
        if !entry.file_type().is_file() {
            continue;
        }
        let metadata = match entry.metadata() {
            Ok(metadata) => metadata,
            Err(error)
                if error
                    .io_error()
                    .is_some_and(|error| error.kind() == io::ErrorKind::NotFound) =>
            {
                continue;
            }
            Err(error) => return Err(error.into()),
        };
        if !metadata.is_file()
            || hard_link_key(entry.path(), &metadata).is_some_and(|key| !hard_links.insert(key))
        {
            continue;
        }
        bytes = bytes
            .checked_add(metadata.len())
            .ok_or_else(|| io::Error::other("directory size overflow"))?;
    }
    Ok(bytes)
}

#[cfg(unix)]
fn hard_link_key(_path: &Path, metadata: &fs::Metadata) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;

    (metadata.nlink() > 1).then(|| (metadata.dev(), metadata.ino()))
}

#[cfg(windows)]
fn hard_link_key(path: &Path, _metadata: &fs::Metadata) -> Option<(u64, u64)> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_FLAG_OPEN_REPARSE_POINT, GetFileInformationByHandle,
    };

    let file = fs::OpenOptions::new()
        .access_mode(0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .ok()?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // The handle and writable output buffer both live through the call.
    let success = unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) };
    (success != 0 && info.nNumberOfLinks > 1).then(|| {
        let index = (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow);
        (u64::from(info.dwVolumeSerialNumber), index)
    })
}

#[cfg(not(any(unix, windows)))]
fn hard_link_key(_path: &Path, _metadata: &fs::Metadata) -> Option<(u64, u64)> {
    None
}
