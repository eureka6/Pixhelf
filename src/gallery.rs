use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::UNIX_EPOCH,
};

use anyhow::{Context, Result, anyhow, bail};
use image::{ImageDecoder, ImageReader, metadata::Orientation};
use tracing::warn;
use walkdir::WalkDir;

use crate::motion::{self, MotionSource};
use crate::video::{self, VideoMetadata};

mod scan_cache;
pub(crate) use scan_cache::ScanCache;

#[derive(Clone, Debug)]
pub struct ImageRecord {
    pub(crate) cloud: Option<crate::storage::cloud::CloudSource>,
    pub id: String,
    pub path: PathBuf,
    pub relative_path: String,
    pub(crate) search_key: String,
    pub name: String,
    pub album: String,
    pub width: u32,
    pub height: u32,
    pub size: u64,
    pub modified_ms: u64,
    pub(crate) taken_at_ms: Option<i64>,
    pub(crate) modified_ns: u128,
    pub motion: Option<MotionSource>,
    pub video: Option<VideoMetadata>,
}

impl ImageRecord {
    pub(crate) fn timeline_timestamp(&self) -> i64 {
        self.taken_at_ms.unwrap_or_else(|| {
            i64::try_from(self.modified_ms)
                .ok()
                .filter(|value| *value > 0)
                .unwrap_or(i64::MIN)
        })
    }

    pub(crate) fn timeline_date(&self) -> Option<String> {
        crate::photo_date::calendar_date(self.timeline_timestamp())
    }

