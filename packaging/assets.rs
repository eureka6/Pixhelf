//! Build-time packing of browser assets and the self-contained media runtime.
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

const MAX_GROUP: usize = 8 * 1024 * 1024;

pub(super) struct PackedGroup {
    pub filename: String,
    pub length: usize,
    pub files: Vec<PackedFile>,
}

pub(super) struct PackedFile {
    pub name: String,
    pub offset: usize,
    pub length: usize,
}

pub(super) struct CompressedAsset {
    pub name: String,
    pub filename: String,
}

fn compress_cached(raw: &[u8], cache: &Path, quality: u32, window: u32) -> Vec<u8> {
    fs::create_dir_all(cache).expect("create compression cache");
    let mut hash = Sha256::new();
    hash.update(format!("rust-brotli-8-q{quality}-w{window}\0"));
    hash.update(raw);
    let path = cache.join(format!("{:x}.br", hash.finalize()));
    if let Ok(packed) = fs::read(&path) {
        let mut decoded = Vec::new();
        if brotli::Decompressor::new(packed.as_slice(), 64 * 1024)
            .take(raw.len() as u64 + 1)
            .read_to_end(&mut decoded)
            .is_ok()
            && decoded == raw
        {
            return packed;
        }
    }
    let mut packed = Vec::new();
    {
        let mut writer = brotli::CompressorWriter::new(&mut packed, 64 * 1024, quality, window);
        writer.write_all(raw).expect("compress build asset");
    }
    let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&temporary, &packed).expect("write compression cache");
    fs::rename(temporary, path).expect("commit compression cache");
    packed
}

pub(super) fn pack_assets(
    root: &Path,
    assets: &Path,
    paths: &[PathBuf],
    output: &Path,
) -> (Vec<PackedGroup>, Vec<CompressedAsset>) {
    let cache = root.join("target/frontend-cache/packed");
    fs::create_dir_all(output).expect("create packed asset output");
    let name = |path: &Path| {
        path.strip_prefix(assets)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/")
    };
    let mut modules: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
    for path in paths {
        let name = name(path);
        if !name.starts_with("libmedia/") {
            continue;
        }
        let key = if name.ends_with(".wasm") {
            name.replace("-simd.wasm", ".wasm")
                .replace("-atomic.wasm", ".wasm")
        } else {
            "libmedia/player".into()
        };
        modules.entry(key).or_default().push(path.clone());
    }
    let mut entries = Vec::new();
    let mut batch = Vec::new();
    let mut batch_bytes = 0;
    for (module, sources) in modules {
        let length: usize = sources
            .iter()
            .map(|path| fs::metadata(path).unwrap().len() as usize)
            .sum();
        assert!(length <= MAX_GROUP, "asset module exceeds 8 MiB: {module}");
        if !module.ends_with(".wasm") {
            entries.push(sources);
            continue;
        }
        if batch_bytes + length > MAX_GROUP && !batch.is_empty() {
            entries.push(std::mem::take(&mut batch));
            batch_bytes = 0;
        }
        batch.extend(sources);
        batch_bytes += length;
    }
    if !batch.is_empty() {
        entries.push(batch);
    }
    let groups = entries
        .iter()
        .enumerate()
        .map(|(index, sources)| {
            let mut raw = Vec::new();
            let files = sources
                .iter()
                .map(|path| {
                    let bytes = fs::read(path).expect("read asset to pack");
                    let file = PackedFile {
                        name: name(path),
                        offset: raw.len(),
                        length: bytes.len(),
                    };
                    raw.extend(bytes);
                    file
                })
                .collect();
            assert!(raw.len() <= MAX_GROUP, "asset group changed while packing");
            let filename = format!("{index}.br");
            fs::write(
                output.join(&filename),
                compress_cached(&raw, &cache, 11, 23),
            )
            .expect("write packed asset");
            PackedGroup {
                filename,
                length: raw.len(),
                files,
            }
        })
        .collect();
    let compressed = paths
        .iter()
        .filter(|path| {
            matches!(
                path.extension().and_then(|ext| ext.to_str()),
                Some("js" | "css")
            ) || name(path) == "pixhelf_ui_bg.wasm"
        })
        .enumerate()
        .map(|(index, path)| {
            let filename = format!("http-{index}.br");
            fs::write(
                output.join(&filename),
                compress_cached(&fs::read(path).expect("read HTTP asset"), &cache, 9, 22),
            )
            .expect("write HTTP asset");
            CompressedAsset {
                name: name(path),
                filename,
            }
        })
        .collect();
    (groups, compressed)
}

