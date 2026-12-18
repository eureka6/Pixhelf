mod client;
pub(crate) mod cloud;
mod config;
mod webdav;

use std::{path::PathBuf, sync::Arc, time::Duration};

use axum::{
    Json, Router,
    body::Body,
    extract::{DefaultBodyLimit, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::{Mutex, Semaphore};

use config::{Config, ConfigInput, ConfigView, Provider};

pub(crate) type StorageResult<T> = Result<T, StorageError>;

#[derive(Debug)]
pub(crate) struct StorageError {
    status: StatusCode,
    code: &'static str,
    message: String,
}

impl std::fmt::Display for StorageError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}
impl std::error::Error for StorageError {}

impl StorageError {
    fn new(status: StatusCode, code: &'static str, message: &str) -> Self {
        Self {
            status,
            code,
            message: message.into(),
        }
    }
    fn input(message: &str) -> Self {
        Self::new(StatusCode::BAD_REQUEST, "invalid_config", message)
    }
    fn internal(message: &str) -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, "storage_config", message)
    }
    fn upstream(message: &str) -> Self {
        Self::new(StatusCode::BAD_GATEWAY, "remote_error", message)
    }
    fn remote_auth() -> Self {
        Self::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "remote_auth",
            "OpenList 认证已失效，请在外部存储设置中更新密码或令牌",
        )
    }
}

impl IntoResponse for StorageError {
    fn into_response(self) -> Response {
        let mut response = (
            self.status,
            Json(crate::protocol::ErrorResponse {
                error: self.message,
                code: Some(self.code.into()),
            }),
        )
            .into_response();
        response
            .headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        response
    }
}

pub(crate) struct Storage {
    path: PathBuf,
    api_client: reqwest::Client,
    media_client: reqwest::Client,
    webdav_media_client: reqwest::Client,
    token: Mutex<Option<client::CachedToken>>,
    updates: Arc<Mutex<()>>,
    requests: Arc<Semaphore>,
    sync: Mutex<cloud::SyncJob>,
}

impl Storage {
    pub(crate) fn new(directory: PathBuf) -> Arc<Self> {
        Arc::new(Self {
            path: directory.join("openlist.json"),
            // Authentication is sent only to the configured API, with redirects disabled.
            api_client: reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(5))
                .timeout(Duration::from_secs(15))
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .expect("OpenList API client"),
            media_client: reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(5))
                .read_timeout(Duration::from_secs(30))
                .redirect(reqwest::redirect::Policy::limited(5))
                .build()
                .expect("OpenList media client"),
            webdav_media_client: reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(5))
                .read_timeout(Duration::from_secs(30))
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .expect("WebDAV media client"),
            token: Mutex::new(None),
            updates: Arc::new(Mutex::new(())),
            requests: Arc::new(Semaphore::new(8)),
            sync: Mutex::new(cloud::SyncJob::default()),
        })
    }

    async fn read(&self) -> StorageResult<Option<Config>> {
        let path = self.path.clone();
        tokio::task::spawn_blocking(move || config::read(&path))
            .await
            .map_err(|_| StorageError::internal("无法读取外部存储配置"))?
    }

    async fn configured(&self) -> StorageResult<Config> {
        self.read().await?.ok_or_else(|| {
            StorageError::new(StatusCode::CONFLICT, "not_configured", "请先连接外部存储")
        })
    }
}

pub(crate) fn router(state: crate::web::AppState) -> Router {
    Router::new()
        .route("/api/storage/config", get(read_config).post(save_config))
        .route("/api/storage/test", post(test_config))
        .route("/api/storage/disconnect", post(disconnect))
        .route("/api/storage/list", get(list))
        .route("/api/storage/file", get(file))
        .route("/api/storage/status", get(cloud::status))
        .route("/api/storage/sync", post(cloud::start))
        .route("/api/storage/sync/cancel", post(cloud::cancel))
        .layer(DefaultBodyLimit::max(16_384))
        .with_state(state)
}

async fn read_config(State(state): State<crate::web::AppState>) -> StorageResult<Response> {
    let storage = &state.storage;
    let config = storage.read().await?;
    Ok(private_json(ConfigView::from_config(config.as_ref())))
}

async fn test_config(
    State(state): State<crate::web::AppState>,
    Json(input): Json<ConfigInput>,
) -> StorageResult<Response> {
    let storage = &state.storage;
    let _permit = storage.requests.clone().try_acquire_owned().map_err(|_| {
        StorageError::new(
            StatusCode::TOO_MANY_REQUESTS,
            "busy",
            "连接请求较多，请稍后重试",
        )
    })?;
    let previous = storage.read().await?;
    let config = input.resolve(previous.as_ref())?;
    storage.verify(&config).await?;
    Ok(private_json(crate::protocol::StorageConnection {
        connected: true,
    }))
}

