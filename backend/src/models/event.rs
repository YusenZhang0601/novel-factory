use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EventType {
    CharacterDelta,
    FactionDelta,
    LocationDelta,
    KnowledgeDelta,
    ConceptLifecycle,
    ForeshadowEvent,
    TimelineAnchor,
    ItemTransfer,
    OffscreenEvent,
    ChapterSummary,
    PublishLocked,
}

impl EventType {
    pub fn as_str(&self) -> &'static str {
        match self {
            EventType::CharacterDelta => "CHARACTER_DELTA",
            EventType::FactionDelta => "FACTION_DELTA",
            EventType::LocationDelta => "LOCATION_DELTA",
            EventType::KnowledgeDelta => "KNOWLEDGE_DELTA",
            EventType::ConceptLifecycle => "CONCEPT_LIFECYCLE",
            EventType::ForeshadowEvent => "FORESHADOW_EVENT",
            EventType::TimelineAnchor => "TIMELINE_ANCHOR",
            EventType::ItemTransfer => "ITEM_TRANSFER",
            EventType::OffscreenEvent => "OFFSCREEN_EVENT",
            EventType::ChapterSummary => "CHAPTER_SUMMARY",
            EventType::PublishLocked => "PUBLISH_LOCKED",
        }
    }
}

/// Immutable Dual-Timeline World Event stored in append-only `events.jsonl`.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct WorldEvent {
    pub id: String,
    pub event_type: EventType,
    /// Narrative order (which chapter introduced/recorded this event; 0 for canon/offscreen pre-story)
    pub chapter_index: u32,
    /// In-world chronological timestamp (default unit: days from epoch; or hours per locations.toml)
    pub world_time: f64,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub summary: String,
    /// Structured event payload (schema depends on `event_type`)
    pub payload: serde_json::Value,
    #[serde(default)]
    pub source_quote: Option<String>,
}

impl WorldEvent {
    pub fn new(
        event_type: EventType,
        chapter_index: u32,
        world_time: f64,
        summary: impl Into<String>,
        payload: serde_json::Value,
    ) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            event_type,
            chapter_index,
            world_time,
            created_at: chrono::Utc::now().to_rfc3339(),
            summary: summary.into(),
            payload,
            source_quote: None,
        }
    }
}
