use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::event::WorldEvent;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct VolumePlan {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub start_chapter: u32,
    #[serde(default)]
    pub end_chapter: u32,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub milestones: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ArcPlan {
    pub id: String,
    pub volume_id: String,
    pub title: String,
    #[serde(default)]
    pub start_chapter: u32,
    #[serde(default)]
    pub end_chapter: u32,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub goals: Vec<String>,
    #[serde(default)]
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SceneItem {
    pub title: String,
    #[serde(default)]
    pub summary: String,
    /// yes_but | no_and | no_but | yes_and
    #[serde(default = "default_outcome")]
    pub outcome: String,
    #[serde(default = "default_in_scene")]
    pub in_scene_ratio: f64,
}

fn default_outcome() -> String {
    "yes_but".to_string()
}
fn default_in_scene() -> f64 {
    0.75
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SceneBlueprint {
    pub chapter_index: u32,
    #[serde(default)]
    pub title: String,
    /// Physical in-world time for this chapter (supports flashbacks where world_time < previous chapter!)
    #[serde(default)]
    pub world_time: f64,
    #[serde(default)]
    pub world_time_label: String,
    /// chronological | flashback | intercut | parallel
    #[serde(default = "default_narrative_mode")]
    pub narrative_mode: String,
    #[serde(default)]
    pub pov: String,
    /// quest | fire | constellation
    #[serde(default = "default_strand")]
    pub strand: String,
    #[serde(default = "default_target_words")]
    pub target_words: usize,
    #[serde(default)]
    pub location_id: String,
    #[serde(default)]
    pub cast: Vec<String>,
    #[serde(default)]
    pub scenes: Vec<SceneItem>,
    #[serde(default)]
    pub opening_hook: String,
    #[serde(default)]
    pub closing_hook: String,
    #[serde(default)]
    pub hook_type: String,
    #[serde(default)]
    pub active_foreshadow_ids: Vec<String>,
    #[serde(default)]
    pub forbidden_disclosures: Vec<String>,
    #[serde(default)]
    pub notes: String,
}

fn default_narrative_mode() -> String {
    "chronological".to_string()
}
fn default_strand() -> String {
    "quest".to_string()
}
fn default_target_words() -> usize {
    4500
}

impl SceneBlueprint {
    pub fn empty(chapter_index: u32) -> Self {
        Self {
            chapter_index,
            title: format!("第{}章", chapter_index),
            world_time: chapter_index as f64,
            world_time_label: String::new(),
            narrative_mode: default_narrative_mode(),
            pov: String::new(),
            strand: default_strand(),
            target_words: default_target_words(),
            location_id: String::new(),
            cast: vec![],
            scenes: vec![],
            opening_hook: String::new(),
            closing_hook: String::new(),
            hook_type: String::new(),
            active_foreshadow_ids: vec![],
            forbidden_disclosures: vec![],
            notes: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct BranchOption {
    pub id: String,
    pub title: String,
    pub summary: String,
    #[serde(default)]
    pub character_cost: String,
    #[serde(default)]
    pub tension_score: i32,
    #[serde(default)]
    pub foreshadow_impact: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opening_hook: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closing_hook: Option<String>,
    pub blueprint_draft: SceneBlueprint,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct BranchSet {
    pub id: String,
    pub chapter_index: u32,
    pub base_event_count: usize,
    #[serde(default)]
    pub stale: bool,
    #[serde(default)]
    pub selected_option_id: Option<String>,
    pub created_at: String,
    pub options: Vec<BranchOption>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct WorldTickProposal {
    pub id: String,
    pub from_world_time: f64,
    pub to_world_time: f64,
    /// pending | approved | rejected
    pub status: String,
    pub created_at: String,
    #[serde(default)]
    pub reasoning: String,
    pub proposed_events: Vec<WorldEvent>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct EmotionBeat {
    pub index: u32,
    pub title: String,
    #[serde(default)]
    pub summary: String,
    /// -9..=+9
    #[serde(default)]
    pub emotion_score: i32,
    #[serde(default)]
    pub twist: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, ToSchema)]
pub struct ShortStoryPlan {
    #[serde(default)]
    pub story_core: String,
    #[serde(default)]
    pub opening_hook: String,
    #[serde(default)]
    pub protagonist_contrast: String,
    #[serde(default)]
    pub beats: Vec<EmotionBeat>,
    #[serde(default)]
    pub blurb_pack: String,
}
