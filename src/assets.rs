use std::{
    collections::VecDeque,
    io::Read,
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, ensure};
use axum::body::Bytes;
use tokio::sync::Semaphore;

use crate::support::mutex_lock;

const CACHE_BYTES: usize = 16 * 1024 * 1024;

pub(crate) struct Asset {
    name: &'static str,
    source: AssetSource,
    pub(crate) brotli: Option<&'static [u8]>,
}

#[derive(Clone, Copy)]
enum AssetSource {
    Plain(&'static [u8]),
    Packed {
        group: usize,
        offset: usize,
        length: usize,
    },
}

struct AssetGroup {
    compressed: &'static [u8],
    length: usize,
}

include!(concat!(env!("OUT_DIR"), "/frontend_assets.rs"));

pub(crate) fn find(name: &str) -> Option<&'static Asset> {
    FRONTEND_ASSETS.iter().find(|asset| asset.name == name)
}

impl Asset {
    pub(crate) async fn read(&self) -> Result<Bytes> {
        match self.source {
            AssetSource::Plain(content) => Ok(Bytes::from_static(content)),
            AssetSource::Packed {
                group,
                offset,
                length,
            } => {
                let store = STORE.get_or_init(|| Arc::new(AssetStore::new(CACHE_BYTES)));
                let content = store.load(group).await?;
                let end = offset.checked_add(length).context("invalid asset range")?;
                ensure!(end <= content.len(), "asset exceeds its decoded group");
                Ok(content.slice(offset..end))
            }
        }
    }
}

static STORE: OnceLock<Arc<AssetStore>> = OnceLock::new();

pub(crate) fn release_idle(timeout: Duration) {
    if let Some(store) = STORE.get() {
        let mut cache = mutex_lock(&store.cache);
        if cache.bytes != 0 && cache.used.elapsed() >= timeout {
            cache.entries.clear();
            cache.bytes = 0;
        }
    }
}

struct AssetStore {
    cache: Mutex<DecodedGroups>,
    decoding: Arc<Semaphore>,
}

impl AssetStore {
    fn new(limit: usize) -> Self {
        Self {
            cache: Mutex::new(DecodedGroups::new(limit)),
            decoding: Arc::new(Semaphore::new(1)),
        }
    }

    async fn load(self: &Arc<Self>, index: usize) -> Result<Bytes> {
        if let Some(content) = mutex_lock(&self.cache).get(index) {
            return Ok(content);
        }
        // Only one cold group allocates/decodes at a time; waiting requests
        // recheck the cache so concurrent requests share the same decoded bytes.
        let permit = Arc::clone(&self.decoding).acquire_owned().await?;
        if let Some(content) = mutex_lock(&self.cache).get(index) {
            return Ok(content);
        }
        let store = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            // Keep the permit until this task finishes even if its HTTP request
            // is cancelled. Decoding never blocks the async request executor.
            let _permit = permit;
            let group = ASSET_GROUPS.get(index).context("unknown asset group")?;
            let content = decode(group)?;
            mutex_lock(&store.cache).insert(index, content.clone());
            Ok(content)
        })
        .await
        .context("asset decoding task failed")?
    }
}

fn decode(group: &AssetGroup) -> Result<Bytes> {
    // Exact allocation keeps the cache's byte accounting equal to its storage.
    let mut content = vec![0; group.length];
    let mut decoder = brotli::Decompressor::new(group.compressed, 8192);
    decoder
        .read_exact(&mut content)
        .context("cannot decompress embedded asset group")?;
    ensure!(
        decoder.read(&mut [0])? == 0,
        "decoded asset group has an unexpected size"
    );
    Ok(Bytes::from(content))
}

struct DecodedGroups {
    limit: usize,
    bytes: usize,
    used: Instant,
    entries: VecDeque<(usize, Bytes)>,
}

impl DecodedGroups {
    fn new(limit: usize) -> Self {
        Self {
            limit,
            bytes: 0,
            used: Instant::now(),
            entries: VecDeque::new(),
        }
    }

    fn get(&mut self, index: usize) -> Option<Bytes> {
        let position = self.entries.iter().position(|(key, _)| *key == index)?;
        let entry = self.entries.remove(position)?;
        self.used = Instant::now();
        let content = entry.1.clone();
        self.entries.push_back(entry);
        Some(content)
    }

    fn insert(&mut self, index: usize, content: Bytes) {
        if let Some(position) = self.entries.iter().position(|(key, _)| *key == index) {
            self.bytes -= self.entries.remove(position).unwrap().1.len();
        }
        if content.len() > self.limit {
            return;
        }
        while self.bytes + content.len() > self.limit {
            self.bytes -= self.entries.pop_front().unwrap().1.len();
        }
        self.used = Instant::now();
        self.bytes += content.len();
        self.entries.push_back((index, content));
    }
}
