//! External test bundles publish a manifest last. Keep the last complete build
//! available while the next bundle is being copied or compiled.
use std::{
    collections::BTreeMap,
    convert::Infallible,
    path::{Component, Path as FilePath, PathBuf},
    pin::Pin,
    sync::{
        Arc, OnceLock, RwLock,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context as TaskContext, Poll},
    time::Duration,
};

use anyhow::{Context, Result, ensure};
use axum::{
    body::{Body, Bytes},
    extract::Path,
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{
        IntoResponse, Response, Sse,
        sse::{Event, KeepAlive},
    },
};
use futures_core::Stream;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tracing::{info, warn};

use super::super::cache::{is_not_modified, with_cache_headers};
use crate::support::{read_lock, write_lock};

static FRONTEND: OnceLock<Arc<ExternalFrontend>> = OnceLock::new();
const MANIFEST: &str = "manifest.json";

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
struct Revision {
    app: String,
    css: String,
}

#[derive(Deserialize)]
struct Manifest {
    version: u32,
    #[serde(flatten)]
    revision: Revision,
    files: BTreeMap<String, String>,
}

struct File {
    digest: String,
    bytes: Bytes,
}

struct Snapshot {
    manifest: Vec<u8>,
    revision: Revision,
    files: BTreeMap<String, File>,
    html: String,
}

struct Releases {
    current: Arc<Snapshot>,
    previous: Option<Arc<Snapshot>>,
}

pub(crate) struct ExternalFrontend {
    releases: RwLock<Releases>,
    stopped: AtomicBool,
}

impl ExternalFrontend {
    pub(crate) fn shutdown(&self) {
        self.stopped.store(true, Ordering::Relaxed);
    }

    fn current(&self) -> Arc<Snapshot> {
        Arc::clone(&read_lock(&self.releases).current)
    }

    fn reload(&self, directory: &FilePath, raw: Vec<u8>) -> Result<Option<bool>> {
        let previous = self.current();
        if raw == previous.manifest {
            return Ok(None);
        }
        let snapshot = load_snapshot(directory, raw, Some(&previous))?;
        let mut releases = write_lock(&self.releases);
        let css_only = releases.current.revision.app == snapshot.revision.app;
        let previous = std::mem::replace(&mut releases.current, Arc::new(snapshot));
        if !css_only {
            releases.previous = Some(previous);
        }
        Ok(Some(css_only))
    }
}

pub(crate) async fn start(directory: &FilePath) -> Result<Arc<ExternalFrontend>> {
    let directory = std::fs::canonicalize(directory).with_context(|| {
        format!("cannot open web directory {}; keep web beside the test executable or use --frontend-dir PATH", directory.display())
    })?;
    let root = directory.clone();
    let snapshot = tokio::task::spawn_blocking(move || {
        let manifest = std::fs::read(root.join(MANIFEST))?;
        load_snapshot(&root, manifest, None)
    })
    .await?
    .with_context(|| {
        format!(
            "invalid frontend bundle in {}; rebuild with cargo xtask frontend",
            directory.display()
        )
    })?;
    let frontend = Arc::new(ExternalFrontend {
        releases: RwLock::new(Releases {
            current: Arc::new(snapshot),
            previous: None,
        }),
        stopped: AtomicBool::new(false),
    });
    ensure!(
        FRONTEND.set(Arc::clone(&frontend)).is_ok(),
        "frontend already initialized"
    );
    info!(path = %directory.display(), "已加载外置网页，更新后自动刷新");
    tokio::spawn(watch(directory, Arc::clone(&frontend)));
    Ok(frontend)
}

