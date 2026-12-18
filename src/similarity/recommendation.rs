//! Colour and style matching for the image viewer. All inputs are available
//! in the persisted search descriptor, including those from existing galleries.

use super::{
    COLOUR_FEATURES, COLOUR_HUE_BINS, COLOUR_SATURATION_BINS, COLOUR_VALUE_BINS, ImageSignature,
    LUMINANCE_SCALE, MIN_LUMINANCE_DEVIATION, PIXEL_COUNT, SAMPLE_EDGE, spatial_colour_similarity,
};

pub(crate) const MIN_RECOMMENDATION_SCORE: f32 = 0.60;
const TONE_INTERVALS: usize = 8;

#[derive(Clone)]
pub(super) struct VisualProfile {
    /// Square roots of hue probabilities plus one achromatic bin.
    palette: [f32; COLOUR_HUE_BINS + 1],
    /// Cumulative luminance distribution, from shadows to highlights.
    tone: [f32; TONE_INTERVALS],
    /// Mean luminance changes at one- and four-sample spacing.
    fine_detail: f32,
    coarse_detail: f32,
}

impl VisualProfile {
    pub(super) fn new(
        histogram: &[u16; COLOUR_FEATURES],
        luminance: &[i8; PIXEL_COUNT],
        mean: u8,
        contrast: f32,
    ) -> Self {
        let mut tone = [0.0; TONE_INTERVALS + 1];
        let scale = (contrast * 255.0).max(MIN_LUMINANCE_DEVIATION) / LUMINANCE_SCALE;
        for &sample in luminance {
            let level = (f32::from(mean) + f32::from(sample) * scale).clamp(0.0, 255.0);
            let position = level * (TONE_INTERVALS as f32 / 255.0);
            let lower = (position as usize).min(TONE_INTERVALS - 1);
            let fraction = position - lower as f32;
            tone[lower] += 1.0 - fraction;
            tone[lower + 1] += fraction;
        }
        let mut cumulative = 0.0;
        Self {
            palette: palette(histogram),
            tone: std::array::from_fn(|index| {
                cumulative += tone[index];
                cumulative / PIXEL_COUNT as f32
            }),
            fine_detail: texture_at_scale(luminance, 1),
            coarse_detail: texture_at_scale(luminance, 4),
        }
    }
}

fn palette(histogram: &[u16; COLOUR_FEATURES]) -> [f32; COLOUR_HUE_BINS + 1] {
    // Hue carries less information in shadows and low-saturation pixels.
    const SATURATION_WEIGHT: [f32; COLOUR_SATURATION_BINS] = [0.04, 0.50, 0.88];
    const VALUE_WEIGHT: [f32; COLOUR_VALUE_BINS] = [0.30, 0.75, 1.0];
    let mut mass = [0.0; COLOUR_HUE_BINS + 1];
    for (hue, counts) in histogram
        .chunks_exact(COLOUR_SATURATION_BINS * COLOUR_VALUE_BINS)
        .enumerate()
    {
        let mut chromatic = 0.0;
        for (index, &count) in counts.iter().enumerate() {
            let weight = SATURATION_WEIGHT[index / COLOUR_VALUE_BINS]
                * VALUE_WEIGHT[index % COLOUR_VALUE_BINS];
            chromatic += f32::from(count) * weight;
            mass[COLOUR_HUE_BINS] += f32::from(count) * (1.0 - weight);
        }
        // Smooth around the hue circle, including the red/magenta boundary.
        for (tap, weight) in [1.0, 4.0, 6.0, 4.0, 1.0].into_iter().enumerate() {
            mass[(hue + COLOUR_HUE_BINS + tap - 2) % COLOUR_HUE_BINS] +=
                chromatic * (weight / 16.0);
        }
    }
    mass.map(|count| (count / PIXEL_COUNT as f32).sqrt())
}

fn texture_at_scale(luminance: &[i8; PIXEL_COUNT], step: usize) -> f32 {
    let edge = SAMPLE_EDGE as usize;
    let differences = |samples: &[i8], offset| -> u32 {
        samples
            .iter()
            .zip(&samples[offset..])
            .map(|(a, b)| u32::from(a.abs_diff(*b)))
            .sum()
    };
    let horizontal: u32 = luminance
        .chunks_exact(edge)
        .map(|row| differences(row, step))
        .sum();
    let vertical = differences(luminance, edge * step);
    let pairs = 2 * edge * (edge - step);
    (horizontal + vertical) as f32 / (pairs as f32 * LUMINANCE_SCALE)
}

pub(crate) fn recommendation_score(first: &ImageSignature, second: &ImageSignature) -> f32 {
    let a = &first.visual_profile;
    let b = &second.visual_profile;
    // Bhattacharyya overlap measures the proportions of shared hues. The
    // continuous Cb/Cr averages also distinguish tints within a hue bin.
    let overlap: f32 = a.palette.iter().zip(&b.palette).map(|(p, q)| p * q).sum();
    let tint = (f32::from(first.average_colour[1].abs_diff(second.average_colour[1]))
        + f32::from(first.average_colour[2].abs_diff(second.average_colour[2])))
        / 255.0;
    let palette_distance = (1.0 - overlap.clamp(0.0, 1.0)) + 2.0 * tint;

    // The area between cumulative tone curves is the 1D Wasserstein distance.
    let tone = a
        .tone
        .iter()
        .zip(&b.tone)
        .map(|(p, q)| (p - q).abs())
        .sum::<f32>()
        / TONE_INTERVALS as f32;
    let texture = (a.fine_detail - b.fine_detail).abs() * 0.75
        + (a.coarse_detail - b.coarse_detail).abs() * 0.35;
    let distance =
        palette_distance + 2.0 * tone + (first.contrast - second.contrast).abs() + texture;
    // Position is a small tie-breaker so a new composition can still be a strong match.
    (-distance).exp() * (0.94 + 0.06 * spatial_colour_similarity(first, second))
}
