//! Duplicate detection verifies original bytes or complete, oriented pixels.
//! Thumbnail similarity is intentionally not sufficient for selecting copies.
use super::{
    AppState,
    models::{ImageView, MAX_QUERY_VALUE_BYTES},
};
use crate::{
    gallery::{GalleryIndex, ImageRecord},
    management::sharing::ReadState,
    support::{BoundedCache, mutex_lock},
};
use axum::{
    Json,
    extract::Query,
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use image::{
    DynamicImage, EncodableLayout, ImageDecoder, ImageReader, Limits, metadata::Orientation,
};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex, OnceLock};
use std::{
    collections::{BTreeMap, HashMap},
    fs::File,
    io::{BufReader, Read},
    sync::atomic::{AtomicUsize, Ordering},
};
use tokio::sync::Semaphore;

#[derive(Clone, Serialize, Deserialize)]
struct Fingerprint {
    bytes: String,
    pixels: Option<String>,
    pixel_checked: bool,
}
#[derive(Clone)]
struct Group {
    id: String,
    images: Vec<Arc<ImageRecord>>,
}
#[derive(Default)]
struct ScanResult {
    groups: Vec<Group>,
    skipped: usize,
    finished: bool,
    failed: bool,
}
struct Scan {
    progress: AtomicUsize,
    total: usize,
    result: Mutex<ScanResult>,
}
static SCANS: OnceLock<Mutex<BoundedCache<Arc<Scan>>>> = OnceLock::new();
static FINGERPRINTS: OnceLock<Mutex<BoundedCache<Fingerprint>>> = OnceLock::new();
static SCAN_LIMIT: OnceLock<Arc<Semaphore>> = OnceLock::new();