    pub(crate) fn is_live(&self) -> bool {
        self.motion.is_some()
            || self
                .cloud
                .as_ref()
                .map_or(self.path.as_path(), |_| Path::new(&self.name))
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| extension.eq_ignore_ascii_case("gif"))
    }

    pub(crate) fn belongs_to_album(&self, album: &str) -> bool {
        self.album == album
    }

    pub(crate) fn matches_metadata(&self, metadata: &fs::Metadata) -> bool {
        let fingerprint = FileFingerprint::from_metadata(metadata);
        metadata.is_file()
            && self.size == fingerprint.size
            && self.modified_ns == fingerprint.modified_ns
    }

    pub(crate) fn ensure_source_is_current(&self) -> Result<()> {
        let metadata = fs::metadata(&self.path)
            .with_context(|| format!("cannot inspect {}", self.path.display()))?;
        if !self.matches_metadata(&metadata) {
            bail!("source media changed since the gallery scan");
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct FileFingerprint {
    size: u64,
    modified_ms: u64,
    modified_ns: u128,
}

impl FileFingerprint {
    fn from_metadata(metadata: &fs::Metadata) -> Self {
        let modified = metadata
            .modified()
            .unwrap_or(UNIX_EPOCH)
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        Self {
            size: metadata.len(),
            modified_ms: modified.as_millis().min(u128::from(u64::MAX)) as u64,
            modified_ns: modified.as_nanos(),
        }
    }
}

pub use crate::protocol::Album;

#[derive(Clone, Default)]
pub struct GalleryIndex {
    pub root: PathBuf,
    pub initializing: bool,
    pub images: Vec<Arc<ImageRecord>>,
    pub(crate) timeline_images: Vec<Arc<ImageRecord>>,
    pub albums: Vec<Album>,
    pub revision: String,
    images_by_id: Vec<Arc<ImageRecord>>,
}

impl GalleryIndex {
    pub(crate) fn replace_cloud(&mut self, records: Vec<Arc<ImageRecord>>) {
        self.images.retain(|record| record.cloud.is_none());
        self.images.extend(records);
        self.rebuild();
    }

    fn rebuild(&mut self) {
        self.images.sort_by(|left, right| {
            natord::compare_ignore_case(&left.relative_path, &right.relative_path)
        });
        let mut albums = BTreeMap::<String, Album>::new();
        for image in &self.images {
            if image.album.is_empty() {
                continue;
            }
            let album = albums.entry(image.album.clone()).or_insert_with(|| Album {
                path: image.album.clone(),
                name: image.cloud.as_ref().map_or_else(
                    || {
                        image
                            .album
                            .rsplit('/')
                            .next()
                            .unwrap_or(&image.album)
                            .to_owned()
                    },
                    |cloud| cloud.album_name(),
                ),
                count: 0,
                cover: Some(image.id.clone()),
                previews: Vec::new(),
            });
            album.count += 1;
            if album.previews.len() < 3 {
                album.previews.push(image.id.clone());
            }
        }
        self.albums = albums.into_values().collect();
        self.albums
            .sort_by(|left, right| natord::compare_ignore_case(&left.path, &right.path));
        self.images_by_id = self.images.clone();
        self.images_by_id
            .sort_unstable_by(|left, right| left.id.cmp(&right.id));
        self.timeline_images = self.images.clone();
        self.timeline_images
            .sort_by_key(|image| std::cmp::Reverse(image.timeline_timestamp()));
        self.revision = index_revision(&self.images, &self.albums);
    }

    pub fn pending(root: PathBuf) -> Self {
        Self {
            root,
            initializing: true,
            revision: "initializing".into(),
            ..Self::default()
        }
    }

    pub(crate) fn shared_view(&self, private: &BTreeSet<String>) -> Self {
        let images: Vec<_> = self
            .images
            .iter()
            .filter(|image| !private.contains(&image.album))
            .cloned()
            .collect();
        let albums: Vec<_> = self
            .albums
            .iter()
            .filter(|album| !private.contains(&album.path))
            .cloned()
            .collect();
        let mut images_by_id = images.clone();
        images_by_id.sort_unstable_by(|left, right| left.id.cmp(&right.id));
        let mut revision = blake3::Hasher::new();
        revision.update(b"shared-gallery-v1\0");
        revision.update(self.revision.as_bytes());
        for path in private {
            revision.update(path.as_bytes());
            revision.update(b"\0");
        }
        Self {
            root: self.root.clone(),
            initializing: self.initializing,
            timeline_images: self
                .timeline_images
                .iter()
                .filter(|image| !private.contains(&image.album))
                .cloned()
                .collect(),
            images,
            albums,
            images_by_id,
            revision: revision.finalize().to_hex().to_string(),
        }
    }

    pub fn image(&self, id: &str) -> Option<&Arc<ImageRecord>> {
        self.images_by_id
            .binary_search_by(|image| image.id.as_str().cmp(id))
            .ok()
            .map(|index| &self.images_by_id[index])
    }

    pub(crate) fn image_by_path(&self, path: &str) -> Option<&Arc<ImageRecord>> {
        let start = self.images.partition_point(|image| {
            natord::compare_ignore_case(&image.relative_path, path).is_lt()
        });
        // Natural ordering can tie for distinct filenames. Keep the exact path
        // check so case-sensitive filesystems never open a neighboring file.
        self.images[start..]
            .iter()
            .take_while(|image| natord::compare_ignore_case(&image.relative_path, path).is_eq())
            .find(|image| image.relative_path == path)
    }
}

pub fn scan_gallery(root: &Path, previous: Option<&GalleryIndex>) -> Result<GalleryIndex> {
    scan(root, previous, &ScanCache::default())
}

pub(crate) fn scan_with_cache(root: &Path, cache: &ScanCache) -> Result<GalleryIndex> {
    scan(root, None, cache)
}

fn scan(root: &Path, previous: Option<&GalleryIndex>, cache: &ScanCache) -> Result<GalleryIndex> {
    let mut paths = Vec::new();
    for entry in WalkDir::new(root)
        .follow_links(false)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|entry| entry.depth() != 1 || entry.file_name() != ".pixhelf-trash")
    {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) if previous.is_some() => {
                return Err(anyhow!(error).context("gallery rescan was incomplete"));
            }
            Err(error) => {
                warn!(%error, "无法读取图库目录项");
                continue;
            }
        };
        if !entry.file_type().is_file() {
            continue;
        }
        if video::mime_type(entry.path()).is_some() || is_supported_image(entry.path()) {
            paths.push(entry.into_path());
        }
    }
    scan_files(root, previous, cache, paths, Vec::new())
}

