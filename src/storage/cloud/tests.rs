use super::*;
use axum::{
    Router,
    body::Body,
    extract::{FromRequestParts, Request},
    http::{Method, StatusCode, header},
    response::IntoResponse,
};
use serde_json::{Value, json};
use std::{
    io::Cursor,
    sync::{
        Mutex as SyncMutex,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
    time::Duration,
};
use tower::ServiceExt;

const HEIF: &[u8] = include_bytes!("../../../frontend/scripts/fixtures/live-photo.heic");

#[derive(Clone)]
struct Upstream {
    origin: String,
    root: Arc<SyncMutex<Vec<Value>>>,
    original: Arc<Vec<u8>>,
    thumb: Arc<Vec<u8>>,
    original_reads: Arc<AtomicUsize>,
    login_reads: Arc<AtomicUsize>,
    minimum_token: Arc<AtomicUsize>,
    failed_login: Arc<AtomicBool>,
    failed_listing: Arc<AtomicBool>,
    delay_media: Arc<AtomicU64>,
    media_started: Arc<tokio::sync::Notify>,
    requests: Arc<SyncMutex<Vec<(String, HeaderMap, Value)>>>,
}

struct Server {
    upstream: Upstream,
    task: tokio::task::JoinHandle<()>,
}
impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn png(width: u32, height: u32) -> Vec<u8> {
    let mut output = Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(width, height)
        .write_to(&mut output, image::ImageFormat::Png)
        .unwrap();
    output.into_inner()
}

impl Server {
    async fn start() -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let mut root = vec![
            json!({"name":"photo.png","is_dir":false,"size":12345,"modified":"2026-11-08T12:00:00Z","thumb":format!("{origin}/media/thumb.png")}),
            json!({"name":"fallback.png","is_dir":false,"size":54321,"modified":"2026-11-07T12:00:00Z"}),
            json!({"name":"旅行","is_dir":true}),
        ];
        // Exercise a second upstream page without generating hundreds of previews.
        root.extend((0..198).map(|n| json!({"name":format!("note-{n}.txt"),"is_dir":false})));
        let upstream = Upstream {
            origin,
            root: Arc::new(SyncMutex::new(root)),
            original: Arc::new(png(96, 64)),
            thumb: Arc::new(png(48, 32)),
            original_reads: Arc::default(),
            login_reads: Arc::default(),
            minimum_token: Arc::new(AtomicUsize::new(1)),
            failed_login: Arc::default(),
            failed_listing: Arc::default(),
            delay_media: Arc::default(),
            media_started: Arc::default(),
            requests: Arc::default(),
        };
        let app = Router::new().fallback(remote).with_state(upstream.clone());
        let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self { upstream, task }
    }
}

