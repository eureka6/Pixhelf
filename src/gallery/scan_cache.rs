use std::{
    collections::HashMap,
    fs::{self, File},
    io::{BufReader, BufWriter, ErrorKind, Write},
    path::{Path, PathBuf},
};

use anyhow::Result;
use serde::{Deserialize, Serialize};

use super::{FileFingerprint, GalleryIndex, MediaMetadata};
use crate::{motion::MotionSource, video::VideoMetadata};

// Bump the filename version when changing the stored fields or probe results.
#[derive(Default, Deserialize, Serialize)]
#[serde(transparent)]
pub(crate) struct ScanCache(HashMap<String, CachedMedia>);

#[derive(Deserialize, Serialize)]
struct CachedMedia {
    size: u64,
    modified_ns: u128,
    width: u32,
    height: u32,
    taken_at_ms: Option<i64>,
    embedded_motion: Option<(u64, u64)>,
    video: Option<VideoMetadata>,
}

impl ScanCache {
    pub(crate) fn path(directory: &Path, root: &Path) -> PathBuf {
        let key = blake3::hash(root.as_os_str().as_encoded_bytes()).to_hex();
        directory.join(format!("gallery-metadata-v1-{key}.json"))
    }

    pub(crate) fn load(path: &Path) -> Result<Self> {
        match File::open(path) {
            Ok(file) => Ok(serde_json::from_reader(BufReader::new(file))?),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error.into()),
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.0.len()
    }

    pub(crate) fn save(path: &Path, index: &GalleryIndex) -> Result<()> {
        let records = index
            .images
            .iter()
            .filter(|record| record.cloud.is_none() && record.modified_ns != 0)
            .map(|record| {
                (
                    &record.relative_path,
                    CachedMedia {
                        size: record.size,
                        modified_ns: record.modified_ns,
                        width: record.width,
                        height: record.height,
                        taken_at_ms: record.taken_at_ms,
                        embedded_motion: record
                            .motion
                            .as_ref()
                            .filter(|motion| motion.offset > 0)
                            .map(|motion| (motion.offset, motion.length)),
                        video: record.video.clone(),
                    },
                )
            })
            .collect::<HashMap<_, _>>();
        let directory = path.parent().expect("gallery cache directory");
        fs::create_dir_all(directory)?;
        let mut file = tempfile::NamedTempFile::new_in(directory)?;
        {
            let mut writer = BufWriter::new(file.as_file_mut());
            serde_json::to_writer(&mut writer, &records)?;
            writer.flush()?;
        }
        file.persist(path)?;
        Ok(())
    }

    pub(super) fn restore(
        &self,
        relative_path: &str,
        path: &Path,
        fingerprint: FileFingerprint,
        is_video: bool,
    ) -> Option<MediaMetadata> {
        let record = self.0.get(relative_path)?;
        if record.size != fingerprint.size
            || record.modified_ns != fingerprint.modified_ns
            || fingerprint.modified_ns == 0
            || record.video.is_some() != is_video
        {
            return None;
        }
        let motion = match record.embedded_motion {
            Some((offset, length)) => Some(MotionSource::restore_embedded(path, offset, length)?),
            // Sidecars are paired against the current directory during every scan.
            None => None,
        };
        Some(MediaMetadata {
            width: record.width,
            height: record.height,
            taken_at_ms: record.taken_at_ms,
            motion,
            video: record.video.clone(),
        })
    }
}
