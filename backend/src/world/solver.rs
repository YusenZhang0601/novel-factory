use crate::models::book::{BookConfig, ChapterMeta};
use crate::models::canon::{CanonBundle, LocationGraph};
use crate::models::event::{EventType, WorldEvent};
use crate::models::plan::SceneBlueprint;
use crate::models::review::{DiagnosticIssue, ReviewReport, Severity, SolverSummary};
use crate::storage::count_words;
use crate::world::replay::{replay_concepts, replay_secrets_matrix, replay_world_state, SliceQuery};
use regex::Regex;
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap, HashSet};
use std::sync::OnceLock;

#[derive(Debug, Clone)]
pub struct SolverInput<'a> {
    pub book_cfg: &'a BookConfig,
    pub canon: &'a CanonBundle,
    pub existing_events: &'a [WorldEvent],
    pub existing_chapters: &'a [ChapterMeta],
    pub chapter_index: u32,
    pub world_time: f64,
    pub blueprint: Option<&'a SceneBlueprint>,
    pub draft_text: &'a str,
    pub proposed_events: &'a [WorldEvent],
    pub ack_advisory_codes: &'a [String],
    pub enforce_word_count: bool,
}

#[derive(Clone, Debug)]
struct HeapNode {
    cost: f64,
    node: String,
}