fn load_snapshot(
    directory: &FilePath,
    raw: Vec<u8>,
    previous: Option<&Snapshot>,
) -> Result<Snapshot> {
    let manifest: Manifest = serde_json::from_slice(&raw)?;
    ensure!(
        manifest.version == 1,
        "unsupported frontend manifest version"
    );
    let mut files = BTreeMap::new();
    let mut app_hash = Sha256::new();
    for (name, digest) in &manifest.files {
        ensure!(
            (name == "index.html" || name.starts_with("assets/"))
                && !name.contains('\\')
                && FilePath::new(name)
                    .components()
                    .all(|part| matches!(part, Component::Normal(_))),
            "invalid frontend asset path: {name}"
        );
        ensure!(
            digest.len() == 64 && digest.bytes().all(|byte| byte.is_ascii_hexdigit()),
            "invalid asset digest"
        );
        if name != "assets/app.css" {
            app_hash.update(format!("{name}\0{digest}\n"));
        }
        let bytes = match previous
            .and_then(|snapshot| snapshot.files.get(name))
            .filter(|file| file.digest == *digest)
        {
            Some(file) => file.bytes.clone(),
            None => {
                let path = directory.join(name).canonicalize()?;
                ensure!(
                    path.starts_with(directory),
                    "asset escapes frontend directory: {name}"
                );
                let bytes = std::fs::read(path)?;
                ensure!(
                    format!("{:x}", Sha256::digest(&bytes)) == *digest,
                    "incomplete frontend update: {name}"
                );
                Bytes::from(bytes)
            }
        };
        files.insert(
            name.clone(),
            File {
                digest: digest.clone(),
                bytes,
            },
        );
    }
    for name in ["index.html", "assets/app.css", "assets/app.js"] {
        ensure!(files.contains_key(name), "missing frontend asset: {name}");
    }
    ensure!(
        manifest.revision.app == format!("{:x}", app_hash.finalize())[..16],
        "invalid frontend revision"
    );
    ensure!(
        manifest.revision.css == files["assets/app.css"].digest[..16],
        "invalid stylesheet revision"
    );
    let html = std::str::from_utf8(&files["index.html"].bytes)?.to_owned();
    for marker in [
        "__PIXHELF_AUTH__",
        "__PIXHELF_BOOTSTRAP__",
        "<!--PIXHELF_IMAGE_PRELOAD-->",
        r#"<link rel="stylesheet" crossorigin href="./assets/app.css">"#,
        "</body>",
    ] {
        ensure!(
            html.matches(marker).count() == 1,
            "invalid frontend template slot: {marker}"
        );
    }
    ensure!(
        html.find("__PIXHELF_AUTH__") < html.find("__PIXHELF_BOOTSTRAP__"),
        "invalid frontend template order"
    );
    Ok(Snapshot {
        manifest: raw,
        revision: manifest.revision,
        files,
        html,
    })
}

async fn watch(directory: PathBuf, frontend: Arc<ExternalFrontend>) {
    let mut last_error = String::new();
    while !frontend.stopped.load(Ordering::Relaxed) {
        tokio::time::sleep(Duration::from_millis(500)).await;
        let Ok(raw) = tokio::fs::read(directory.join(MANIFEST)).await else {
            continue;
        };
        if raw == frontend.current().manifest {
            continue;
        }
        let root = directory.clone();
        let updating = Arc::clone(&frontend);
        let result = tokio::task::spawn_blocking(move || updating.reload(&root, raw)).await;
        match result {
            Ok(Ok(Some(css_only))) => {
                last_error.clear();
                info!(css_only, "网页构建已更新");
            }
            Ok(Ok(None)) => {}
            result => {
                let message = match result {
                    Ok(Err(error)) => format!("{error:#}"),
                    Err(error) => error.to_string(),
                    Ok(Ok(_)) => unreachable!(),
                };
                if message != last_error {
                    warn!(%message, "网页更新尚未完整，继续使用上一版");
                    last_error = message;
                }
            }
        }
    }
}

pub(super) fn available() -> bool {
    FRONTEND.get().is_some()
}

