use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClipKind {
    Text,
    Link,
    Code,
    Image,
}

impl ClipKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            ClipKind::Text => "text",
            ClipKind::Link => "link",
            ClipKind::Code => "code",
            ClipKind::Image => "image",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "link" | "url" => ClipKind::Link,
            "code" => ClipKind::Code,
            "image" | "img" => ClipKind::Image,
            _ => ClipKind::Text,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClipItem {
    pub id: i64,
    pub kind: ClipKind,
    pub content_text: String,
    pub preview_text: String,
    pub pin_label: Option<String>,
    pub category: String,
    pub source_app: Option<String>,
    pub source_title: Option<String>,
    pub sha256_hash: String,
    pub is_pinned: bool,
    pub pin_order: i64,
    pub image_width: Option<u32>,
    pub image_height: Option<u32>,
    pub image_bytes_len: Option<u64>,
    pub thumb_data_url: Option<String>,
    pub hit_count: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewClipInput {
    pub kind: ClipKind,
    pub content_text: String,
    pub preview_text: String,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub source_app: Option<String>,
    #[serde(default)]
    pub source_title: Option<String>,
    pub sha256_hash: String,
    #[serde(default)]
    pub image_bytes: Option<Vec<u8>>,
    #[serde(default)]
    pub image_width: Option<u32>,
    #[serde(default)]
    pub image_height: Option<u32>,
    #[serde(default)]
    pub image_bytes_len: Option<u64>,
    #[serde(default)]
    pub thumb_data_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CategoryItem {
    pub id: i64,
    pub name: String,
    pub slug: String,
    pub is_builtin: bool,
    pub sort_order: i64,
    pub clip_count: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ClipQuery {
    pub search: Option<String>,
    pub category: Option<String>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppStateSnapshot {
    pub clips: Vec<ClipItem>,
    pub pinned: Vec<ClipItem>,
    pub categories: Vec<CategoryItem>,
    pub total_count: i64,
    pub winv_active: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MigrationReport {
    pub already_ran: bool,
    pub backed_up_count: usize,
    pub imported_count: usize,
    pub backup_path: Option<String>,
    pub registry_disabled: bool,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CategoryRule {
    pub id: String,
    pub category_slug: String,
    pub match_kind: String,
    #[serde(default)]
    pub min_chars: Option<usize>,
    #[serde(default)]
    pub max_chars: Option<usize>,
    /// When true, `min_chars` matches strictly `> min_chars` and `max_chars` matches strictly `< max_chars`.
    #[serde(default)]
    pub strict_bounds: bool,
    #[serde(default)]
    pub contains: Option<String>,
    #[serde(default = "default_rule_enabled")]
    pub enabled: bool,
}

fn default_rule_enabled() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    pub theme: String,
    pub dark_mode: bool,
    #[serde(default)]
    pub glass_blur: bool,
    pub accent_color: String,
    pub translucency: u8,
    pub winv_enabled: bool,
    pub start_with_windows: bool,
    pub max_history_items: usize,
    #[serde(default = "default_hover_delay")]
    pub image_hover_delay_ms: u64,
    #[serde(default)]
    pub category_rules: Vec<CategoryRule>,
}

fn default_hover_delay() -> u64 {
    5000
}