// Uploads only change the new file and its same-stem pairing group. Keep the
// periodic walk as the authoritative check for unrelated filesystem changes.
pub(crate) fn after_upload(previous: &GalleryIndex, target: &Path) -> Result<GalleryIndex> {
    let key = |path: &Path| {
        if motion::is_video_path(path) {
            motion::companion_key(path).map(|(key, _)| key)
        } else {
            motion::pairing_key(path)
        }
    };
    let target_key = key(target);
    let mut paths = BTreeSet::from([target.to_path_buf()]);
    let mut retained = Vec::with_capacity(previous.images.len() + 1);
    for record in &previous.images {
        if record.cloud.is_none()
            && record.path.parent() == target.parent()
            && key(&record.path) == target_key
        {
            paths.insert(record.path.clone());
            if let Some(source) = &record.motion {
                paths.insert(source.path.clone());
            }
        } else if record.cloud.is_none() {
            retained.push(Arc::clone(record));
        }
    }
    let paths = paths
        .into_iter()
        .filter(|path| fs::symlink_metadata(path).is_ok_and(|m| m.is_file()))
        .collect();
    let updated = scan_files(
        &previous.root,
        Some(previous),
        &ScanCache::default(),
        paths,
        retained,
    )?;
    if !updated
        .images
        .iter()
        .any(|item| item.path == target || item.motion.as_ref().is_some_and(|m| m.path == target))
    {
        bail!("文件已保存，但暂时无法读取，请刷新查看");
    }
    Ok(updated)
}

fn scan_files(
    root: &Path,
    previous: Option<&GalleryIndex>,
    cache: &ScanCache,
    paths: Vec<PathBuf>,
    retained: Vec<Arc<ImageRecord>>,
) -> Result<GalleryIndex> {
    let previous_by_path: HashMap<&str, &Arc<ImageRecord>> = previous
        .into_iter()
        .flat_map(|index| index.images.iter())
        .filter(|record| record.cloud.is_none())
        .map(|record| (record.relative_path.as_str(), record))
        .collect();
    let mut photo_paths = Vec::new();
    let mut videos = HashMap::<(PathBuf, String), Vec<PathBuf>>::new();
    let mut video_paths = Vec::new();
    let mut photo_counts = HashMap::new();
    for path in paths {
        if video::mime_type(&path).is_some() {
            if motion::is_video_path(&path)
                && let Some((key, _)) = motion::companion_key(&path)
            {
                videos.entry(key).or_default().push(path.clone());
            }
            video_paths.push(path);
        } else {
            if let Some(key) = motion::pairing_key(&path) {
                *photo_counts.entry(key).or_insert(0usize) += 1;
            }
            photo_paths.push(path);
        }
    }
    let worker_count = std::thread::available_parallelism().map_or(1, |count| count.get().min(4));
    let photo_workers = if previous.is_none() && photo_paths.len() >= 64 {
        worker_count
    } else {
        1
    };
    let mut images = scan_paths(&photo_paths, photo_workers, |path| {
        scan_media(root, path, &previous_by_path, cache, false)
    })?;

    let mut paired = HashSet::new();
    for image in &mut images {
        if image
            .motion
            .as_ref()
            .is_some_and(|source| source.offset > 0)
        {
            continue;
        }
        let source = motion::pairing_key(&image.path).and_then(|key| {
            if photo_counts.get(&key) != Some(&1) {
                return None;
            }
            let mut matches = videos.get(&key)?.iter().filter_map(|path| {
                if let Some(previous) = &image.motion
                    && previous.path == *path
                    && fs::metadata(path).is_ok_and(|metadata| previous.matches_metadata(&metadata))
                {
                    return Some(previous.clone());
                }
                if motion::companion_key(path)?.1 || motion::same_asset(&image.path, path) {
                    motion::paired_video(path)
                } else {
                    None
                }
            });
            let only = matches.next()?;
            matches.next().is_none().then_some(only)
        });
        if let Some(motion) = &source {
            paired.insert(motion.path.clone());
        }
        if image.motion != source {
            Arc::make_mut(image).motion = source;
        }
    }

    // Ambiguous or orphaned clips stay independently visible and manageable.
    video_paths.retain(|path| !paired.contains(path));
    let video_workers = if previous.is_none() { worker_count } else { 1 };
    images.extend(scan_paths(&video_paths, video_workers, |path| {
        scan_media(root, path, &previous_by_path, cache, true)
    })?);

    images.extend(retained);
    // Cloud records point to persistent previews outside the local media tree.
    // Preserve them when local uploads and file operations trigger a rescan.
    images.extend(
        previous
            .into_iter()
            .flat_map(|index| index.images.iter())
            .filter(|record| record.cloud.is_some())
            .cloned(),
    );
    let mut index = GalleryIndex {
        root: root.to_path_buf(),
        initializing: false,
        images,
        ..GalleryIndex::default()
    };
    index.rebuild();
    Ok(index)
}

