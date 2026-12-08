use super::*;

fn web_bundle(directory: &Path) {
    fs::create_dir_all(directory.join("assets/nested")).unwrap();
    for (name, data) in [
        ("index.html", "<main>Gallery</main>"),
        ("assets/app.css", ":root { color: black; }"),
        ("assets/app.js", "import './nested/chunk.js';"),
        ("assets/nested/chunk.js", "export const version = 1;"),
        ("assets/media.wasm", "compiled wasm fixture"),
    ] {
        fs::write(directory.join(name), data).unwrap();
    }
    write_manifest(directory).unwrap();
}

fn manifest(directory: &Path) -> serde_json::Value {
    serde_json::from_slice(&fs::read(directory.join("manifest.json")).unwrap()).unwrap()
}

#[test]
fn manifests_track_content_and_keep_style_updates_separate() {
    let web = tempfile::tempdir().unwrap();
    let directory = web.path();
    web_bundle(directory);
    let original = manifest(directory);
    assert_eq!(original["files"].as_object().unwrap().len(), 5);
    assert!(original["files"].get("assets/nested/chunk.js").is_some());
    assert!(original["files"].get("index.html").is_some());
    assert!(original["files"].get("manifest.json").is_none());

    fs::write(directory.join("assets/app.css"), ":root { color: red; }").unwrap();
    write_manifest(directory).unwrap();
    let styled = manifest(directory);
    assert_eq!(original["app"], styled["app"]);
    assert_ne!(original["css"], styled["css"]);
    assert_eq!(
        original["files"]["assets/app.js"],
        styled["files"]["assets/app.js"]
    );

    fs::write(
        directory.join("assets/nested/chunk.js"),
        "export const version = 2;",
    )
    .unwrap();
    write_manifest(directory).unwrap();
    let changed = manifest(directory);
    assert_ne!(styled["app"], changed["app"]);
    assert_eq!(styled["css"], changed["css"]);
    let expected = fs::read(directory.join("manifest.json")).unwrap();
    fs::write(
        directory.join("assets/nested/chunk.js"),
        "export const version = 2;",
    )
    .unwrap();
    write_manifest(directory).unwrap();
    assert_eq!(fs::read(directory.join("manifest.json")).unwrap(), expected);
}

fn style_sources(root: &Path) {
    fs::create_dir_all(root.join("frontend/src")).unwrap();
    for name in STYLES {
        fs::write(
            root.join("frontend/src").join(name),
            format!("/* {name} */"),
        )
        .unwrap();
    }
}

#[test]
fn styles_only_updates_preserve_the_compiled_application() {
    let project = tempfile::tempdir().unwrap();
    let root = project.path();
    style_sources(root);
    let web = root.join("frontend/dist");
    web_bundle(&web);
    let original = manifest(&web);
    build(
        root,
        &BuildOptions {
            styles_only: true,
            ..Default::default()
        },
    )
    .unwrap();
    let updated = manifest(&web);
    assert_eq!(updated["app"], original["app"]);
    assert_ne!(updated["css"], original["css"]);
    for file in [
        "index.html",
        "assets/app.js",
        "assets/media.wasm",
        "assets/nested/chunk.js",
    ] {
        assert_eq!(updated["files"][file], original["files"][file], "{file}");
    }
    let css = fs::read_to_string(web.join("assets/app.css")).unwrap();
    for name in STYLES {
        assert!(css.contains(&format!("/* {name} */")), "missing {name}");
    }
}

#[test]
fn styles_only_requires_a_previously_built_bundle() {
    let project = tempfile::tempdir().unwrap();
    let root = project.path();
    style_sources(root);
    let error = build(
        root,
        &BuildOptions {
            styles_only: true,
            ..Default::default()
        },
    )
    .unwrap_err();
    assert!(
        error.to_string().contains("build the frontend once"),
        "{error:#}"
    );
    assert!(!root.join("frontend/dist").exists());
}