async fn save_config(
    State(state): State<crate::web::AppState>,
    Json(input): Json<ConfigInput>,
) -> StorageResult<Response> {
    let storage = &state.storage;
    let guard = storage.updates.clone().try_lock_owned().map_err(|_| {
        StorageError::new(
            StatusCode::CONFLICT,
            "busy",
            "另一项设置正在保存，请稍后重试",
        )
    })?;
    let previous = storage.read().await?;
    let config = input.resolve(previous.as_ref())?;
    storage.verify(&config).await?;
    let view = ConfigView::from_config(Some(&config));
    let path = storage.path.clone();
    let _guard = tokio::task::spawn_blocking(move || {
        config::write(&path, &config)?;
        Ok::<_, StorageError>(guard)
    })
    .await
    .map_err(|_| StorageError::internal("保存外部存储设置失败"))??;
    cloud::reload(&state).await?;
    Ok(private_json(view))
}

async fn disconnect(State(state): State<crate::web::AppState>) -> StorageResult<StatusCode> {
    let storage = &state.storage;
    let _guard = storage
        .updates
        .try_lock()
        .map_err(|_| StorageError::input("请先停止预览同步，再断开连接"))?;
    match tokio::fs::remove_file(&storage.path).await {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return Err(StorageError::internal("无法清除外部存储配置")),
    }
    *storage.token.lock().await = None;
    cloud::reload(&state).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ListQuery {
    #[serde(default = "root")]
    path: String,
    #[serde(default = "first_page")]
    page: u32,
}
fn root() -> String {
    "/".into()
}
fn first_page() -> u32 {
    1
}

struct RemoteEntry {
    name: String,
    is_dir: bool,
    size: u64,
    modified: String,
    thumbnail: String,
    etag: Option<String>,
}

impl RemoteEntry {
    fn child_path(&self, parent: &str) -> Option<String> {
        if self.name.is_empty() || self.name.contains(['/', '\\']) {
            return None;
        }
        let path = format!("{}/{}", parent.trim_end_matches('/'), self.name);
        config::normalize_path(&path)
            .ok()
            .filter(|valid| *valid == path)
    }
}

struct DirectoryPage {
    entries: Vec<RemoteEntry>,
    total: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    name: String,
    path: String,
    is_dir: bool,
    size: u64,
    modified: String,
    kind: &'static str,
}

async fn list(
    State(state): State<crate::web::AppState>,
    Query(query): Query<ListQuery>,
) -> StorageResult<Response> {
    let storage = &state.storage;
    if query.page == 0 || query.page > 1_000_000 {
        return Err(StorageError::input("页码无效"));
    }
    let _permit = storage
        .requests
        .clone()
        .acquire_owned()
        .await
        .map_err(|_| StorageError::upstream("连接已关闭"))?;
    let config = storage.configured().await?;
    let path = config::normalize_path(&query.path)?;
    const PAGE_SIZE: u32 = 60;
    let DirectoryPage { entries, total } = match config.provider {
        Provider::OpenList => {
            storage
                .openlist_page(&config, &path, query.page.into(), PAGE_SIZE.into())
                .await?
        }
        Provider::WebDav => {
            let entries = storage.webdav_directory(&config, &path, true).await?;
            let total = entries.len() as u64;
            let entries = entries
                .into_iter()
                .skip(((query.page - 1) * PAGE_SIZE) as usize)
                .take(PAGE_SIZE as usize)
                .collect();
            DirectoryPage { entries, total }
        }
    };
    let items: Vec<_> = entries
        .into_iter()
        .take(PAGE_SIZE as usize)
        .filter_map(|entry| {
            Some(Entry {
                path: entry.child_path(&path)?,
                kind: file_kind(&entry.name, entry.is_dir),
                name: entry.name,
                is_dir: entry.is_dir,
                size: entry.size,
                modified: entry.modified,
            })
        })
        .collect();
    Ok(private_json(
        json!({ "items": items, "path": path, "total": total, "page": query.page, "nextPage": (u64::from(query.page) * u64::from(PAGE_SIZE) < total).then_some(query.page + 1) }),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileQuery {
    path: String,
    #[serde(default)]
    thumbnail: bool,
    #[serde(default)]
    download: bool,
}

async fn file(
    State(state): State<crate::web::AppState>,
    Query(query): Query<FileQuery>,
    headers: HeaderMap,
) -> StorageResult<Response> {
    let storage = &state.storage;
    let config = storage.configured().await?;
    storage.proxy_file(&config, query, &headers, None).await
}

impl Storage {
    async fn proxy_file(
        &self,
        config: &Config,
        query: FileQuery,
        headers: &HeaderMap,
        expected: Option<&cloud::CloudSource>,
    ) -> StorageResult<Response> {
        let storage = self;
        let _permit = storage
            .requests
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| StorageError::upstream("连接已关闭"))?;
        let (name, upstream) = match config.provider {
            Provider::OpenList => {
                let object = storage.openlist_file(config, &query.path).await?;
                if let Some(expected) = expected {
                    expected.check_version(object.size, &object.modified, None)?;
                }
                let source = if query.thumbnail && !object.thumbnail.is_empty() {
                    &object.thumbnail
                } else {
                    &object.original
                };
                let upstream = storage.openlist_media(config, source, headers).await?;
                (object.name, upstream)
            }
            Provider::WebDav => {
                let path = config::normalize_path(&query.path)?;
                let name = path
                    .rsplit('/')
                    .next()
                    .filter(|name| !name.is_empty())
                    .ok_or_else(|| StorageError::input("请选择要打开的文件"))?;
                let upstream = storage.webdav_file(config, &path, headers).await?;
                (name.to_owned(), upstream)
            }
        };
        if let (Provider::WebDav, Some(expected)) = (&config.provider, expected) {
            expected.check_response(&upstream)?;
        }
        let status = upstream.status();
        if !status.is_success()
            && status != StatusCode::NOT_MODIFIED
            && status != StatusCode::RANGE_NOT_SATISFIABLE
        {
            return Err(StorageError::upstream(
                "外部文件暂时无法访问，请刷新目录后重试",
            ));
        }
        let mut response_headers = HeaderMap::new();
        for key in [
            header::CONTENT_LENGTH,
            header::CONTENT_RANGE,
            header::ACCEPT_RANGES,
            header::ETAG,
            header::LAST_MODIFIED,
        ] {
            if let Some(value) = upstream.headers().get(&key) {
                response_headers.insert(key, value.clone());
            }
        }
        let media_type = if query.thumbnail {
            upstream
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
                .filter(|value| {
                    matches!(
                        *value,
                        "image/jpeg" | "image/png" | "image/webp" | "image/gif" | "image/avif"
                    )
                })
                .unwrap_or(mime_type(&name))
        } else {
            mime_type(&name)
        };
        response_headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_str(media_type).expect("static media type"),
        );
        response_headers.insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("private, no-cache"),
        );
        let disposition = if query.download || media_type == "application/octet-stream" {
            "attachment"
        } else {
            "inline"
        };
        let encoded = name
            .bytes()
            .map(|byte| {
                if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
                    (byte as char).to_string()
                } else {
                    format!("%{byte:02X}")
                }
            })
            .collect::<String>();
        response_headers.insert(
            header::CONTENT_DISPOSITION,
            HeaderValue::from_str(&format!("{disposition}; filename*=UTF-8''{encoded}"))
                .map_err(|_| StorageError::upstream("外部文件名无效"))?,
        );
        Ok((
            status,
            response_headers,
            Body::from_stream(upstream.bytes_stream()),
        )
            .into_response())
    }
}

