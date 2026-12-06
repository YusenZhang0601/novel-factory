use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CalendarSpec {
    #[serde(default = "default_era_name")]
    pub era_name: String,
    #[serde(default = "default_epoch_year")]
    pub epoch_year: i32,
    #[serde(default = "default_days_per_year")]
    pub days_per_year: f64,
    /// "nominal_sui" (Chinese 虚岁 = year_diff + 1) or "exact_years"
    #[serde(default = "default_age_mode")]
    pub age_mode: String,
}

fn default_era_name() -> String {
    "Year".to_string()
}
fn default_epoch_year() -> i32 {
    1
}
fn default_days_per_year() -> f64 {
    365.0
}
fn default_age_mode() -> String {
    "exact_years".to_string()
}

impl Default for CalendarSpec {
    fn default() -> Self {
        Self {
            era_name: default_era_name(),
            epoch_year: default_epoch_year(),
            days_per_year: default_days_per_year(),
            age_mode: default_age_mode(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct WorldLawRule {
    pub id: String,
    pub name: String,
    pub category: String,
    pub description: String,
    #[serde(default)]
    pub hard_constraint: bool,
}

/// Generalized World Laws — works for historical, xianxia/cultivation, sci-fi, urban, fantasy.
#[derive(Debug, Clone, Serialize, Deserialize, Default, ToSchema)]
pub struct WorldLaws {
    #[serde(default)]
    pub world_name: String,
    #[serde(default)]
    pub setting_type: String,
    #[serde(default)]
    pub calendar: CalendarSpec,
    /// Whether instantaneous travel (teleportation/portal) is permitted by default
    #[serde(default)]
    pub allow_instant_travel: bool,
    /// Whether instantaneous long-range communication (radio/telepathy/jade slip) is permitted
    #[serde(default)]
    pub allow_instant_comms: bool,
    /// Default courier/message travel mode name in locations.toml
    #[serde(default = "default_comms_mode")]
    pub default_comms_mode: String,
    /// Default character travel mode name in locations.toml
    #[serde(default = "default_travel_mode")]
    pub default_travel_mode: String,
    /// Global forbidden terms / anachronisms for this world
    #[serde(default)]
    pub forbidden_terms: Vec<String>,
    /// Named world law rules (cultivation realms, bureaucratic ranks, FTL costs, magic prices, etc.)
    #[serde(default)]
    pub rules: Vec<WorldLawRule>,
    /// Freeform key-value metadata for arbitrary genre systems
    #[serde(default)]
    pub metadata: HashMap<String, String>,
}

fn default_comms_mode() -> String {
    "fast_courier".to_string()
}
fn default_travel_mode() -> String {
    "normal".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct LocationNode {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub aliases: Vec<String>,
    #[serde(default)]
    pub region: String,
    #[serde(default)]
    pub controlling_faction: String,
    #[serde(default)]
    pub features: String,
    #[serde(default)]
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct TravelEdge {
    pub from: String,
    pub to: String,
    /// Mode such as "normal", "fast_courier", "army", "ship", "sword_flight", "warp"
    #[serde(default = "default_travel_mode")]
    pub mode: String,
    /// Minimum travel duration in world_time hours (world_time unit = hours or days; converted consistently)
    pub min_hours: f64,
    #[serde(default = "default_bidirectional")]
    pub bidirectional: bool,
}

fn default_bidirectional() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, ToSchema)]
pub struct LocationGraph {
    /// Unit of `world_time` across events: "days" (default) or "hours"
    #[serde(default = "default_time_unit")]
    pub time_unit: String,
    #[serde(default)]
    pub nodes: Vec<LocationNode>,
    #[serde(default)]
    pub edges: Vec<TravelEdge>,
}

fn default_time_unit() -> String {
    "days".to_string()
}

impl LocationGraph {
    pub fn world_time_delta_to_hours(&self, delta: f64) -> f64 {
        if self.time_unit.eq_ignore_ascii_case("hours") {
            delta
        } else {
            delta * 24.0
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct Faction {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub aliases: Vec<String>,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub goals: Vec<String>,
    #[serde(default)]
    pub resources: HashMap<String, String>,
    #[serde(default)]
    pub allies: Vec<String>,
    #[serde(default)]
    pub enemies: Vec<String>,
    #[serde(default)]
    pub headquarters: String,
    #[serde(default)]
    pub power_level: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, ToSchema)]
pub struct PersonalitySliders {
    /// 0..=100 pragmatic <-> idealistic
    #[serde(default = "default_slider")]
    pub pragmatism: i32,
    /// 0..=100 cautious <-> bold
    #[serde(default = "default_slider")]
    pub boldness: i32,
    /// 0..=100 guarded <-> empathetic
    #[serde(default = "default_slider")]
    pub empathy: i32,
}

fn default_slider() -> i32 {
    50
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, ToSchema)]
pub struct CharacterTimelineMilestone {
    pub year: i32,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct Character {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub aliases: Vec<String>,
    /// Birth year in the book's calendar epoch (e.g., 1400 or -20)
    pub birth_year: i32,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub faction_id: String,
    #[serde(default)]
    pub initial_location: String,
    #[serde(default)]
    pub initial_title: String,
    #[serde(default)]
    pub sliders: PersonalitySliders,
    #[serde(default)]
    pub ghost: String,
    #[serde(default)]
    pub wound: String,
    #[serde(default)]
    pub lie: String,
    #[serde(default)]
    pub want: String,
    #[serde(default)]
    pub need: String,
    #[serde(default)]
    pub voice_fingerprint: String,
    #[serde(default)]
    pub sample_lines: Vec<String>,
    #[serde(default)]
    pub hard_constraints: Vec<String>,
    #[serde(default)]
    pub timeline: Vec<CharacterTimelineMilestone>,
}

impl Character {
    /// Computes character age deterministically at a given `world_time`.
    pub fn compute_age(&self, world_time: f64, calendar: &CalendarSpec, time_unit: &str) -> i32 {
        let days = if time_unit.eq_ignore_ascii_case("hours") {
            world_time / 24.0
        } else {
            world_time
        };
        let days_per_year = if calendar.days_per_year > 0.0 {
            calendar.days_per_year
        } else {
            365.0
        };
        let elapsed_years = (days / days_per_year).floor() as i32;
        let current_year = calendar.epoch_year + elapsed_years;
        let raw_diff = current_year - self.birth_year;
        if calendar.age_mode.eq_ignore_ascii_case("nominal_sui") {
            raw_diff + 1
        } else {
            raw_diff
        }
    }

    pub fn all_names(&self) -> Vec<&str> {
        let mut names = Vec::with_capacity(1 + self.aliases.len());
        names.push(self.name.as_str());
        for a in &self.aliases {
            if !a.trim().is_empty() {
                names.push(a.as_str());
            }
        }
        names
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, ToSchema)]
pub struct CanonBundle {
    pub world_laws: WorldLaws,
    pub locations: LocationGraph,
    pub factions: Vec<Faction>,
    pub characters: Vec<Character>,
    pub style_bible_md: String,
}
