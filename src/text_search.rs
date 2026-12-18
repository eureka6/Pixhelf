//! Local embeddings for natural-language and semantic image search.
//!
//! The model, vocabulary, image embeddings, and text queries stay local. A
//! background worker builds compact quantised image vectors beside thumbnails;
//! text queries use the same shared embedding space and are cached in memory.

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering},
    },
    time::Duration,
};

use anyhow::{Result, anyhow};
use tokio::sync::Notify;
use tracing::{debug, warn};

use crate::support::{
    BoundedCache, PriorityQueue,
    embedding::{
        Fingerprint, QuantizedEmbedding, fingerprint_files, fingerprint_token, is_sidecar,
        read_sidecar, remove_sidecar, sidecar_path, write_sidecar,
    },
    mutex_lock, read_lock, write_lock,
};

mod download;
mod model;
mod siglip;

pub(crate) use download::ensure_automatic_model;

use model::LazyModel;

const EMBEDDING_SIZE: usize = 768;
const EMBEDDING_MAGIC: &[u8; 8] = b"PXHFCN1\0";
const EMBEDDING_EXTENSION: &str = "siglip2";
const EMBEDDING_BATCH_SIZE: usize = 8;
const QUERY_CACHE_LIMIT: usize = 16;

pub(crate) type TextSearchEmbedding = QuantizedEmbedding<EMBEDDING_SIZE>;

pub(crate) fn text_image_similarity(
    query: &TextSearchEmbedding,
    image: &TextSearchEmbedding,
) -> f32 {
    query.cosine_similarity(image)
}

pub(crate) struct TextSearchIndex {
    model: Arc<Mutex<LazyModel>>,
    model_fingerprint: Fingerprint,
    model_token: String,
    entries: RwLock<HashMap<String, Arc<TextSearchEntry>>>,
    queue: PriorityQueue,
    query_cache: Mutex<BoundedCache<Arc<TextSearchEmbedding>>>,
    worker_started: AtomicBool,
    revision: AtomicU64,
}

struct TextSearchEntry {
    retries: AtomicU8,
    thumbnail: PathBuf,
    state: Mutex<TextSearchState>,
    notify: Notify,
}

enum TextSearchState {
    Pending,
    Processing,
    Ready(Arc<TextSearchEmbedding>),
    Failed,
    Removed,
}

pub(crate) use crate::protocol::TextSearchStatus;

impl TextSearchStatus {
    pub(crate) fn disabled() -> Self {
        Self {
            enabled: false,
            total: 0,
            ready: 0,
            queued: 0,
            processing: 0,
            failed: 0,
            background_complete: true,
        }
    }
}

impl TextSearchIndex {
    pub(crate) fn load(model_path: &Path, tokenizer_path: &Path) -> Result<Arc<Self>> {
        const PINNED_FILES: Fingerprint = 0x282c431c231418a65708a63b3b222a2du128.to_be_bytes();
        const PINNED_INDEX: Fingerprint = 0x5f0e8068a8f14404941dd1feeb8f9946u128.to_be_bytes();
        let files = fingerprint_files(&[model_path, tokenizer_path], "SigLIP 2 model file")?;
        // The pinned Base checkpoint has the same embedding space as the preview
        // implementation. Keep its on-disk cache identity across the runtime change.
        let model_fingerprint = if files == PINNED_FILES {
            PINNED_INDEX
        } else {
            files
        };
        let model = LazyModel::new(model_path, tokenizer_path);
        Ok(Arc::new(Self {
            model: Arc::new(Mutex::new(model)),
            model_fingerprint,
            model_token: fingerprint_token(&model_fingerprint),
            entries: RwLock::new(HashMap::new()),
            queue: PriorityQueue::default(),
            query_cache: Mutex::new(BoundedCache::new(QUERY_CACHE_LIMIT)),
            worker_started: AtomicBool::new(false),
            revision: AtomicU64::new(0),
        }))
    }

    pub(crate) fn start_worker(self: &Arc<Self>) {
        if self.worker_started.swap(true, Ordering::AcqRel) {
            return;
        }
        let index = Arc::clone(self);
        tokio::spawn(async move {
            index.worker_loop().await;
        });
    }

    pub(crate) fn reconcile(&self, valid_ids: &HashSet<&str>) {
        {
            let mut entries = write_lock(&self.entries);
            entries.retain(|id, entry| {
                let retained = valid_ids.contains(id.as_str());
                if !retained {
                    *mutex_lock(&entry.state) = TextSearchState::Removed;
                    entry.notify.notify_waiters();
                }
                retained
            });
        }
        self.queue.retain(valid_ids);
    }