async fn remote(State(upstream): State<Upstream>, request: Request) -> Response {
    let path = request.uri().path().to_owned();
    let headers = request.headers().clone();
    let bytes = axum::body::to_bytes(request.into_body(), 1_048_576)
        .await
        .unwrap();
    let body = serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null);
    upstream
        .requests
        .lock()
        .unwrap()
        .push((path.clone(), headers.clone(), body.clone()));
    if path.starts_with("/media/") {
        assert!(
            !headers.contains_key(header::AUTHORIZATION) && !headers.contains_key(header::COOKIE)
        );
        let delay = upstream.delay_media.load(Ordering::SeqCst);
        if delay > 0 {
            upstream.media_started.notify_one();
            tokio::time::sleep(Duration::from_millis(delay)).await;
        }
        let original = path != "/media/thumb.png";
        let bytes: &[u8] = if original {
            upstream.original_reads.fetch_add(1, Ordering::SeqCst);
            if path.ends_with(".heic") {
                HEIF
            } else {
                &upstream.original
            }
        } else {
            &upstream.thumb
        };
        let (status, payload) = if headers
            .get(header::RANGE)
            .is_some_and(|value| value == "bytes=1-3")
        {
            (StatusCode::PARTIAL_CONTENT, bytes[1..4].to_vec())
        } else {
            (StatusCode::OK, bytes.to_vec())
        };
        let mut response = (status, [(header::CONTENT_TYPE, "image/png")], payload).into_response();
        if status == StatusCode::PARTIAL_CONTENT {
            response.headers_mut().insert(
                header::CONTENT_RANGE,
                format!("bytes 1-3/{}", bytes.len()).parse().unwrap(),
            );
        }
        return response;
    }
    if path == "/openlist/api/auth/login/hash" {
        let generation = upstream.login_reads.fetch_add(1, Ordering::SeqCst) + 1;
        if upstream.failed_login.load(Ordering::SeqCst) {
            return StatusCode::BAD_GATEWAY.into_response();
        }
        assert_eq!(body["username"], "reader");
        assert_eq!(
            body["password"],
            "951226bfe293b8b76351a10ace66b274a8841a969544b60f4b32a84b285e4997"
        );
        return axum::Json(
            json!({"code":200,"data":{"token":format!("server-token-{generation}")}}),
        )
        .into_response();
    }
    let token = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    let authenticated = token == "api-token"
        || token
            .strip_prefix("server-token-")
            .and_then(|n| n.parse::<usize>().ok())
            .is_some_and(|n| n >= upstream.minimum_token.load(Ordering::SeqCst));
    if !authenticated {
        return axum::Json(json!({"code":401})).into_response();
    }
    let data = match path.as_str() {
        "/openlist/api/me" => json!({"role":2,"disabled":false}),
        "/openlist/api/fs/list" => {
            if upstream.failed_listing.load(Ordering::SeqCst) {
                return StatusCode::BAD_GATEWAY.into_response();
            }
            assert_eq!(body["password"], "directory-password");
            let values = match body["path"].as_str().unwrap() {
                "/照片" => upstream.root.lock().unwrap().clone(),
                "/照片/旅行" => vec![
                    json!({"name":"nested.png","is_dir":false,"size":222,"modified":"2026-11-06T12:00:00Z","thumb":format!("{}/media/thumb.png",upstream.origin)}),
                ],
                path => panic!("path escaped configured root: {path}"),
            };
            let size = body["per_page"].as_u64().unwrap() as usize;
            let page = body["page"].as_u64().unwrap() as usize;
            json!({"total":values.len(),"content":values.iter().skip((page-1)*size).take(size).collect::<Vec<_>>()})
        }
        "/openlist/api/fs/get" => {
            assert_eq!(body["password"], "directory-password");
            let path = body["path"].as_str().unwrap();
            assert!(path.starts_with("/照片/") && !path.contains(".."));
            json!({"name":path.rsplit('/').next().unwrap(),"is_dir":false,"raw_url":format!("{}/media/original.{}",upstream.origin,if path.ends_with(".heic") {"heic"} else {"png"})})
        }
        _ => panic!("unexpected upstream endpoint {path}"),
    };
    axum::Json(json!({"code":200,"data":data})).into_response()
}

struct Fixture {
    root: tempfile::TempDir,
    _cache: tempfile::TempDir,
    state: AppState,
    app: Router,
    server: Server,
}
impl Fixture {
    async fn new() -> Self {
        let server = Server::start().await;
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join("local.png"), png(24, 16)).unwrap();
        let cache = tempfile::tempdir().unwrap();
        let manager = crate::thumbs::ThumbnailManager::new(cache.path().to_owned()).unwrap();
        let index = crate::gallery::scan_gallery(root.path(), None).unwrap();
        manager.reconcile(&index.images);
        manager.start_workers(2);
        let state = AppState::new(Arc::new(tokio::sync::RwLock::new(Arc::new(index))), manager);
        let app =
            crate::web::test_support::router(state.clone(), crate::auth::AuthConfig::default());
        Self {
            root,
            _cache: cache,
            state,
            app,
            server,
        }
    }
    fn config(&self, mode: &str) -> Value {
        json!({"name":"云端照片","url":format!("{}/openlist",self.server.upstream.origin),"rootPath":"/照片",
            "authMode":mode,"username":"reader","secret":if mode=="password" {"remote-password"} else {"api-token"},"directoryPassword":"directory-password"})
    }
    async fn connect(&self, mode: &str) {
        let value = json_body(
            send(
                &self.app,
                Method::POST,
                "/api/storage/config",
                Some(self.config(mode)),
            )
            .await,
        )
        .await;
        assert_eq!(value["configured"], true);
        assert!(value.get("secret").is_none());
    }
    async fn sync(&self) -> Value {
        json_body(
            send(
                &self.app,
                Method::POST,
                "/api/storage/sync",
                Some(json!({})),
            )
            .await,
        )
        .await;
        self.wait().await
    }
    async fn wait(&self) -> Value {
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                let status =
                    json_body(send(&self.app, Method::GET, "/api/storage/status", None).await)
                        .await;
                if status["running"] == false {
                    break status;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("cloud sync did not finish")
    }
}