#[derive(Default, Deserialize)]
pub(super) struct DuplicateQuery {
    offset: Option<usize>,
    limit: Option<usize>,
    search: Option<String>,
    #[serde(default)]
    refresh: bool,
    #[serde(default)]
    plan: bool,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DuplicateImage {
    #[serde(flatten)]
    image: ImageView,
    path: String,
    size: u64,
    modified_ms: u64,
}
#[derive(Serialize)]
struct DuplicateGroup {
    id: String,
    images: Vec<DuplicateImage>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DuplicatePage {
    groups: Vec<DuplicateGroup>,
    total: usize,
    scanned: usize,
    image_total: usize,
    skipped: usize,
    scanning: bool,
    revision: String,
    offset: usize,
    next_offset: Option<usize>,
    plan: Option<Vec<SelectionGroup>>,
}

#[derive(Serialize)]
struct SelectionGroup {
    id: String,
    images: Vec<SelectionImage>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SelectionImage {
    id: String,
    size: u64,
    modified_ms: u64,
}

fn file_size(image: &ImageRecord) -> u64 {
    image.size.saturating_add(
        image
            .motion
            .as_ref()
            .filter(|motion| motion.path != image.path)
            .map_or(0, |motion| motion.length),
    )
}

pub(crate) async fn warm(state: &AppState) {
    let index = Arc::clone(&*state.index.read().await);
    if !index.initializing {
        start_scan(index, state.thumbnails.settings_directory(), false);
    }
}

fn start_scan(index: Arc<GalleryIndex>, directory: std::path::PathBuf, refresh: bool) -> Arc<Scan> {
    let key = format!("{}:{}", index.root.display(), index.revision);
    let mut scans = mutex_lock(SCANS.get_or_init(|| Mutex::new(BoundedCache::new(4))));
    if let Some(scan) = scans.get_cloned(&key)
        && (!refresh || !mutex_lock(&scan.result).finished)
    {
        return scan;
    }
    let scan = Arc::new(Scan {
        progress: AtomicUsize::new(0),
        total: index
            .images
            .iter()
            .filter(|image| image.video.is_none() && image.cloud.is_none())
            .count(),
        result: Mutex::new(ScanResult::default()),
    });
    scans.insert(key, Arc::clone(&scan));
    let job = Arc::clone(&scan);
    tokio::spawn(async move {
        let limit = Arc::clone(SCAN_LIMIT.get_or_init(|| Arc::new(Semaphore::new(1))));
        let Ok(permit) = limit.acquire_owned().await else {
            return;
        };
        let worker = Arc::clone(&job);
        let result = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let root_key = blake3::hash(index.root.as_os_str().as_encoded_bytes()).to_hex();
            let cache_file = directory.join(format!("duplicates-v2-{root_key}.json"));
            scan_records(&index.images, &worker, &cache_file)
        })
        .await;
        *mutex_lock(&job.result) = match result {
            Ok((groups, skipped)) => ScanResult {
                groups,
                skipped,
                finished: true,
                failed: false,
            },
            Err(_) => ScanResult {
                finished: true,
                failed: true,
                ..Default::default()
            },
        };
    });
    scan
}

pub(super) async fn images(
    axum::extract::State(original): axum::extract::State<AppState>,
    ReadState(state): ReadState,
    Query(query): Query<DuplicateQuery>,
) -> Response {
    if query
        .search
        .as_ref()
        .is_some_and(|s| s.len() > MAX_QUERY_VALUE_BYTES)
    {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({"error": "搜索内容过长"})),
        )
            .into_response();
    }
    let index = Arc::clone(&*state.index.read().await);
    let original_index = Arc::clone(&*original.index.read().await);
    let shared = index.revision != original_index.revision;
    let visible_total = index
        .images
        .iter()
        .filter(|image| image.video.is_none() && image.cloud.is_none())
        .count();
    let scan = start_scan(
        original_index,
        state.thumbnails.settings_directory(),
        query.refresh,
    );
    let result = mutex_lock(&scan.result);
    if result.failed {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({"error": "重复图片检查失败，请稍后重试"})),
        )
            .into_response();
    }
    let search = query.search.unwrap_or_default().trim().to_lowercase();
    let groups: Vec<_> = result
        .groups
        .iter()
        // Reuse the startup scan, but expose only the requesting user's files.
        .filter_map(|group| {
            let images: Vec<_> = group
                .images
                .iter()
                .filter(|image| index.image(&image.id).is_some())
                .cloned()
                .collect();
            (images.len() > 1).then(|| Group {
                id: group.id.clone(),
                images,
            })
        })
        .filter(|group| {
            search.is_empty()
                || group
                    .images
                    .iter()
                    .any(|image| image.relative_path.to_lowercase().contains(&search))
        })
        .collect();
    let total = groups.len();
    let offset = query.offset.unwrap_or(0).min(total);
    let limit = query.limit.unwrap_or(12).clamp(1, 40);
    let end = offset.saturating_add(limit).min(total);
    let response = DuplicatePage {
        groups: groups[offset..end]
            .iter()
            .map(|group| DuplicateGroup {
                id: group.id.clone(),
                images: group
                    .images
                    .iter()
                    .map(|image| DuplicateImage {
                        image: ImageView::from(image.as_ref()),
                        path: image.relative_path.clone(),
                        size: file_size(image),
                        modified_ms: image.modified_ms,
                    })
                    .collect(),
            })
            .collect(),
        total,
        scanned: scan
            .progress
            .load(Ordering::Relaxed)
            .saturating_mul(visible_total)
            / scan.total.max(1),
        image_total: visible_total,
        skipped: if shared { 0 } else { result.skipped },
        scanning: !result.finished || index.initializing,
        revision: index.revision.clone(),
        offset,
        next_offset: (end < total).then_some(end),
        plan: (query.plan && result.finished).then(|| {
            groups
                .iter()
                .map(|group| SelectionGroup {
                    id: group.id.clone(),
                    images: group
                        .images
                        .iter()
                        .map(|image| SelectionImage {
                            id: image.id.clone(),
                            size: file_size(image),
                            modified_ms: image.modified_ms,
                        })
                        .collect(),
                })
                .collect()
        }),
    };
    let mut response = Json(response).into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

fn hash_file(path: &std::path::Path) -> anyhow::Result<blake3::Hash> {
    let mut file = BufReader::new(File::open(path)?);
    let mut hash = blake3::Hasher::new();
    let mut buffer = [0; 64 * 1024];
    loop {
        let length = file.read(&mut buffer)?;
        if length == 0 {
            break;
        }
        hash.update(&buffer[..length]);
    }
    Ok(hash.finalize())
}

fn pixel_hash(record: &ImageRecord) -> anyhow::Result<Option<String>> {
    // Preserve every animation frame and Live Photo movie by comparing full files.
    if record.is_live() || u64::from(record.width) * u64::from(record.height) > 25_000_000 {
        return Ok(None);
    }
    let extension = record
        .path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !matches!(extension.as_str(), "jpg" | "jpeg" | "png") {
        return Ok(None);
    }
    let mut reader = ImageReader::open(&record.path)?.with_guessed_format()?;
    if !matches!(
        reader.format(),
        Some(image::ImageFormat::Jpeg | image::ImageFormat::Png)
    ) {
        return Ok(None);
    }
    let gamma = if reader.format() == Some(image::ImageFormat::Png) {
        let decoder =
            image::codecs::png::PngDecoder::new(BufReader::new(File::open(&record.path)?))?;
        if decoder.is_apng()? {
            return Ok(None);
        }
        decoder.gamma_value()?
    } else {
        None
    };
    let mut limits = Limits::default();
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let mut decoder = reader.into_decoder()?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let profile = decoder.icc_profile()?.unwrap_or_default();
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(orientation);
    let mut hash = blake3::Hasher::new();
    hash.update(b"pixhelf-full-pixels-v1");
    hash.update(&image.width().to_le_bytes());
    hash.update(&image.height().to_le_bytes());
    hash.update(&(profile.len() as u64).to_le_bytes());
    hash.update(&profile);
    if let Some(gamma) = gamma {
        hash.update(b"gamma");
        hash.update(&gamma.to_le_bytes());
    }
    let pixels = image.into_rgba16();
    hash.update(pixels.as_raw().as_bytes());
    Ok(Some(hash.finalize().to_hex().to_string()))
}