fn scan_paths(
    paths: &[PathBuf],
    workers: usize,
    scan: impl Fn(&Path) -> Result<Option<Arc<ImageRecord>>> + Sync,
) -> Result<Vec<Arc<ImageRecord>>> {
    let batch = |paths: &[PathBuf]| -> Result<Vec<_>> {
        paths
            .iter()
            .filter_map(|path| scan(path).transpose())
            .collect()
    };
    if workers == 1 || paths.len() < 2 {
        return batch(paths);
    }
    // Keep traversal order for records that compare equal when sorted.
    std::thread::scope(|scope| {
        let workers = paths
            .chunks(paths.len().div_ceil(workers))
            .map(|paths| scope.spawn(|| batch(paths)))
            .collect::<Vec<_>>();
        let mut records = Vec::with_capacity(paths.len());
        for worker in workers {
            records.extend(
                worker
                    .join()
                    .map_err(|_| anyhow!("media scan worker stopped"))??,
            );
        }
        Ok(records)
    })
}

struct MediaMetadata {
    width: u32,
    height: u32,
    taken_at_ms: Option<i64>,
    motion: Option<MotionSource>,
    video: Option<VideoMetadata>,
}

fn read_media(path: &Path, is_video: bool) -> Result<MediaMetadata> {
    if is_video {
        let (width, height, video) = video::probe(path)?;
        return Ok(MediaMetadata {
            width,
            height,
            taken_at_ms: None,
            motion: None,
            video: Some(video),
        });
    }
    let (width, height, taken_at_ms) = probe_image(path)?;
    Ok(MediaMetadata {
        width,
        height,
        taken_at_ms,
        motion: motion::embedded_video(path),
        video: None,
    })
}

fn scan_media(
    root: &Path,
    path: &Path,
    previous_by_path: &HashMap<&str, &Arc<ImageRecord>>,
    cache: &ScanCache,
    is_video: bool,
) -> Result<Option<Arc<ImageRecord>>> {
    let relative = path
        .strip_prefix(root)
        .with_context(|| format!("{} is outside the gallery root", path.display()))?;
    let Some(relative_path) = path_to_url(relative) else {
        warn!(path = %path.display(), "已跳过路径不是 UTF-8 编码的图片");
        return Ok(None);
    };
    let existing = previous_by_path
        .get(relative_path.as_str())
        .copied()
        .filter(|record| record.video.is_some() == is_video);
    let metadata = match fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(error) => {
            warn!(path = %path.display(), %error, "无法读取媒体文件信息");
            return Ok(existing.cloned());
        }
    };
    if !metadata.is_file() {
        return Ok(None);
    }
    let fingerprint = FileFingerprint::from_metadata(&metadata);
    if let Some(existing) = existing.filter(|record| record.matches_metadata(&metadata)) {
        return Ok(Some(Arc::clone(existing)));
    }

    let media = match cache.restore(&relative_path, path, fingerprint, is_video) {
        Some(media) => media,
        None => match read_media(path, is_video) {
            Ok(media) => media,
            Err(error) => {
                warn!(path = %path.display(), error = %format!("{error:#}"), "无法读取媒体信息");
                return Ok(existing.cloned());
            }
        },
    };
    let album = relative
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .and_then(path_to_url)
        .unwrap_or_default();
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(&relative_path)
        .to_owned();
    let id = image_id(&relative_path, fingerprint.size, fingerprint.modified_ns);
    let search_key = relative_path.to_lowercase();
    let record = ImageRecord {
        cloud: None,
        id,
        path: path.to_owned(),
        relative_path,
        search_key,
        name,
        album,
        width: media.width,
        height: media.height,
        size: fingerprint.size,
        modified_ms: fingerprint.modified_ms,
        taken_at_ms: media.taken_at_ms,
        modified_ns: fingerprint.modified_ns,
        motion: media.motion,
        video: media.video,
    };
    if is_video && let Err(error) = record.ensure_source_is_current() {
        warn!(path = %path.display(), error = %format!("{error:#}"), "无法读取视频信息");
        return Ok(existing.cloned());
    }
    Ok(Some(Arc::new(record)))
}

