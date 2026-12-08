use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum StorageProvider {
    #[default]
    OpenList,
    WebDav,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum StorageAuthMode {
    #[default]
    Password,
    Token,
    Anonymous,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StorageConfigInput {
    #[serde(default)]
    pub provider: StorageProvider,
    pub name: String,
    pub url: String,
    pub root_path: String,
    pub auth_mode: StorageAuthMode,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub secret: String,
    /// Omission preserves the saved password; an empty string clears it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub directory_password: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageConfig {
    pub configured: bool,
    #[serde(default)]
    pub provider: StorageProvider,
    pub name: String,
    pub url: String,
    pub root_path: String,
    pub auth_mode: StorageAuthMode,
    pub username: String,
    pub has_secret: bool,
    pub has_directory_password: bool,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncStatus {
    pub running: bool,
    pub scanned: usize,
    pub ready: usize,
    pub failed: usize,
    #[serde(default)]
    pub skipped: usize,
    #[serde(default)]
    pub cached: usize,
    pub error: Option<String>,
}

#[derive(Deserialize, Serialize)]
pub struct StorageConnection {
    pub connected: bool,
}