impl PartialEq for HeapNode {
    fn eq(&self, other: &Self) -> bool {
        self.cost == other.cost && self.node == other.node
    }
}
impl Eq for HeapNode {}
impl Ord for HeapNode {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .cost
            .partial_cmp(&self.cost)
            .unwrap_or(Ordering::Equal)
            .then_with(|| self.node.cmp(&other.node))
    }
}
impl PartialOrd for HeapNode {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Resolves a location identifier, canonical name, or alias to its canonical node ID.
pub fn resolve_location_id(graph: &LocationGraph, raw: &str) -> String {
    let trimmed = raw.trim();
    for n in &graph.nodes {
        if n.id.eq_ignore_ascii_case(trimmed)
            || n.name == trimmed
            || n.aliases.iter().any(|a| a == trimmed)
        {
            return n.id.clone();
        }
    }
    trimmed.to_string()
}

/// Dijkstra shortest travel time (in hours) between two locations on `locations.toml`.
/// When `mode_filter` is `Some(m)`, prefers edges matching `m` (falling back to any edge if no edge of `m` exists in the graph).
pub fn min_travel_hours(
    graph: &LocationGraph,
    from_raw: &str,
    to_raw: &str,
    mode_filter: Option<&str>,
) -> Option<(f64, Vec<String>)> {
    let from = resolve_location_id(graph, from_raw);
    let to = resolve_location_id(graph, to_raw);
    if from.is_empty() || to.is_empty() {
        return None;
    }
    if from == to {
        return Some((0.0, vec![from]));
    }

    let has_mode = mode_filter
        .map(|m| graph.edges.iter().any(|e| e.mode.eq_ignore_ascii_case(m)))
        .unwrap_or(false);

    let mut adj: HashMap<String, Vec<(String, f64)>> = HashMap::new();
    for edge in &graph.edges {
        if let Some(m) = mode_filter {
            if has_mode && !edge.mode.eq_ignore_ascii_case(m) {
                continue;
            }
        }
        let u = resolve_location_id(graph, &edge.from);
        let v = resolve_location_id(graph, &edge.to);
        adj.entry(u.clone()).or_default().push((v.clone(), edge.min_hours));
        if edge.bidirectional {
            adj.entry(v).or_default().push((u, edge.min_hours));
        }
    }

    let mut dist: HashMap<String, f64> = HashMap::new();
    let mut prev: HashMap<String, String> = HashMap::new();
    let mut heap = BinaryHeap::new();

    dist.insert(from.clone(), 0.0);
    heap.push(HeapNode {
        cost: 0.0,
        node: from.clone(),
    });

    while let Some(HeapNode { cost, node }) = heap.pop() {
        if node == to {
            let mut path = vec![to.clone()];
            let mut cur = to.clone();
            while let Some(p) = prev.get(&cur) {
                path.push(p.clone());
                cur = p.clone();
            }
            path.reverse();
            return Some((cost, path));
        }
        if let Some(&best) = dist.get(&node) {
            if cost > best + 1e-9 {
                continue;
            }
        }
        if let Some(neighbors) = adj.get(&node) {
            for (next, w) in neighbors {
                let next_cost = cost + *w;
                let better = dist
                    .get(next)
                    .map(|&cur| next_cost + 1e-9 < cur)
                    .unwrap_or(true);
                if better {
                    dist.insert(next.clone(), next_cost);
                    prev.insert(next.clone(), node.clone());
                    heap.push(HeapNode {
                        cost: next_cost,
                        node: next.clone(),
                    });
                }
            }
        }
    }

    None
}

/// Runs ALL 5 Deterministic World-Law Conservation Solvers + Mechanical & Advisory Checks in milliseconds.
pub fn run_all_solvers(input: &SolverInput<'_>) -> ReviewReport {
    let start = std::time::Instant::now();
    let mut issues: Vec<DiagnosticIssue> = Vec::new();

    // Solver 1: No Look-Ahead
    check_no_look_ahead(input, &mut issues);

    // Solver 2: Spacetime Reachability / CFL Check
    check_spacetime_cfl(input, &mut issues);

    // Solver 3: Entity Liveness & Unique Item Conservation
    check_liveness_and_items(input, &mut issues);

    // Solver 4: Epistemic Light-Cone (Secret Matrix + Message Propagation)
    check_epistemic_light_cone(input, &mut issues);

    // Solver 5: Chronology, Auto-Calculated Age & Mechanical/Advisory Gate
    let (word_count, stddev, cliche_hits) = check_chronology_and_mechanics(input, &mut issues);

    // Apply advisory acknowledgments (never allow acking Blocking issues!)
    let ack_set: HashSet<&str> = input.ack_advisory_codes.iter().map(|s| s.as_str()).collect();
    for iss in &mut issues {
        if iss.severity == Severity::Advisory && ack_set.contains(iss.code.as_str()) {
            iss.acknowledged = true;
        }
    }

    let mut blocking = Vec::new();
    let mut advisory = Vec::new();
    for iss in issues {
        match iss.severity {
            Severity::Blocking => blocking.push(iss),
            Severity::Advisory => advisory.push(iss),
        }
    }

    let blocking_count = blocking.len();
    let advisory_count = advisory.len();

    ReviewReport {
        passed_blocking: blocking_count == 0,
        blocking,
        advisory,
        solver_summary: SolverSummary {
            word_count,
            sentence_length_stddev: stddev,
            ai_cliche_hits: cliche_hits,
            blocking_count,
            advisory_count,
            elapsed_ms: start.elapsed().as_millis() as u64,
        },
        sepia_passes: None,
        reader_reactions: None,
        usage: None,
    }
}

/// Solver 1: No Look-Ahead — strictly forbids concepts/terms/institutions whose effective_time > T
/// (or effective_chapter > N for chronological scenes) and blueprint forbidden disclosures.
fn check_no_look_ahead(input: &SolverInput<'_>, out: &mut Vec<DiagnosticIssue>) {
    if input.draft_text.trim().is_empty() {
        return;
    }
    let slice = SliceQuery::Dual {
        chapter: input.chapter_index,
        world_time: input.world_time,
    };
    let concepts = replay_concepts(input.existing_events, slice);
    let is_flashback = input
        .blueprint
        .map(|b| b.narrative_mode.eq_ignore_ascii_case("flashback"))
        .unwrap_or(false);

    for concept in &concepts {
        let premature_by_time = concept.effective_time > input.world_time + 1e-9;
        let premature_by_chapter = !is_flashback && concept.effective_chapter > input.chapter_index;
        if premature_by_time || premature_by_chapter {
            let mut terms = vec![concept.name.as_str()];
            for a in &concept.aliases {
                if !a.trim().is_empty() {
                    terms.push(a.as_str());
                }
            }
            for term in terms {
                if term.chars().count() < 2 {
                    continue;
                }
                if let Some((line_no, excerpt)) = find_term_in_text(input.draft_text, term) {
                    out.push(DiagnosticIssue {
                        code: "NO_LOOK_AHEAD_VIOLATION".to_string(),
                        solver: "no_look_ahead".to_string(),
                        severity: Severity::Blocking,
                        message: format!(
                            "Premature mention of concept '{}' (matched '{}'): effective at ch{:03} / world_time {}, but current scene is ch{:03} / world_time {}",
                            concept.name,
                            term,
                            concept.effective_chapter,
                            concept.effective_time,
                            input.chapter_index,
                            input.world_time
                        ),
                        line: Some(line_no),
                        excerpt: Some(excerpt),
                        suggestion: Some(format!(
                            "Remove '{}' or replace with era-accurate phrasing before world_time {}",
                            term, concept.effective_time
                        )),
                        acknowledged: false,
                    });
                    break;
                }
            }
        }
    }

    // Also enforce blueprint's explicit `forbidden_disclosures`
    if let Some(bp) = input.blueprint {
        for forbidden in &bp.forbidden_disclosures {
            let term = forbidden.trim();
            if term.chars().count() < 2 {
                continue;
            }
            if let Some((line_no, excerpt)) = find_term_in_text(input.draft_text, term) {
                out.push(DiagnosticIssue {
                    code: "FORBIDDEN_DISCLOSURE_VIOLATION".to_string(),
                    solver: "no_look_ahead".to_string(),
                    severity: Severity::Blocking,
                    message: format!(
                        "Blueprint forbids premature disclosure of '{}' in ch{:03}",
                        term, input.chapter_index
                    ),
                    line: Some(line_no),
                    excerpt: Some(excerpt),
                    suggestion: Some("Defer this reveal to its planned chapter.".to_string()),
                    acknowledged: false,
                });
            }
        }
    }
}

/// Solver 2: Spacetime Reachability / CFL Condition — verifies shortest travel path on `locations.toml`
/// against elapsed `delta world_time` in BOTH forward and backward (flashback) chronological directions.
fn check_spacetime_cfl(input: &SolverInput<'_>, out: &mut Vec<DiagnosticIssue>) {
    if input.canon.world_laws.allow_instant_travel {
        return;
    }

    #[derive(Clone, Debug)]
    struct LocPoint {
        world_time: f64,
        chapter_index: u32,
        location_id: String,
        transport_mode: Option<String>,
        is_current_chapter: bool,
    }

    let mut timelines: HashMap<String, Vec<LocPoint>> = HashMap::new();

    // Seed initial canon locations at world_time = 0.0 (only if character has an initial_location)
    for ch in &input.canon.characters {
        if !ch.initial_location.trim().is_empty() {
            timelines.entry(ch.id.clone()).or_default().push(LocPoint {
                world_time: 0.0,
                chapter_index: 0,
                location_id: resolve_location_id(&input.canon.locations, &ch.initial_location),
                transport_mode: None,
                is_current_chapter: false,
            });
        }
    }

    // Add committed historical/future location events (excluding current chapter if re-evaluating it)
    for ev in input.existing_events {
        if ev.event_type != EventType::CharacterDelta || ev.chapter_index == input.chapter_index {
            continue;
        }
        if let (Some(cid), Some(loc)) = (
            ev.payload.get("character_id").and_then(|v| v.as_str()),
            ev.payload.get("location_id").and_then(|v| v.as_str()),
        ) {
            if loc.trim().is_empty() {
                continue;
            }
            let mode = ev
                .payload
                .get("transport_mode")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            timelines.entry(cid.to_string()).or_default().push(LocPoint {
                world_time: ev.world_time,
                chapter_index: ev.chapter_index,
                location_id: resolve_location_id(&input.canon.locations, loc),
                transport_mode: mode,
                is_current_chapter: false,
            });
        }
    }

    // Add proposed events from the current chapter
    let mut proposed_chars_with_loc: HashSet<String> = HashSet::new();
    for ev in input.proposed_events {
        if ev.event_type != EventType::CharacterDelta {
            continue;
        }
        if let (Some(cid), Some(loc)) = (
            ev.payload.get("character_id").and_then(|v| v.as_str()),
            ev.payload.get("location_id").and_then(|v| v.as_str()),
        ) {
            if loc.trim().is_empty() {
                continue;
            }
            proposed_chars_with_loc.insert(cid.to_string());
            let mode = ev
                .payload
                .get("transport_mode")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            timelines.entry(cid.to_string()).or_default().push(LocPoint {
                world_time: ev.world_time,
                chapter_index: input.chapter_index,
                location_id: resolve_location_id(&input.canon.locations, loc),
                transport_mode: mode,
                is_current_chapter: true,
            });
        }
    }

    // Also incorporate blueprint's location_id for cast characters if not already in proposed_events
    if let Some(bp) = input.blueprint {
        if !bp.location_id.trim().is_empty() {
            let bp_loc = resolve_location_id(&input.canon.locations, &bp.location_id);
            for cid in &bp.cast {
                if !proposed_chars_with_loc.contains(cid) {
                    timelines.entry(cid.clone()).or_default().push(LocPoint {
                        world_time: input.world_time,
                        chapter_index: input.chapter_index,
                        location_id: bp_loc.clone(),
                        transport_mode: None,
                        is_current_chapter: true,
                    });
                }
            }
        }
    }

    for (cid, mut pts) in timelines {
        pts.sort_by(|a, b| {
            a.world_time
                .partial_cmp(&b.world_time)
                .unwrap_or(Ordering::Equal)
                .then_with(|| a.chapter_index.cmp(&b.chapter_index))
        });

        for pair in pts.windows(2) {
            let prev = &pair[0];
            let next = &pair[1];
            // Only flag transitions involving the current chapter (either incoming or outgoing)
            if !prev.is_current_chapter && !next.is_current_chapter {
                continue;
            }
            if prev.location_id == next.location_id {
                continue;
            }

            let delta_world_time = (next.world_time - prev.world_time).max(0.0);
            let available_hours = input
                .canon
                .locations
                .world_time_delta_to_hours(delta_world_time);

            let travel_res = if let Some(explicit_mode) = next.transport_mode.as_deref() {
                // Explicit transport_mode stays strictly filtered
                min_travel_hours(
                    &input.canon.locations,
                    &prev.location_id,
                    &next.location_id,
                    Some(explicit_mode),
                )
            } else {
                // Implicit default mode: try default_travel_mode first, then fall back to multi-modal shortest path
                min_travel_hours(
                    &input.canon.locations,
                    &prev.location_id,
                    &next.location_id,
                    Some(input.canon.world_laws.default_travel_mode.as_str()),
                )
                .or_else(|| {
                    min_travel_hours(
                        &input.canon.locations,
                        &prev.location_id,
                        &next.location_id,
                        None,
                    )
                })
            };

            match travel_res {
                Some((required_hours, path)) => {
                    if available_hours + 1e-6 < required_hours {
                        out.push(DiagnosticIssue {
                            code: "CFL_TELEPORTATION_VIOLATION".to_string(),
                            solver: "spacetime_cfl".to_string(),
                            severity: Severity::Blocking,
                            message: format!(
                                "Character '{}' moved '{}' -> '{}' in {:.1}h (world_time {} -> {}), but shortest path [{}] requires {:.1}h",
                                cid,
                                prev.location_id,
                                next.location_id,
                                available_hours,
                                prev.world_time,
                                next.world_time,
                                path.join(" -> "),
                                required_hours
                            ),
                            line: None,
                            excerpt: None,
                            suggestion: Some(format!(
                                "Advance world_time by at least {:.1}h or adjust location/transport_mode.",
                                required_hours - available_hours
                            )),
                            acknowledged: false,
                        });
                    }
                }
                None => {
                    // Only flag unreachable if locations graph actually defines nodes/edges
                    if !input.canon.locations.edges.is_empty() {
                        out.push(DiagnosticIssue {
                            code: "CFL_UNREACHABLE_LOCATION".to_string(),
                            solver: "spacetime_cfl".to_string(),
                            severity: Severity::Blocking,
                            message: format!(
                                "Character '{}' moved '{}' -> '{}' with no valid travel route in locations.toml",
                                cid, prev.location_id, next.location_id
                            ),
                            line: None,
                            excerpt: None,
                            suggestion: Some(
                                "Add a travel edge in canon/locations.toml or fix location_id."
                                    .to_string(),
                            ),
                            acknowledged: false,
                        });
                    }
                }
            }
        }
    }
}

/// Solver 3: Entity Liveness & Unique Item Conservation.
fn check_liveness_and_items(input: &SolverInput<'_>, out: &mut Vec<DiagnosticIssue>) {
    // Replay state strictly prior to current chapter's new mutations at `world_time`
    let prior_events: Vec<WorldEvent> = input
        .existing_events
        .iter()
        .filter(|e| e.chapter_index != input.chapter_index)
        .cloned()
        .collect();

    let state = replay_world_state(
        input.canon,
        &prior_events,
        SliceQuery::WorldTime(input.world_time),
    );

    let resurrected_in_proposed: HashSet<&str> = input
        .proposed_events
        .iter()
        .filter(|e| e.event_type == EventType::CharacterDelta)
        .filter(|e| {
            matches!(
                e.payload.get("status").and_then(|v| v.as_str()),
                Some("resurrected") | Some("released") | Some("alive")
            ) || e.payload.get("alive").and_then(|v| v.as_bool()) == Some(true)
        })
        .filter_map(|e| e.payload.get("character_id").and_then(|v| v.as_str()))
        .collect();

    let current_loc = input
        .blueprint
        .map(|b| resolve_location_id(&input.canon.locations, &b.location_id))
        .unwrap_or_default();

    // 3a. Character Liveness / Imprisonment check
    for ch in &state.characters {
        if resurrected_in_proposed.contains(ch.id.as_str()) {
            continue;
        }
        let is_dead = !ch.alive || ch.status == "dead" || ch.status == "deceased";
        let is_imprisoned = (ch.status == "imprisoned" || ch.status == "sealed")
            && !current_loc.is_empty()
            && !ch.location_id.is_empty()
            && resolve_location_id(&input.canon.locations, &ch.location_id) != current_loc;

        if !is_dead && !is_imprisoned {
            continue;
        }

        let reason_label = if is_dead { "dead" } else { "imprisoned/sealed" };

        // Check blueprint cast
        if let Some(bp) = input.blueprint {
            if bp.cast.iter().any(|c| c == &ch.id || c == &ch.name) || bp.pov == ch.id || bp.pov == ch.name {
                out.push(DiagnosticIssue {
                    code: "ENTITY_LIVENESS_VIOLATION".to_string(),
                    solver: "liveness_and_items".to_string(),
                    severity: Severity::Blocking,
                    message: format!(
                        "Character '{}' ({}) is {} at world_time {} but listed as active cast/POV in ch{:03}",
                        ch.name, ch.id, reason_label, input.world_time, input.chapter_index
                    ),
                    line: None,
                    excerpt: None,
                    suggestion: Some(
                        "Remove character from active cast, set flashback world_time before death/imprisonment, or record a resurrection/release event."
                            .to_string(),
                    ),
                    acknowledged: false,
                });
                continue;
            }
        }

        // Check proposed events acting on the dead/imprisoned character
        let active_in_proposed = input.proposed_events.iter().any(|ev| {
            ev.event_type == EventType::CharacterDelta
                && ev.payload.get("character_id").and_then(|v| v.as_str()) == Some(ch.id.as_str())
        });
        if active_in_proposed {
            out.push(DiagnosticIssue {
                code: "ENTITY_LIVENESS_VIOLATION".to_string(),
                solver: "liveness_and_items".to_string(),
                severity: Severity::Blocking,
                message: format!(
                    "Proposed CHARACTER_DELTA mutates {} character '{}' ({}) at world_time {} without resurrection/release",
                    reason_label, ch.name, ch.id, input.world_time
                ),
                line: None,
                excerpt: None,
                suggestion: Some("Remove invalid delta or add an explicit resurrection/release event.".to_string()),
                acknowledged: false,
            });
            continue;
        }

        // Check draft text for active speaking/action by dead/imprisoned character (using canonical name + aliases!)
        if !input.draft_text.trim().is_empty() {
            let mut names = vec![ch.name.as_str()];
            for a in &ch.aliases {
                if !a.trim().is_empty() {
                    names.push(a.as_str());
                }
            }
            if let Some((line_no, excerpt)) = find_active_character_action(input.draft_text, &names) {
                out.push(DiagnosticIssue {
                    code: "ENTITY_LIVENESS_VIOLATION".to_string(),
                    solver: "liveness_and_items".to_string(),
                    severity: Severity::Blocking,
                    message: format!(
                        "Character '{}' ({}) is {} at world_time {} yet appears actively speaking/acting in ch{:03}",
                        ch.name, ch.id, reason_label, input.world_time, input.chapter_index
                    ),
                    line: Some(line_no),
                    excerpt: Some(excerpt),
                    suggestion: Some(
                        "Only refer to deceased characters in past-tense memory/dialogue, or adjust flashback world_time."
                            .to_string(),
                    ),
                    acknowledged: false,
                });
            }
        }
    }

    // 3b. Unique Item Conservation check (enforces custody chain & rejects simultaneous duplication while allowing sequential handoffs)
    let mut item_state: HashMap<String, (String, String, f64)> = state
        .items
        .iter()
        .map(|i| (i.id.clone(), (i.holder.clone(), i.status.clone(), i.last_transfer_time)))
        .collect();

    let mut proposed_transfers: Vec<&WorldEvent> = input
        .proposed_events
        .iter()
        .filter(|e| e.event_type == EventType::ItemTransfer)
        .collect();
    proposed_transfers.sort_by(|a, b| {
        a.world_time
            .partial_cmp(&b.world_time)
            .unwrap_or(Ordering::Equal)
    });

    // Track (item_id, time_bucket) -> active holders when transfers share the exact same instant without custody handoff
    let mut simultaneous_claims: HashMap<(String, i64), HashSet<String>> = HashMap::new();

    for ev in proposed_transfers {
        let Some(item_id) = ev.payload.get("item_id").and_then(|v| v.as_str()) else {
            continue;
        };
        let from_holder = ev.payload.get("from_holder").and_then(|v| v.as_str()).unwrap_or("").trim();
        let to_holder = ev.payload.get("to_holder").and_then(|v| v.as_str()).unwrap_or("").trim();
        let new_status = ev.payload.get("status").and_then(|v| v.as_str()).unwrap_or("held");
        let time_bucket = (ev.world_time * 1000.0).round() as i64;

        let mut custody_ok = true;
        if let Some((cur_holder, cur_status, _)) = item_state.get(item_id) {
            if cur_status == "destroyed" {
                out.push(DiagnosticIssue {
                    code: "ITEM_DESTROYED_VIOLATION".to_string(),
                    solver: "liveness_and_items".to_string(),
                    severity: Severity::Blocking,
                    message: format!(
                        "Unique item '{}' was already destroyed before world_time {} and cannot be transferred to '{}'",
                        item_id, ev.world_time, to_holder
                    ),
                    line: None,
                    excerpt: None,
                    suggestion: Some("Remove the transfer or use a different item.".to_string()),
                    acknowledged: false,
                });
                continue;
            }
            // Enforce strict custody chain whenever item is currently held by someone else
            if cur_status == "held" && !cur_holder.is_empty() && to_holder != cur_holder {
                if from_holder.is_empty() || from_holder != cur_holder {
                    custody_ok = false;
                    out.push(DiagnosticIssue {
                        code: "ITEM_DUPLICATION_VIOLATION".to_string(),
                        solver: "liveness_and_items".to_string(),
                        severity: Severity::Blocking,
                        message: format!(
                            "Unique item '{}' transfer to '{}' has invalid/missing from_holder='{}', while canonical holder at world_time {} is '{}'",
                            item_id, to_holder, from_holder, ev.world_time, cur_holder
                        ),
                        line: None,
                        excerpt: None,
                        suggestion: Some(format!(
                            "Specify explicit custody transfer from '{}' before transferring '{}'.",
                            cur_holder, item_id
                        )),
                        acknowledged: false,
                    });
                }
            }
        }

        // Only flag simultaneous multi-holder duplication if two transfers claim distinct holders at the exact same instant
        // without forming a valid sequential custody relay (`from_holder == prev_holder`)
        if !to_holder.is_empty() && new_status == "held" && !custody_ok {
            let set = simultaneous_claims
                .entry((item_id.to_string(), time_bucket))
                .or_default();
            set.insert(to_holder.to_string());
        } else if !to_holder.is_empty() && new_status == "held" {
            // Check if a different holder already claimed the item at the exact same timestamp without handing it off
            let prev_holder = item_state.get(item_id).map(|(h, _, _)| h.as_str()).unwrap_or("");
            if from_holder.is_empty() && !prev_holder.is_empty() && prev_holder != to_holder {
                let set = simultaneous_claims
                    .entry((item_id.to_string(), time_bucket))
                    .or_default();
                set.insert(prev_holder.to_string());
                set.insert(to_holder.to_string());
            }
        }

        if custody_ok {
            item_state.insert(
                item_id.to_string(),
                (to_holder.to_string(), new_status.to_string(), ev.world_time),
            );
        }
    }

    for ((item_id, _), holders) in simultaneous_claims {
        if holders.len() > 1 {
            out.push(DiagnosticIssue {
                code: "ITEM_DUPLICATION_VIOLATION".to_string(),
                solver: "liveness_and_items".to_string(),
                severity: Severity::Blocking,
                message: format!(
                    "Unique item '{}' is simultaneously assigned to multiple holders ({:?}) in ch{:03}",
                    item_id, holders, input.chapter_index
                ),
                line: None,
                excerpt: None,
                suggestion: Some("Ensure a unique item has at most one holder at any instant.".to_string()),
                acknowledged: false,
            });
        }
    }
}

/// Solver 4: Epistemic Light-Cone — verifies secret knowledge boundaries AND physical message travel speed.
fn check_epistemic_light_cone(input: &SolverInput<'_>, out: &mut Vec<DiagnosticIssue>) {
    let prior_events: Vec<WorldEvent> = input
        .existing_events
        .iter()
        .filter(|e| e.chapter_index != input.chapter_index)
        .cloned()
        .collect();

    let slice = SliceQuery::Dual {
        chapter: input.chapter_index,
        world_time: input.world_time,
    };
    let secrets = replay_secrets_matrix(&prior_events, slice);
    let state = replay_world_state(input.canon, &prior_events, SliceQuery::WorldTime(input.world_time));

    let char_loc_map: HashMap<String, String> = state
        .characters
        .iter()
        .map(|c| (c.id.clone(), c.location_id.clone()))
        .collect();

    let mut newly_learned: HashSet<(String, String)> = HashSet::new();

    // 4a. Check causality & message propagation speed on proposed KNOWLEDGE_DELTA events
    for ev in input.proposed_events {
        if ev.event_type != EventType::KnowledgeDelta {
            continue;
        }
        let Some(sid) = ev.payload.get("secret_id").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(cid) = ev.payload.get("character_id").and_then(|v| v.as_str()) else {
            continue;
        };
        let source = ev.payload.get("source").and_then(|v| v.as_str()).unwrap_or("messenger");

        if let Some(secret) = secrets.iter().find(|s| s.id == sid) {
            // Hard causality gate: NOBODY (not even direct_witness or instant_comms!) can learn a secret BEFORE it occurred!
            if ev.world_time + 1e-9 < secret.occurred_at_time {
                out.push(DiagnosticIssue {
                    code: "EPISTEMIC_LIGHT_CONE_VIOLATION".to_string(),
                    solver: "epistemic_light_cone".to_string(),
                    severity: Severity::Blocking,
                    message: format!(
                        "Character '{}' learns secret '{}' at world_time {}, BEFORE it occurred at world_time {}",
                        cid, secret.title, ev.world_time, secret.occurred_at_time
                    ),
                    line: None,
                    excerpt: None,
                    suggestion: Some(format!(
                        "Secret cannot be learned before occurred_at_time={}.",
                        secret.occurred_at_time
                    )),
                    acknowledged: false,
                });
                continue;
            }

            let char_loc = ev
                .payload
                .get("character_location")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .or_else(|| char_loc_map.get(cid).cloned())
                .unwrap_or_default();

            if source == "direct_witness" {
                if !secret.origin_location.is_empty() && !char_loc.is_empty() {
                    let orig_id = resolve_location_id(&input.canon.locations, &secret.origin_location);
                    let char_id = resolve_location_id(&input.canon.locations, &char_loc);
                    if orig_id != char_id {
                        out.push(DiagnosticIssue {
                            code: "EPISTEMIC_LIGHT_CONE_VIOLATION".to_string(),
                            solver: "epistemic_light_cone".to_string(),
                            severity: Severity::Blocking,
                            message: format!(
                                "Character '{}' at '{}' claims direct_witness of secret '{}' which occurred at '{}'",
                                cid, char_id, secret.title, orig_id
                            ),
                            line: None,
                            excerpt: None,
                            suggestion: Some("Move character to origin_location or use a courier/messenger source.".to_string()),
                            acknowledged: false,
                        });
                        continue;
                    }
                }
                newly_learned.insert((sid.to_string(), cid.to_string()));
                continue;
            }

            if !input.canon.world_laws.allow_instant_comms
                && !secret.origin_location.is_empty()
                && !char_loc.is_empty()
            {
                let delta_hours = input
                    .canon
                    .locations
                    .world_time_delta_to_hours(ev.world_time - secret.occurred_at_time);
                let comms_res = min_travel_hours(
                    &input.canon.locations,
                    &secret.origin_location,
                    &char_loc,
                    Some(&input.canon.world_laws.default_comms_mode),
                )
                .or_else(|| {
                    min_travel_hours(
                        &input.canon.locations,
                        &secret.origin_location,
                        &char_loc,
                        None,
                    )
                });
                if let Some((min_h, path)) = comms_res {
                    if delta_hours + 1e-6 < min_h {
                        out.push(DiagnosticIssue {
                            code: "EPISTEMIC_LIGHT_CONE_VIOLATION".to_string(),
                            solver: "epistemic_light_cone".to_string(),
                            severity: Severity::Blocking,
                            message: format!(
                                "Character '{}' at '{}' learns secret '{}' from '{}' in {:.1}h, faster than fastest comms path [{}] ({:.1}h)",
                                cid,
                                char_loc,
                                secret.title,
                                secret.origin_location,
                                delta_hours,
                                path.join(" -> "),
                                min_h
                            ),
                            line: None,
                            excerpt: None,
                            suggestion: Some(format!(
                                "Delay knowledge arrival by {:.1}h or establish an earlier courier/informant.",
                                min_h - delta_hours
                            )),
                            acknowledged: false,
                        });
                        continue;
                    }
                }
            }
        }
        newly_learned.insert((sid.to_string(), cid.to_string()));
    }

    // 4b. Check prose for secret leaks by POV character (including FUTURE secrets in flashbacks!)
    if input.draft_text.trim().is_empty() {
        return;
    }

    let pov_id = input
        .blueprint
        .map(|b| b.pov.trim())
        .filter(|s| !s.is_empty())
        .map(|p| {
            input
                .canon
                .characters
                .iter()
                .find(|c| c.id == p || c.name == p || c.aliases.iter().any(|a| a == p))
                .map(|c| c.id.as_str())
                .unwrap_or(p)
        });

    if let Some(pov) = pov_id {
        for secret in &secrets {
            if secret.leak_markers.is_empty() {
                continue;
            }
            if secret.char_known.contains_key(pov)
                || newly_learned.contains(&(secret.id.clone(), pov.to_string()))
            {
                continue;
            }
            for marker in &secret.leak_markers {
                if marker.chars().count() < 2 {
                    continue;
                }
                if let Some((line_no, excerpt)) = find_term_in_text(input.draft_text, marker) {
                    out.push(DiagnosticIssue {
                        code: "SECRET_LEAK_VIOLATION".to_string(),
                        solver: "epistemic_light_cone".to_string(),
                        severity: Severity::Blocking,
                        message: format!(
                            "POV character '{}' does not know secret '{}' ({}) at world_time {} (occurred_at_time={}), yet text leaks marker '{}'",
                            pov, secret.title, secret.id, input.world_time, secret.occurred_at_time, marker
                        ),
                        line: Some(line_no),
                        excerpt: Some(excerpt),
                        suggestion: Some(
                            "Remove POV knowledge of this secret or add a valid KNOWLEDGE_DELTA event explaining how they learned it."
                                .to_string(),
                        ),
                        acknowledged: false,
                    });
                    break;
                }
            }
        }
    }

    // 4c. Also check non-POV speaking characters blurting out secrets (including FUTURE secrets in flashbacks!)
    for secret in &secrets {
        if secret.leak_markers.is_empty() {
            continue;
        }
        for ch in &input.canon.characters {
            if Some(ch.id.as_str()) == pov_id {
                continue;
            }
            if secret.char_known.contains_key(&ch.id)
                || newly_learned.contains(&(secret.id.clone(), ch.id.clone()))
            {
                continue;
            }
            let names = ch.all_names();
            for (idx, line) in input.draft_text.lines().enumerate() {
                let has_dialogue =
                    line.contains('“') || line.contains('「') || line.contains('"') || line.contains("道：");
                if !has_dialogue || !names.iter().any(|n| line.contains(n)) {
                    continue;
                }
                if let Some(marker) = secret
                    .leak_markers
                    .iter()
                    .find(|m| m.chars().count() >= 2 && line.contains(m.as_str()))
                {
                    out.push(DiagnosticIssue {
                        code: "SECRET_LEAK_VIOLATION".to_string(),
                        solver: "epistemic_light_cone".to_string(),
                        severity: Severity::Blocking,
                        message: format!(
                            "Character '{}' ({}) does not know secret '{}' ({}) at world_time {} (occurred_at_time={}), yet dialogue leaks marker '{}'",
                            ch.name, ch.id, secret.title, secret.id, input.world_time, secret.occurred_at_time, marker
                        ),
                        line: Some(idx + 1),
                        excerpt: Some(line.chars().take(120).collect()),
                        suggestion: Some(
                            "Remove this character's knowledge of the secret or record a valid KNOWLEDGE_DELTA first."
                                .to_string(),
                        ),
                        acknowledged: false,
                    });
                    break;
                }
            }
        }
    }
}

/// Solver 5: Chronology & Auto-Calculated Age + Format Rule 152 + Wordcount + Degeneration + Advisory Checks.
fn check_chronology_and_mechanics(
    input: &SolverInput<'_>,
    out: &mut Vec<DiagnosticIssue>,
) -> (usize, f64, usize) {
    let text = input.draft_text;
    let word_count = count_words(text);

    // 5a. Auto-calculated character age verification against explicit age mentions in prose
    if !text.trim().is_empty() {
        for ch in &input.canon.characters {
            let expected_age = ch.compute_age(
                input.world_time,
                &input.canon.world_laws.calendar,
                &input.canon.locations.time_unit,
            );
            let names = ch.all_names();
            for (idx, line) in text.lines().enumerate() {
                if !names.iter().any(|n| line.contains(n)) {
                    continue;
                }
                if let Some(mentioned_age) = extract_mentioned_age(line) {
                    if (mentioned_age - expected_age).abs() > 1 {
                        out.push(DiagnosticIssue {
                            code: "AGE_CHRONOLOGY_MISMATCH".to_string(),
                            solver: "chronology_and_format".to_string(),
                            severity: Severity::Blocking,
                            message: format!(
                                "Character '{}' mentioned as age {} at world_time {}, but birth_year {} yields age {}",
                                ch.name, mentioned_age, input.world_time, ch.birth_year, expected_age
                            ),
                            line: Some(idx + 1),
                            excerpt: Some(line.chars().take(120).collect()),
                            suggestion: Some(format!("Correct age to ~{} (or adjust world_time).", expected_age)),
                            acknowledged: false,
                        });
                    }
                }
            }
        }
    }

    // 5b. Wordcount check (Blocking when enforced)
    if input.enforce_word_count {
        if word_count < input.book_cfg.min_words {
            out.push(DiagnosticIssue {
                code: "WORDCOUNT_BELOW_MIN".to_string(),
                solver: "chronology_and_format".to_string(),
                severity: Severity::Blocking,
                message: format!(
                    "Word count {} is below book minimum {}",
                    word_count, input.book_cfg.min_words
                ),
                line: None,
                excerpt: None,
                suggestion: Some("Expand active scenes before finalizing.".to_string()),
                acknowledged: false,
            });
        } else if word_count > input.book_cfg.max_words {
            out.push(DiagnosticIssue {
                code: "WORDCOUNT_ABOVE_MAX".to_string(),
                solver: "chronology_and_format".to_string(),
                severity: Severity::Blocking,
                message: format!(
                    "Word count {} exceeds book maximum {}",
                    word_count, input.book_cfg.max_words
                ),
                line: None,
                excerpt: None,
                suggestion: Some("Run Adversarial Cut Diff to tighten pacing.".to_string()),
                acknowledged: false,
            });
        }
    }

    // 5c. Rule 152: Zero blank lines between narrative paragraphs
    if input.book_cfg.zero_blank_lines_in_narrative && !text.trim().is_empty() {
        let lines: Vec<&str> = text.lines().collect();
        let mut saw_narrative = false;
        let mut prev_was_divider_or_heading = false;
        let mut blank_violations = Vec::new();

        for (i, raw_line) in lines.iter().enumerate() {
            let trimmed = raw_line.trim();
            if trimmed.starts_with('#') || trimmed == "***" || trimmed == "---" {
                prev_was_divider_or_heading = true;
                continue;
            }
            if trimmed.is_empty() {
                if saw_narrative && !prev_was_divider_or_heading {
                    // Only flag if there is another narrative line later
                    let has_more_narrative = lines[i + 1..]
                        .iter()
                        .any(|l| {
                            let t = l.trim();
                            !t.is_empty() && !t.starts_with('#') && t != "***" && t != "---"
                        });
                    if has_more_narrative {
                        blank_violations.push(i + 1);
                    }
                }
            } else {
                saw_narrative = true;
                prev_was_divider_or_heading = false;
            }
        }

        if !blank_violations.is_empty() {
            out.push(DiagnosticIssue {
                code: "RULE_152_BLANK_LINE_VIOLATION".to_string(),
                solver: "chronology_and_format".to_string(),
                severity: Severity::Blocking,
                message: format!(
                    "Rule 152 violation: found {} blank line(s) inside narrative body (first at line {})",
                    blank_violations.len(),
                    blank_violations[0]
                ),
                line: Some(blank_violations[0]),
                excerpt: None,
                suggestion: Some("Remove empty lines between consecutive narrative paragraphs.".to_string()),
                acknowledged: false,
            });
        }
    }

    // 5d. Truncation & model degeneration check
    if word_count >= 50 {
        let trimmed = text.trim_end();
        let last_char = trimmed.chars().last().unwrap_or('。');
        let valid_end = matches!(
            last_char,
            '。' | '！' | '？' | '”' | '」' | '』' | '"' | '.' | '!' | '?' | '…' | '—' | ')' | '）'
        );
        if !valid_end {
            out.push(DiagnosticIssue {
                code: "TRUNCATED_CHAPTER_END".to_string(),
                solver: "chronology_and_format".to_string(),
                severity: Severity::Blocking,
                message: format!(
                    "Chapter ends abruptly on '{}' without terminal punctuation (possible generation cutoff)",
                    last_char
                ),
                line: Some(text.lines().count()),
                excerpt: Some(
                    trimmed
                        .chars()
                        .rev()
                        .take(40)
                        .collect::<String>()
                        .chars()
                        .rev()
                        .collect(),
                ),
                suggestion: Some("Complete the final sentence or regenerate ending.".to_string()),
                acknowledged: false,
            });
        }

        if let Some(repeated_phrase) = detect_repetition_degeneration(text) {
            out.push(DiagnosticIssue {
                code: "DEGENERATION_REPETITION".to_string(),
                solver: "chronology_and_format".to_string(),
                severity: Severity::Blocking,
                message: format!(
                    "Model repetition degeneration detected: phrase '{}' repeats excessively",
                    repeated_phrase
                ),
                line: None,
                excerpt: Some(repeated_phrase),
                suggestion: Some("Rewrite or regenerate the looping passage.".to_string()),
                acknowledged: false,
            });
        }
    }

    // 5e. Forbidden jargon / anachronisms (book.toml + world_laws.toml, honoring whitelist)
    let whitelist: HashSet<&str> = input
        .book_cfg
        .whitelist_words
        .iter()
        .map(|s| s.as_str())
        .collect();

    let mut forbidden_all: Vec<&str> = input
        .book_cfg
        .forbidden_words
        .iter()
        .map(|s| s.as_str())
        .collect();
    for t in &input.canon.world_laws.forbidden_terms {
        if !forbidden_all.contains(&t.as_str()) {
            forbidden_all.push(t.as_str());
        }
    }

    for word in forbidden_all {
        if word.trim().is_empty() || whitelist.contains(word) {
            continue;
        }
        if let Some((line_no, excerpt)) = find_term_in_text(text, word) {
            out.push(DiagnosticIssue {
                code: "FORBIDDEN_JARGON_VIOLATION".to_string(),
                solver: "chronology_and_format".to_string(),
                severity: Severity::Blocking,
                message: format!("Forbidden anachronism/term '{}' appeared in chapter", word),
                line: Some(line_no),
                excerpt: Some(excerpt),
                suggestion: Some(format!(
                    "Replace '{}' with world-consistent wording or add to book.toml whitelist.",
                    word
                )),
                acknowledged: false,
            });
        }
    }

    // 5f. Advisory Checks
    // (1) Sentence-length variance / std-dev (metronome AI cadence detection)
    let stddev = compute_sentence_length_stddev(text);
    if word_count >= 300 && stddev > 0.0 && stddev < 4.5 {
        out.push(DiagnosticIssue {
            code: "ADVISORY_METRONOME_CADENCE".to_string(),
            solver: "advisory_style".to_string(),
            severity: Severity::Advisory,
            message: format!(
                "Sentence length std-dev is low ({:.2}), indicating uniform AI metronome cadence",
                stddev
            ),
            line: None,
            excerpt: None,
            suggestion: Some("Vary short punchy beats (5-12 chars) with longer immersive sentences (28-55 chars).".to_string()),
            acknowledged: false,
        });
    }

    // (2) High-frequency AI cliché hits
    let mut cliche_hits = 0usize;
    let mut matched_cliches = Vec::new();
    for pat in &input.book_cfg.ai_cliche_patterns {
        if pat.trim().is_empty() {
            continue;
        }
        let count = text.matches(pat.as_str()).count();
        if count > 0 {
            cliche_hits += count;
            matched_cliches.push(format!("{}×{}", pat, count));
        }
    }
    if cliche_hits >= 4 {
        out.push(DiagnosticIssue {
            code: "ADVISORY_AI_CLICHE_DENSITY".to_string(),
            solver: "advisory_style".to_string(),
            severity: Severity::Advisory,
            message: format!(
                "Detected {} AI-cliché hits: {}",
                cliche_hits,
                matched_cliches.into_iter().take(6).collect::<Vec<_>>().join(", ")
            ),
            line: None,
            excerpt: None,
            suggestion: Some("Run Sepia De-AI critic or Adversarial Cut Diff.".to_string()),
            acknowledged: false,
        });
    }

    // (3) POV sliding-window balance advisory
    if !input.book_cfg.protagonist_id.is_empty() && input.book_cfg.pov_window_size >= 3 {
        let mut recent_povs: Vec<String> = input
            .existing_chapters
            .iter()
            .filter(|c| c.chapter_index < input.chapter_index && !c.pov.is_empty())
            .rev()
            .take(input.book_cfg.pov_window_size.saturating_sub(1))
            .map(|c| c.pov.clone())
            .collect();
        if let Some(bp) = input.blueprint {
            if !bp.pov.is_empty() {
                recent_povs.push(bp.pov.clone());
            }
        }
        if recent_povs.len() >= 4 {
            let non_mc = recent_povs
                .iter()
                .filter(|p| *p != &input.book_cfg.protagonist_id)
                .count();
            let ratio = non_mc as f64 / recent_povs.len() as f64;
            if ratio < input.book_cfg.non_protagonist_pov_min
                || ratio > input.book_cfg.non_protagonist_pov_max
            {
                out.push(DiagnosticIssue {
                    code: "ADVISORY_POV_WINDOW_DRIFT".to_string(),
                    solver: "advisory_structure".to_string(),
                    severity: Severity::Advisory,
                    message: format!(
                        "Non-protagonist POV ratio is {:.0}% over last {} chapters (target {:.0}%–{:.0}%)",
                        ratio * 100.0,
                        recent_povs.len(),
                        input.book_cfg.non_protagonist_pov_min * 100.0,
                        input.book_cfg.non_protagonist_pov_max * 100.0
                    ),
                    line: None,
                    excerpt: None,
                    suggestion: Some("Consider alternating POV in the upcoming chapter.".to_string()),
                    acknowledged: false,
                });
            }
        }
    }

    // (4) Strand gap check (alerts if a core strand hasn't appeared for >= 6 chapters)
    let recent_strands: Vec<&str> = input
        .existing_chapters
        .iter()
        .filter(|c| c.chapter_index < input.chapter_index && !c.strand.is_empty())
        .rev()
        .take(6)
        .map(|c| c.strand.as_str())
        .collect();
    if recent_strands.len() >= 6 {
        for strand in ["fire", "constellation"] {
            let current_is_strand = input
                .blueprint
                .map(|b| b.strand == strand)
                .unwrap_or(false);
            if !current_is_strand && !recent_strands.contains(&strand) {
                out.push(DiagnosticIssue {
                    code: format!("ADVISORY_STRAND_GAP_{}", strand.to_uppercase()),
                    solver: "advisory_structure".to_string(),
                    severity: Severity::Advisory,
                    message: format!(
                        "Strand '{}' has been absent for 6+ consecutive chapters",
                        strand
                    ),
                    line: None,
                    excerpt: None,
                    suggestion: Some(format!("Weave a '{}' beat into the next scene.", strand)),
                    acknowledged: false,
                });
            }
        }
    }

    (word_count, stddev, cliche_hits)
}

fn find_term_in_text(text: &str, term: &str) -> Option<(usize, String)> {
    for (idx, line) in text.lines().enumerate() {
        if line.contains(term) {
            return Some((idx + 1, line.chars().take(120).collect()));
        }
    }
    None
}

/// Detects active speaking or physical action by a character (ignoring passive historical mentions like "想起了已故的X").
fn find_active_character_action(text: &str, names: &[&str]) -> Option<(usize, String)> {
    let remembrance_markers = ["已故", "生前", "当年", "遗物", "忌日", "祭奠", "墓碑", "想起", "回忆", "昔日", "亡故", "formerly", "late ", "memory of", "remembered"];
    let active_cues = [
        "说道", "道：", "说：", "笑道", "冷笑", "喝道", "问：", "问道", "答道", "叹道", "低声道",
        "起身", "推门", "走进", "走到", "拔剑", "挥手", "点头", "摇头", "抬头", "转身", "举杯",
        "伸手", "拍案", "坐在", "站在", "走了进来", "开口", "冷声", "沉声",
        " said", " asked", " replied", " walked", " stepped", " smiled", " shouted", " drew ",
    ];

    for (idx, line) in text.lines().enumerate() {
        let matched_name = names.iter().find(|n| !n.is_empty() && line.contains(**n));
        let Some(name) = matched_name else {
            continue;
        };
        if remembrance_markers.iter().any(|m| line.contains(m)) {
            continue;
        }
        if active_cues.iter().any(|c| line.contains(c))
            || line.contains(&format!("{}「", name))
            || line.contains(&format!("{}“", name))
            || line.contains(&format!("{}：", name))
        {
            return Some((idx + 1, line.chars().take(120).collect()));
        }
    }
    None
}

fn extract_mentioned_age(line: &str) -> Option<i32> {
    static NUM_ZH: OnceLock<Regex> = OnceLock::new();
    static NUM_EN: OnceLock<Regex> = OnceLock::new();
    static CN_AGE: OnceLock<Regex> = OnceLock::new();

    let re_num_zh = NUM_ZH.get_or_init(|| Regex::new(r"(\d{1,3})\s*岁").unwrap());
    if let Some(cap) = re_num_zh.captures(line) {
        if let Ok(n) = cap[1].parse::<i32>() {
            return Some(n);
        }
    }

    let re_num_en =
        NUM_EN.get_or_init(|| Regex::new(r"(?i)(?:age\s+(\d{1,3})|(\d{1,3})[\s-]years?[\s-]old)").unwrap());
    if let Some(cap) = re_num_en.captures(line) {
        let s = cap.get(1).or_else(|| cap.get(2)).map(|m| m.as_str()).unwrap_or("");
        if let Ok(n) = s.parse::<i32>() {
            return Some(n);
        }
    }

    let re_cn = CN_AGE.get_or_init(|| {
        Regex::new(r"(?:年方|年仅|芳龄|虚岁|今年|已满|不过)?([一二三四五六七八九十百]{1,4})岁").unwrap()
    });
    if let Some(cap) = re_cn.captures(line) {
        if let Some(v) = parse_cn_number(&cap[1]) {
            return Some(v);
        }
    }

    None
}

fn parse_cn_number(s: &str) -> Option<i32> {
    let digit = |c: char| -> Option<i32> {
        match c {
            '一' => Some(1),
            '二' => Some(2),
            '三' => Some(3),
            '四' => Some(4),
            '五' => Some(5),
            '六' => Some(6),
            '七' => Some(7),
            '八' => Some(8),
            '九' => Some(9),
            _ => None,
        }
    };
    let chars: Vec<char> = s.chars().collect();
    match chars.as_slice() {
        [a] if *a == '十' => Some(10),
        [a] => digit(*a),
        ['十', b] => digit(*b).map(|x| 10 + x),
        [a, '十'] => digit(*a).map(|x| x * 10),
        [a, '十', b] => match (digit(*a), digit(*b)) {
            (Some(tens), Some(ones)) => Some(tens * 10 + ones),
            _ => None,
        },
        _ => None,
    }
}

fn detect_repetition_degeneration(text: &str) -> Option<String> {
    let chars: Vec<char> = text.chars().filter(|c| !c.is_whitespace()).collect();
    if chars.len() < 120 {
        return None;
    }
    let window = 14usize;
    let mut counts: HashMap<String, usize> = HashMap::new();
    for chunk in chars.windows(window).step_by(3) {
        let s: String = chunk.iter().collect();
        let entry = counts.entry(s.clone()).or_insert(0);
        *entry += 1;
        if *entry >= 6 {
            return Some(s);
        }
    }
    None
}

pub fn compute_sentence_length_stddev(text: &str) -> f64 {
    let mut lengths: Vec<f64> = Vec::new();
    let mut cur = 0usize;
    for ch in text.chars() {
        if matches!(ch, '。' | '！' | '？' | '.' | '!' | '?' | '\n') {
            if cur >= 2 {
                lengths.push(cur as f64);
            }
            cur = 0;
        } else if !ch.is_whitespace() {
            cur += 1;
        }
    }
    if cur >= 2 {
        lengths.push(cur as f64);
    }
    if lengths.len() < 4 {
        return 0.0;
    }
    let mean = lengths.iter().sum::<f64>() / lengths.len() as f64;
    let var = lengths.iter().map(|l| (l - mean).powi(2)).sum::<f64>() / lengths.len() as f64;
    var.sqrt()
}
