//! Frontend assets, initial gallery data and authentication documents.
mod first_screen;
pub(super) use first_screen::first_screen;

use super::{
    cache::{is_not_modified, not_modified, with_cache_headers},
    listing::summary_from_index,
    models::ImageRequest,
    pagination::image_page,
};
use crate::{assets, auth::AuthView, management::sharing::ReadState, thumbs::ThumbnailStatus};
use axum::{
    body::Body,
    extract::{Path, Request},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use std::sync::OnceLock;
use tracing::error;

const INDEX_HTML: &str = include_str!(concat!(env!("OUT_DIR"), "/frontend/index.html"));
const APP_CSS: &str = include_str!(concat!(env!("OUT_DIR"), "/frontend/assets/app.css"));
const ASSET_VERSION: &str = env!("PIXHELF_ASSET_VERSION");

use crate::protocol::BootstrapData as BootstrapResponse;

pub(super) async fn frontend_asset(
    Path((version, path)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    if version != ASSET_VERSION {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Some(asset) = assets::find(&path) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let compressed = asset.brotli.filter(|_| accepts_brotli(&headers));
    let encoding = if compressed.is_some() { "-br" } else { "" };
    let etag = format!("\"asset-{path}-{ASSET_VERSION}{encoding}\"");
    let content = if is_not_modified(&headers, &etag) {
        None
    } else if let Some(bytes) = compressed {
        Some(axum::body::Bytes::from_static(bytes))
    } else {
        Some(match asset.read().await {
            Ok(content) => content,
            Err(error) => {
                error!(%path, %error, "无法读取内置前端资源");
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            }
        })
    };
    let content_type = if path.ends_with(".js") {
        "text/javascript; charset=utf-8"
    } else if path.ends_with(".css") {
        "text/css; charset=utf-8"
    } else if path.ends_with(".wasm") {
        "application/wasm"
    } else if path.ends_with(".svg") {
        "image/svg+xml"
    } else {
        "text/plain; charset=utf-8"
    };
    let mut response = if let Some(content) = content {
        let mut response = Response::new(Body::from(content.clone()));
        response
            .headers_mut()
            .insert(header::CONTENT_LENGTH, HeaderValue::from(content.len()));
        response
    } else {
        StatusCode::NOT_MODIFIED.into_response()
    };
    response
        .headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    response
        .headers_mut()
        .append(header::VARY, HeaderValue::from_static("Accept-Encoding"));
    if compressed.is_some() {
        response
            .headers_mut()
            .insert(header::CONTENT_ENCODING, HeaderValue::from_static("br"));
    }
    with_cache_headers(response, &etag, "public, max-age=31536000, immutable")
}

fn accepts_brotli(headers: &HeaderMap) -> bool {
    let mut wildcard = false;
    for value in headers.get_all(header::ACCEPT_ENCODING) {
        let Ok(value) = value.to_str() else { continue };
        for entry in value.split(',') {
            let mut parts = entry.split(';');
            let coding = parts.next().unwrap_or_default().trim();
            let quality = parts
                .find_map(|part| {
                    let (key, value) = part.trim().split_once('=')?;
                    key.trim()
                        .eq_ignore_ascii_case("q")
                        .then(|| value.trim().parse::<f32>().unwrap_or(0.0))
                })
                .unwrap_or(1.0);
            let allowed = quality > 0.0 && quality <= 1.0;
            if coding.eq_ignore_ascii_case("br") {
                return allowed;
            }
            if coding == "*" {
                wildcard = allowed;
            }
        }
    }
    wildcard
}

fn gallery_asset_preloads() -> &'static str {
    static PRELOADS: OnceLock<String> = OnceLock::new();
    PRELOADS.get_or_init(|| format!(
        r#"<link rel="modulepreload" crossorigin href="/assets/{ASSET_VERSION}/app.js" />"#,
    ))
}

pub(super) async fn frontend(ReadState(state): ReadState, request: Request) -> Response {
    if request.uri().path() != "/" {
        return StatusCode::NOT_FOUND.into_response();
    }
    if request.method() != Method::GET && request.method() != Method::HEAD {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    let authentication = request
        .extensions()
        .get::<AuthView>()
        .cloned()
        .unwrap_or_default();
    let index = state.index.read().await;
    let status = if index.initializing {
        ThumbnailStatus::pending()
    } else {
        state.thumbnails.status()
    };
    let etag = format!(
        "\"index-{ASSET_VERSION}-{}-{}-{}\"",
        index.revision, status.ready, status.failed
    );
    if !authentication.enabled && is_not_modified(request.headers(), &etag) {
        return not_modified(&etag, "private, no-cache");
    }
    let summary = summary_from_index(&index);
    let images = image_page(
        &index,
        &ImageRequest {
            sort: super::models::ImageSort::Timeline,
            ..ImageRequest::default()
        },
    );

    let mut preload = String::new();
    if !index.initializing {
        preload.push_str(gallery_asset_preloads());
    }
    // Download the first rows alongside the runtime, before the gallery mounts.
    for image in images.items.iter().take(8) {
        let url = format!("/api/images/{}/thumbnail", image.id);
        preload.push_str(&format!(
            r#"<link rel="preload" as="image" href="{url}" fetchpriority="high" />"#
        ));
    }
    let bootstrap = BootstrapResponse {
        summary,
        status,
        images,
    };
    let bootstrap_json = match serde_json::to_string(&bootstrap) {
        Ok(json) => escape_script_json(json),
        Err(error) => {
            error!(%error, "无法生成页面初始数据");
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
    };
    let html = frontend_document(&bootstrap_json, &authentication, &preload);
    drop(index);

    let body = if request.method() == Method::HEAD {
        Body::empty()
    } else {
        Body::from(html)
    };
    let mut response = Response::new(body);
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    with_cache_headers(response, &etag, "private, no-cache")
}

pub(crate) fn authentication_html(authentication: &AuthView) -> Response {
    // Keep login independent of a potentially large browser cache purge. Protected
    // media revalidates authentication, and explicit logout still clears caches.
    let title = if authentication.setup_required {
        "<title>欢迎使用 · Pixhelf</title>"
    } else {
        "<title>登录 · Pixhelf</title>"
    };
    let html =
        frontend_document("null", authentication, "").replace("<title>Pixhelf</title>", title);
    (
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        html,
    )
        .into_response()
}

fn frontend_document(bootstrap_json: &str, authentication: &AuthView, preload: &str) -> String {
    let authentication = escape_script_json(
        serde_json::to_string(authentication).expect("serializable authentication view"),
    );
    static TEMPLATE: OnceLock<String> = OnceLock::new();
    let template = TEMPLATE
        .get_or_init(|| {
            INDEX_HTML
                .replace(
                    r#"<link rel="stylesheet" crossorigin href="./assets/app.css">"#,
                    &format!("<style>{APP_CSS}</style>"),
                )
                .replace("./assets/", &format!("/assets/{ASSET_VERSION}/"))
        })
        .replace("<!--PIXHELF_IMAGE_PRELOAD-->", preload);
    // Substitute each template slot once without interpreting markers inside usernames or filenames.
    let (before_auth, remainder) = template
        .split_once("__PIXHELF_AUTH__")
        .expect("authentication template slot");
    let (between, after_bootstrap) = remainder
        .split_once("__PIXHELF_BOOTSTRAP__")
        .expect("gallery template slot");
    format!("{before_auth}{authentication}{between}{bootstrap_json}{after_bootstrap}")
}

fn escape_script_json(json: String) -> String {
    json.replace('&', "\\u0026")
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
}
