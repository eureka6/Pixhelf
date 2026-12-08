use super::*;
use std::{fs, future::poll_fn};

struct Bundle {
    _directory: tempfile::TempDir,
    root: PathBuf,
    files: BTreeMap<String, Vec<u8>>,
}

impl Bundle {
    fn new() -> Self {
        let files: [(&str, &[u8]); 7] = [
            ("index.html", include_bytes!("fixture.html")),
            ("assets/app.css", b":root { color: black; }"),
            (
                "assets/app.js",
                b"import init from './GalleryApp.js'; init();",
            ),
            ("assets/GalleryApp.js", b"export default function init() {}"),
            ("assets/libmedia/fixture.wasm", b"\0asm\x01\0\0\0"),
            ("assets/bridge/firstScreen.js", b"// early photos"),
            (
                "assets/pixhelf-mark.svg",
                b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>",
            ),
        ];
        let directory = tempfile::tempdir().unwrap();
        let bundle = Self {
            root: directory.path().canonicalize().unwrap(),
            _directory: directory,
            files: files
                .into_iter()
                .map(|(name, data)| (name.into(), data.to_vec()))
                .collect(),
        };
        bundle.publish();
        bundle
    }

    fn path(&self) -> &FilePath {
        &self.root
    }

    fn manifest(&self) -> serde_json::Value {
        let files: BTreeMap<_, _> = self
            .files
            .iter()
            .map(|(name, bytes)| (name.clone(), format!("{:x}", Sha256::digest(bytes))))
            .collect();
        let mut app = Sha256::new();
        for (name, digest) in &files {
            if name != "assets/app.css" {
                app.update(format!("{name}\0{digest}\n"));
            }
        }
        serde_json::json!({
            "version": 1,
            "app": &format!("{:x}", app.finalize())[..16],
            "css": &files["assets/app.css"][..16],
            "files": files,
        })
    }

    fn publish(&self) -> Vec<u8> {
        for (name, bytes) in &self.files {
            let path = self.path().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, bytes).unwrap();
        }
        let raw = serde_json::to_vec(&self.manifest()).unwrap();
        let staging = self.path().join("manifest.next");
        fs::write(&staging, &raw).unwrap();
        fs::rename(staging, self.path().join(MANIFEST)).unwrap();
        raw
    }

    fn frontend(&self) -> Arc<ExternalFrontend> {
        let snapshot = load_snapshot(
            self.path(),
            fs::read(self.path().join(MANIFEST)).unwrap(),
            None,
        )
        .unwrap();
        Arc::new(ExternalFrontend {
            releases: RwLock::new(Releases {
                current: Arc::new(snapshot),
                previous: None,
            }),
            stopped: AtomicBool::new(false),
        })
    }
}

/// The HTTP tests share immutable bytes; update tests use their own stores.
pub(crate) fn initialize() -> String {
    FRONTEND
        .get_or_init(|| Bundle::new().frontend())
        .current()
        .revision
        .app
        .clone()
}

fn assert_invalid(bundle: &Bundle, manifest: &serde_json::Value, message: &str) {
    let error = load_snapshot(bundle.path(), serde_json::to_vec(manifest).unwrap(), None)
        .err()
        .expect("invalid bundle must be rejected");
    assert!(
        error.to_string().contains(message),
        "expected {message}: {error:#}"
    );
}

#[test]
fn snapshot_rejects_invalid_versions_revisions_digests_and_missing_assets() {
    let bundle = Bundle::new();
    for (field, value, error) in [
        (
            "version",
            serde_json::json!(2),
            "unsupported frontend manifest version",
        ),
        (
            "app",
            serde_json::json!("0000000000000000"),
            "invalid frontend revision",
        ),
        (
            "css",
            serde_json::json!("0000000000000000"),
            "invalid stylesheet revision",
        ),
    ] {
        let mut manifest = bundle.manifest();
        manifest[field] = value;
        assert_invalid(&bundle, &manifest, error);
    }
    for name in ["index.html", "assets/app.css", "assets/app.js"] {
        let mut manifest = bundle.manifest();
        manifest["files"].as_object_mut().unwrap().remove(name);
        assert_invalid(
            &bundle,
            &manifest,
            &format!("missing frontend asset: {name}"),
        );
    }
    let mut manifest = bundle.manifest();
    manifest["files"]["assets/app.js"] = "not-a-sha256".into();
    assert_invalid(&bundle, &manifest, "invalid asset digest");
    fs::write(bundle.path().join("assets/app.js"), b"incomplete copy").unwrap();
    assert_invalid(
        &bundle,
        &bundle.manifest(),
        "incomplete frontend update: assets/app.js",
    );
}