async fn send(app: &Router, method: Method, path: &str, body: Option<Value>) -> Response {
    let mut request = Request::builder()
        .method(method)
        .uri(path)
        .header(header::HOST, "localhost")
        .header("x-pixhelf-origin", "http://localhost")
        .header(header::ORIGIN, "http://localhost");
    let body = if let Some(body) = body {
        request = request.header(header::CONTENT_TYPE, "application/json");
        Body::from(body.to_string())
    } else {
        Body::empty()
    };
    app.clone()
        .oneshot(request.body(body).unwrap())
        .await
        .unwrap()
}
async fn json_body(response: Response) -> Value {
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 4 * 1024 * 1024)
        .await
        .unwrap();
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    serde_json::from_slice(&bytes).unwrap()
}

#[tokio::test]
async fn cloud_sync_caches_previews_and_gallery_reads_stay_offline() {
    for mode in ["password", "token"] {
        let fixture = Fixture::new().await;
        fixture.connect(mode).await;
        let status = fixture.sync().await;
        assert_eq!(status["cached"], 3);
        assert_eq!(status["failed"], 0);
        assert_eq!(
            fixture
                .server
                .upstream
                .original_reads
                .load(Ordering::SeqCst),
            1,
            "only the image without a thumbnail may fetch its original"
        );
        let index = fixture.state.index.read().await.clone();
        assert_eq!(index.images.len(), 4);
        let cloud = index
            .images
            .iter()
            .find(|image| image.name == "photo.png")
            .unwrap();
        assert!(cloud.path.starts_with(directory(&fixture.state.storage)));
        assert!(
            fixture
                .server
                .upstream
                .requests
                .lock()
                .unwrap()
                .iter()
                .any(|(_, _, body)| body["per_page"] == 200 && body["page"] == 2)
        );
        let requests = fixture.server.upstream.requests.lock().unwrap().len();
        for path in [
            "/api/gallery".into(),
            "/api/timeline".into(),
            "/api/images".into(),
            format!("/api/images/{}", cloud.id),
            format!("/api/images/{}/preview", cloud.id),
            format!("/api/images/{}/thumbnail", cloud.id),
            format!("/api/images/{}/details", cloud.id),
        ] {
            assert_eq!(
                send(&fixture.app, Method::GET, &path, None).await.status(),
                StatusCode::OK,
                "{path}"
            );
        }
        assert_eq!(
            fixture.server.upstream.requests.lock().unwrap().len(),
            requests,
            "browsing must use only local previews"
        );
        let view = json_body(
            send(
                &fixture.app,
                Method::GET,
                &format!("/api/images/{}", cloud.id),
                None,
            )
            .await,
        )
        .await;
        assert_eq!(view["cloud"], true);
        assert_eq!(view["originalSize"], 12345);
        assert_eq!(
            fs::read_dir(directory(&fixture.state.storage).join("temporary"))
                .unwrap()
                .count(),
            0,
            "temporary originals must be deleted after preview generation"
        );
        let mut rescanned =
            crate::gallery::scan_gallery(fixture.root.path(), Some(&index)).unwrap();
        assert_eq!(
            rescanned.images.len(),
            4,
            "local rescans must retain cloud images"
        );
        rescanned.replace_cloud(records(&fixture.state.storage).unwrap());
        assert_eq!(
            rescanned.images.len(),
            4,
            "restart must load previews without contacting OpenList"
        );
    }
}