    pub(crate) fn enqueue(&self, id: &str, thumbnail: &Path, urgent: bool) {
        let (entry, inserted) = {
            let mut entries = write_lock(&self.entries);
            match entries.get(id) {
                Some(entry) => (Arc::clone(entry), false),
                None => {
                    let entry = Arc::new(TextSearchEntry {
                        retries: AtomicU8::new(0),
                        thumbnail: thumbnail.to_owned(),
                        state: Mutex::new(TextSearchState::Pending),
                        notify: Notify::new(),
                    });
                    entries.insert(id.to_owned(), Arc::clone(&entry));
                    (entry, true)
                }
            }
        };

        let pending = matches!(*mutex_lock(&entry.state), TextSearchState::Pending);
        if !inserted && !pending {
            return;
        }
        if urgent {
            self.queue.push_urgent(id.to_owned());
        } else {
            self.queue.push_background(id.to_owned());
        }
    }

    pub(crate) fn embedding(&self, id: &str) -> Option<Arc<TextSearchEmbedding>> {
        let entry = read_lock(&self.entries).get(id).cloned()?;
        let state = mutex_lock(&entry.state);
        match &*state {
            TextSearchState::Ready(embedding) => Some(Arc::clone(embedding)),
            _ => None,
        }
    }

    pub(crate) async fn embed_query(&self, query: &str) -> Result<Arc<TextSearchEmbedding>> {
        if let Some(embedding) = self.cached_query(query) {
            return Ok(embedding);
        }
        let model = Arc::clone(&self.model);
        let owned_query = query.to_owned();
        let embedding =
            tokio::task::spawn_blocking(move || mutex_lock(&model).embed_text(&owned_query))
                .await
                .map_err(|error| anyhow!("text-search query worker stopped: {error}"))??;
        let embedding = Arc::new(embedding);
        self.cache_query(query.to_owned(), Arc::clone(&embedding));
        Ok(embedding)
    }

    pub(crate) fn embed_image(&self, image: image::DynamicImage) -> Result<TextSearchEmbedding> {
        mutex_lock(&self.model).embed_image(image)
    }

    fn cached_query(&self, query: &str) -> Option<Arc<TextSearchEmbedding>> {
        mutex_lock(&self.query_cache).get_cloned(query)
    }

    fn cache_query(&self, query: String, embedding: Arc<TextSearchEmbedding>) {
        mutex_lock(&self.query_cache).insert(query, embedding);
    }

    pub(crate) fn cache_token(&self) -> String {
        format!(
            "{}-{}",
            self.model_token,
            self.revision.load(Ordering::Acquire)
        )
    }

    pub(crate) fn status(&self) -> TextSearchStatus {
        let entries = read_lock(&self.entries);
        let mut ready = 0;
        let mut queued = 0;
        let mut processing = 0;
        let mut failed = 0;
        for entry in entries.values() {
            match &*mutex_lock(&entry.state) {
                TextSearchState::Pending => queued += 1,
                TextSearchState::Processing => processing += 1,
                TextSearchState::Ready(_) => ready += 1,
                TextSearchState::Failed => failed += 1,
                TextSearchState::Removed => {}
            }
        }
        let total = entries.len();
        TextSearchStatus {
            enabled: true,
            total,
            ready,
            queued,
            processing,
            failed,
            background_complete: ready + failed == total && processing == 0,
        }
    }

    pub(crate) fn release_idle(&self, timeout: Duration) {
        if let Ok(mut model) = self.model.try_lock()
            && model.release_if_idle(timeout)
        {
            debug!(idle_seconds = timeout.as_secs(), "已释放空闲的文字搜图模型");
        }
    }

    pub(crate) fn retry_failed(&self) -> usize {
        let entries = read_lock(&self.entries);
        let mut count = 0;
        for (id, entry) in entries.iter() {
            let mut state = mutex_lock(&entry.state);
            if matches!(*state, TextSearchState::Failed) {
                entry.retries.store(0, Ordering::Relaxed);
                *state = TextSearchState::Pending;
                self.queue.push_background(id.clone());
                count += 1;
            }
        }
        count
    }

