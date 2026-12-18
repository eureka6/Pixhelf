use std::{collections::HashMap, path::Path};

use anyhow::{Context, Result, anyhow, ensure};
use candle_core::{
    DType, Device, IndexOp, Tensor,
    safetensors::{Load, MmapedSafetensors},
};
use candle_nn::VarBuilder;
use candle_transformers::models::siglip::{Config, TextModel, VisionModel};
use image::{DynamicImage, imageops::FilterType};
use tokenizers::{Tokenizer, TruncationParams};

use super::TextSearchEmbedding;

const IMAGE_SIZE: usize = 224;
const TEXT_LENGTH: usize = 64;
const TOKEN_TABLE: &str = "text_model.embeddings.token_embedding.weight";

pub(super) struct TextEncoder {
    tokenizer: Tokenizer,
    vocabulary: MmapedSafetensors,
    layers: HashMap<String, Tensor>,
}

fn checkpoint(weights: &Path) -> Result<MmapedSafetensors> {
    // SAFETY: installed checkpoints are read-only. Verified downloads are
    // installed via a separate partial file before opening the mapping.
    Ok(unsafe { MmapedSafetensors::new(weights)? })
}

impl TextEncoder {
    pub(super) fn load(weights: &Path, tokenizer: &Path) -> Result<Self> {
        let mut tokenizer = Tokenizer::from_file(tokenizer)
            .map_err(|error| anyhow!("cannot read SigLIP 2 tokenizer: {error}"))?;
        tokenizer
            .with_truncation(Some(TruncationParams {
                max_length: TEXT_LENGTH,
                ..Default::default()
            }))
            .map_err(|error| anyhow!("cannot configure SigLIP 2 tokenizer: {error}"))?;

        // Release the pages read to initialize the layers. Keep a fresh mapping
        // for sparse token lookups so those layers don't stay resident twice.
        let mut layers = HashMap::new();
        for (name, tensor) in checkpoint(weights)?.tensors() {
            if name.starts_with("text_model.") && name != TOKEN_TABLE {
                layers.insert(name, tensor.load(&Device::Cpu)?.to_dtype(DType::F32)?);
            }
        }
        Ok(Self {
            tokenizer,
            vocabulary: checkpoint(weights)?,
            layers,
        })
    }

    pub(super) fn embed_text(&self, text: &str) -> Result<TextSearchEmbedding> {
        let tokens = self
            .tokenizer
            .encode(text.to_lowercase(), true)
            .map_err(|error| anyhow!("cannot tokenize SigLIP 2 query: {error}"))?;
        let ids = tokens.get_ids();
        ensure!(
            !ids.is_empty() && ids.len() <= TEXT_LENGTH,
            "invalid SigLIP 2 sequence length"
        );

        // Candle normally copies the entire 750 MiB vocabulary into a CPU tensor.
        // Gather the exact rows in sequence order, including repeats and padding.
        // Sequential IDs then produce the same embeddings and positional inputs.
        let mut config = Config::base_patch16_224().text_config;
        let table = self.vocabulary.get(TOKEN_TABLE)?;
        ensure!(
            table.shape() == [256_000, config.hidden_size],
            "unexpected SigLIP 2 token table"
        );
        let dtype = DType::try_from(table.dtype())?;
        let stride = config.hidden_size * dtype.size_in_bytes();
        let mut rows = Vec::with_capacity(ids.len() * stride);
        for &id in ids {
            ensure!((id as usize) < table.shape()[0], "invalid SigLIP 2 token");
            let start = id as usize * stride;
            rows.extend_from_slice(&table.data()[start..start + stride]);
        }
        config.vocab_size = ids.len();
        let values =
            Tensor::from_raw_buffer(&rows, dtype, &[ids.len(), config.hidden_size], &Device::Cpu)?;
        // Tensor clones share storage. Only the small lookup table varies by query.
        let mut layers = self.layers.clone();
        layers.insert(TOKEN_TABLE.to_owned(), values.to_dtype(DType::F32)?);
        let builder = VarBuilder::from_tensors(layers, DType::F32, &Device::Cpu);
        let model = TextModel::new(&config, builder.pp("text_model"))?;
        let input = Tensor::arange(0u32, ids.len() as u32, &Device::Cpu)?.unsqueeze(0)?;
        TextSearchEmbedding::quantize(&input.apply(&model)?.i(0)?.to_vec1()?, "SigLIP 2")
    }
}

pub(super) struct ImageEncoder {
    model: VisionModel,
}

impl ImageEncoder {
    pub(super) fn load(weights: &Path) -> Result<Self> {
        let builder =
            VarBuilder::from_backend(Box::new(checkpoint(weights)?), DType::F32, Device::Cpu);
        let config = Config::base_patch16_224().vision_config;
        let model = VisionModel::new(&config, true, builder.pp("vision_model"))
            .context("cannot load SigLIP 2 vision weights")?;
        Ok(Self { model })
    }

    fn image_features(&self, image: DynamicImage) -> Result<Tensor> {
        let input = prepare_image(image)?.unsqueeze(0)?;
        Ok(input.apply(&self.model)?.i(0)?)
    }

    pub(super) fn embed_image(&mut self, image: DynamicImage) -> Result<TextSearchEmbedding> {
        TextSearchEmbedding::quantize(&self.image_features(image)?.to_vec1()?, "SigLIP 2")
    }

    pub(super) fn embed_thumbnails(
        &mut self,
        thumbnails: &[&Path],
    ) -> Vec<Result<TextSearchEmbedding>> {
        let batch = (|| -> Result<Vec<Vec<f32>>> {
            let images = thumbnails
                .iter()
                .map(|path| prepare_image(image::open(path)?))
                .collect::<Result<Vec<_>>>()?;
            let input = Tensor::stack(&images, 0)?;
            Ok(input.apply(&self.model)?.to_vec2()?)
        })();
        match batch {
            Ok(vectors) => vectors
                .iter()
                .map(|values| TextSearchEmbedding::quantize(values, "SigLIP 2"))
                .collect(),
            Err(_) => thumbnails
                .iter()
                .map(|path| self.embed_image(image::open(path)?))
                .collect(),
        }
    }
}

fn prepare_image(image: DynamicImage) -> Result<Tensor> {
    let image = image.into_rgb8();
    let image = image::imageops::resize(
        &image,
        IMAGE_SIZE as u32,
        IMAGE_SIZE as u32,
        FilterType::Triangle,
    );
    let mut values = vec![0f32; 3 * IMAGE_SIZE * IMAGE_SIZE];
    for (pixel, rgb) in image.pixels().enumerate() {
        for (channel, value) in rgb.0.into_iter().enumerate() {
            values[channel * IMAGE_SIZE * IMAGE_SIZE + pixel] = f32::from(value) / 127.5 - 1.0;
        }
    }
    Ok(Tensor::from_vec(
        values,
        (3, IMAGE_SIZE, IMAGE_SIZE),
        &Device::Cpu,
    )?)
}