fn forward_file_headers(
    mut request: reqwest::RequestBuilder,
    headers: &HeaderMap,
) -> reqwest::RequestBuilder {
    for key in [
        header::RANGE,
        header::IF_RANGE,
        header::IF_NONE_MATCH,
        header::IF_MODIFIED_SINCE,
    ] {
        if let Some(value) = headers.get(&key) {
            request = request.header(key, value);
        }
    }
    request
}

fn file_kind(name: &str, directory: bool) -> &'static str {
    if directory {
        "folder"
    } else {
        let mime = mime_type(name);
        if mime.starts_with("image/") {
            "image"
        } else if mime.starts_with("audio/") {
            "audio"
        } else if mime.starts_with("video/")
            || crate::video::mime_type(std::path::Path::new(name)).is_some()
        {
            "video"
        } else {
            "file"
        }
    }
}

fn mime_type(name: &str) -> &'static str {
    match name
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "avif" => "image/avif",
        "bmp" => "image/bmp",
        "mp3" => "audio/mpeg",
        "ogg" => "audio/ogg",
        "wav" => "audio/wav",
        "m4a" => "audio/mp4",
        _ => crate::video::mime_type(std::path::Path::new(name))
            .unwrap_or("application/octet-stream"),
    }
}

fn private_json(value: impl Serialize) -> Response {
    ([(header::CACHE_CONTROL, "no-store")], Json(value)).into_response()
}
