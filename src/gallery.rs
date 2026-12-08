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
    let previous_by_path: HashMap<&str, &Arc<ImageRecord>> = previous
        .into_iter()
        .flat_map(|index| index.images.iter())
        .filter(|record| record.cloud.is_none())
        .map(|record| (record.relative_path.as_str(), record))
        .collect();

    let mut photo_paths = Vec::new();
    let mut videos = HashMap::<(PathBuf, String), Vec<PathBuf>>::new();
    let mut video_paths = Vec::new();
    let mut photo_keys = HashSet::new();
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
        if video::mime_type(entry.path()).is_some() {
            if motion::is_video_path(entry.path())
                && let Some(key) = motion::pairing_key(entry.path())
            {
                videos.entry(key).or_default().push(entry.path().to_owned());
            }
            video_paths.push(entry.into_path());
            continue;
        }
        if !is_supported_image(entry.path()) {
            continue;
        }
        if let Some(key) = motion::pairing_key(entry.path()) {
            photo_keys.insert(key);
        }
        photo_paths.push(entry.into_path());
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

    for image in &mut images {
        if image
            .motion
            .as_ref()
            .is_some_and(|source| source.offset > 0)
        {
            continue;
        }
        let candidates = motion::pairing_key(&image.path).and_then(|key| videos.get_mut(&key));
        let source = candidates.and_then(|candidates| {
            candidates.sort_by_key(|path| {
                path.extension()
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("mov"))
            });
            candidates.iter().find_map(|path| {
                if let Some(previous) = &image.motion
                    && previous.path == *path
                    && fs::metadata(path).is_ok_and(|metadata| previous.matches_metadata(&metadata))
                {
                    return Some(previous.clone());
                }
                motion::paired_video(path)
            })
        });
        if image.motion != source {
            Arc::make_mut(image).motion = source;
        }
    }

    // A motion companion belongs to its photo, even while that photo is incomplete.
    video_paths.retain(|path| {
        !motion::is_video_path(path)
            || !motion::pairing_key(path).is_some_and(|key| photo_keys.contains(&key))
    });
    let video_workers = if previous.is_none() { worker_count } else { 1 };
    images.extend(scan_paths(&video_paths, video_workers, |path| {
        scan_media(root, path, &previous_by_path, cache, true)
    })?);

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_jpeg_orientation_and_date_during_scan() {
        use image::{ImageEncoder, codecs::jpeg::JpegEncoder};

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("portrait.jpg");
        let mut encoder = JpegEncoder::new(fs::File::create(path).unwrap());
        let exif = [
            b"II*\0\x08\0\0\0\x02\0".as_slice(),
            b"\x12\x01\x03\0\x01\0\0\0\x06\0\0\0", // Orientation = 6
            b"\x32\x01\x02\0\x14\0\0\0\x26\0\0\0", // DateTime at offset 38
            b"\0\0\0\0",
            b"2024:03:06 10:23:45\0",
        ]
        .concat();
        encoder.set_exif_metadata(exif).unwrap();
        encoder
            .encode(&[0; 12 * 8 * 3], 12, 8, image::ExtendedColorType::Rgb8)
            .unwrap();

        let index = scan_gallery(directory.path(), None).unwrap();
        let image = &index.images[0];
        assert_eq!((image.width, image.height), (8, 12));
        let timestamp = time::macros::datetime!(2024-03-06 10:23:45 UTC).unix_timestamp() * 1000;
        assert_eq!(image.taken_at_ms, Some(timestamp));
    }

    #[test]
    fn path_lookup_preserves_exact_names_and_shared_visibility() {
        let directory = tempfile::tempdir().unwrap();
        let names = [
            #[cfg(not(windows))]
            "Photo-2.png",
            "photo-2.png",
            "photo-02.png",
            "photo-10.png",
            "照片.png",
            "private/inside.png",
        ];
        fs::create_dir(directory.path().join("private")).unwrap();
        for name in names {
            image::RgbImage::new(4, 3)
                .save(directory.path().join(name))
                .unwrap();
        }
        let index = scan_gallery(directory.path(), None).unwrap();
        for name in names {
            assert_eq!(index.image_by_path(name).unwrap().relative_path, name);
        }
        for missing in [
            "",
            "PHOTO-2.png",
            "photo-0002.png",
            "photo-3.png",
            "zzzz.png",
        ] {
            assert!(index.image_by_path(missing).is_none(), "{missing}");
        }
        let shared = index.shared_view(&BTreeSet::from(["private".into()]));
        assert!(shared.image_by_path("private/inside.png").is_none());
        assert!(shared.image_by_path("photo-2.png").is_some());
    }

    #[test]
    fn heif_live_photos_keep_all_same_name_companions_out_of_video_results() {
        let temp = tempfile::tempdir().unwrap();
        let photo = temp.path().join("IMG_0011.HEIC");
        fs::write(
            &photo,
            include_bytes!("../frontend/scripts/fixtures/live-photo.heic"),
        )
        .unwrap();
        for name in ["img_0011.mov", "IMG_0011.mp4"] {
            fs::write(
                temp.path().join(name),
                include_bytes!("../frontend/scripts/fixtures/live-photo.mp4"),
            )
            .unwrap();
        }
        let index = scan_gallery(temp.path(), None).unwrap();
        assert_eq!(index.images.len(), 1);
        let record = &index.images[0];
        assert_eq!(record.name, "IMG_0011.HEIC");
        assert_eq!((record.width, record.height), (120, 90));
        assert!(record.motion.is_some());
        assert!(record.video.is_none());
        let stable = scan_gallery(temp.path(), Some(&index)).unwrap();
        assert!(Arc::ptr_eq(record, &stable.images[0]));

        fs::create_dir(temp.path().join("other")).unwrap();
        fs::copy(
            temp.path().join("img_0011.mov"),
            temp.path().join("other/IMG_0011.mov"),
        )
        .unwrap();
        let other = scan_gallery(temp.path(), Some(&stable)).unwrap();
        assert_eq!(other.images.len(), 2);
        assert_eq!(
            other
                .images
                .iter()
                .filter(|image| image.video.is_some())
                .count(),
            1
        );

        // A partially copied still must not briefly publish its MOV as a movie.
        fs::write(photo, b"incomplete HEIF").unwrap();
        let incomplete = scan_gallery(temp.path(), None).unwrap();
        assert_eq!(incomplete.images.len(), 1);
        assert_eq!(incomplete.images[0].album, "other");
    }

    #[test]
    fn standalone_videos_join_the_gallery_and_reuse_unchanged_metadata() {
        let temp = tempfile::tempdir().unwrap();
        let video = temp.path().join("-独立视频.MP4");
        fs::write(
            &video,
            include_bytes!("../frontend/scripts/fixtures/live-photo.mp4"),
        )
        .unwrap();
        fs::write(temp.path().join("broken.mkv"), b"incomplete video").unwrap();
        let index = scan_gallery(temp.path(), None).unwrap();
        assert_eq!(index.images.len(), 1);
        let record = &index.images[0];
        assert!(record.motion.is_none());
        assert_eq!(record.video.as_ref().unwrap().codec, "h264");
        assert!(record.video.as_ref().unwrap().duration.unwrap() > 0.0);
        let stable = scan_gallery(temp.path(), Some(&index)).unwrap();
        assert!(Arc::ptr_eq(record, &stable.images[0]));
        image::RgbImage::new(20, 10)
            .save(temp.path().join("-独立视频.jpg"))
            .unwrap();
        let paired = scan_gallery(temp.path(), Some(&stable)).unwrap();
        assert_eq!(paired.images.len(), 1);
        assert!(paired.images[0].video.is_none());
        assert!(paired.images[0].motion.is_some());
        fs::remove_file(temp.path().join("-独立视频.jpg")).unwrap();
        let unpaired = scan_gallery(temp.path(), Some(&paired)).unwrap();
        assert_eq!(unpaired.images.len(), 1);
        assert_eq!(unpaired.images[0].id, record.id);
        fs::write(&video, b"being replaced").unwrap();
        let incomplete = scan_gallery(temp.path(), Some(&unpaired)).unwrap();
        assert_eq!(incomplete.images[0].id, record.id);
        assert!(incomplete.images[0].ensure_source_is_current().is_err());
        fs::remove_file(video).unwrap();
        assert!(
            scan_gallery(temp.path(), Some(&incomplete))
                .unwrap()
                .images
                .is_empty()
        );
    }

    #[test]
    fn startup_cache_reuses_video_stream_and_ignores_removed_or_changed_media() {
        let gallery = tempfile::tempdir().unwrap();
        let data = tempfile::tempdir().unwrap();
        let still = gallery.path().join("still.png");
        let movie = gallery.path().join("movie.mp4");
        image::RgbImage::new(20, 10).save(&still).unwrap();
        fs::write(
            &movie,
            include_bytes!("../frontend/scripts/fixtures/live-photo.mp4"),
        )
        .unwrap();

        let mut index = scan_gallery(gallery.path(), None).unwrap();
        let movie_record = index
            .images
            .iter_mut()
            .find(|image| image.path == movie)
            .unwrap();
        // A freshly probed fixture has stream 0. Exercise the on-disk value explicitly.
        Arc::make_mut(movie_record)
            .video
            .as_mut()
            .unwrap()
            .stream_index = 3;
        let path = ScanCache::path(data.path(), gallery.path());
        ScanCache::save(&path, &index).unwrap();
        let cache = ScanCache::load(&path).unwrap();
        assert_eq!(cache.len(), 2);
        let warm = scan_with_cache(gallery.path(), &cache).unwrap();
        assert_eq!(warm.revision, index.revision);
        assert_eq!(
            warm.image_by_path("movie.mp4")
                .unwrap()
                .video
                .as_ref()
                .unwrap()
                .stream_index,
            3
        );

        fs::remove_file(movie).unwrap();
        image::RgbImage::new(40, 10).save(&still).unwrap();
        let updated = scan_with_cache(gallery.path(), &cache).unwrap();
        assert_eq!(updated.images.len(), 1);
        assert_eq!(updated.images[0].width, 40);
        ScanCache::save(&path, &updated).unwrap();
        assert_eq!(ScanCache::load(&path).unwrap().len(), 1);
    }

    #[test]
    fn swaps_dimensions_for_quarter_turns() {
        assert_eq!(
            oriented_dimensions(1200, 800, Orientation::Rotate90),
            (800, 1200)
        );
        assert_eq!(
            oriented_dimensions(1200, 800, Orientation::Rotate270FlipH),
            (800, 1200)
        );
        assert_eq!(
            oriented_dimensions(1200, 800, Orientation::Rotate180),
            (1200, 800)
        );
    }

    #[test]
    fn scans_images_and_skips_other_files() {
        let temp = tempfile::tempdir().unwrap();
        let album = temp.path().join("album");
        fs::create_dir(&album).unwrap();
        image::RgbImage::new(20, 10)
            .save(album.join("image.png"))
            .unwrap();
        fs::write(album.join("notes.tsv"), "ignored").unwrap();

        let index = scan_gallery(temp.path(), None).unwrap();
        assert_eq!(index.images.len(), 1);
        assert_eq!(index.images[0].album, "album");
        assert_eq!((index.images[0].width, index.images[0].height), (20, 10));
        assert_eq!(index.albums[0].count, 1);
        assert_eq!(
            index
                .image(&index.images[0].id)
                .map(|image| image.name.as_str()),
            Some("image.png")
        );
        assert!(index.image("missing").is_none());
    }

    #[test]
    fn album_previews_follow_cover_order_and_stay_within_the_album() {
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir_all(temp.path().join("album/child")).unwrap();
        for path in [
            "album/photo10.png",
            "album/photo3.png",
            "album/photo1.png",
            "album/photo2.png",
            "album/child/first.png",
        ] {
            image::RgbImage::new(20, 10)
                .save(temp.path().join(path))
                .unwrap();
        }
        let index = scan_gallery(temp.path(), None).unwrap();
        let album = index
            .albums
            .iter()
            .find(|album| album.path == "album")
            .unwrap();
        assert_eq!(album.count, 4);
        assert_eq!(album.previews.first(), album.cover.as_ref());
        assert_eq!(
            album
                .previews
                .iter()
                .map(|id| index.image(id).unwrap().name.as_str())
                .collect::<Vec<_>>(),
            ["photo1.png", "photo2.png", "photo3.png"]
        );

        let shared = index.shared_view(&BTreeSet::from(["album".to_owned()]));
        assert_eq!(shared.albums.len(), 1);
        assert_eq!(shared.albums[0].path, "album/child");
        assert!(
            shared.albums[0]
                .previews
                .iter()
                .all(|id| shared.image(id).is_some())
        );
        assert!(album.previews.iter().all(|id| shared.image(id).is_none()));

        fs::remove_file(temp.path().join("album/photo1.png")).unwrap();
        let rescanned = scan_gallery(temp.path(), Some(&index)).unwrap();
        let album = rescanned
            .albums
            .iter()
            .find(|album| album.path == "album")
            .unwrap();
        assert_eq!(album.previews.first(), album.cover.as_ref());
        assert_eq!(
            album
                .previews
                .iter()
                .map(|id| rescanned.image(id).unwrap().name.as_str())
                .collect::<Vec<_>>(),
            ["photo2.png", "photo3.png", "photo10.png"]
        );
    }

    #[test]
    fn albums_are_flat_and_include_only_direct_media_contents() {
        let temp = tempfile::tempdir().unwrap();
        for path in [
            "旅行/海边",
            "旅行集",
            "parent/child",
            "empty",
            "album10",
            "album2",
        ] {
            fs::create_dir_all(temp.path().join(path)).unwrap();
        }
        for path in [
            "root.png",
            "旅行/direct.png",
            "旅行/海边/child.png",
            "旅行集/other.png",
            "parent/child/photo.png",
            "album2/photo.png",
            "album10/photo.png",
        ] {
            image::RgbImage::new(20, 10)
                .save(temp.path().join(path))
                .unwrap();
        }
        let index = scan_gallery(temp.path(), None).unwrap();
        fs::write(temp.path().join("empty/notes.txt"), b"not media").unwrap();
        let index = scan_gallery(temp.path(), Some(&index)).unwrap();
        assert_eq!(index.images.len(), 7);
        assert_eq!(index.albums.len(), 6);
        assert_eq!(index.albums[0].path, "album2");
        assert_eq!(index.albums[1].path, "album10");
        assert!(index.albums.iter().all(|album| !album.path.is_empty()));
        for (path, count) in [
            ("旅行", 1),
            ("旅行/海边", 1),
            ("旅行集", 1),
            ("parent/child", 1),
            ("album2", 1),
            ("album10", 1),
        ] {
            let album = index
                .albums
                .iter()
                .find(|album| album.path == path)
                .unwrap();
            assert_eq!(album.count, count);
            assert_eq!(
                index
                    .images
                    .iter()
                    .filter(|image| image.belongs_to_album(path))
                    .count(),
                count
            );
            if count == 0 {
                assert!(album.cover.is_none());
            } else {
                assert!(
                    index
                        .image(album.cover.as_deref().unwrap())
                        .unwrap()
                        .belongs_to_album(path)
                );
            }
        }
        assert!(
            !index
                .albums
                .iter()
                .any(|album| ["parent", "empty"].contains(&album.path.as_str()))
        );
    }

    #[test]
    fn empty_directories_do_not_change_the_album_catalog_or_revision() {
        let temp = tempfile::tempdir().unwrap();
        image::RgbImage::new(20, 10)
            .save(temp.path().join("root.png"))
            .unwrap();
        let first = scan_gallery(temp.path(), None).unwrap();
        fs::create_dir(temp.path().join("new-album")).unwrap();
        let added = scan_gallery(temp.path(), Some(&first)).unwrap();
        assert_eq!(added.revision, first.revision);
        assert!(added.albums.is_empty());
        assert_eq!(added.images[0].id, first.images[0].id);
        fs::remove_dir(temp.path().join("new-album")).unwrap();
        let removed = scan_gallery(temp.path(), Some(&added)).unwrap();
        assert_eq!(removed.revision, first.revision);
        assert!(removed.albums.is_empty());
    }

    #[test]
    fn pairs_live_photos_and_tracks_video_changes_without_rebuilding_thumbnails() {
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir(temp.path().join("other")).unwrap();
        for path in ["Photo.jpg", "other/Photo.jpg"] {
            image::RgbImage::new(20, 10)
                .save(temp.path().join(path))
                .unwrap();
        }
        let plain = scan_gallery(temp.path(), None).unwrap();
        let id = plain
            .images
            .iter()
            .find(|image| image.name == "Photo.jpg" && image.album.is_empty())
            .unwrap()
            .id
            .clone();
        let video = temp.path().join("photo.MOV");
        fs::write(&video, crate::motion::tests::video_bytes()).unwrap();
        let paired = scan_gallery(temp.path(), Some(&plain)).unwrap();
        assert_eq!(paired.images.len(), 2);
        assert!(paired.image(&id).unwrap().motion.is_some());
        assert!(
            paired
                .images
                .iter()
                .find(|image| image.album == "other")
                .unwrap()
                .motion
                .is_none()
        );
        assert_ne!(plain.revision, paired.revision);
        let stable = scan_gallery(temp.path(), Some(&paired)).unwrap();
        assert_eq!(paired.revision, stable.revision);
        assert!(Arc::ptr_eq(
            paired.image(&id).unwrap(),
            stable.image(&id).unwrap()
        ));
        let mut bytes = crate::motion::tests::video_bytes();
        bytes.extend_from_slice(&[0, 0, 0, 8, b'f', b'r', b'e', b'e']);
        fs::write(&video, bytes).unwrap();
        let changed = scan_gallery(temp.path(), Some(&paired)).unwrap();
        assert_ne!(
            changed.image(&id).unwrap().motion,
            paired.image(&id).unwrap().motion
        );
        assert_ne!(changed.revision, paired.revision);
        fs::remove_file(video).unwrap();
        let removed = scan_gallery(temp.path(), Some(&changed)).unwrap();
        assert!(removed.image(&id).unwrap().motion.is_none());
        assert_eq!(removed.revision, plain.revision);
    }

    #[cfg(unix)]
    #[test]
    fn never_pairs_video_symlinks_outside_the_gallery() {
        let temp = tempfile::tempdir().unwrap();
        let gallery = temp.path().join("gallery");
        fs::create_dir(&gallery).unwrap();
        image::RgbImage::new(20, 10)
            .save(gallery.join("photo.jpg"))
            .unwrap();
        let outside = temp.path().join("outside.mp4");
        fs::write(&outside, crate::motion::tests::video_bytes()).unwrap();
        std::os::unix::fs::symlink(outside, gallery.join("photo.mp4")).unwrap();
        let index = scan_gallery(&gallery, None).unwrap();
        assert!(index.images[0].motion.is_none());
    }

    #[test]
    fn detects_sources_changed_after_the_scan() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("image.png");
        image::RgbImage::new(20, 10).save(&path).unwrap();
        let index = scan_gallery(temp.path(), None).unwrap();
        let record = &index.images[0];

        assert!(record.ensure_source_is_current().is_ok());
        fs::write(&path, "replacement with a different size").unwrap();
        assert!(record.ensure_source_is_current().is_err());
    }

    #[test]
    fn rescan_keeps_previous_record_while_file_is_invalid() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("image.png");
        image::RgbImage::new(20, 10).save(&path).unwrap();
        let previous = scan_gallery(temp.path(), None).unwrap();
        let previous_id = previous.images[0].id.clone();

        fs::write(&path, "incomplete image data").unwrap();
        let updated = scan_gallery(temp.path(), Some(&previous)).unwrap();

        assert_eq!(updated.images.len(), 1);
        assert_eq!(updated.images[0].id, previous_id);
    }

    #[test]
    fn incomplete_rescan_does_not_return_a_partial_index() {
        let temp = tempfile::tempdir().unwrap();
        let previous = GalleryIndex::default();
        let missing = temp.path().join("missing");

        assert!(scan_gallery(&missing, Some(&previous)).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn skips_non_utf8_paths() {
        use std::{ffi::OsString, os::unix::ffi::OsStringExt};

        let temp = tempfile::tempdir().unwrap();
        image::RgbImage::new(20, 10)
            .save(temp.path().join("valid.png"))
            .unwrap();
        let invalid_name = OsString::from_vec(vec![0xff, b'.', b'p', b'n', b'g']);
        image::RgbImage::new(20, 10)
            .save(temp.path().join(invalid_name))
            .unwrap();

        let index = scan_gallery(temp.path(), None).unwrap();
        assert_eq!(index.images.len(), 1);
        assert_eq!(index.images[0].name, "valid.png");
    }
}