#[tokio::test]
async fn legacy_previews_remain_available_and_upgrade_only_when_syncing() {
    let fixture = Fixture::new().await;
    fixture.connect("token").await;
    fixture.sync().await;
    let path = directory(&fixture.state.storage);
    let mut manifest = read_manifest(&path).unwrap();
    let mut previous_ids = Vec::new();
    for entry in &mut manifest.entries {
        let id = entry_id(
            &manifest.connection,
            &entry.path,
            entry.size,
            &entry.modified,
            1,
        );
        fs::rename(preview_path(&path, &entry.id), preview_path(&path, &id)).unwrap();
        entry.id = id.clone();
        previous_ids.push(id);
    }
    // Old manifests have no profile field; keep their cache IDs valid on startup.
    let mut value = serde_json::to_value(&manifest).unwrap();
    for entry in value["entries"].as_array_mut().unwrap() {
        entry.as_object_mut().unwrap().remove("previewVersion");
    }
    fs::write(path.join("library.json"), value.to_string()).unwrap();
    let reads = fixture
        .server
        .upstream
        .original_reads
        .load(Ordering::SeqCst);
    reload(&fixture.state).await.unwrap();
    for id in &previous_ids {
        assert_eq!(
            send(
                &fixture.app,
                Method::GET,
                &format!("/api/images/{id}/preview"),
                None
            )
            .await
            .status(),
            StatusCode::OK
        );
    }
    assert_eq!(
        fixture
            .server
            .upstream
            .original_reads
            .load(Ordering::SeqCst),
        reads
    );
    assert_eq!(fixture.sync().await["cached"], 3);
    let updated = read_manifest(&path).unwrap();
    assert!(
        updated
            .entries
            .iter()
            .all(|entry| entry.preview_version == PREVIEW_VERSION
                && !previous_ids.contains(&entry.id))
    );
    assert!(
        previous_ids
            .iter()
            .all(|id| !preview_path(&path, id).exists())
    );
    assert_eq!(
        fixture
            .server
            .upstream
            .original_reads
            .load(Ordering::SeqCst),
        reads + 1
    );
    fixture.sync().await;
    assert_eq!(
        fixture
            .server
            .upstream
            .original_reads
            .load(Ordering::SeqCst),
        reads + 1,
        "upgraded previews must be reused by subsequent syncs"
    );
}

#[tokio::test]
async fn original_requests_and_archives_deliver_cloud_bytes_and_keep_preview_files() {
    let fixture = Fixture::new().await;
    fixture.connect("token").await;
    fixture.sync().await;
    let index = fixture.state.index.read().await.clone();
    let cloud = index
        .images
        .iter()
        .find(|image| image.name == "photo.png")
        .unwrap();
    let preview = fs::read(&cloud.path).unwrap();
    let request = Request::builder()
        .uri(format!("/api/images/{}.png?download=true", cloud.id))
        .header(header::RANGE, "bytes=1-3")
        .header(header::COOKIE, "session=private")
        .body(Body::empty())
        .unwrap();
    let response = fixture.app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT);
    assert!(
        response.headers()[header::CONTENT_DISPOSITION]
            .to_str()
            .unwrap()
            .starts_with("attachment;")
    );
    assert_eq!(
        axum::body::to_bytes(response.into_body(), 4096)
            .await
            .unwrap()
            .as_ref(),
        &fixture.server.upstream.original[1..4]
    );
    let local = index
        .images
        .iter()
        .find(|image| image.cloud.is_none())
        .unwrap();
    let local_bytes = fs::read(&local.path).unwrap();
    for (selection, count, has_local) in [
        (json!({"ids":[cloud.id],"kind":"images"}), 1, false),
        (json!({"ids":[cloud.id,local.id],"kind":"images"}), 2, true),
        (json!({"ids":[cloud.album],"kind":"albums"}), 3, false),
    ] {
        let result = json_body(
            send(
                &fixture.app,
                Method::POST,
                "/api/management/downloads",
                Some(selection),
            )
            .await,
        )
        .await;
        let response = send(
            &fixture.app,
            Method::GET,
            result["url"].as_str().unwrap(),
            None,
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(response.into_body(), 1_048_576)
            .await
            .unwrap();
        let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        assert_eq!(archive.len(), count);
        for i in 0..archive.len() {
            let mut file = archive.by_index(i).unwrap();
            let expected = if has_local && file.name().unwrap().as_ref() == local.relative_path {
                &local_bytes
            } else {
                fixture.server.upstream.original.as_ref()
            };
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes).unwrap();
            assert_eq!(
                &bytes, expected,
                "archives must contain originals, never cached previews"
            );
        }
    }
    let result = json_body(
        send(
            &fixture.app,
            Method::POST,
            "/api/management/batch",
            Some(json!({"ids":[local.id],"action":"move","destination":cloud.album})),
        )
        .await,
    )
    .await;
    assert_eq!(result["results"][0]["ok"], false);
    assert!(
        result["results"][0]["error"]
            .as_str()
            .unwrap()
            .contains("外部存储")
    );
    assert!(local.path.exists());
    assert_eq!(fs::read(&cloud.path).unwrap(), preview);
    let result = json_body(
        send(
            &fixture.app,
            Method::POST,
            "/api/management/batch",
            Some(json!({"ids":[cloud.id],"action":"trash"})),
        )
        .await,
    )
    .await;
    assert_eq!(result["results"][0]["ok"], false);
    assert!(cloud.path.exists());
    let result = json_body(
        send(
            &fixture.app,
            Method::POST,
            "/api/management/batch",
            Some(json!({"ids":[cloud.id],"action":"favorite","favorite":true})),
        )
        .await,
    )
    .await;
    assert_eq!(result["results"][0]["ok"], true);
}

