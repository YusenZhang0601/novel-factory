use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum BookKind {
    LongForm,
    ShortStory,
}

impl Default for BookKind {
    fn default() -> Self {
        Self::LongForm
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ChapterStatus {
    Draft,
    Finalized,
    PublishedFrozen,
}

impl Default for ChapterStatus {
    fn default() -> Self {
        Self::Draft
    }
}

impl ChapterStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            ChapterStatus::Draft => "draft",
            ChapterStatus::Finalized => "finalized",
            ChapterStatus::PublishedFrozen => "published_frozen",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s {
            "finalized" => ChapterStatus::Finalized,
            "published_frozen" => ChapterStatus::PublishedFrozen,
            _ => ChapterStatus::Draft,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct BookConfig {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub kind: BookKind,
    #[serde(default = "default_genre")]
    pub genre: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_min_words")]
    pub min_words: usize,
    #[serde(default = "default_max_words")]
    pub max_words: usize,
    /// Rule 152: forbid blank lines between narrative paragraphs
    #[serde(default = "default_true")]
    pub zero_blank_lines_in_narrative: bool,
    /// Target non-protagonist POV ratio range over sliding window
    #[serde(default = "default_pov_window")]
    pub pov_window_size: usize,
    #[serde(default = "default_non_mc_min")]
    pub non_protagonist_pov_min: f64,
    #[serde(default = "default_non_mc_max")]
    pub non_protagonist_pov_max: f64,
    #[serde(default)]
    pub protagonist_id: String,
    #[serde(default = "default_prev_tail")]
    pub prev_chapter_tail_chars: usize,
    #[serde(default = "default_max_tokens_per_chapter")]
    pub max_tokens_per_chapter: u64,
    #[serde(default)]
    pub forbidden_words: Vec<String>,
    #[serde(default)]
    pub whitelist_words: Vec<String>,
    #[serde(default)]
    pub ai_cliche_patterns: Vec<String>,
    #[serde(default)]
    pub bound_references: Vec<String>,
    #[serde(default)]
    pub active_skills: Vec<String>,
    #[serde(default)]
    pub strict_entity_check: bool,
    #[serde(default)]
    pub style_sample: String,
}

fn default_genre() -> String {
    "historical_intrigue".to_string()
}
fn default_min_words() -> usize {
    2500
}
fn default_max_words() -> usize {
    8000
}
fn default_true() -> bool {
    true
}
fn default_pov_window() -> usize {
    10
}
fn default_non_mc_min() -> f64 {
    0.0
}
fn default_non_mc_max() -> f64 {
    0.6
}
fn default_prev_tail() -> usize {
    600
}
fn default_max_tokens_per_chapter() -> u64 {
    150_000
}

impl BookConfig {
    pub fn default_for(id: &str, title: &str, kind: BookKind, genre: &str) -> Self {
        Self {
            id: id.to_string(),
            title: title.to_string(),
            kind,
            genre: genre.to_string(),
            author: String::new(),
            description: String::new(),
            min_words: default_min_words(),
            max_words: default_max_words(),
            zero_blank_lines_in_narrative: true,
            pov_window_size: default_pov_window(),
            non_protagonist_pov_min: default_non_mc_min(),
            non_protagonist_pov_max: default_non_mc_max(),
            protagonist_id: String::new(),
            prev_chapter_tail_chars: default_prev_tail(),
            max_tokens_per_chapter: default_max_tokens_per_chapter(),
            forbidden_words: vec![],
            whitelist_words: vec![],
            ai_cliche_patterns: default_ai_cliches(),
            bound_references: vec![],
            active_skills: vec!["sepia-deai".to_string(), "webnovel-craft".to_string()],
            strict_entity_check: false,
            style_sample: String::new(),
        }
    }
}

pub fn default_ai_cliches() -> Vec<String> {
    vec![
        "仿佛".to_string(),
        "宛如".to_string(),
        "空气仿佛凝固".to_string(),
        "眸光一沉".to_string(),
        "不由得".to_string(),
        "嘴角微微上扬".to_string(),
        "意味深长".to_string(),
        "眼神中闪过一丝".to_string(),
        "这一刻".to_string(),
        "深深地吸了一口气".to_string(),
        "心跳加速".to_string(),
        "内心翻涌".to_string(),
        "显而易见".to_string(),
        "不可否认".to_string(),
    ]
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ChapterMeta {
    pub chapter_index: u32,
    pub title: String,
    pub status: ChapterStatus,
    pub world_time: f64,
    #[serde(default)]
    pub pov: String,
    #[serde(default)]
    pub strand: String,
    pub word_count: usize,
    pub sha256: String,
    pub updated_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub published_platform: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub published_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct BookSummary {
    pub id: String,
    pub title: String,
    pub kind: BookKind,
    pub genre: String,
    pub author: String,
    pub chapters_total: usize,
    pub frozen_count: usize,
    pub finalized_count: usize,
    pub draft_count: usize,
    pub current_arc: String,
    pub total_words: usize,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct BookDetail {
    pub summary: BookSummary,
    pub book_toml: BookConfig,
    pub compass_md: String,
    pub chapters: Vec<ChapterMeta>,
    pub bound_references: Vec<String>,
}
