//! JSON contracts shared by the Axum server and the Leptos client.
//! Keep browser state and server implementation details in their owning modules.
use serde::{Deserialize, Serialize};

#[path = "api/account.rs"]
mod account;
pub use account::{AccountInput, GuestSettings, PasswordInput};
#[path = "api/storage.rs"]
mod storage;
pub use storage::{
    StorageAuthMode, StorageConfig, StorageConfigInput, StorageConnection, StorageProvider,
    SyncStatus,
};
#[path = "api/management.rs"]
mod management;
pub use management::*;

#[derive(Serialize, Deserialize)]
pub struct OperationResult {
    pub ok: bool,
}

#[derive(Serialize, Deserialize)]
pub struct ErrorResponse {
    pub error: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub struct UploadResponse {
    pub path: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Album {
    pub path: String,
    pub name: String,
    pub count: usize,
    pub cover: Option<String>,
    #[serde(default, deserialize_with = "album_previews")]
    pub previews: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GallerySummary {
    pub total: usize,
    pub albums: Vec<Album>,
    pub revision: String,
    #[serde(default)]
    pub initializing: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GalleryImage {
    pub id: String,
    pub name: String,
    #[serde(deserialize_with = "positive_integer")]
    pub width: u32,
    #[serde(deserialize_with = "positive_integer")]
    pub height: u32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cloud: bool,
    #[serde(
        default,
        deserialize_with = "optional_integer",
        skip_serializing_if = "Option::is_none"
    )]
    pub original_size: Option<u64>,
    #[serde(
        default,
        deserialize_with = "image_date",
        skip_serializing_if = "Option::is_none"
    )]
    pub date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub motion: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub video: Option<VideoMetadata>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub playback: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoMetadata {
    #[serde(deserialize_with = "positive_or_null")]
    pub duration: Option<f64>,
    pub codec: String,
    pub audio_codec: Option<String>,
    #[serde(deserialize_with = "positive_or_null")]
    pub frame_rate: Option<f64>,
    pub container: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", try_from = "RawImagesPage")]
pub struct ImagesPage {
    pub items: Vec<GalleryImage>,
    pub total: usize,
    pub offset: usize,
    pub limit: usize,
    pub next_offset: Option<usize>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TimelineDay {
    pub date: String,
    pub count: usize,
    pub offset: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "RawGalleryTimeline")]
pub struct GalleryTimeline {
    pub revision: String,
    pub total: usize,
    pub days: Vec<TimelineDay>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PhotoExifField {
    pub label: String,
    pub value: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PhotoHistogram {
    #[serde(deserialize_with = "histogram_channel")]
    pub red: Vec<u32>,
    #[serde(deserialize_with = "histogram_channel")]
    pub green: Vec<u32>,
    #[serde(deserialize_with = "histogram_channel")]
    pub blue: Vec<u32>,
    #[serde(deserialize_with = "histogram_channel")]
    pub luminance: Vec<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PhotoDetails {
    pub file_size: u64,
    pub modified_ms: u64,
    pub exif: Vec<PhotoExifField>,
    pub histogram: Option<PhotoHistogram>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub video: Option<VideoMetadata>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundJobStatus {
    pub total: usize,
    pub ready: usize,
    pub queued: usize,
    pub processing: usize,
    pub failed: usize,
    pub background_complete: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextSearchStatus {
    pub enabled: bool,
    pub total: usize,
    pub ready: usize,
    pub queued: usize,
    pub processing: usize,
    pub failed: usize,
    pub background_complete: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct VideoJobs {
    pub playback: BackgroundJobStatus,
    pub preview: BackgroundJobStatus,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThumbnailStatus {
    pub total: usize,
    pub ready: usize,
    pub queued: usize,
    pub processing: usize,
    pub failed: usize,
    pub initial_batch_ready: bool,
    pub background_complete: bool,
    pub videos: Option<VideoJobs>,
    pub text_search: TextSearchStatus,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BootstrapData {
    pub summary: GallerySummary,
    pub status: ThumbnailStatus,
    pub images: ImagesPage,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContentCategory {
    pub name: String,
    pub query: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Authentication {
    pub enabled: bool,
    pub authenticated: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub guest: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub setup_required: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub csrf_token: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub can_change_password: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CategoryConfig {
    pub categories: Vec<ContentCategory>,
}

// Keep the original API contract validation at the Rust deserialization boundary.
fn integer(value: f64, minimum: f64) -> bool {
    value.is_finite()
        && value >= minimum
        && value <= 9_007_199_254_740_991.0
        && value.fract() == 0.0
}
fn positive_integer<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
    let value = f64::deserialize(d)?;
    if integer(value, 1.0) && value <= u32::MAX as f64 {
        Ok(value as u32)
    } else {
        Err(serde::de::Error::custom("expected positive integer"))
    }
}
// History saved by the earlier client encoded file sizes as integral floats.
fn optional_integer<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<u64>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Number {
        Integer(u64),
        Float(f64),
    }
    match Option::<Number>::deserialize(d)? {
        None => Ok(None),
        Some(Number::Integer(value)) => Ok(Some(value)),
        Some(Number::Float(value)) if integer(value, 0.0) => Ok(Some(value as u64)),
        _ => Err(serde::de::Error::custom("expected nonnegative integer")),
    }
}
fn positive_or_null<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<f64>, D::Error> {
    let value = Option::<f64>::deserialize(d)?;
    if value.is_none_or(|v| v.is_finite() && v > 0.0) {
        Ok(value)
    } else {
        Err(serde::de::Error::custom("expected positive value or null"))
    }
}
fn valid_date(value: &str) -> bool {
    value.len() == 10
        && value.bytes().enumerate().all(|(i, v)| {
            if i == 4 || i == 7 {
                v == b'-'
            } else {
                v.is_ascii_digit()
            }
        })
}
fn image_date<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    let value = Option::<String>::deserialize(d)?;
    if value.as_ref().is_none_or(|v| valid_date(v)) {
        Ok(value)
    } else {
        Err(serde::de::Error::custom("invalid photo date"))
    }
}
fn album_previews<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    let value = Vec::<String>::deserialize(d)?;
    if value.len() <= 3 {
        Ok(value)
    } else {
        Err(serde::de::Error::custom("too many album previews"))
    }
}
fn histogram_channel<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<u32>, D::Error> {
    let value = Vec::<u32>::deserialize(d)?;
    if value.len() == 256 {
        Ok(value)
    } else {
        Err(serde::de::Error::custom("invalid histogram channel"))
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawImagesPage {
    items: Vec<GalleryImage>,
    total: usize,
    offset: usize,
    limit: usize,
    next_offset: Option<usize>,
}
impl TryFrom<RawImagesPage> for ImagesPage {
    type Error = &'static str;
    fn try_from(value: RawImagesPage) -> Result<Self, Self::Error> {
        if value.limit == 0
            || value
                .next_offset
                .is_some_and(|next| next <= value.offset || next >= value.total)
        {
            return Err("invalid image pagination");
        }
        Ok(Self {
            items: value.items,
            total: value.total,
            offset: value.offset,
            limit: value.limit,
            next_offset: value.next_offset,
        })
    }
}
#[derive(Deserialize)]
struct RawGalleryTimeline {
    revision: String,
    total: usize,
    days: Vec<TimelineDay>,
}
impl TryFrom<RawGalleryTimeline> for GalleryTimeline {
    type Error = &'static str;
    fn try_from(value: RawGalleryTimeline) -> Result<Self, Self::Error> {
        let mut offset = 0usize;
        for day in &value.days {
            if day.count == 0
                || day.offset != offset
                || !(day.date == "unknown" || valid_date(&day.date))
            {
                return Err("invalid timeline day");
            }
            offset = offset
                .checked_add(day.count)
                .ok_or("timeline count overflow")?;
        }
        if offset != value.total {
            return Err("timeline count mismatch");
        }
        Ok(Self {
            revision: value.revision,
            total: value.total,
            days: value.days,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn images_read_existing_history_and_keep_integer_wire_dimensions() {
        let image: GalleryImage = serde_json::from_value(json!({
            "id": "cloud", "name": "云端照片.jpg", "width": 1200.0, "height": 900.0,
            "cloud": true, "originalSize": 123456.0
        }))
        .unwrap();
        assert_eq!(
            (image.width, image.height, image.original_size),
            (1200, 900, Some(123456))
        );
        let encoded = serde_json::to_value(&image).unwrap();
        assert_eq!(encoded["width"].as_u64(), Some(1200));
        assert_eq!(encoded["originalSize"].as_u64(), Some(123456));
        assert!(encoded.get("video").is_none());
        for value in [json!(-1), json!(1.5), json!("123")] {
            let mut invalid = encoded.clone();
            invalid["originalSize"] = value;
            assert!(serde_json::from_value::<GalleryImage>(invalid).is_err());
        }
    }

    #[test]
    fn storage_updates_distinguish_preserving_and_clearing_directory_passwords() {
        let mut input: StorageConfigInput = serde_json::from_value(json!({
            "name": "OpenList", "url": "https://files.example.com", "rootPath": "/照片",
            "authMode": "password"
        }))
        .unwrap();
        assert!(
            serde_json::to_value(&input)
                .unwrap()
                .get("directoryPassword")
                .is_none()
        );
        input.directory_password = Some(String::new());
        assert_eq!(
            serde_json::to_value(&input).unwrap()["directoryPassword"],
            ""
        );
    }

    #[test]
    fn malformed_pagination_cannot_repeat_or_skip_past_the_result_set() {
        for next in [0, 10, 100, 101] {
            let page =
                json!({"items": [], "total": 100, "offset": 10, "limit": 30, "nextOffset": next});
            assert!(serde_json::from_value::<ImagesPage>(page).is_err());
        }
        let valid = json!({"items": [], "total": 100, "offset": 10, "limit": 30, "nextOffset": 40});
        assert_eq!(
            serde_json::from_value::<ImagesPage>(valid)
                .unwrap()
                .next_offset,
            Some(40)
        );
    }

    #[test]
    fn timeline_requires_contiguous_offsets_and_matching_total() {
        let valid = json!({"revision": "r", "total": 5, "days": [
            {"date": "2026-11-07", "count": 3, "offset": 0},
            {"date": "unknown", "count": 2, "offset": 3}
        ]});
        assert!(serde_json::from_value::<GalleryTimeline>(valid.clone()).is_ok());
        let mut gap = valid.clone();
        gap["days"][1]["offset"] = json!(4);
        assert!(serde_json::from_value::<GalleryTimeline>(gap).is_err());
        let mut wrong_total = valid;
        wrong_total["total"] = json!(6);
        assert!(serde_json::from_value::<GalleryTimeline>(wrong_total).is_err());
    }

    #[test]
    fn invalid_dimensions_and_histogram_cannot_reach_the_layout() {
        for width in [0.0, -1.0, 1.5] {
            assert!(
                serde_json::from_value::<GalleryImage>(json!({
                    "id": "photo", "name": "photo.jpg", "width": width, "height": 100
                }))
                .is_err()
            );
        }
        let channel = vec![0; 256];
        let mut histogram =
            json!({"red": channel, "green": channel, "blue": channel, "luminance": channel});
        assert!(serde_json::from_value::<PhotoHistogram>(histogram.clone()).is_ok());
        histogram["red"] = json!(vec![0; 255]);
        assert!(serde_json::from_value::<PhotoHistogram>(histogram).is_err());
    }
}