#[tokio::test]
async fn incomplete_and_cancelled_syncs_preserve_the_published_library() {
    let fixture = Fixture::new().await;
    fixture.connect("password").await;
    fixture.sync().await;
    let manifest = fs::read(directory(&fixture.state.storage).join("library.json")).unwrap();
    fixture
        .server
        .upstream
        .failed_listing
        .store(true, Ordering::SeqCst);
    let status = fixture.sync().await;
    assert!(status["error"].is_string());
    assert_eq!(status["cached"], 3);
    assert_eq!(
        fs::read(directory(&fixture.state.storage).join("library.json")).unwrap(),
        manifest
    );
    fixture
        .server
        .upstream
        .failed_listing
        .store(false, Ordering::SeqCst);
    fixture.server.upstream.root.lock().unwrap()[0]["modified"] = "2026-11-09T12:00:00Z".into();
    fixture
        .server
        .upstream
        .delay_media
        .store(500, Ordering::SeqCst);
    json_body(
        send(
            &fixture.app,
            Method::POST,
            "/api/storage/sync",
            Some(json!({})),
        )
        .await,
    )
    .await;
    tokio::time::timeout(
        Duration::from_secs(3),
        fixture.server.upstream.media_started.notified(),
    )
    .await
    .unwrap();
    json_body(
        send(
            &fixture.app,
            Method::POST,
            "/api/storage/sync/cancel",
            Some(json!({})),
        )
        .await,
    )
    .await;
    let status = fixture.wait().await;
    assert_eq!(status["cached"], 3);
    assert_eq!(
        fs::read(directory(&fixture.state.storage).join("library.json")).unwrap(),
        manifest
    );
}

