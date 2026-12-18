//! A persistent preview library. Originals are fetched only during preview
//! preparation or an explicit viewer/download request, never by gallery reads.
mod media;
mod sync;

use std::{
    borrow::Cow,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
    time::UNIX_EPOCH,
};

use axum::{extract::State, http::HeaderMap, response::Response};
use serde::{Deserialize, Serialize};
use tokio::sync::oneshot;

use super::{
    Config, FileQuery, Provider, Storage, StorageError, StorageResult, config, private_json,
};
use crate::{gallery::ImageRecord, web::AppState};

pub(super) use sync::{cancel, start, status};

const PREVIEW_VERSION: u8 = 2;

fn legacy_preview_version() -> u8 {
    1
}

#[derive(Clone, Debug)]
pub(crate) struct CloudSource {
    pub connection: String,
    pub path: String,
    pub library_name: String,
    pub size: u64,
    pub modified: String,
    pub etag: Option<String>,
}

impl CloudSource {
    pub(super) fn check_version(
        &self,
        size: Option<u64>,
        modified: &str,
        etag: Option<&str>,
    ) -> StorageResult<()> {
        let timestamp = |s: &str| {
            time::OffsetDateTime::parse(s, &time::format_description::well_known::Rfc3339)
                .ok()
                .map(|value| value.unix_timestamp())
        };
        let changed = self.etag.as_deref().zip(etag).is_some_and(|(a, b)| a != b)
            || (self.size != 0 && size.is_some_and(|size| self.size != size))
            || timestamp(&self.modified)
                .zip(timestamp(modified))
                .is_some_and(|(a, b)| a != b);
        if changed {
            return Err(StorageError::input(
                "外部原图已变化，请重新同步预览后再打开",
            ));
        }
        Ok(())
    }

    pub(super) fn check_response(&self, response: &reqwest::Response) -> StorageResult<()> {
        if !response.status().is_success() {
            return Ok(());
        }
        let value = |key: &str| response.headers().get(key).and_then(|v| v.to_str().ok());
        let size = if response.status() == reqwest::StatusCode::PARTIAL_CONTENT {
            value("content-range")
                .and_then(|s| s.rsplit_once('/'))
                .and_then(|(_, s)| s.parse().ok())
        } else {
            value("content-length").and_then(|s| s.parse().ok())
        };
        let modified = value("last-modified")
            .and_then(|s| httpdate::parse_http_date(s).ok())
            .and_then(|d| {
                time::OffsetDateTime::from(d)
                    .format(&time::format_description::well_known::Rfc3339)
                    .ok()
            });
        self.check_version(size, modified.as_deref().unwrap_or(""), value("etag"))
    }

    pub(crate) fn album_name(&self) -> String {
        let parent = self.path.rsplit_once('/').map_or("", |(parent, _)| parent);
        if parent.is_empty() {
            format!("外部存储 · {}", self.library_name)
        } else {
            format!(
                "{} · {}",
                self.library_name,
                parent.rsplit('/').next().unwrap_or(parent)
            )
        }
    }
}

pub(super) use crate::protocol::SyncStatus;

#[derive(Default)]
pub(super) struct SyncJob {
    status: SyncStatus,
    cancel: Option<oneshot::Sender<()>>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct CloudEntry {
    id: String,
    #[serde(default = "legacy_preview_version")]
    preview_version: u8,
    path: String,
    size: u64,
    modified: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    etag: Option<String>,
    width: u32,
    height: u32,
    taken_at_ms: Option<i64>,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    version: u8,
    connection: String,
    updated_at: u64,
    entries: Vec<CloudEntry>,
}

fn directory(storage: &Storage) -> PathBuf {
    storage
        .path
        .parent()
        .expect("settings directory")
        .join("openlist-library")
}

fn connection_key(config: &Config) -> String {
    let mut hash = blake3::Hasher::new();
    // Preserve the key and cached preview IDs used by existing OpenList connections.
    if config.provider == Provider::WebDav {
        hash.update(b"webdav\0");
    }
    for part in [&config.url, &config.root_path, &config.username] {
        hash.update(part.as_bytes());
        hash.update(b"\0");
    }
    hash.finalize().to_hex().to_string()
}

fn revision<'a>(modified: &'a str, etag: Option<&str>) -> Cow<'a, str> {
    etag.map_or(Cow::Borrowed(modified), |tag| {
        Cow::Owned(format!("{modified}\0{tag}"))
    })
}

fn entry_id(
    connection: &str,
    path: &str,
    size: u64,
    modified: &str,
    preview_version: u8,
) -> String {
    let mut hash = blake3::Hasher::new();
    hash.update(format!("openlist-preview-v{preview_version}\0").as_bytes());
    for part in [connection, path, modified] {
        hash.update(part.as_bytes());
        hash.update(b"\0");
    }
    hash.update(&size.to_le_bytes());
    hash.finalize().to_hex().to_string()
}

fn preview_path(directory: &Path, id: &str) -> PathBuf {
    directory.join("previews").join(format!("{id}.jpg"))
}

pub(crate) fn cleanup_startup(storage: &Storage) -> std::io::Result<()> {
    match fs::remove_dir_all(directory(storage).join("temporary")) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

fn read_manifest(directory: &Path) -> StorageResult<Manifest> {
    let file = match fs::File::open(directory.join("library.json")) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Manifest::default());
        }
        Err(_) => return Err(StorageError::internal("无法读取云存储预览索引")),
    };
    const LIMIT: u64 = 64 * 1024 * 1024;
    let mut bytes = Vec::new();
    file.take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| StorageError::internal("无法读取云存储预览索引"))?;
    if bytes.len() as u64 > LIMIT {
        return Err(StorageError::internal("云存储预览索引超过大小限制"));
    }
    let manifest: Manifest =
        serde_json::from_slice(&bytes).map_err(|_| StorageError::internal("云存储预览索引损坏"))?;
    if manifest.version != 1 {
        return Err(StorageError::internal("云存储预览索引版本不支持"));
    }
    Ok(manifest)
}