pub(super) fn pack_media(source: &Path, output: &Path, arch: &str) {
    let machine = match arch {
        "x86_64" => 62,
        "aarch64" => 183,
        _ => panic!("unsupported media architecture {arch}"),
    };
    let binaries: Vec<_> = ["ffmpeg", "ffprobe"]
        .into_iter()
        .map(|name| {
            let bytes = fs::read(source.join(name)).expect("read embedded media executable");
            assert!(
                bytes.len() >= 64 && &bytes[..4] == b"\x7fELF" && bytes[4] == 2 && bytes[5] == 1,
                "invalid ELF {name}"
            );
            let u16_at = |at| u16::from_le_bytes(bytes[at..at + 2].try_into().unwrap()) as usize;
            let u64_at = |at| u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap()) as usize;
            assert_eq!(u16_at(18), machine, "unexpected architecture {name}");
            let headers = u64_at(32);
            let entry_size = u16_at(54);
            let count = u16_at(56);
            assert!(
                entry_size >= 56
                    && headers
                        .checked_add(count * entry_size)
                        .is_some_and(|size| size <= bytes.len()),
                "invalid ELF program headers"
            );
            for index in 0..count {
                let header = headers + index * entry_size;
                let kind = u32::from_le_bytes(bytes[header..header + 4].try_into().unwrap());
                assert_ne!(kind, 3, "{name} requires a dynamic loader");
                if kind == 2 {
                    let offset = u64_at(header + 8);
                    let size = u64_at(header + 32);
                    assert!(
                        offset
                            .checked_add(size)
                            .is_some_and(|end| end <= bytes.len()),
                        "invalid ELF dynamic segment"
                    );
                    for at in (offset..offset + size).step_by(16) {
                        if at + 16 > offset + size {
                            break;
                        }
                        let tag = i64::from_le_bytes(bytes[at..at + 8].try_into().unwrap());
                        if tag == 0 {
                            break;
                        }
                        assert_ne!(tag, 1, "{name} requires a shared library");
                    }
                }
            }
            bytes
        })
        .collect();
    let raw = binaries.concat();
    assert!(
        raw.len() <= 96 * 1024 * 1024,
        "media runtime exceeds 96 MiB"
    );
    let digest = Sha256::digest(&raw);
    // The old cache uses the raw hash; accepting it after decompression validation
    // avoids recompressing a previously built, byte-identical media runtime.
    let legacy = source.join(format!("{digest:x}.br"));
    let packed = fs::read(legacy)
        .ok()
        .filter(|packed| {
            let mut decoded = Vec::new();
            brotli::Decompressor::new(packed.as_slice(), 64 * 1024)
                .take(raw.len() as u64 + 1)
                .read_to_end(&mut decoded)
                .is_ok()
                && decoded == raw
        })
        .unwrap_or_else(|| compress_cached(&raw, &source.join("packed-cache"), 11, 24));
    fs::create_dir_all(output).expect("create media output");
    let packed_path = output.join("media-runtime.br");
    fs::write(&packed_path, packed).expect("write packed media runtime");
    let license_path = output.join("media-licenses.txt");
    let mut license = "Embedded FFmpeg 8.1.3, x264, dav1d 1.5.3 and zlib 1.3.2. Sources and reproducible build: packaging/build-media-runtime.sh.\n\n".to_owned();
    for name in [
        "COPYING.GPLv2",
        "COPYING.x264",
        "LICENSE.zlib",
        "COPYING.dav1d",
    ] {
        license.push_str(&format!(
            "{name}\n\n{}\n\n",
            fs::read_to_string(source.join(name)).expect("read media license")
        ));
    }
    fs::write(&license_path, license).expect("write media licenses");
    fs::write(output.join("media_runtime.rs"), format!(
        "const PACKED: &[u8] = include_bytes!({:?});\nconst LENGTHS: [usize; 2] = [{}, {}];\nconst SHA256: [u8; 32] = {:?};\npub(crate) const LICENSES: &str = include_str!({:?});\n",
        packed_path, binaries[0].len(), binaries[1].len(), digest.as_slice(), license_path,
    )).expect("write media source");
}
