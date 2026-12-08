use super::GalleryImage;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagementState {
    pub favorite_ids: Vec<String>,
    #[serde(default)]
    pub favorite_albums: Vec<String>,
    #[serde(default)]
    pub private_albums: Vec<String>,
    #[serde(default)]
    pub trash_count: usize,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum SelectionKind {
    #[default]
    Images,
    Albums,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    pub ids: Vec<String>,
    #[serde(default)]
    pub kind: SelectionKind,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum BatchAction {
    Favorite,
    Move,
    Copy,
    Trash,
    Restore,
    Purge,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BatchRequest {
    pub ids: Vec<String>,
    #[serde(default)]
    pub kind: SelectionKind,
    pub action: BatchAction,
    pub destination: Option<String>,
    pub favorite: Option<bool>,
    #[serde(default, rename = "duplicateKeepers")]
    pub duplicate_keepers: Option<HashMap<String, String>>,
}

impl BatchRequest {
    pub fn new(action: BatchAction, ids: Vec<String>) -> Self {
        Self {
            ids,
            action,
            kind: SelectionKind::Images,
            destination: None,
            favorite: None,
            duplicate_keepers: None,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct BatchResult {
    pub id: String,
    pub ok: bool,
    pub error: Option<String>,
}

#[derive(Deserialize, Serialize)]
pub struct BatchResponse {
    pub results: Vec<BatchResult>,
}

#[derive(Deserialize, Serialize)]
pub struct DownloadResponse {
    pub url: String,
    #[serde(default)]
    pub size: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectoryEntry {
    pub path: String,
    pub name: String,
    #[serde(default)]
    pub directory: bool,
    #[serde(default)]
    pub has_children: bool,
    #[serde(default)]
    pub size: u64,
    pub image_id: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectoryPage {
    #[serde(default)]
    pub path: String,
    pub items: Vec<DirectoryEntry>,
    #[serde(default)]
    pub images: Vec<GalleryImage>,
    #[serde(default)]
    pub total: usize,
    pub next_offset: Option<usize>,
    #[serde(default)]
    pub truncated: bool,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DirectoryAction {
    Create,
    Rename,
    Move,
    Trash,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DirectoryInput {
    pub action: DirectoryAction,
    pub path: String,
    pub name: Option<String>,
    pub destination: Option<String>,
}

#[derive(Deserialize, Serialize)]
pub struct DirectoryResult {
    pub path: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ShareInput {
    pub path: String,
    pub shared: bool,
}