pub(super) fn template(preload: &str) -> String {
    let snapshot = FRONTEND.get().expect("initialized frontend").current();
    let Revision { app, css } = &snapshot.revision;
    snapshot.html
        .replace(r#"<link rel="stylesheet" crossorigin href="./assets/app.css">"#,
            &format!(r#"<link rel="stylesheet" crossorigin data-pixhelf-style href="./assets/app.css?v={css}">"#))
        .replace("./assets/", &format!("/assets/{app}/"))
        .replace("<!--PIXHELF_IMAGE_PRELOAD-->", &preload.replace("/assets/external/", &format!("/assets/{app}/")))
        .replace("</body>", &format!(r#"<script defer src="/_pixhelf/dev/reload.js" data-app="{app}" data-css="{css}"></script></body>"#))
}

pub(crate) async fn asset(
    Path((version, path)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let Some(frontend) = FRONTEND.get() else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    asset_response(frontend, &version, &path, &headers)
}

fn asset_response(
    frontend: &ExternalFrontend,
    version: &str,
    path: &str,
    headers: &HeaderMap,
) -> Response {
    let snapshot = {
        let releases = read_lock(&frontend.releases);
        if version == releases.current.revision.app {
            Arc::clone(&releases.current)
        } else if let Some(previous) = releases
            .previous
            .as_ref()
            .filter(|snapshot| snapshot.revision.app == version)
        {
            Arc::clone(previous)
        } else {
            return StatusCode::NOT_FOUND.into_response();
        }
    };
    let Some(file) = snapshot.files.get(&format!("assets/{path}")) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let etag = format!("\"{}\"", file.digest);
    let mut response = if is_not_modified(headers, &etag) {
        StatusCode::NOT_MODIFIED.into_response()
    } else {
        let mut response = Response::new(Body::from(file.bytes.clone()));
        response
            .headers_mut()
            .insert(header::CONTENT_LENGTH, HeaderValue::from(file.bytes.len()));
        response
    };
    let mime = match path.rsplit('.').next().unwrap_or_default() {
        "js" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "wasm" => "application/wasm",
        "svg" => "image/svg+xml",
        "json" => "application/json",
        "png" => "image/png",
        "webp" => "image/webp",
        "jpg" | "jpeg" => "image/jpeg",
        "woff2" => "font/woff2",
        _ => "application/octet-stream",
    };
    response
        .headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
    // App revisions include every file except the stylesheet. CSS has its own
    // query revision and continues to revalidate during style-only updates.
    let cache_control = if path == "app.css" {
        "private, no-cache"
    } else {
        "public, max-age=31536000, immutable"
    };
    with_cache_headers(response, &etag, cache_control)
}

pub(crate) async fn reload_script() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        include_str!("reload.js"),
    )
}

pub(crate) async fn events() -> Response {
    let Some(frontend) = FRONTEND.get() else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let stream = ReloadEvents {
        frontend: Arc::clone(frontend),
        interval: tokio::time::interval(Duration::from_millis(500)),
        revision: None,
    };
    let mut response = Sse::new(stream)
        .keep_alive(KeepAlive::default())
        .into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
        .headers_mut()
        .insert("x-accel-buffering", HeaderValue::from_static("no"));
    response
}

struct ReloadEvents {
    frontend: Arc<ExternalFrontend>,
    interval: tokio::time::Interval,
    revision: Option<Revision>,
}

impl Stream for ReloadEvents {
    type Item = Result<Event, Infallible>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<Option<Self::Item>> {
        loop {
            if self.frontend.stopped.load(Ordering::Relaxed) {
                return Poll::Ready(None);
            }
            std::task::ready!(self.interval.poll_tick(cx));
            let revision = self.frontend.current().revision.clone();
            if self.revision.as_ref() != Some(&revision) {
                let event = Event::default()
                    .event("change")
                    .json_data(&revision)
                    .expect("serializable frontend revision");
                self.revision = Some(revision);
                return Poll::Ready(Some(Ok(event)));
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;
