//! On-demand SigLIP 2 model loading and idle memory release.

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use anyhow::{Result, anyhow};
use tracing::debug;

use super::{
    TextSearchEmbedding,
    siglip::{ImageEncoder, TextEncoder},
};

// Searches and indexing already share a mutex. Keep at most one encoder
// resident, even if a query immediately follows a large indexing job.
pub(super) struct LazyModel {
    weights: PathBuf,
    tokenizer: PathBuf,
    image: Option<Box<ImageEncoder>>,
    text: Option<Box<TextEncoder>>,
    image_error: Option<String>,
    text_error: Option<String>,
    last_used: Option<Instant>,
}

impl LazyModel {
    pub(super) fn new(weights: &Path, tokenizer: &Path) -> Self {
        Self {
            weights: weights.to_owned(),
            tokenizer: tokenizer.to_owned(),
            image: None,
            text: None,
            image_error: None,
            text_error: None,
            // Fingerprinting reads both files even when every vector is cached.
            last_used: cfg!(target_os = "linux").then(Instant::now),
        }
    }

    fn with_image<T>(&mut self, run: impl FnOnce(&mut ImageEncoder) -> T) -> Result<T> {
        self.text = None;
        let model = load(&mut self.image, &mut self.image_error, || {
            debug!("按需加载图片编码器");
            ImageEncoder::load(&self.weights)
        })?;
        let result = run(model);
        self.last_used = Some(Instant::now());
        Ok(result)
    }

    pub(super) fn embed_image(
        &mut self,
        image: image::DynamicImage,
    ) -> Result<TextSearchEmbedding> {
        self.with_image(|model| model.embed_image(image))?
    }

    pub(super) fn embed_thumbnails(&mut self, paths: &[&Path]) -> Vec<Result<TextSearchEmbedding>> {
        self.with_image(|model| model.embed_thumbnails(paths))
            .unwrap_or_else(|error| paths.iter().map(|_| Err(anyhow!("{error:#}"))).collect())
    }

    pub(super) fn embed_text(&mut self, text: &str) -> Result<TextSearchEmbedding> {
        self.image = None;
        let model = load(&mut self.text, &mut self.text_error, || {
            debug!("按需加载文本编码器");
            TextEncoder::load(&self.weights, &self.tokenizer)
        })?;
        let result = model.embed_text(text);
        self.last_used = Some(Instant::now());
        result
    }

    pub(super) fn release_if_idle(&mut self, timeout: Duration) -> bool {
        if !self
            .last_used
            .is_some_and(|last_used| last_used.elapsed() >= timeout)
        {
            return false;
        }
        self.image = None;
        self.text = None;
        self.last_used = None;
        // The mapping is gone, but Linux may still charge the entire checkpoint
        // to the container's file cache. Only hint about these read-only files.
        #[cfg(target_os = "linux")]
        for path in [&self.weights, &self.tokenizer] {
            if let Ok(file) = std::fs::File::open(path) {
                let _ = rustix::fs::fadvise(file, 0, None, rustix::fs::Advice::DontNeed);
            }
        }
        true
    }
}

// A bad tokenizer must not disable the independent image encoder.
fn load<'a, T>(
    slot: &'a mut Option<Box<T>>,
    error: &mut Option<String>,
    init: impl FnOnce() -> Result<T>,
) -> Result<&'a mut T> {
    if let Some(message) = error {
        return Err(anyhow!(
            "natural-language search model is unavailable: {message}"
        ));
    }
    if slot.is_none() {
        let encoder = init().inspect_err(|e| *error = Some(format!("{e:#}")))?;
        *slot = Some(Box::new(encoder));
    }
    Ok(slot.as_deref_mut().expect("encoder was initialized"))
}