fn write_manifest(directory: &Path, manifest: &Manifest) -> StorageResult<()> {
    let write = || -> std::io::Result<()> {
        fs::create_dir_all(directory)?;
        let mut file = tempfile::NamedTempFile::new_in(directory)?;
        serde_json::to_writer(file.as_file_mut(), manifest)?;
        file.flush()?;
        file.as_file().sync_all()?;
        file.persist(directory.join("library.json"))?;
        Ok(())
    };
    write().map_err(|_| StorageError::internal("无法保存云存储预览索引"))
}

pub(crate) fn records(storage: &Storage) -> StorageResult<Vec<Arc<ImageRecord>>> {
    let Some(config) = config::read(&storage.path)? else {
        return Ok(Vec::new());
    };
    let directory = directory(storage);
    let manifest = read_manifest(&directory)?;
    let key = connection_key(&config);
    if manifest.connection != key {
        return Ok(Vec::new());
    }
    let mut records = Vec::with_capacity(manifest.entries.len());
    for entry in manifest.entries {
        if config::normalize_path(&entry.path).as_ref().ok() != Some(&entry.path)
            || !matches!(entry.preview_version, 1 | PREVIEW_VERSION)
            || entry.id
                != entry_id(
                    &key,
                    &entry.path,
                    entry.size,
                    &revision(&entry.modified, entry.etag.as_deref()),
                    entry.preview_version,
                )
            || entry.width == 0
            || entry.height == 0
        {
            return Err(StorageError::internal("云存储预览索引包含无效图片"));
        }
        let path = preview_path(&directory, &entry.id);
        let metadata = match fs::metadata(&path) {
            Ok(metadata) if metadata.is_file() && metadata.len() > 0 => metadata,
            _ => continue,
        };
        let modified = metadata
            .modified()
            .unwrap_or(UNIX_EPOCH)
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        // The existing reserved album namespace also holds WebDAV previews.
        let relative_path = format!("@openlist/{}{}", &key[..12], entry.path);
        let album = relative_path.rsplit_once('/').unwrap().0.to_owned();
        let name = entry.path.rsplit('/').next().unwrap().to_owned();
        let modified_ms = time::OffsetDateTime::parse(
            &entry.modified,
            &time::format_description::well_known::Rfc3339,
        )
        .ok()
        .and_then(|date| u64::try_from(date.unix_timestamp_nanos() / 1_000_000).ok())
        .unwrap_or(modified.as_millis() as u64);
        records.push(Arc::new(ImageRecord {
            id: entry.id,
            path,
            search_key: format!("{} {}", config.name, entry.path).to_lowercase(),
            relative_path,
            name,
            album,
            width: entry.width,
            height: entry.height,
            size: metadata.len(),
            modified_ms,
            modified_ns: modified.as_nanos(),
            taken_at_ms: entry.taken_at_ms,
            motion: None,
            video: None,
            cloud: Some(CloudSource {
                connection: key.clone(),
                path: entry.path,
                library_name: config.name.clone(),
                size: entry.size,
                modified: entry.modified,
                etag: entry.etag,
            }),
        }));
    }
    Ok(records)
}

pub(super) async fn reload(state: &AppState) -> StorageResult<()> {
    let storage = state.storage.clone();
    let records = tokio::task::spawn_blocking(move || records(&storage))
        .await
        .map_err(|_| StorageError::internal("无法加载云存储预览"))??;
    let mut index = state.index.write().await;
    let mut updated = (**index).clone();
    updated.replace_cloud(records);
    let manager = state.thumbnails.clone();
    let updated = Arc::new(updated);
    let snapshot = updated.clone();
    tokio::task::spawn_blocking(move || manager.reconcile(&snapshot.images))
        .await
        .map_err(|_| StorageError::internal("无法刷新云存储预览"))?;
    *index = updated;
    drop(index);
    state.thumbnails.start_similarity_warmup();
    Ok(())
}

async fn checked_config(storage: &Storage, image: &ImageRecord) -> StorageResult<Config> {
    let cloud = image
        .cloud
        .as_ref()
        .ok_or_else(|| StorageError::input("此图片不是云存储图片"))?;
    let config = storage.configured().await?;
    if cloud.connection != connection_key(&config) {
        return Err(StorageError::input("云存储连接已更改，请重新同步预览"));
    }
    Ok(config)
}

pub(crate) async fn original(
    storage: &Storage,
    image: &ImageRecord,
    headers: &HeaderMap,
    download: bool,
) -> StorageResult<Response> {
    let config = checked_config(storage, image).await?;
    storage
        .proxy_file(
            &config,
            FileQuery {
                path: image.cloud.as_ref().unwrap().path.clone(),
                thumbnail: false,
                download,
            },
            headers,
            image.cloud.as_ref(),
        )
        .await
}

pub(crate) async fn download_original(
    storage: &Storage,
    image: &ImageRecord,
) -> StorageResult<tempfile::NamedTempFile> {
    let config = checked_config(storage, image).await?;
    media::download_original(
        storage,
        &config,
        &image.cloud.as_ref().unwrap().path,
        &image.name,
        image.cloud.as_ref(),
    )
    .await
}

pub(crate) async fn display_original(
    storage: &Storage,
    image: &ImageRecord,
) -> StorageResult<Response> {
    media::display_original(storage, image).await
}
