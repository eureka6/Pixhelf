use super::{empty_router, request};
use crate::web::test_support::asset_version;
use axum::{
    body::{Body, to_bytes},
    http::{Method, Request, StatusCode, header},
};
use serde_json::Value;
use tower::ServiceExt;

#[cfg(not(feature = "external-frontend"))]
#[tokio::test]
async fn embedded_assets_serve_precompressed_bytes_with_variant_validators() {
    use std::io::Read;
    let version = asset_version();
    let path = format!("/assets/{version}/app.js");
    let compressed = empty_router()
        .oneshot(
            Request::builder()
                .uri(&path)
                .header(header::ACCEPT_ENCODING, "br")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(compressed.status(), StatusCode::OK);
    assert_eq!(compressed.headers()[header::CONTENT_ENCODING], "br");
    assert!(
        compressed
            .headers()
            .get_all(header::VARY)
            .iter()
            .any(|value| value.to_str().unwrap().contains("Accept-Encoding"))
    );
    let etag = compressed.headers()[header::ETAG].clone();
    let length = compressed.headers()[header::CONTENT_LENGTH].clone();
    let bytes = axum::body::to_bytes(compressed.into_body(), usize::MAX)
        .await
        .unwrap();
    assert_eq!(
        length.to_str().unwrap().parse::<usize>().unwrap(),
        bytes.len()
    );
    let mut decoded = Vec::new();
    brotli::Decompressor::new(bytes.as_ref(), 8192)
        .read_to_end(&mut decoded)
        .unwrap();
    let plain = request(&path).await;
    assert_ne!(plain.headers()[header::ETAG], etag);
    assert_eq!(
        axum::body::to_bytes(plain.into_body(), usize::MAX)
            .await
            .unwrap()
            .as_ref(),
        decoded
    );
    let cached = empty_router()
        .oneshot(
            Request::builder()
                .uri(&path)
                .header(header::ACCEPT_ENCODING, "br")
                .header(header::IF_NONE_MATCH, &etag)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(cached.status(), StatusCode::NOT_MODIFIED);
    assert_eq!(cached.headers()[header::ETAG], etag);
    let head = empty_router()
        .oneshot(
            Request::builder()
                .method(Method::HEAD)
                .uri(&path)
                .header(header::ACCEPT_ENCODING, "br")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(head.headers()[header::CONTENT_LENGTH], length);
    assert!(
        axum::body::to_bytes(head.into_body(), usize::MAX)
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn assets_enforce_versions_and_cache_policy() {
    let version = asset_version();
    let path = format!("/assets/{version}/app.js");
    let response = request(&path).await;
    assert_eq!(response.status(), StatusCode::OK);
    let cache_control = "public, max-age=31536000, immutable";
    assert_eq!(response.headers()[header::CACHE_CONTROL], cache_control);
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "text/javascript; charset=utf-8"
    );
    let etag = response.headers()[header::ETAG].clone();
    let length = response.headers()[header::CONTENT_LENGTH].clone();
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    assert!(!bytes.is_empty());
    assert_eq!(
        length.to_str().unwrap().parse::<usize>().unwrap(),
        bytes.len()
    );
    for validator in [
        etag.to_str().unwrap().to_owned(),
        format!("\"stale\", W/{}", etag.to_str().unwrap()),
    ] {
        let cached = empty_router()
            .oneshot(
                Request::builder()
                    .uri(&path)
                    .header(header::IF_NONE_MATCH, validator)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(cached.status(), StatusCode::NOT_MODIFIED);
        assert_eq!(cached.headers()[header::ETAG], etag);
        assert_eq!(cached.headers()[header::CACHE_CONTROL], cache_control);
        assert!(to_bytes(cached.into_body(), 1024).await.unwrap().is_empty());
    }
    let head = empty_router()
        .oneshot(
            Request::builder()
                .method(Method::HEAD)
                .uri(&path)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(head.status(), StatusCode::OK);
    assert_eq!(head.headers()[header::CONTENT_LENGTH], length);
    assert_eq!(head.headers()[header::ETAG], etag);
    assert!(to_bytes(head.into_body(), 1024).await.unwrap().is_empty());
    assert_eq!(
        request("/assets/stale/app.js").await.status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        request(&format!("/assets/{version}/missing.js"))
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
}

#[cfg(not(feature = "external-frontend"))]
#[tokio::test]
async fn libmedia_assets_are_embedded_and_versioned() {
    let version = asset_version();
    for (path, mime) in [
        ("libmedia/avplayer.js", "text/javascript; charset=utf-8"),
        ("libmedia/wasm/decode/h264-simd.wasm", "application/wasm"),
    ] {
        let uri = format!("/assets/{version}/{path}");
        let response = request(&uri).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[header::CONTENT_TYPE], mime);
        let etag = response.headers()[header::ETAG].clone();
        let body = axum::body::to_bytes(response.into_body(), 4 * 1024 * 1024)
            .await
            .unwrap();
        let original = std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("frontend/dist/assets")
                .join(path),
        )
        .unwrap();
        assert_eq!(body.as_ref(), original);
        if path.ends_with(".wasm") {
            assert!(body.starts_with(b"\0asm"));
        }
        let compressed = empty_router()
            .oneshot(
                Request::builder()
                    .uri(&uri)
                    .header(header::ACCEPT_ENCODING, "br")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(compressed.headers()[header::CONTENT_ENCODING], "br");
        assert_eq!(compressed.headers()[header::CONTENT_TYPE], mime);
        let encoded = axum::body::to_bytes(compressed.into_body(), 4 * 1024 * 1024)
            .await
            .unwrap();
        let mut decoded = Vec::new();
        brotli::BrotliDecompress(&mut encoded.as_ref(), &mut decoded).unwrap();
        assert_eq!(decoded, original);
        let cached = empty_router()
            .oneshot(
                Request::builder()
                    .uri(&uri)
                    .header(header::IF_NONE_MATCH, etag)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(cached.status(), StatusCode::NOT_MODIFIED);
        assert_eq!(
            request(&format!("/assets/stale/{path}")).await.status(),
            StatusCode::NOT_FOUND
        );
    }
    assert_eq!(
        request(&format!("/assets/{version}/missing.wasm"))
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn frontend_embeds_bootstrap_and_versioned_assets() {
    let version = asset_version();
    let response = request("/").await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let html = std::str::from_utf8(&body).unwrap();
    assert!(html.contains(&format!("/assets/{version}/app.js")));
    #[cfg(not(feature = "external-frontend"))]
    {
        assert!(html.contains("<style>:root"));
        assert!(!html.contains(&format!("/assets/{version}/app.css")));
        assert!(!html.contains("/_pixhelf/dev/reload.js"));
    }
    #[cfg(feature = "external-frontend")]
    {
        assert!(html.contains("data-pixhelf-style"));
        assert!(html.contains(&format!("/assets/{version}/app.css?v=")));
        assert!(html.contains("/_pixhelf/dev/reload.js"));
        assert!(!html.contains("/assets/external/"));
    }
    let bootstrap = script_json(html, "pixhelf-bootstrap");
    assert_eq!(bootstrap["summary"]["total"], 0);
    assert_eq!(bootstrap["images"]["items"], serde_json::json!([]));
    let authentication = script_json(html, "pixhelf-auth");
    assert_eq!(authentication["enabled"], false);
    assert!(!html.contains("__PIXHELF_BOOTSTRAP__"));
    assert!(!html.contains("__PIXHELF_AUTH__"));
}

fn script_json(html: &str, id: &str) -> Value {
    let (_, script) = html
        .split_once(&format!(r#"<script id="{id}""#))
        .expect("JSON script");
    let (_, content) = script.split_once('>').unwrap();
    let (json, _) = content.split_once("</script>").unwrap();
    serde_json::from_str(json).expect("valid JSON in document")
}

#[tokio::test]
async fn first_screen_rejects_invalid_dimensions_and_stale_gallery() {
    for width in ["0", "-1", "NaN", "inf", "10001"] {
        let response = request(&format!(
            "/api/gallery/first-screen?width={width}&revision=stale"
        ))
        .await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{width}");
    }
    let response = request("/api/gallery/first-screen?width=390&revision=stale").await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    for gap in ["-1", "NaN", "inf", "33"] {
        let response = request(&format!(
            "/api/gallery/first-screen?width=390&gap={gap}&revision=stale"
        ))
        .await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "gap={gap}");
    }
}

#[tokio::test]
async fn document_head_and_conditional_requests_follow_the_frontend_mode() {
    let response = request("/").await;
    let etag = response.headers()[header::ETAG].clone();
    let cache_control = if cfg!(feature = "external-frontend") {
        "no-store"
    } else {
        "private, no-cache"
    };
    assert_eq!(response.headers()[header::CACHE_CONTROL], cache_control);
    for method in [Method::GET, Method::HEAD] {
        let response = empty_router()
            .oneshot(
                Request::builder()
                    .method(method.clone())
                    .uri("/")
                    .header(header::IF_NONE_MATCH, &etag)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let expected = if cfg!(feature = "external-frontend") {
            StatusCode::OK
        } else {
            StatusCode::NOT_MODIFIED
        };
        assert_eq!(response.status(), expected, "{method}");
        assert_eq!(response.headers()[header::CACHE_CONTROL], cache_control);
        let body = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
        assert_eq!(
            body.is_empty(),
            method == Method::HEAD || expected == StatusCode::NOT_MODIFIED
        );
    }
}