#[tokio::test]
async fn successful_sync_reuses_cached_previews_and_removes_only_deleted_cloud_entries() {
    let fixture = Fixture::new().await;
    fixture.connect("token").await;
    fixture.sync().await;
    let requests = fixture
        .server
        .upstream
        .original_reads
        .load(Ordering::SeqCst);
    fixture
        .server
        .upstream
        .root
        .lock()
        .unwrap()
        .retain(|entry| entry["name"] != "photo.png");
    let status = fixture.sync().await;
    assert_eq!(status["cached"], 2);
    assert_eq!(
        fixture
            .server
            .upstream
            .original_reads
            .load(Ordering::SeqCst),
        requests
    );
    assert!(
        fixture
            .state
            .index
            .read()
            .await
            .images
            .iter()
            .any(|image| image.name == "local.png")
    );
    assert_eq!(
        send(&fixture.app, Method::POST, "/api/storage/disconnect", None)
            .await
            .status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(fixture.state.index.read().await.images.len(), 1);
    assert!(
        directory(&fixture.state.storage)
            .join("library.json")
            .exists(),
        "disconnect keeps the preview cache"
    );
}

#[tokio::test]
async fn temporary_login_failure_recovers_immediately_and_expired_tokens_refresh_once() {
    let fixture = Fixture::new().await;
    let config: config::ConfigInput = serde_json::from_value(fixture.config("password")).unwrap();
    let config = config.resolve(None).unwrap();
    let upstream = &fixture.server.upstream;
    upstream.failed_login.store(true, Ordering::SeqCst);
    assert_eq!(
        fixture
            .state
            .storage
            .api(&config, "me", None)
            .await
            .unwrap_err()
            .status,
        StatusCode::BAD_GATEWAY
    );
    upstream.failed_login.store(false, Ordering::SeqCst);
    assert_eq!(
        fixture
            .state
            .storage
            .api(&config, "me", None)
            .await
            .unwrap()["role"],
        2
    );
    upstream.minimum_token.store(3, Ordering::SeqCst);
    let (a, b) = tokio::join!(
        fixture.state.storage.api(&config, "me", None),
        fixture.state.storage.api(&config, "me", None)
    );
    assert_eq!(a.unwrap()["role"], 2);
    assert_eq!(b.unwrap()["role"], 2);
    assert_eq!(
        upstream.login_reads.load(Ordering::SeqCst),
        3,
        "concurrent expired requests share one refresh"
    );
}

#[tokio::test]
async fn cloud_heif_originals_decode_on_request_and_temporary_originals_are_removed() {
    let fixture = Fixture::new().await;
    *fixture.server.upstream.root.lock().unwrap() = vec![json!({
        "name":"original.heic", "is_dir":false, "size":HEIF.len(), "modified":"2026-11-08T12:00:00Z"
    })];
    fixture.connect("token").await;
    assert_eq!(fixture.sync().await["cached"], 1);
    let index = fixture.state.index.read().await.clone();
    let cloud = index
        .images
        .iter()
        .find(|image| image.cloud.is_some())
        .unwrap();
    assert_eq!((cloud.width, cloud.height), (120, 90));
    let view = json_body(
        send(
            &fixture.app,
            Method::GET,
            &format!("/api/images/{}", cloud.id),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(view["display"], format!("/api/images/{}/display", cloud.id));
    let response = send(
        &fixture.app,
        Method::GET,
        view["display"].as_str().unwrap(),
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CONTENT_TYPE], "image/jpeg");
    let bytes = axum::body::to_bytes(response.into_body(), 1_048_576)
        .await
        .unwrap();
    let displayed = image::load_from_memory(&bytes).unwrap();
    assert_eq!((displayed.width(), displayed.height()), (120, 90));
    let response = send(
        &fixture.app,
        Method::GET,
        &format!("/api/images/{}/original?download=true", cloud.id),
        None,
    )
    .await;
    let bytes = axum::body::to_bytes(response.into_body(), 1_048_576)
        .await
        .unwrap();
    assert_eq!(
        bytes.as_ref(),
        HEIF,
        "downloads preserve the original HEIF bytes"
    );
    let temporary = directory(&fixture.state.storage).join("temporary");
    assert_eq!(fs::read_dir(&temporary).unwrap().count(), 0);
    fs::write(temporary.join("abandoned-original.heic"), HEIF).unwrap();
    cleanup_startup(&fixture.state.storage).unwrap();
    assert!(
        !temporary.exists(),
        "startup removes temporary originals left by a stopped process"
    );
    assert!(cloud.path.exists());
}

#[tokio::test]
async fn cloud_previews_follow_album_sharing_and_reuse_the_same_storage_session() {
    use crate::{auth::AuthView, management::sharing::ReadState};
    let fixture = Fixture::new().await;
    fixture.connect("password").await;
    fixture.sync().await;
    let requests = fixture.server.upstream.requests.lock().unwrap().len();
    let mut parts = Request::builder()
        .extension(AuthView {
            enabled: true,
            guest: true,
            ..AuthView::default()
        })
        .body(Body::empty())
        .unwrap()
        .into_parts()
        .0;
    let ReadState(public) = ReadState::from_request_parts(&mut parts, &fixture.state)
        .await
        .unwrap();
    let cloud = public
        .index
        .read()
        .await
        .images
        .iter()
        .find(|image| image.name == "photo.png")
        .cloned()
        .unwrap();
    assert!(Arc::ptr_eq(&public.storage, &fixture.state.storage));
    assert_eq!(public.index.read().await.images.len(), 4);
    let response = send(
        &fixture.app,
        Method::POST,
        "/api/management/sharing",
        Some(json!({"path":cloud.album,"shared":false})),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let ReadState(private) = ReadState::from_request_parts(&mut parts, &fixture.state)
        .await
        .unwrap();
    assert!(private.index.read().await.image(&cloud.id).is_none());
    assert!(fixture.state.index.read().await.image(&cloud.id).is_some());
    assert_eq!(
        fixture.server.upstream.requests.lock().unwrap().len(),
        requests,
        "sharing and guest preview lookup must not read cloud originals"
    );
}