fn index_revision(images: &[Arc<ImageRecord>], albums: &[Album]) -> String {
    let mut hasher = blake3::Hasher::new();
    // The flat album catalog excludes empty and container-only directories.
    hasher.update(b"pixhelf-index-v11\0");
    for image in images {
        hasher.update(image.id.as_bytes());
        hasher.update(b"\0");
        if let Some(motion) = &image.motion {
            hasher.update(motion.id.as_bytes());
            hasher.update(b"\0");
        }
    }
    for album in albums {
        hasher.update(album.path.as_bytes());
        hasher.update(b"\0");
        hasher.update(album.name.as_bytes());
        hasher.update(b"\0");
    }
    hasher.finalize().to_hex().to_string()
}

fn probe_image(path: &Path) -> Result<(u32, u32, Option<i64>)> {
    if crate::heif::is_image(path) {
        let (width, height) = crate::heif::dimensions(path)?;
        return Ok((width, height, crate::photo_date::read_taken_at(path)));
    }
    let reader = ImageReader::open(path)?.with_guessed_format()?;
    let format = reader.format();
    if format == Some(image::ImageFormat::Jpeg) {
        // The image crate's JPEG decoder buffers the whole file. Drive the same
        // decoder with a buffered file to read only the headers during a scan.
        let options = zune_core::options::DecoderOptions::default()
            .set_strict_mode(false)
            .set_max_width(usize::MAX)
            .set_max_height(usize::MAX);
        let mut decoder = zune_jpeg::JpegDecoder::new_with_options(reader.into_inner(), options);
        decoder.decode_headers()?;
        let (width, height) = decoder.dimensions().context("missing JPEG dimensions")?;
        let exif = decoder.exif();
        let orientation = exif
            .and_then(|data| Orientation::from_exif_chunk(data))
            .unwrap_or(Orientation::NoTransforms);
        let (width, height) = oriented_dimensions(width as u32, height as u32, orientation);
        let taken_at_ms = exif.cloned().and_then(crate::photo_date::from_exif);
        return Ok((width, height, taken_at_ms));
    }
    let mut decoder = reader.into_decoder()?;
    let (width, height) = decoder.dimensions();
    // Reuse the metadata from the decoder. PNG EXIF can also follow the pixel data.
    let taken_at_ms = match decoder.exif_metadata().ok().flatten() {
        Some(exif) => crate::photo_date::from_exif(exif),
        None if format == Some(image::ImageFormat::Png) => {
            crate::photo_date::read_png_taken_at(path)
        }
        None => None,
    };
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let (width, height) = oriented_dimensions(width, height, orientation);
    Ok((width, height, taken_at_ms))
}

fn oriented_dimensions(width: u32, height: u32, orientation: Orientation) -> (u32, u32) {
    match orientation {
        Orientation::Rotate90
        | Orientation::Rotate270
        | Orientation::Rotate90FlipH
        | Orientation::Rotate270FlipH => (height, width),
        _ => (width, height),
    }
}

pub(crate) fn is_supported_image(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| {
            matches!(
                extension.to_ascii_lowercase().as_str(),
                "jpg" | "jpeg" | "png" | "webp" | "gif" | "heic" | "heif"
            )
        })
        .unwrap_or(false)
}

fn image_id(relative_path: &str, size: u64, modified_ns: u128) -> String {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"pixhelf-image-v1\0");
    hasher.update(relative_path.as_bytes());
    hasher.update(&size.to_le_bytes());
    hasher.update(&modified_ns.to_le_bytes());
    hasher.finalize().to_hex().to_string()
}

fn path_to_url(path: &Path) -> Option<String> {
    path.components()
        .map(|component| component.as_os_str().to_str())
        .collect::<Option<Vec<_>>>()
        .map(|components| components.join("/"))
}
