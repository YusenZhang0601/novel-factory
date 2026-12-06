use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Blocking,
    Advisory,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct DiagnosticIssue {
    pub code: String,
    pub solver: String,
    pub severity: Severity,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub excerpt: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<String>,
    #[serde(default)]
    pub acknowledged: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SepiaPassResult {
    pub pass_name: String,
    pub summary: String,
    pub findings: Vec<SepiaFinding>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SepiaFinding {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    #[serde(default)]
    pub quote: String,
    pub issue: String,
    pub suggestion: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ReaderReaction {
    pub persona: String,
    pub score: i32,
    pub comment: String,
    #[serde(default)]
    pub drop_risk: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, ToSchema)]
pub struct UsageMetrics {
    pub provider: String,
    pub model: String,
    pub role: String,
    pub input_tokens: u64,
    pub cached_tokens: u64,
    pub output_tokens: u64,
    pub latency_ms: u64,
    pub cost_usd: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SolverSummary {
    pub word_count: usize,
    pub sentence_length_stddev: f64,
    pub ai_cliche_hits: usize,
    pub blocking_count: usize,
    pub advisory_count: usize,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ReviewReport {
    pub passed_blocking: bool,
    pub blocking: Vec<DiagnosticIssue>,
    pub advisory: Vec<DiagnosticIssue>,
    pub solver_summary: SolverSummary,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sepia_passes: Option<Vec<SepiaPassResult>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reader_reactions: Option<Vec<ReaderReaction>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage: Option<UsageMetrics>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct DiffHunk {
    pub id: String,
    pub start_line: usize,
    pub end_line: usize,
    pub original_text: String,
    pub revised_text: String,
    #[serde(default)]
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct InlineAnnotation {
    pub id: String,
    #[serde(default)]
    pub start_offset: usize,
    #[serde(default)]
    pub end_offset: usize,
    pub selected_text: String,
    pub comment: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct AffectedChapter {
    pub chapter_index: u32,
    pub reasons: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ImpactReport {
    pub chapter_index: u32,
    pub affected_chapters: Vec<AffectedChapter>,
    pub dependent_events_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RunRecord {
    pub run_id: String,
    pub book_id: String,
    pub chapter_index: Option<u32>,
    pub step: String,
    pub created_at: String,
    pub usage: UsageMetrics,
    #[serde(default)]
    pub status: String,
}