#[test]
fn snapshot_rejects_paths_outside_the_bundle() {
    let bundle = Bundle::new();
    for name in [
        "../outside.js",
        "/assets/app.js",
        "assets/../../outside.js",
        "assets/..\\outside.js",
    ] {
        let mut manifest = bundle.manifest();
        manifest["files"][name] = "0".repeat(64).into();
        assert_invalid(&bundle, &manifest, "invalid frontend asset path");
    }
}

#[cfg(unix)]
#[test]
fn snapshot_rejects_symlinks_even_when_the_target_has_the_expected_bytes() {
    let bundle = Bundle::new();
    let outside = tempfile::tempdir().unwrap();
    let target = outside.path().join("app.js");
    fs::write(&target, &bundle.files["assets/app.js"]).unwrap();
    let asset = bundle.path().join("assets/app.js");
    fs::remove_file(&asset).unwrap();
    std::os::unix::fs::symlink(target, asset).unwrap();
    assert_invalid(
        &bundle,
        &bundle.manifest(),
        "asset escapes frontend directory",
    );
}

#[test]
fn snapshot_rejects_missing_duplicate_or_misordered_template_slots() {
    let mut bundle = Bundle::new();
    let html = String::from_utf8(bundle.files["index.html"].clone()).unwrap();
    for slot in [
        "__PIXHELF_AUTH__",
        "__PIXHELF_BOOTSTRAP__",
        "<!--PIXHELF_IMAGE_PRELOAD-->",
        r#"<link rel="stylesheet" crossorigin href="./assets/app.css">"#,
        "</body>",
    ] {
        for replacement in [String::new(), slot.repeat(2)] {
            bundle.files.insert(
                "index.html".into(),
                html.replace(slot, &replacement).into_bytes(),
            );
            bundle.publish();
            assert_invalid(
                &bundle,
                &bundle.manifest(),
                "invalid frontend template slot",
            );
        }
    }
    bundle.files.insert(
        "index.html".into(),
        html.replace("__PIXHELF_AUTH__", "__SWAP__")
            .replace("__PIXHELF_BOOTSTRAP__", "__PIXHELF_AUTH__")
            .replace("__SWAP__", "__PIXHELF_BOOTSTRAP__")
            .into_bytes(),
    );
    bundle.publish();
    assert_invalid(
        &bundle,
        &bundle.manifest(),
        "invalid frontend template order",
    );
}

