use super::super::*;
use axum::http::{Method, Request};
use tower::ServiceExt;

#[test]
fn saved_openlist_configs_without_a_provider_remain_readable() {
    let password = "old-password-hash";
    let legacy = json!({
        "version": 1, "name": "Old library", "url": "https://files.example.com/",
        "rootPath": "/", "authMode": "password", "username": "reader",
        "secret": password, "directoryPassword": ""
    });
    let config: Config = serde_json::from_value(legacy).unwrap();
    assert_eq!(config.provider, Provider::OpenList);
    assert_eq!(config.secret, password);
    assert_eq!(
        ConfigView::from_config(Some(&config)).provider,
        Provider::OpenList
    );
}

#[tokio::test]
async fn webdav_connection_syncs_nested_photos_and_streams_authenticated_ranges() {
    use std::{io::Cursor, time::Duration};

    const ROOT: &str = "/dav/%E7%85%A7%E7%89%87/";
    const ALBUM: &str = "/dav/%E7%85%A7%E7%89%87/Trip%20A/";
    const PHOTO: &str = "/dav/%E7%85%A7%E7%89%87/Trip%20A/Snow%20&%20Wind%231.png";
    const XML_PHOTO: &str = "/dav/%E7%85%A7%E7%89%87/Trip%20A/Snow%20&amp;%20Wind%231.png";
    let mut image = Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(18, 12)
        .write_to(&mut image, image::ImageFormat::Png)
        .unwrap();
    let image = Arc::new(image.into_inner());
    let original = image.clone();
    let remote = Router::new().fallback(move |request: Request<Body>| {
        let image = image.clone();
        async move {
            let path = request.uri().path();
            let auth = request.headers().get(header::AUTHORIZATION);
            if path == "/public/" && auth.is_none() && request.method().as_str() == "PROPFIND" {
                return (StatusCode::MULTI_STATUS, dav_xml("/public/", "")).into_response();
            }
            if path == "/media/photo.png" && request.method() == Method::GET {
                assert!(auth.is_none());
                if request.headers().get(header::RANGE).is_some_and(|v| v == "bytes=1-3") {
                    let range = format!("bytes 1-3/{}", image.len());
                    return (StatusCode::PARTIAL_CONTENT, [(header::CONTENT_RANGE, range)], image[1..4].to_vec()).into_response();
                }
                return image.as_ref().clone().into_response();
            }
            if !auth.is_some_and(|value| value == "Basic cmVhZGVyOnBhc3M=") {
                return StatusCode::UNAUTHORIZED.into_response();
            }
            match (request.method().as_str(), path) {
                ("PROPFIND", ROOT) => {
                    let child = if request.headers()["depth"] == "1" { dav_collection(ALBUM) } else { String::new() };
                    (StatusCode::MULTI_STATUS, dav_xml(ROOT, &child)).into_response()
                }
                ("PROPFIND", ALBUM) => {
                    assert_eq!(request.headers()["depth"], "1");
                    let photo = format!("<d:response><d:href>{XML_PHOTO}</d:href><d:propstat><d:prop><d:resourcetype/><d:getcontentlength>{}</d:getcontentlength><d:getlastmodified>Thu, 26 Nov 2026 12:00:00 GMT</d:getlastmodified><d:getetag>&quot;photo&quot;</d:getetag></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>", image.len());
                    (StatusCode::MULTI_STATUS, dav_xml(ALBUM, &photo)).into_response()
                }
                ("GET", PHOTO) => (StatusCode::FOUND, [(header::LOCATION, "/media/photo.png")]).into_response(),
                _ => StatusCode::NOT_FOUND.into_response(),
            }
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, remote).await.unwrap() });

    let cache = tempfile::tempdir().unwrap();
    let state = crate::web::AppState::new(
        Arc::new(tokio::sync::RwLock::new(Arc::new(
            crate::gallery::GalleryIndex::default(),
        ))),
        crate::thumbs::ThumbnailManager::new(cache.path().to_owned()).unwrap(),
    );
    let app = router(state.clone());
    let post = |path, payload: Value| {
        app.clone().oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(path)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(payload.to_string()))
                .unwrap(),
        )
    };
    let parameters = json!({"provider":"webdav", "name":"DAV", "url":format!("{origin}/dav"),
        "rootPath":"/照片", "authMode":"password", "username":"reader", "secret":"pass"});
    let mut wrong = parameters.clone();
    wrong["secret"] = "incorrect".into();
    assert_eq!(
        post("/api/storage/test", wrong).await.unwrap().status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let public = json!({"provider":"webdav", "name":"Public", "url":format!("{origin}/public/"),
        "rootPath":"/", "authMode":"anonymous"});
    assert_eq!(
        post("/api/storage/test", public).await.unwrap().status(),
        StatusCode::OK
    );
    let configured = response_json(post("/api/storage/config", parameters).await.unwrap()).await;
    assert_eq!(configured["provider"], "webdav");
    assert_eq!(configured["hasSecret"], true);
    assert!(configured.get("secret").is_none());

    let listing = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/storage/list?path=%2FTrip%20A")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let listing = response_json(listing).await;
    assert_eq!(listing["items"][0]["name"], "Snow & Wind#1.png");
    assert_eq!(listing["items"][0]["modified"], "2026-11-26T12:00:00Z");
    assert_eq!(
        post("/api/storage/sync", Value::Null)
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let status = app
                .clone()
                .oneshot(
                    Request::builder()
                        .uri("/api/storage/status")
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            let status = response_json(status).await;
            if status["running"] == false {
                assert_eq!(status["ready"], 1, "{status}");
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    let record = state.index.read().await.images[0].clone();
    assert_eq!(record.name, "Snow & Wind#1.png");
    assert_eq!((record.width, record.height), (18, 12));
    let mut headers = HeaderMap::new();
    headers.insert(header::RANGE, HeaderValue::from_static("bytes=1-3"));
    let file = cloud::original(&state.storage, &record, &headers, true)
        .await
        .unwrap();
    assert_eq!(file.status(), StatusCode::PARTIAL_CONTENT);
    assert!(
        file.headers()[header::CONTENT_DISPOSITION]
            .to_str()
            .unwrap()
            .starts_with("attachment")
    );
    assert_eq!(
        &axum::body::to_bytes(file.into_body(), 4096).await.unwrap()[..],
        &original[1..4]
    );
    server.abort();
}

fn dav_collection(href: &str) -> String {
    format!(
        "<d:response><d:href>{href}</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>"
    )
}

fn dav_xml(href: &str, children: &str) -> String {
    format!(
        "<?xml version=\"1.0\"?><d:multistatus xmlns:d=\"DAV:\">{}{children}</d:multistatus>",
        dav_collection(href)
    )
}

async fn response_json(response: Response) -> Value {
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 4096)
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