    async fn worker_loop(self: Arc<Self>) {
        loop {
            let first = self.queue.pop().await;
            let batch: Vec<_> = std::iter::once(first)
                .chain(std::iter::from_fn(|| self.queue.try_pop()))
                .take(EMBEDDING_BATCH_SIZE)
                .filter_map(|id| {
                    let entry = read_lock(&self.entries).get(&id).cloned()?;
                    {
                        let mut state = mutex_lock(&entry.state);
                        if !matches!(*state, TextSearchState::Pending) {
                            return None;
                        }
                        *state = TextSearchState::Processing;
                    }
                    Some((id, entry))
                })
                .collect();
            if batch.is_empty() {
                continue;
            }
            let thumbnails: Vec<_> = batch
                .iter()
                .map(|(_, entry)| entry.thumbnail.clone())
                .collect();
            let model = Arc::clone(&self.model);
            let fingerprint = self.model_fingerprint;
            let results = tokio::task::spawn_blocking(move || {
                let sidecars: Vec<_> = thumbnails
                    .iter()
                    .map(|thumbnail| sidecar_path(thumbnail, EMBEDDING_EXTENSION))
                    .collect();
                let mut results: Vec<_> = sidecars
                    .iter()
                    .map(|path| read_embedding(path, &fingerprint))
                    .collect();
                let missing: Vec<_> = results
                    .iter()
                    .enumerate()
                    .filter_map(|(index, result)| result.is_err().then_some(index))
                    .collect();
                if !missing.is_empty() {
                    let paths: Vec<_> = missing
                        .iter()
                        .map(|&index| thumbnails[index].as_path())
                        .collect();
                    let generated = mutex_lock(&model).embed_thumbnails(&paths);
                    for (index, result) in missing.into_iter().zip(generated) {
                        let sidecar = &sidecars[index];
                        if let Ok(embedding) = &result
                            && let Err(error) = write_embedding(sidecar, &fingerprint, embedding)
                        {
                            warn!(path = %sidecar.display(), %error, "无法保存文字搜图索引");
                        }
                        results[index] = result;
                    }
                }
                results
            })
            .await
            .unwrap_or_else(|error| {
                batch
                    .iter()
                    .map(|_| Err(anyhow!("text-search index worker stopped: {error}")))
                    .collect()
            });
            for ((id, entry), result) in batch.into_iter().zip(results) {
                if result.is_err() {
                    let attempt = entry.retries.fetch_add(1, Ordering::Relaxed);
                    if let Some(&seconds) = [2, 10].get(attempt as usize) {
                        let mut state = mutex_lock(&entry.state);
                        if matches!(*state, TextSearchState::Processing) {
                            *state = TextSearchState::Pending;
                            let index = Arc::downgrade(&self);
                            let retry = Arc::downgrade(&entry);
                            tokio::spawn(async move {
                                tokio::time::sleep(Duration::from_secs(seconds)).await;
                                if let (Some(index), Some(entry)) =
                                    (index.upgrade(), retry.upgrade())
                                    && matches!(*mutex_lock(&entry.state), TextSearchState::Pending)
                                {
                                    index.queue.push_background(id);
                                }
                            });
                        }
                        continue;
                    }
                }
                self.finish_embedding(&id, &entry, result);
            }
        }
    }

    fn finish_embedding(
        &self,
        id: &str,
        entry: &TextSearchEntry,
        result: Result<TextSearchEmbedding>,
    ) {
        let mut removed = false;
        match result {
            Ok(embedding) => {
                let mut state = mutex_lock(&entry.state);
                if matches!(*state, TextSearchState::Processing) {
                    *state = TextSearchState::Ready(Arc::new(embedding));
                    self.revision.fetch_add(1, Ordering::AcqRel);
                } else {
                    removed = matches!(*state, TextSearchState::Removed);
                }
            }
            Err(error) => {
                let mut state = mutex_lock(&entry.state);
                if matches!(*state, TextSearchState::Processing) {
                    *state = TextSearchState::Failed;
                    self.revision.fetch_add(1, Ordering::AcqRel);
                    warn!(image = %id, %error, "文字搜图索引生成失败");
                } else {
                    removed = matches!(*state, TextSearchState::Removed);
                }
            }
        }
        entry.notify.notify_waiters();
        if removed && let Err(error) = remove_embedding_for_thumbnail(&entry.thumbnail) {
            warn!(path = %entry.thumbnail.display(), %error, "无法清理过期文字搜图索引");
        }
    }
}

pub(crate) fn is_text_search_sidecar(path: &Path) -> bool {
    is_sidecar(path, EMBEDDING_EXTENSION)
}

pub(crate) fn remove_embedding_for_thumbnail(thumbnail: &Path) -> std::io::Result<()> {
    remove_sidecar(thumbnail, EMBEDDING_EXTENSION)
}

fn read_embedding(path: &Path, expected_fingerprint: &Fingerprint) -> Result<TextSearchEmbedding> {
    read_sidecar(
        path,
        expected_fingerprint,
        EMBEDDING_MAGIC,
        "SigLIP 2 embedding",
    )
}

fn write_embedding(
    path: &Path,
    fingerprint: &Fingerprint,
    embedding: &TextSearchEmbedding,
) -> Result<()> {
    write_sidecar(
        path,
        fingerprint,
        EMBEDDING_MAGIC,
        embedding,
        "SigLIP 2 embedding",
    )
}