#[tokio::test]
async fn reload_reuses_assets_preserves_complete_builds_and_expires_older_versions() {
    let mut bundle = Bundle::new();
    let frontend = bundle.frontend();
    let first = frontend.current();
    let initial_css = first.files["assets/app.css"].bytes.clone();
    assert_eq!(
        frontend.reload(bundle.path(), bundle.publish()).unwrap(),
        None
    );
    assert!(Arc::ptr_eq(&first, &frontend.current()));

    bundle
        .files
        .insert("assets/app.css".into(), b":root { color: red; }".to_vec());
    assert_eq!(
        frontend.reload(bundle.path(), bundle.publish()).unwrap(),
        Some(true)
    );
    let styled = frontend.current();
    assert_eq!(styled.revision.app, first.revision.app);
    assert_ne!(styled.revision.css, first.revision.css);
    assert!(read_lock(&frontend.releases).previous.is_none());
    assert_eq!(
        styled.files["assets/libmedia/fixture.wasm"].bytes.as_ptr(),
        first.files["assets/libmedia/fixture.wasm"].bytes.as_ptr()
    );
    assert_ne!(styled.files["assets/app.css"].bytes, initial_css);

    bundle
        .files
        .insert("assets/chunk.js".into(), b"export const next = 1;".to_vec());
    let update = bundle.publish();
    fs::remove_file(bundle.path().join("assets/chunk.js")).unwrap();
    assert!(frontend.reload(bundle.path(), update.clone()).is_err());
    assert!(Arc::ptr_eq(&styled, &frontend.current()));
    assert!(read_lock(&frontend.releases).previous.is_none());
    let response = asset_response(
        &frontend,
        &styled.revision.app,
        "app.css",
        &HeaderMap::new(),
    );
    assert_eq!(
        axum::body::to_bytes(response.into_body(), 1024)
            .await
            .unwrap(),
        styled.files["assets/app.css"].bytes
    );

    fs::write(
        bundle.path().join("assets/chunk.js"),
        &bundle.files["assets/chunk.js"],
    )
    .unwrap();
    assert_eq!(frontend.reload(bundle.path(), update).unwrap(), Some(false));
    let second = frontend.current();
    assert_ne!(second.revision.app, styled.revision.app);
    assert_eq!(
        asset_response(&frontend, &styled.revision.app, "app.js", &HeaderMap::new()).status(),
        StatusCode::OK
    );
    bundle
        .files
        .insert("assets/app.js".into(), b"import './chunk.js';".to_vec());
    assert_eq!(
        frontend.reload(bundle.path(), bundle.publish()).unwrap(),
        Some(false)
    );
    assert_eq!(
        asset_response(&frontend, &second.revision.app, "app.js", &HeaderMap::new()).status(),
        StatusCode::OK
    );
    assert_eq!(
        asset_response(&frontend, &first.revision.app, "app.js", &HeaderMap::new()).status(),
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn watcher_publishes_a_complete_build_and_stops_on_shutdown() {
    let mut bundle = Bundle::new();
    let frontend = bundle.frontend();
    let watching = tokio::spawn(watch(bundle.path().to_owned(), Arc::clone(&frontend)));
    bundle.files.insert(
        "assets/app.js".into(),
        b"export const changed = true;".to_vec(),
    );
    let expected: Manifest = serde_json::from_slice(&bundle.publish()).unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        while frontend.current().revision != expected.revision {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("watcher must publish the new revision");
    frontend.shutdown();
    tokio::time::timeout(Duration::from_secs(5), watching)
        .await
        .unwrap()
        .unwrap();
}

#[tokio::test]
async fn reload_events_report_the_current_revision_and_end_on_shutdown() {
    let bundle = Bundle::new();
    let frontend = bundle.frontend();
    let stream = ReloadEvents {
        frontend: Arc::clone(&frontend),
        interval: tokio::time::interval(Duration::from_millis(500)),
        revision: None,
    };
    let mut body = Sse::new(stream)
        .into_response()
        .into_body()
        .into_data_stream();
    let event = tokio::time::timeout(
        Duration::from_secs(5),
        poll_fn(|cx| Pin::new(&mut body).poll_next(cx)),
    )
    .await
    .unwrap()
    .unwrap()
    .unwrap();
    let event = std::str::from_utf8(&event).unwrap();
    assert!(event.lines().any(|line| {
        line.strip_prefix("event:")
            .is_some_and(|value| value.trim_start() == "change")
    }));
    let data = event
        .lines()
        .find_map(|line| line.strip_prefix("data:"))
        .expect("change event data")
        .trim_start();
    assert_eq!(
        serde_json::from_str::<Revision>(data).unwrap(),
        frontend.current().revision
    );
    frontend.shutdown();
    assert!(
        tokio::time::timeout(
            Duration::from_secs(5),
            poll_fn(|cx| Pin::new(&mut body).poll_next(cx)),
        )
        .await
        .expect("reload stream must stop after shutdown")
        .is_none()
    );
}
