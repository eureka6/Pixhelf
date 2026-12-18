//! Query normalization and serialized gallery responses.
use crate::gallery::ImageRecord;
use axum::http::StatusCode;
use serde::Deserialize;

pub(super) const DEFAULT_PAGE_SIZE: usize = 60;
pub(super) const MAX_PAGE_SIZE: usize = 200;
pub(super) const MAX_QUERY_VALUE_BYTES: usize = 4096;

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ImagesQuery {
    #[serde(default)]
    pub(super) filename_only: bool,
    pub(super) album: Option<String>,
    pub(super) search: Option<String>,
    #[serde(default)]
    pub(super) kind: ImageKind,
    #[serde(default)]
    pub(super) orientation: ImageOrientation,
    #[serde(default)]
    pub(super) sort: ImageSort,
    pub(super) seed: Option<String>,
    pub(super) offset: Option<usize>,
    pub(super) limit: Option<usize>,
}

#[derive(Debug)]
pub(crate) struct ImageRequest {
    pub(super) album: Option<String>,
    pub(super) search: Option<String>,
    pub(super) kind: ImageKind,
    pub(super) orientation: ImageOrientation,
    pub(super) sort: ImageSort,
    pub(super) seed: String,
    pub(super) offset: usize,
    pub(super) limit: usize,
}

impl ImagesQuery {
    pub(crate) fn normalize(self) -> Result<ImageRequest, StatusCode> {
        if [&self.album, &self.search, &self.seed]
            .into_iter()
            .flatten()
            .any(|value| value.len() > MAX_QUERY_VALUE_BYTES)
        {
            return Err(StatusCode::BAD_REQUEST);
        }

        Ok(ImageRequest {
            album: self.album.filter(|album| !album.is_empty()),
            search: self
                .search
                .as_deref()
                .map(str::trim)
                .filter(|search| !search.is_empty())
                .map(str::to_lowercase),
            kind: self.kind,
            orientation: self.orientation,
            sort: self.sort,
            seed: self.seed.unwrap_or_default(),
            offset: self.offset.unwrap_or(0),
            limit: self
                .limit
                .unwrap_or(DEFAULT_PAGE_SIZE)
                .clamp(1, MAX_PAGE_SIZE),
        })
    }
}

impl Default for ImageRequest {
    fn default() -> Self {
        Self {
            album: None,
            search: None,
            kind: ImageKind::default(),
            orientation: ImageOrientation::default(),
            sort: ImageSort::default(),
            seed: String::new(),
            offset: 0,
            limit: DEFAULT_PAGE_SIZE,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[repr(u8)]
#[serde(rename_all = "kebab-case")]
pub(super) enum ImageSort {
    #[default]
    Default,
    NameAsc,
    NameDesc,
    Newest,
    Oldest,
    Explore,
    Timeline,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[repr(u8)]
#[serde(rename_all = "kebab-case")]
pub(super) enum ImageKind {
    #[default]
    All,
    Photo,
    Live,
    Video,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[repr(u8)]
#[serde(rename_all = "kebab-case")]
pub(super) enum ImageOrientation {
    #[default]
    All,
    Landscape,
    Portrait,
    Square,
}

impl ImageRequest {
    pub(super) fn matches_filters(&self, record: &ImageRecord) -> bool {
        let kind = match self.kind {
            ImageKind::All => true,
            ImageKind::Photo => record.video.is_none() && !record.is_live(),
            ImageKind::Live => record.is_live(),
            ImageKind::Video => record.video.is_some(),
        };
        let orientation = match self.orientation {
            ImageOrientation::All => true,
            ImageOrientation::Landscape => record.width > record.height,
            ImageOrientation::Portrait => record.width < record.height,
            ImageOrientation::Square => record.width == record.height,
        };
        kind && orientation
    }
}

pub(crate) use crate::protocol::{
    GalleryImage as ImageView, GallerySummary, ImagesPage as ImagesResponse,
};

impl From<&ImageRecord> for ImageView {
    fn from(record: &ImageRecord) -> Self {
        Self {
            id: record.id.clone(),
            name: record.name.clone(),
            width: record.width,
            height: record.height,
            cloud: record.cloud.is_some(),
            original_size: record.cloud.as_ref().map(|cloud| cloud.size),
            date: record.timeline_date(),
            display: crate::heif::is_image(std::path::Path::new(&record.name))
                .then(|| format!("/api/images/{}/display", record.id)),
            video: record.video.as_ref().map(Into::into),
            companion_name: record
                .motion
                .as_ref()
                .filter(|source| source.path != record.path)
                .and_then(|source| source.path.file_name()?.to_str().map(str::to_owned)),
            motion: record
                .motion
                .as_ref()
                .map(|motion| format!("/api/images/{}/motion/original/{}", record.id, motion.id)),
        }
    }
}