#[derive(Default)]
struct FingerprintCache {
    stored: HashMap<String, Fingerprint>,
    pixels: Mutex<HashMap<String, Arc<OnceLock<Option<String>>>>>,
    hashed: AtomicUsize,
    decoded: AtomicUsize,
    reused: AtomicUsize,
}

fn fingerprint_key(record: &ImageRecord) -> String {
    format!(
        "{}:{}:{}",
        record.path.display(),
        record.id,
        record.motion.as_ref().map_or("", |motion| &motion.id)
    )
}

fn current(record: &ImageRecord) -> anyhow::Result<()> {
    record.ensure_source_is_current()?;
    if let Some(motion) = &record.motion {
        anyhow::ensure!(
            motion.matches_metadata(&std::fs::metadata(&motion.path)?),
            "motion changed"
        );
    }
    Ok(())
}

fn fingerprint(
    record: &ImageRecord,
    pixels: bool,
    saved: &FingerprintCache,
) -> anyhow::Result<Fingerprint> {
    current(record)?;
    let key = fingerprint_key(record);
    let cache = FINGERPRINTS.get_or_init(|| Mutex::new(BoundedCache::new(32_768)));
    let memory = mutex_lock(cache).peek_cloned(&key);
    let from_disk = memory.is_none();
    let cached = memory.or_else(|| saved.stored.get(&key).cloned());
    if let Some(value) = &cached
        && (!pixels || value.pixel_checked)
    {
        saved.reused.fetch_add(1, Ordering::Relaxed);
        if from_disk {
            mutex_lock(cache).insert(key, value.clone());
        }
        return Ok(value.clone());
    }
    let mut result = if let Some(value) = cached {
        value
    } else {
        saved.hashed.fetch_add(1, Ordering::Relaxed);
        let mut bytes = blake3::Hasher::new();
        bytes.update(hash_file(&record.path)?.as_bytes());
        if let Some(motion) = &record.motion {
            bytes.update(b"live");
            if motion.path != record.path {
                bytes.update(hash_file(&motion.path)?.as_bytes());
            }
        }
        Fingerprint {
            bytes: bytes.finalize().to_hex().to_string(),
            pixels: None,
            pixel_checked: false,
        }
    };
    if pixels {
        // Copies with identical original bytes share one decode, including when
        // two workers reach the same original at the same time.
        let decoded = mutex_lock(&saved.pixels)
            .entry(result.bytes.clone())
            .or_default()
            .clone();
        result.pixels = decoded
            .get_or_init(|| {
                saved.decoded.fetch_add(1, Ordering::Relaxed);
                pixel_hash(record).unwrap_or(None)
            })
            .clone();
        result.pixel_checked = true;
    }
    current(record)?;
    mutex_lock(cache).insert(key, result.clone());
    Ok(result)
}

// Revalidate the retained original immediately before recycling a duplicate.
// A changed/missing keeper must never turn an automatic cleanup into data loss.
pub(crate) fn verify_pair(copy: &ImageRecord, keeper: &ImageRecord) -> anyhow::Result<()> {
    anyhow::ensure!(
        copy.cloud.is_none() && keeper.cloud.is_none(),
        "云存储预览不能用于判断原图副本"
    );
    anyhow::ensure!(copy.id != keeper.id, "必须保留一张原图");
    let cache = FingerprintCache::default();
    let left = fingerprint(copy, true, &cache)?;
    let right = fingerprint(keeper, true, &cache)?;
    anyhow::ensure!(
        left.bytes == right.bytes || left.pixels.is_some() && left.pixels == right.pixels,
        "保留图片已变化，已跳过这张副本，请重新检查"
    );
    Ok(())
}

fn grouped(records: &BTreeMap<String, Vec<Arc<ImageRecord>>>) -> Vec<Group> {
    let mut groups: Vec<_> = records
        .iter()
        .filter(|(_, images)| images.len() > 1)
        .map(|(id, images)| {
            let mut images = images.clone();
            images.sort_by(|left, right| left.relative_path.cmp(&right.relative_path));
            Group {
                id: id.clone(),
                images,
            }
        })
        .collect();
    groups.sort_by_key(|group| {
        (
            std::cmp::Reverse(
                group
                    .images
                    .iter()
                    .skip(1)
                    .map(|image| file_size(image))
                    .sum::<u64>(),
            ),
            group.id.clone(),
        )
    });
    groups
}

