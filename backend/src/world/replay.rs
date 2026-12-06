use crate::models::canon::CanonBundle;
use crate::models::event::{EventType, WorldEvent};
use crate::models::review::{AffectedChapter, ImpactReport};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use utoipa::ToSchema;

#[derive(Debug, Clone, Copy)]
pub enum SliceQuery {
    Chapter(u32),
    WorldTime(f64),
    Dual { chapter: u32, world_time: f64 },
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CharacterSnapshot {
    pub id: String,
    pub name: String,
    pub aliases: Vec<String>,
    pub computed_age: i32,
    pub alive: bool,
    pub status: String,
    pub location_id: String,
    pub title: String,
    pub faction_id: String,
    pub mood: String,
    pub injuries: Vec<String>,
    pub known_secrets_count: usize,
    pub last_event_time: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct FactionSnapshot {
    pub id: String,
    pub name: String,
    pub power_level: i32,
    pub headquarters: String,
    pub allies: Vec<String>,
    pub enemies: Vec<String>,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct LocationSnapshot {
    pub id: String,
    pub name: String,
    pub region: String,
    pub controlling_faction: String,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ItemSnapshot {
    pub id: String,
    pub name: String,
    pub holder: String,
    pub status: String,
    pub location_id: String,
    pub last_transfer_time: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct WorldStateSnapshot {
    pub axis: String,
    pub chapter_index: u32,
    pub world_time: f64,
    pub characters: Vec<CharacterSnapshot>,
    pub factions: Vec<FactionSnapshot>,
    pub locations: Vec<LocationSnapshot>,
    pub items: Vec<ItemSnapshot>,
    pub recent_events: Vec<WorldEvent>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CharKnowledgeRecord {
    pub learned_at_time: f64,
    pub learned_at_chapter: u32,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SecretEntry {
    pub id: String,
    pub title: String,
    pub summary: String,
    pub origin_location: String,
    pub occurred_at_time: f64,
    pub author_truth: bool,
    pub reader_known: bool,
    pub leak_markers: Vec<String>,
    pub char_known: HashMap<String, CharKnowledgeRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ForeshadowHistoryItem {
    pub chapter_index: u32,
    pub world_time: f64,
    pub action: String,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ForeshadowEntry {
    pub id: String,
    pub title: String,
    /// planted | advanced | paid_off | deferred | overdue
    pub status: String,
    pub planted_chapter: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub due_chapter: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payoff_chapter: Option<u32>,
    pub description: String,
    pub history: Vec<ForeshadowHistoryItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ConceptEntry {
    pub id: String,
    pub name: String,
    pub aliases: Vec<String>,
    /// emerged | named | public | authorized
    pub stage: String,
    pub effective_chapter: u32,
    pub effective_time: f64,
    pub available_at_slice: bool,
}

/// Filters and orders events according to the requested slice axis.
/// Crucially guarantees NO LOOK-AHEAD: events with `world_time > target_world_time`
/// never bleed into physical world state (including flashback scenes!).
pub fn resolve_slice_bounds(events: &[WorldEvent], query: SliceQuery) -> (String, u32, f64) {
    match query {
        SliceQuery::Dual {
            chapter,
            world_time,
        } => ("dual".to_string(), chapter, world_time),
        SliceQuery::WorldTime(t) => {
            let max_ch = events
                .iter()
                .filter(|e| e.world_time <= t)
                .map(|e| e.chapter_index)
                .max()
                .unwrap_or(0);
            ("world_time".to_string(), max_ch, t)
        }
        SliceQuery::Chapter(n) => {
            // Find chapter N's own world_time if recorded, otherwise max world_time of events <= N
            let ch_time = events
                .iter()
                .rev()
                .find(|e| e.chapter_index == n && e.event_type == EventType::ChapterSummary)
                .or_else(|| events.iter().rev().find(|e| e.chapter_index == n))
                .map(|e| e.world_time)
                .unwrap_or_else(|| {
                    events
                        .iter()
                        .filter(|e| e.chapter_index <= n)
                        .map(|e| e.world_time)
                        .fold(f64::NEG_INFINITY, f64::max)
                });
            let resolved_t = if ch_time.is_finite() {
                ch_time
            } else {
                n as f64
            };
            ("chapter".to_string(), n, resolved_t)
        }
    }
}

/// Returns events strictly in physical causal past for a given slice, ordered chronologically by `world_time`.
pub fn causal_events_for_slice<'a>(
    events: &'a [WorldEvent],
    query: SliceQuery,
) -> (String, u32, f64, Vec<&'a WorldEvent>) {
    let (axis, chapter_index, world_time) = resolve_slice_bounds(events, query);
    let mut filtered: Vec<&WorldEvent> = events
        .iter()
        .filter(|ev| match query {
            SliceQuery::WorldTime(t) => ev.world_time <= t + 1e-9,
            SliceQuery::Chapter(n) => {
                ev.chapter_index <= n && ev.world_time <= world_time + 1e-9
            }
            SliceQuery::Dual {
                chapter,
                world_time: t,
            } => ev.world_time <= t + 1e-9 && (ev.chapter_index == 0 || ev.chapter_index <= chapter),
        })
        .collect();

    // Physical world state must always be integrated in chronological world_time order!
    filtered.sort_by(|a, b| {
        a.world_time
            .partial_cmp(&b.world_time)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.chapter_index.cmp(&b.chapter_index))
    });

    (axis, chapter_index, world_time, filtered)
}

/// Replays complete world state (characters with computed age, factions, locations, unique items) at a slice.
pub fn replay_world_state(
    canon: &CanonBundle,
    events: &[WorldEvent],
    query: SliceQuery,
) -> WorldStateSnapshot {
    let (axis, chapter_index, world_time, causal) = causal_events_for_slice(events, query);

    let mut chars: BTreeMap<String, CharacterSnapshot> = BTreeMap::new();
    for c in &canon.characters {
        let age = c.compute_age(
            world_time,
            &canon.world_laws.calendar,
            &canon.locations.time_unit,
        );
        chars.insert(
            c.id.clone(),
            CharacterSnapshot {
                id: c.id.clone(),
                name: c.name.clone(),
                aliases: c.aliases.clone(),
                computed_age: age,
                alive: true,
                status: "active".to_string(),
                location_id: c.initial_location.clone(),
                title: c.initial_title.clone(),
                faction_id: c.faction_id.clone(),
                mood: String::new(),
                injuries: vec![],
                known_secrets_count: 0,
                last_event_time: 0.0,
            },
        );
    }

    let mut factions: BTreeMap<String, FactionSnapshot> = BTreeMap::new();
    for f in &canon.factions {
        factions.insert(
            f.id.clone(),
            FactionSnapshot {
                id: f.id.clone(),
                name: f.name.clone(),
                power_level: f.power_level,
                headquarters: f.headquarters.clone(),
                allies: f.allies.clone(),
                enemies: f.enemies.clone(),
                summary: f.summary.clone(),
            },
        );
    }

    let mut locations: BTreeMap<String, LocationSnapshot> = BTreeMap::new();
    for l in &canon.locations.nodes {
        locations.insert(
            l.id.clone(),
            LocationSnapshot {
                id: l.id.clone(),
                name: l.name.clone(),
                region: l.region.clone(),
                controlling_faction: l.controlling_faction.clone(),
                status: if l.status.is_empty() {
                    "normal".to_string()
                } else {
                    l.status.clone()
                },
            },
        );
    }

    let mut items: BTreeMap<String, ItemSnapshot> = BTreeMap::new();
    let mut char_secrets: HashMap<String, HashSet<String>> = HashMap::new();

    for ev in &causal {
        match ev.event_type {
            EventType::CharacterDelta => {
                if let Some(cid) = ev.payload.get("character_id").and_then(|v| v.as_str()) {
                    let entry = chars.entry(cid.to_string()).or_insert_with(|| {
                        CharacterSnapshot {
                            id: cid.to_string(),
                            name: ev
                                .payload
                                .get("name")
                                .and_then(|v| v.as_str())
                                .unwrap_or(cid)
                                .to_string(),
                            aliases: vec![],
                            computed_age: 0,
                            alive: true,
                            status: "active".to_string(),
                            location_id: String::new(),
                            title: String::new(),
                            faction_id: String::new(),
                            mood: String::new(),
                            injuries: vec![],
                            known_secrets_count: 0,
                            last_event_time: ev.world_time,
                        }
                    });
                    if let Some(loc) = ev.payload.get("location_id").and_then(|v| v.as_str()) {
                        if !loc.is_empty() {
                            entry.location_id = loc.to_string();
                        }
                    }
                    if let Some(st) = ev.payload.get("status").and_then(|v| v.as_str()) {
                        entry.status = st.to_string();
                        match st {
                            "dead" | "deceased" => entry.alive = false,
                            "alive" | "active" | "resurrected" | "released" => entry.alive = true,
                            _ => {}
                        }
                    }
                    if let Some(alive) = ev.payload.get("alive").and_then(|v| v.as_bool()) {
                        entry.alive = alive;
                        if !alive {
                            entry.status = "dead".to_string();
                        }
                    }
                    if let Some(title) = ev.payload.get("title").and_then(|v| v.as_str()) {
                        entry.title = title.to_string();
                    }
                    if let Some(fid) = ev.payload.get("faction_id").and_then(|v| v.as_str()) {
                        entry.faction_id = fid.to_string();
                    }
                    if let Some(mood) = ev.payload.get("mood").and_then(|v| v.as_str()) {
                        entry.mood = mood.to_string();
                    }
                    if let Some(inj) = ev.payload.get("injury").and_then(|v| v.as_str()) {
                        if !inj.is_empty() && !entry.injuries.contains(&inj.to_string()) {
                            entry.injuries.push(inj.to_string());
                        }
                    }
                    entry.last_event_time = ev.world_time;
                }
            }
            EventType::FactionDelta => {
                if let Some(fid) = ev.payload.get("faction_id").and_then(|v| v.as_str()) {
                    let entry = factions.entry(fid.to_string()).or_insert_with(|| FactionSnapshot {
                        id: fid.to_string(),
                        name: ev
                            .payload
                            .get("name")
                            .and_then(|v| v.as_str())
                            .unwrap_or(fid)
                            .to_string(),
                        power_level: 50,
                        headquarters: String::new(),
                        allies: vec![],
                        enemies: vec![],
                        summary: String::new(),
                    });
                    if let Some(delta) = ev.payload.get("power_delta").and_then(|v| v.as_i64()) {
                        entry.power_level += delta as i32;
                    }
                    if let Some(pl) = ev.payload.get("power_level").and_then(|v| v.as_i64()) {
                        entry.power_level = pl as i32;
                    }
                    if let Some(ally) = ev.payload.get("add_ally").and_then(|v| v.as_str()) {
                        if !entry.allies.contains(&ally.to_string()) {
                            entry.allies.push(ally.to_string());
                        }
                        entry.enemies.retain(|e| e != ally);
                    }
                    if let Some(enemy) = ev.payload.get("add_enemy").and_then(|v| v.as_str()) {
                        if !entry.enemies.contains(&enemy.to_string()) {
                            entry.enemies.push(enemy.to_string());
                        }
                        entry.allies.retain(|a| a != enemy);
                    }
                }
            }
            EventType::LocationDelta => {
                if let Some(lid) = ev.payload.get("location_id").and_then(|v| v.as_str()) {
                    let entry = locations
                        .entry(lid.to_string())
                        .or_insert_with(|| LocationSnapshot {
                            id: lid.to_string(),
                            name: ev
                                .payload
                                .get("name")
                                .and_then(|v| v.as_str())
                                .unwrap_or(lid)
                                .to_string(),
                            region: String::new(),
                            controlling_faction: String::new(),
                            status: "normal".to_string(),
                        });
                    if let Some(st) = ev.payload.get("status").and_then(|v| v.as_str()) {
                        entry.status = st.to_string();
                    }
                    if let Some(cf) = ev.payload.get("controlling_faction").and_then(|v| v.as_str()) {
                        entry.controlling_faction = cf.to_string();
                    }
                }
            }
            EventType::ItemTransfer => {
                if let Some(item_id) = ev.payload.get("item_id").and_then(|v| v.as_str()) {
                    let item_name = ev
                        .payload
                        .get("item_name")
                        .and_then(|v| v.as_str())
                        .unwrap_or(item_id)
                        .to_string();
                    let to_holder = ev
                        .payload
                        .get("to_holder")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    let status = ev
                        .payload
                        .get("status")
                        .and_then(|v| v.as_str())
                        .unwrap_or("held")
                        .to_string();
                    let loc = ev
                        .payload
                        .get("location_id")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    items.insert(
                        item_id.to_string(),
                        ItemSnapshot {
                            id: item_id.to_string(),
                            name: item_name,
                            holder: to_holder,
                            status,
                            location_id: loc,
                            last_transfer_time: ev.world_time,
                        },
                    );
                }
            }
            EventType::KnowledgeDelta => {
                if let Some(sid) = ev.payload.get("secret_id").and_then(|v| v.as_str()) {
                    if let Some(cid) = ev.payload.get("character_id").and_then(|v| v.as_str()) {
                        let knows = ev
                            .payload
                            .get("knows")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(true);
                        if knows {
                            char_secrets
                                .entry(cid.to_string())
                                .or_default()
                                .insert(sid.to_string());
                        }
                    }
                }
            }
            _ => {}
        }
    }

    for (cid, secrets) in &char_secrets {
        if let Some(c) = chars.get_mut(cid) {
            c.known_secrets_count = secrets.len();
        }
    }

    let recent_events: Vec<WorldEvent> = causal.into_iter().rev().take(30).cloned().collect();

    WorldStateSnapshot {
        axis,
        chapter_index,
        world_time,
        characters: chars.into_values().collect(),
        factions: factions.into_values().collect(),
        locations: locations.into_values().collect(),
        items: items.into_values().collect(),
        recent_events,
    }
}

/// Builds the 3-layer Epistemic Secret Matrix (`author_truth`, `reader_known`, `char_known`) at a slice.
pub fn replay_secrets_matrix(events: &[WorldEvent], query: SliceQuery) -> Vec<SecretEntry> {
    let (_, chapter_index, world_time) = resolve_slice_bounds(events, query);
    let mut map: BTreeMap<String, SecretEntry> = BTreeMap::new();

    // Sort chronologically for deterministic replay
    let mut ordered: Vec<&WorldEvent> = events
        .iter()
        .filter(|e| e.event_type == EventType::KnowledgeDelta)
        .collect();
    ordered.sort_by(|a, b| {
        a.world_time
            .partial_cmp(&b.world_time)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.chapter_index.cmp(&b.chapter_index))
    });

    for ev in ordered {
        let Some(sid) = ev.payload.get("secret_id").and_then(|v| v.as_str()) else {
            continue;
        };

        let entry = map.entry(sid.to_string()).or_insert_with(|| SecretEntry {
            id: sid.to_string(),
            title: ev
                .payload
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or(sid)
                .to_string(),
            summary: ev.summary.clone(),
            origin_location: ev
                .payload
                .get("origin_location")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            occurred_at_time: ev
                .payload
                .get("occurred_at_time")
                .and_then(|v| v.as_f64())
                .unwrap_or(ev.world_time),
            author_truth: false,
            reader_known: false,
            leak_markers: vec![],
            char_known: HashMap::new(),
        });

        if let Some(markers) = ev.payload.get("leak_markers").and_then(|v| v.as_array()) {
            for m in markers {
                if let Some(s) = m.as_str() {
                    if !s.is_empty() && !entry.leak_markers.contains(&s.to_string()) {
                        entry.leak_markers.push(s.to_string());
                    }
                }
            }
        }
        if let Some(orig) = ev.payload.get("origin_location").and_then(|v| v.as_str()) {
            if !orig.is_empty() {
                entry.origin_location = orig.to_string();
            }
        }
        if let Some(occ) = ev.payload.get("occurred_at_time").and_then(|v| v.as_f64()) {
            entry.occurred_at_time = occ;
        }

        // Physical truth & character knowledge depend on `world_time <= slice_world_time`
        if ev.world_time <= world_time + 1e-9 {
            if ev
                .payload
                .get("author_truth")
                .and_then(|v| v.as_bool())
                .unwrap_or(true)
            {
                entry.author_truth = true;
            }
            if let Some(cid) = ev.payload.get("character_id").and_then(|v| v.as_str()) {
                let knows = ev
                    .payload
                    .get("knows")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(true);
                if knows {
                    entry.char_known.insert(
                        cid.to_string(),
                        CharKnowledgeRecord {
                            learned_at_time: ev.world_time,
                            learned_at_chapter: ev.chapter_index,
                            source: ev
                                .payload
                                .get("source")
                                .and_then(|v| v.as_str())
                                .unwrap_or("observed")
                                .to_string(),
                        },
                    );
                }
            }
        }

        // Reader knowledge depends on narrative `chapter_index <= slice_chapter`
        if ev.chapter_index <= chapter_index {
            if ev
                .payload
                .get("reader_known")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
            {
                entry.reader_known = true;
            }
        }
    }

    map.into_values().collect()
}

/// Builds the Foreshadow Ledger across all chapters (marking overdue items against `current_chapter`).
pub fn replay_foreshadow_ledger(events: &[WorldEvent], current_chapter: u32) -> Vec<ForeshadowEntry> {
    let mut map: BTreeMap<String, ForeshadowEntry> = BTreeMap::new();
    for ev in events
        .iter()
        .filter(|e| e.event_type == EventType::ForeshadowEvent)
    {
        let Some(fid) = ev.payload.get("foreshadow_id").and_then(|v| v.as_str()) else {
            continue;
        };
        let action = ev
            .payload
            .get("action")
            .and_then(|v| v.as_str())
            .unwrap_or("plant");
        let entry = map.entry(fid.to_string()).or_insert_with(|| ForeshadowEntry {
            id: fid.to_string(),
            title: ev
                .payload
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or(fid)
                .to_string(),
            status: "planted".to_string(),
            planted_chapter: ev.chapter_index,
            due_chapter: ev
                .payload
                .get("due_chapter")
                .and_then(|v| v.as_u64())
                .map(|x| x as u32),
            payoff_chapter: None,
            description: ev.summary.clone(),
            history: vec![],
        });

        match action {
            "plant" => {
                entry.status = "planted".to_string();
                entry.planted_chapter = ev.chapter_index;
            }
            "advance" => {
                if entry.status != "paid_off" {
                    entry.status = "advanced".to_string();
                }
            }
            "payoff" => {
                entry.status = "paid_off".to_string();
                entry.payoff_chapter = Some(ev.chapter_index);
            }
            "defer" => {
                if entry.status != "paid_off" {
                    entry.status = "deferred".to_string();
                }
            }
            _ => {}
        }

        if let Some(due) = ev.payload.get("due_chapter").and_then(|v| v.as_u64()) {
            entry.due_chapter = Some(due as u32);
        }

        entry.history.push(ForeshadowHistoryItem {
            chapter_index: ev.chapter_index,
            world_time: ev.world_time,
            action: action.to_string(),
            note: ev.summary.clone(),
        });
    }

    for entry in map.values_mut() {
        if entry.status != "paid_off" {
            if let Some(due) = entry.due_chapter {
                if current_chapter > due {
                    entry.status = "overdue".to_string();
                }
            }
        }
    }

    map.into_values().collect()
}

/// Builds the Concept Lifecycle table indicating availability at a given `(chapter, world_time)` slice.
pub fn replay_concepts(events: &[WorldEvent], query: SliceQuery) -> Vec<ConceptEntry> {
    let (_, slice_chapter, slice_world_time) = resolve_slice_bounds(events, query);
    let mut map: BTreeMap<String, ConceptEntry> = BTreeMap::new();

    for ev in events
        .iter()
        .filter(|e| e.event_type == EventType::ConceptLifecycle)
    {
        let Some(cid) = ev.payload.get("concept_id").and_then(|v| v.as_str()) else {
            continue;
        };
        let name = ev
            .payload
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or(cid)
            .to_string();
        let stage = ev
            .payload
            .get("stage")
            .and_then(|v| v.as_str())
            .unwrap_or("emerged")
            .to_string();
        let effective_chapter = ev
            .payload
            .get("effective_chapter")
            .and_then(|v| v.as_u64())
            .map(|x| x as u32)
            .unwrap_or(ev.chapter_index);
        let effective_time = ev
            .payload
            .get("effective_time")
            .and_then(|v| v.as_f64())
            .unwrap_or(ev.world_time);
        let aliases: Vec<String> = ev
            .payload
            .get("aliases")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|x| x.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default();

        let available = match query {
            SliceQuery::WorldTime(t) => effective_time <= t + 1e-9,
            SliceQuery::Dual { world_time: t, .. } => effective_time <= t + 1e-9,
            SliceQuery::Chapter(_) => {
                effective_time <= slice_world_time + 1e-9 && effective_chapter <= slice_chapter
            }
        };

        let entry = map.entry(cid.to_string()).or_insert_with(|| ConceptEntry {
            id: cid.to_string(),
            name: name.clone(),
            aliases: aliases.clone(),
            stage: stage.clone(),
            effective_chapter,
            effective_time,
            available_at_slice: available,
        });

        // Preserve earliest effective time/chapter when concept progresses through later stages
        if effective_time < entry.effective_time {
            entry.effective_time = effective_time;
        }
        if effective_chapter < entry.effective_chapter {
            entry.effective_chapter = effective_chapter;
        }
        for a in aliases {
            if !entry.aliases.contains(&a) {
                entry.aliases.push(a);
            }
        }
        if available {
            entry.stage = stage;
            entry.available_at_slice = true;
        }
    }

    map.into_values().collect()
}

/// Computes downstream impact analysis when reopening a finalized chapter `chapter_index`.
pub fn analyze_chapter_impact(events: &[WorldEvent], chapter_index: u32) -> ImpactReport {
    let mut touched_entities: HashSet<String> = HashSet::new();
    let mut touched_keys: HashSet<String> = HashSet::new();

    for ev in events.iter().filter(|e| e.chapter_index == chapter_index) {
        for field in [
            "character_id",
            "faction_id",
            "location_id",
            "item_id",
            "secret_id",
            "foreshadow_id",
            "concept_id",
        ] {
            if let Some(val) = ev.payload.get(field).and_then(|v| v.as_str()) {
                touched_entities.insert(format!("{field}:{val}"));
                touched_keys.insert(val.to_string());
            }
        }
    }

    let mut affected: BTreeMap<u32, Vec<String>> = BTreeMap::new();
    let mut dependent_events_count = 0usize;

    for ev in events.iter().filter(|e| e.chapter_index > chapter_index) {
        let mut matched_reasons = Vec::new();
        for field in [
            "character_id",
            "faction_id",
            "location_id",
            "item_id",
            "secret_id",
            "foreshadow_id",
            "concept_id",
        ] {
            if let Some(val) = ev.payload.get(field).and_then(|v| v.as_str()) {
                let tag = format!("{field}:{val}");
                if touched_entities.contains(&tag) {
                    matched_reasons.push(format!(
                        "Depends on {} '{}' modified in ch{:03} ({})",
                        field, val, chapter_index, ev.summary
                    ));
                }
            }
        }
        if !matched_reasons.is_empty() {
            dependent_events_count += 1;
            let entry = affected.entry(ev.chapter_index).or_default();
            for r in matched_reasons {
                if !entry.contains(&r) {
                    entry.push(r);
                }
            }
        }
    }

    ImpactReport {
        chapter_index,
        affected_chapters: affected
            .into_iter()
            .map(|(ch, reasons)| AffectedChapter {
                chapter_index: ch,
                reasons,
            })
            .collect(),
        dependent_events_count,
    }
}
