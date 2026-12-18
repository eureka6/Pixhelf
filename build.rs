use std::{collections::BTreeMap, env, fs, path::PathBuf, process::Command};

#[path = "packaging/assets.rs"]
mod packing;

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("manifest directory"));
    let output_dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        embed_media_runtime(&manifest_dir, &output_dir);
    }

    for path in [
        "build.rs",
        "packaging/assets.rs",
        "frontend/index.html",
        "frontend/package.json",
        "frontend/package-lock.json",
        "frontend/vite.config.ts",
        "frontend/tsconfig.json",
        "frontend/tsconfig.app.json",
        "frontend/scripts",
        "frontend/libmedia-assets.json",
        "frontend/bridge",
        "frontend/src",
    ] {
        println!("cargo:rerun-if-changed={path}");
    }
    // Keep each Cargo build's embedded files isolated from other targets and stale bundles.
    let frontend_dir = output_dir.join("frontend");
    let npm = if cfg!(windows) { "npm.cmd" } else { "npm" };
    let status = Command::new(npm)
        .current_dir(manifest_dir.join("frontend"))
        .args(["run", "build", "--", "--outDir"])
        .arg(&frontend_dir)
        .status()
        .expect("run npm to build embedded assets");
    assert!(status.success(), "failed to build embedded assets");

    let assets_dir = frontend_dir.join("assets");
    let mut assets = Vec::new();
    for entry in walkdir::WalkDir::new(&assets_dir) {
        let entry = entry.expect("read frontend assets");
        assert!(
            !entry.file_type().is_symlink(),
            "symlink in frontend assets"
        );
        if entry.file_type().is_file() {
            assets.push(entry.into_path());
        }
    }
    assets.sort();
    let packed_dir = output_dir.join("frontend-packed");
    let (groups, compressed) =
        packing::pack_assets(&manifest_dir, &assets_dir, &assets, &packed_dir);
    let mut compressed: BTreeMap<_, _> = compressed
        .into_iter()
        .map(|asset| (asset.name, asset.filename))
        .collect();
    let mut packed_files = BTreeMap::new();
    let mut embedded = String::from("const ASSET_GROUPS: &[AssetGroup] = &[\n");
    for (index, group) in groups.iter().enumerate() {
        embedded.push_str(&format!(
            "AssetGroup {{ compressed: include_bytes!({:?}), length: {} }},\n",
            packed_dir.join(&group.filename).to_string_lossy(),
            group.length,
        ));
        for file in &group.files {
            assert!(file.offset + file.length <= group.length);
            assert!(
                packed_files
                    .insert(file.name.as_str(), (index, file.offset, file.length))
                    .is_none(),
                "duplicate packed asset"
            );
        }
    }
    embedded.push_str("];\nconst FRONTEND_ASSETS: &[Asset] = &[\n");
    for path in &assets {
        let name = path
            .strip_prefix(&assets_dir)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let source = match packed_files.remove(name.as_str()) {
            Some((group, offset, length)) => {
                format!(
                    "AssetSource::Packed {{ group: {group}, offset: {offset}, length: {length} }}"
                )
            }
            None => {
                assert!(
                    !name.starts_with("libmedia/"),
                    "unpacked libmedia asset: {name}"
                );
                format!(
                    "AssetSource::Plain(include_bytes!({:?}))",
                    path.to_string_lossy()
                )
            }
        };
        let brotli = compressed.remove(&name).map_or_else(
            || "None".to_owned(),
            |filename| {
                format!(
                    "Some(include_bytes!({:?}))",
                    packed_dir.join(filename).to_string_lossy()
                )
            },
        );
        embedded.push_str(&format!(
            "Asset {{ name: {name:?}, source: {source}, brotli: {brotli} }},\n"
        ));
    }
    assert!(
        packed_files.is_empty(),
        "packed assets missing from frontend output"
    );
    assert!(
        compressed.is_empty(),
        "compressed assets missing from frontend output"
    );
    embedded.push_str("];\n");
    fs::write(output_dir.join("frontend_assets.rs"), embedded)
        .expect("write embedded frontend assets");
    let asset_version = asset_version(&frontend_dir, &assets);
    println!("cargo:rustc-env=PIXHELF_ASSET_VERSION={asset_version}");
}

fn embed_media_runtime(manifest_dir: &std::path::Path, output_dir: &std::path::Path) {
    println!("cargo:rerun-if-changed=packaging/build-media-runtime.sh");
    for name in [
        "PIXHELF_MEDIA_CC",
        "PIXHELF_MEDIA_STRIP",
        "PIXHELF_MEDIA_JOBS",
    ] {
        println!("cargo:rerun-if-env-changed={name}");
    }
    let target = env::var("TARGET").unwrap();
    let arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap();
    let cache = manifest_dir.join("target/media");
    let status = Command::new("sh")
        .arg(manifest_dir.join("packaging/build-media-runtime.sh"))
        .arg(&target)
        .arg(&cache)
        .status()
        .expect("build embedded media runtime; install the media build toolchain (see README)");
    assert!(status.success(), "embedded media runtime build failed");
    packing::pack_media(&cache.join(&arch), output_dir, &arch);
}

fn asset_version(frontend_dir: &std::path::Path, assets: &[PathBuf]) -> String {
    let mut hash = 0xcbf29ce484222325u64;
    for path in std::iter::once(frontend_dir.join("index.html")).chain(assets.iter().cloned()) {
        let relative = path
            .strip_prefix(frontend_dir)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let content = fs::read(&path)
            .unwrap_or_else(|error| panic!("cannot read built asset {}: {error}", path.display()));
        for byte in relative.bytes().chain(content) {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x100000001b3);
        }
    }
    format!("{hash:016x}")
}