fn scan_records(
    records: &[Arc<ImageRecord>],
    scan: &Scan,
    path: &std::path::Path,
) -> (Vec<Group>, usize) {
    let started = std::time::Instant::now();
    let saved = FingerprintCache {
        stored: File::open(path)
            .ok()
            .and_then(|file| serde_json::from_reader(BufReader::new(file)).ok())
            .unwrap_or_default(),
        ..Default::default()
    };
    for value in saved.stored.values().filter(|value| value.pixel_checked) {
        mutex_lock(&saved.pixels)
            .entry(value.bytes.clone())
            .or_insert_with(|| Arc::new(OnceLock::from(value.pixels.clone())));
    }
    let records: Vec<_> = records
        .iter()
        .filter(|image| image.video.is_none() && image.cloud.is_none())
        .collect();
    let mut sizes = HashMap::<_, usize>::new();
    let mut dimensions = HashMap::<_, usize>::new();
    for record in &records {
        *sizes
            .entry((
                record.size,
                record.motion.as_ref().map(|motion| motion.length),
            ))
            .or_default() += 1;
        if !record.is_live() {
            *dimensions
                .entry((
                    record.width.min(record.height),
                    record.width.max(record.height),
                ))
                .or_default() += 1;
        }
    }
    let mut by_key = BTreeMap::<String, Vec<Arc<ImageRecord>>>::new();
    let mut persisted = HashMap::new();
    let mut skipped = 0;
    let cursor = AtomicUsize::new(0);
    let (send, receive) = std::sync::mpsc::sync_channel(4);
    let workers = std::thread::available_parallelism().map_or(1, |n| n.get().min(2));
    std::thread::scope(|scope| {
        for _ in 0..workers {
            let send = send.clone();
            let (records, sizes, dimensions, saved, cursor) =
                (&records, &sizes, &dimensions, &saved, &cursor);
            scope.spawn(move || {
                loop {
                    let index = cursor.fetch_add(1, Ordering::Relaxed);
                    let Some(record) = records.get(index) else {
                        break;
                    };
                    let pixels = !record.is_live()
                        && dimensions
                            .get(&(
                                record.width.min(record.height),
                                record.width.max(record.height),
                            ))
                            .copied()
                            .unwrap_or(0)
                            > 1;
                    let bytes = sizes[&(
                        record.size,
                        record.motion.as_ref().map(|motion| motion.length),
                    )] > 1;
                    let result = if pixels || bytes {
                        fingerprint(record, pixels, saved).map(Some)
                    } else {
                        Ok(None)
                    };
                    if send.send((Arc::clone(record), result)).is_err() {
                        break;
                    }
                }
            });
        }
        drop(send);
        let mut published = std::time::Instant::now();
        for (record, result) in receive {
            match result {
                Ok(Some(value)) => {
                    let key = value.pixels.as_ref().map_or_else(
                        || format!("bytes-{}", value.bytes),
                        |pixels| format!("pixels-{pixels}"),
                    );
                    persisted.insert(fingerprint_key(&record), value);
                    by_key.entry(key).or_default().push(record);
                }
                Ok(None) => {}
                Err(_) => skipped += 1,
            }
            scan.progress.fetch_add(1, Ordering::Relaxed);
            if published.elapsed() >= std::time::Duration::from_millis(500) {
                mutex_lock(&scan.result).groups = grouped(&by_key);
                published = std::time::Instant::now();
            }
        }
    });
    let save = || -> anyhow::Result<()> {
        let parent = path.parent().unwrap();
        std::fs::create_dir_all(parent)?;
        let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
        let mut writer = std::io::BufWriter::new(temporary.as_file_mut());
        serde_json::to_writer(&mut writer, &persisted)?;
        std::io::Write::flush(&mut writer)?;
        drop(writer);
        temporary.persist(path)?;
        Ok(())
    };
    if let Err(error) = save() {
        tracing::warn!(%error, "无法保存重复图片缓存");
    }
    let groups = grouped(&by_key);
    tracing::info!(
        images = records.len(),
        groups = groups.len(),
        skipped,
        hashed = saved.hashed.load(Ordering::Relaxed),
        decoded = saved.decoded.load(Ordering::Relaxed),
        reused = saved.reused.load(Ordering::Relaxed),
        elapsed_ms = started.elapsed().as_millis(),
        "重复图片后台检查完成"
    );
    (groups, skipped)
}
