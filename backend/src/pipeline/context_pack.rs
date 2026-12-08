use crate::config::ConfigSnapshot;
use crate::error::AppResult;
use crate::models::event::EventType;
use crate::models::plan::SceneBlueprint;
use crate::storage::{
    book_fs::{
        infer_default_world_time_sync, load_arcs_sync, load_blueprint_sync, load_book_config_sync,
        load_canon_sync, load_volumes_sync, read_chapter_content_sync,
    },
    events::read_events_sync,
    is_cjk,
    references::search_bound_references_sync,
    sha256_hex,
    sqlite::{db_path_for, open_db_sync, search_manuscripts_fts_sync},
};
use crate::world::replay::{
    replay_concepts, replay_foreshadow_ledger, replay_secrets_matrix, replay_world_state,
    SliceQuery,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::Path;
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ContextSection {
    pub id: String,
    /// "immutable_prefix" | "dynamic_suffix"
    pub group: String,
    pub title: String,
    pub source_type: String,
    pub content: String,
    pub tokens: usize,
    pub toggleable: bool,
    pub excluded: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ContextPack {
    pub prefix_hash: String,
    pub estimated_input_tokens: usize,
    pub estimated_prefix_tokens: usize,
    pub estimated_cache_hit_pct: f64,
    pub sections: Vec<ContextSection>,
}

impl ContextPack {
    /// Produces the strictly ordered `(immutable_system_prefix, dynamic_user_prompt)` pair.
    /// Zero timestamps, UUIDs, or dynamic fields ever appear in `immutable_system_prefix`.
    pub fn render_prompts(&self) -> (String, String) {
        let mut prefix = String::new();
        let mut suffix = String::new();

        for sec in &self.sections {
            if sec.excluded || sec.content.trim().is_empty() {
                continue;
            }
            let block = format!("## {}\n{}\n\n", sec.title, sec.content.trim());
            if sec.group == "immutable_prefix" {
                prefix.push_str(&block);
            } else {
                suffix.push_str(&block);
            }
        }
        (prefix.trim().to_string(), suffix.trim().to_string())
    }
}

/// Estimates CJK + Latin token count deterministically (~0.75 tok/CJK char, ~1.3 tok/word).
pub fn estimate_tokens(text: &str) -> usize {
    let mut cjk = 0usize;
    let mut non_cjk_words = 0usize;
    let mut in_word = false;
    for ch in text.chars() {
        if is_cjk(ch) {
            cjk += 1;
            in_word = false;
        } else if ch.is_alphanumeric() {
            if !in_word {
                non_cjk_words += 1;
                in_word = true;
            }
        } else {
            in_word = false;
        }
    }
    ((cjk as f64 * 0.78) + (non_cjk_words as f64 * 1.35)).ceil() as usize
}

/// Builds the Prefix-Cache Dual-Anchoring Context Pack for `chapter_index`.
pub fn build_context_pack_sync(
    data_dir: &Path,
    bdir: &Path,
    cfg_snap: &ConfigSnapshot,
    chapter_index: u32,
    exclude_recalls: &HashSet<String>,
    exclude_refs: &HashSet<String>,
    steering_note: Option<&str>,
) -> AppResult<ContextPack> {
    let book_cfg = load_book_config_sync(bdir)?;
    let canon = load_canon_sync(bdir)?;
    let events = read_events_sync(&bdir.join("events.jsonl"))?;
    let volumes = load_volumes_sync(bdir)?;
    let arcs = load_arcs_sync(bdir)?;
    let loaded_bp = load_blueprint_sync(bdir, chapter_index)?;
    let bp = loaded_bp.clone().unwrap_or_else(|| {
        let mut empty = SceneBlueprint::empty(chapter_index);
        empty.world_time = infer_default_world_time_sync(bdir, chapter_index);
        empty
    });

    let target_world_time = if loaded_bp.is_some() {
        if bp.world_time > 0.0 || bp.narrative_mode == "flashback" {
            bp.world_time
        } else {
            infer_default_world_time_sync(bdir, chapter_index)
        }
    } else {
        bp.world_time
    };

    let mut sections: Vec<ContextSection> = Vec::new();

    // =========================================================================
    // GROUP 1: IMMUTABLE PREFIX (maximizes KV Prefix Cache hit rate across turns & volume!)
    // Strictly ordered from most static to volume-scoped. ZERO timestamps or dynamic IDs!
    // =========================================================================

    // 1.1 System craft prompt + active Skills (strip trailing dynamic template section if present)
    let raw_prompt = cfg_snap
        .prompts
        .get("write_chapter")
        .cloned()
        .unwrap_or_else(|| {
            "You are a literary fiction co-author. Render vivid scenes strictly faithful to the world laws, character voices, and epistemic boundaries. Output pure narrative prose without meta commentary."
                .to_string()
        });
    let mut craft_text = crate::pipeline::workflows::strip_dynamic_template_tail(&raw_prompt);
    for skill_name in &book_cfg.active_skills {
        if let Some(skill_md) = cfg_snap.skills.get(skill_name) {
            craft_text.push_str(&format!("\n\n### Active Skill: {}\n{}", skill_name, skill_md));
        }
    }
    if let Some(genre_toml) = cfg_snap.genres.get(&book_cfg.genre) {
        craft_text.push_str(&format!("\n\n### Genre Craft Pack ({})\n{}", book_cfg.genre, genre_toml));
    }
    push_section(
        &mut sections,
        "prefix_craft_skills",
        "immutable_prefix",
        "Craft Constitution & Active Skills",
        "config",
        craft_text,
        false,
        false,
    );

    // 1.2 Book World Laws + Style Bible (Static Canon Anchor #1)
    let mut world_text = format!(
        "Book: {} (Genre: {}, Word Range: {}-{}, Zero Blank Lines: {})\nCalendar: era={}, epoch_year={}, days_per_year={}, age_mode={}\n",
        book_cfg.title,
        book_cfg.genre,
        book_cfg.min_words,
        book_cfg.max_words,
        book_cfg.zero_blank_lines_in_narrative,
        canon.world_laws.calendar.era_name,
        canon.world_laws.calendar.epoch_year,
        canon.world_laws.calendar.days_per_year,
        canon.world_laws.calendar.age_mode
    );
    if !canon.world_laws.rules.is_empty() {
        world_text.push_str("\n### World Laws\n");
        for r in &canon.world_laws.rules {
            world_text.push_str(&format!("- [{}] {}: {}\n", r.category, r.name, r.description));
        }
    }
    if !canon.style_bible_md.trim().is_empty() {
        world_text.push_str("\n### Style Bible\n");
        world_text.push_str(canon.style_bible_md.trim());
    }
    if !book_cfg.style_sample.trim().is_empty() {
        world_text.push_str("\n\n### Style Baseline Sample\n");
        world_text.push_str(book_cfg.style_sample.trim());
    }
    push_section(
        &mut sections,
        "prefix_world_style",
        "immutable_prefix",
        "World Laws & Style Bible",
        "canon",
        world_text,
        false,
        false,
    );

    // 1.3 Static Character Voice Fingerprints (sorted deterministically by id)
    if !canon.characters.is_empty() {
        let mut voice_text = String::new();
        for ch in &canon.characters {
            voice_text.push_str(&format!(
                "- {} ({}): voice=[{}]; constraints=[{}]",
                ch.name,
                ch.id,
                ch.voice_fingerprint,
                ch.hard_constraints.join("; ")
            ));
            if !ch.sample_lines.is_empty() {
                voice_text.push_str(&format!("; samples=[\"{}\"]", ch.sample_lines.join("\" / \"")));
            }
            voice_text.push('\n');
        }
        push_section(
            &mut sections,
            "prefix_character_voices",
            "immutable_prefix",
            "Character Voice Fingerprints",
            "canon",
            voice_text,
            false,
            false,
        );
    }

    // 1.4 Current Volume Summary (stable across the entire volume)
    if let Some(vol) = volumes
        .iter()
        .find(|v| chapter_index >= v.start_chapter && (v.end_chapter == 0 || chapter_index <= v.end_chapter))
        .or_else(|| volumes.last())
    {
        let vol_text = format!(
            "Volume: {} (ch{}-ch{})\n{}\nMilestones: {}",
            vol.title,
            vol.start_chapter,
            vol.end_chapter,
            vol.summary,
            vol.milestones.join(" | ")
        );
        push_section(
            &mut sections,
            "prefix_volume_summary",
            "immutable_prefix",
            "Current Volume Summary",
            "plan",
            vol_text,
            false,
            false,
        );
    }

    // =========================================================================
    // GROUP 2: DYNAMIC SUFFIX (changes per chapter/turn — strictly after prefix!)
    // =========================================================================

    // 2.1 Current Arc Summary
    if let Some(arc) = arcs
        .iter()
        .find(|a| chapter_index >= a.start_chapter && (a.end_chapter == 0 || chapter_index <= a.end_chapter))
        .or_else(|| arcs.last())
    {
        let arc_text = format!(
            "Arc: {} (ch{}-ch{})\n{}\nGoals: {}",
            arc.title,
            arc.start_chapter,
            arc.end_chapter,
            arc.summary,
            arc.goals.join(" | ")
        );
        push_section(
            &mut sections,
            "suffix_arc_summary",
            "dynamic_suffix",
            "Current Arc Summary",
            "plan",
            arc_text,
            false,
            false,
        );
    }

    // 2.2 Sliding Window of Last 3 Chapter Summaries (strictly < chapter_index!)
    let mut prior_summaries: Vec<_> = events
        .iter()
        .filter(|e| e.event_type == EventType::ChapterSummary && e.chapter_index < chapter_index)
        .collect();
    prior_summaries.sort_by_key(|e| e.chapter_index);
    let window_summaries: Vec<String> = prior_summaries
        .into_iter()
        .rev()
        .take(3)
        .rev()
        .map(|e| format!("Ch{:03} (t={}): {}", e.chapter_index, e.world_time, e.summary))
        .collect();
    if !window_summaries.is_empty() {
        push_section(
            &mut sections,
            "suffix_recent_summaries",
            "dynamic_suffix",
            "Recent 3 Chapters Sliding Window",
            "events",
            window_summaries.join("\n"),
            false,
            false,
        );
    }

    // 2.3 Previous Chapter Tail (strictly chapter_index - 1)
    if chapter_index > 1 {
        if let Ok(prev_content) = read_chapter_content_sync(bdir, chapter_index - 1) {
            let trimmed = prev_content.trim();
            if !trimmed.is_empty() {
                let tail_chars = book_cfg.prev_chapter_tail_chars.max(200);
                let tail: String = trimmed
                    .chars()
                    .rev()
                    .take(tail_chars)
                    .collect::<String>()
                    .chars()
                    .rev()
                    .collect();
                push_section(
                    &mut sections,
                    "suffix_prev_tail",
                    "dynamic_suffix",
                    &format!("Previous Chapter (Ch{:03}) Tail", chapter_index - 1),
                    "manuscript",
                    tail,
                    false,
                    false,
                );
            }
        }
    }

    // 2.4 Strictly No-Look-Ahead World State Slice at (world_time <= T, chapter < N)
    let prior_events: Vec<_> = events
        .iter()
        .filter(|e| e.chapter_index < chapter_index && e.world_time <= target_world_time + 1e-9)
        .cloned()
        .collect();
    let state = replay_world_state(&canon, &prior_events, SliceQuery::WorldTime(target_world_time));
    let mut state_lines = vec![format!(
        "Physical Slice: world_time={} (chapter_index={}, mode={})",
        target_world_time, chapter_index, bp.narrative_mode
    )];
    for ch in &state.characters {
        let in_cast = bp.cast.is_empty()
            || bp.cast.iter().any(|c| c == &ch.id || c == &ch.name)
            || bp.pov == ch.id
            || bp.pov == ch.name;
        if in_cast {
            state_lines.push(format!(
                "- {} ({}): age={}, status={}, loc={}, title={}, mood={}",
                ch.name, ch.id, ch.computed_age, ch.status, ch.location_id, ch.title, ch.mood
            ));
        }
    }
    push_section(
        &mut sections,
        "suffix_world_slice",
        "dynamic_suffix",
        "Dynamic Cast & World State Slice (Zero Look-Ahead)",
        "world_state",
        state_lines.join("\n"),
        false,
        false,
    );

    // 2.5 Active / Due / Overdue Foreshadows
    let foreshadows = replay_foreshadow_ledger(&prior_events, chapter_index);
    let active_fs: Vec<String> = foreshadows
        .into_iter()
        .filter(|f| f.status != "paid_off")
        .map(|f| {
            format!(
                "- [{}] {} (planted ch{:03}, due={:?}): {}",
                f.status, f.title, f.planted_chapter, f.due_chapter, f.description
            )
        })
        .collect();
    if !active_fs.is_empty() {
        push_section(
            &mut sections,
            "suffix_foreshadows",
            "dynamic_suffix",
            "Active & Due Foreshadows",
            "foreshadow",
            active_fs.join("\n"),
            false,
            false,
        );
    }

    // 2.6 SQLite FTS5 Historical Manuscript Recalls (strictly < chapter_index, toggleable!)
    let mut query_terms: Vec<String> = bp.cast.clone();
    if !bp.location_id.is_empty() {
        query_terms.push(bp.location_id.clone());
    }
    if !bp.title.is_empty() {
        query_terms.push(bp.title.clone());
    }
    for s in &bp.scenes {
        if !s.title.is_empty() {
            query_terms.push(s.title.clone());
        }
    }
    if let Ok(conn) = open_db_sync(&db_path_for(bdir)) {
        if let Ok(hits) = search_manuscripts_fts_sync(&conn, &query_terms, chapter_index, 3) {
            for hit in hits {
                let excluded = exclude_recalls.contains(&hit.id);
                push_section(
                    &mut sections,
                    &hit.id,
                    "dynamic_suffix",
                    &format!("FTS5 Recall: Ch{:03} {}", hit.chapter_index, hit.title),
                    "fts_recall",
                    hit.snippet,
                    true,
                    excluded,
                );
            }
        }
    }

    // 2.7 Bound Reference Library Craft Slices (isolated from canon truth, toggleable!)
    if !book_cfg.bound_references.is_empty() {
        if let Ok(chunks) =
            search_bound_references_sync(data_dir, &book_cfg.bound_references, &query_terms, 2)
        {
            for ch in chunks {
                let excluded = exclude_refs.contains(&ch.id);
                let framed = format!(
                    "[CRAFT REFERENCE ONLY — NEVER IMPORT FACTS INTO CANON]\nCategory: {} | {}\n{}",
                    ch.category, ch.title, ch.content
                );
                push_section(
                    &mut sections,
                    &ch.id,
                    "dynamic_suffix",
                    &format!("Craft Reference: {}", ch.title),
                    "reference_craft",
                    framed,
                    true,
                    excluded,
                );
            }
        }
    }

    // 2.8 Scene Blueprint
    let bp_json = serde_json::to_string_pretty(&bp).unwrap_or_default();
    push_section(
        &mut sections,
        "suffix_blueprint",
        "dynamic_suffix",
        "Chapter Scene Blueprint",
        "blueprint",
        bp_json,
        false,
        false,
    );

    // 2.9 Hard Boundaries: Future Concepts (No Look-Ahead) + Secret Boundaries
    let concepts = replay_concepts(
        &events,
        SliceQuery::Dual {
            chapter: chapter_index,
            world_time: target_world_time,
        },
    );
    let future_terms: Vec<String> = concepts
        .into_iter()
        .filter(|c| !c.available_at_slice)
        .map(|c| format!("{} (effective t={}, ch{:03})", c.name, c.effective_time, c.effective_chapter))
        .collect();

    let secrets = replay_secrets_matrix(
        &prior_events,
        SliceQuery::Dual {
            chapter: chapter_index,
            world_time: target_world_time,
        },
    );
    let hidden_from_pov: Vec<String> = secrets
        .into_iter()
        .filter(|s| s.author_truth && !bp.pov.is_empty() && !s.char_known.contains_key(&bp.pov))
        .map(|s| format!("{} (POV '{}' does NOT know this yet)", s.title, bp.pov))
        .collect();

    let mut boundary_lines = Vec::new();
    if !future_terms.is_empty() {
        boundary_lines.push(format!(
            "Concepts NOT YET EXISTENT at world_time {}: {}",
            target_world_time,
            future_terms.join(", ")
        ));
    }
    if !hidden_from_pov.is_empty() {
        boundary_lines.push(format!("Epistemic boundaries: {}", hidden_from_pov.join("; ")));
    }
    if !bp.forbidden_disclosures.is_empty() {
        boundary_lines.push(format!(
            "Deferred reveals for later chapters: {}",
            bp.forbidden_disclosures.join(", ")
        ));
    }
    if !boundary_lines.is_empty() {
        push_section(
            &mut sections,
            "suffix_boundaries",
            "dynamic_suffix",
            "Causal & Epistemic Boundaries",
            "solver",
            boundary_lines.join("\n"),
            false,
            false,
        );
    }

    // 2.10 Task Anchor #2 (recency anchor + live director steering)
    let mut task_text = format!(
        "<task>\nDraft Chapter {} ('{}') at world_time {} ({} mode), POV='{}', Strand='{}', target {} words.\nFollow the scene blueprint, character voice fingerprints, and zero-blank-line formatting if enabled.\n",
        chapter_index,
        bp.title,
        target_world_time,
        bp.narrative_mode,
        bp.pov,
        bp.strand,
        bp.target_words
    );
    if let Some(note) = steering_note {
        if !note.trim().is_empty() {
            task_text.push_str(&format!("\nDirector Steering Instruction:\n{}\n", note.trim()));
        }
    }
    task_text.push_str("</task>");
    push_section(
        &mut sections,
        "suffix_task_anchor",
        "dynamic_suffix",
        "Task Anchor",
        "task",
        task_text,
        false,
        false,
    );

    let mut prefix_concat = String::new();
    let mut prefix_tokens = 0usize;
    let mut total_tokens = 0usize;
    for s in &sections {
        if s.excluded {
            continue;
        }
        total_tokens += s.tokens;
        if s.group == "immutable_prefix" {
            prefix_tokens += s.tokens;
            prefix_concat.push_str(&s.content);
            prefix_concat.push('\n');
        }
    }

    let prefix_hash = sha256_hex(prefix_concat.as_bytes());
    let estimated_cache_hit_pct = if total_tokens > 0 {
        ((prefix_tokens as f64 / total_tokens as f64) * 100.0 * 10.0).round() / 10.0
    } else {
        0.0
    };

    Ok(ContextPack {
        prefix_hash,
        estimated_input_tokens: total_tokens,
        estimated_prefix_tokens: prefix_tokens,
        estimated_cache_hit_pct,
        sections,
    })
}

#[allow(clippy::too_many_arguments)]
fn push_section(
    sections: &mut Vec<ContextSection>,
    id: &str,
    group: &str,
    title: &str,
    source_type: &str,
    content: String,
    toggleable: bool,
    excluded: bool,
) {
    let tokens = estimate_tokens(&content);
    sections.push(ContextSection {
        id: id.to_string(),
        group: group.to_string(),
        title: title.to_string(),
        source_type: source_type.to_string(),
        content,
        tokens,
        toggleable,
        excluded,
    });
}
