use crate::config::ConfigStore;
use crate::error::{AppError, AppResult};
use crate::llm::parser::{parse_llm_json, strip_think_and_fences};
use crate::llm::{LlmRequest, LlmRouter};
use crate::models::event::{EventType, WorldEvent};
use crate::models::plan::{
    ArcPlan, BranchOption, BranchSet, SceneBlueprint, ShortStoryPlan, WorldTickProposal,
};
use crate::models::reference::ReferenceChunk;
use crate::models::review::{
    DiffHunk, InlineAnnotation, ReaderReaction, ReviewReport, SepiaFinding, SepiaPassResult,
    UsageMetrics,
};
use crate::pipeline::context_pack::build_context_pack_sync;
use crate::pipeline::diff::compute_diff_hunks;
use crate::storage::book_fs::{
    book_dir, chapter_tokens_used_sync, infer_default_world_time_sync, load_blueprint_sync,
    load_book_config_sync, load_canon_sync, log_run_usage_sync, read_chapter_content_sync,
};
use crate::storage::count_words;
use crate::storage::events::read_events_sync;
use crate::storage::sqlite::{db_path_for, list_chapters_sync, open_db_sync};
use crate::world::replay::{replay_world_state, SliceQuery};
use crate::world::solver::{run_all_solvers, SolverInput};
use serde::Deserialize;
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

/// Strips trailing `--- / ## Dynamic Context` template placeholder blocks from prompt files
/// before embedding into `immutable_system_prefix`.
pub fn strip_dynamic_template_tail(prompt: &str) -> String {
    if let Some(idx) = prompt.find("\n---\n\n## Dynamic Context") {
        return prompt[..idx].trim_end().to_string();
    }
    if let Some(idx) = prompt.find("\n---\n## Dynamic Context") {
        return prompt[..idx].trim_end().to_string();
    }
    if let Some(idx) = prompt.find("\n## Dynamic Context") {
        return prompt[..idx].trim_end().to_string();
    }
    prompt.trim_end().to_string()
}

/// Generates a stable opaque session ID scoped to a book+chapter (for providers declaring `session_header`).
pub fn chapter_session_id(book_id: &str, chapter_index: u32) -> String {
    format!("nf-{book_id}-ch{chapter_index:03}")
}

/// Parses Sepia Critic output supporting BOTH `{ passes, reader_reactions }`
/// AND `config-templates/prompts/critic_sepia.md` `{ overall_score, verdict, summary, issues, persona_notes }`.
pub fn parse_critic_output(
    raw: &str,
    include_readers: bool,
) -> (Vec<SepiaPassResult>, Option<Vec<ReaderReaction>>) {
    #[derive(Deserialize)]
    struct RawIssue {
        #[serde(default = "default_pass_name")]
        pass: String,
        #[serde(default)]
        line_start: Option<usize>,
        #[serde(default)]
        line: Option<usize>,
        #[serde(default)]
        quote: String,
        #[serde(default, alias = "issue")]
        diagnosis: String,
        #[serde(default)]
        suggestion: String,
    }
    fn default_pass_name() -> String {
        "pass1_architecture".to_string()
    }

    #[derive(Deserialize)]
    struct RawPersona {
        persona: String,
        #[serde(default)]
        score: Option<f64>,
        comment: String,
        #[serde(default)]
        drop_risk: Option<String>,
    }

    #[derive(Deserialize)]
    struct UnifiedCriticPayload {
        #[serde(default)]
        summary: String,
        #[serde(default)]
        overall_score: Option<f64>,
        #[serde(default)]
        passes: Vec<SepiaPassResult>,
        #[serde(default)]
        issues: Vec<RawIssue>,
        #[serde(default)]
        reader_reactions: Vec<ReaderReaction>,
        #[serde(default)]
        persona_notes: Vec<RawPersona>,
    }

    if let Ok(parsed) = parse_llm_json::<UnifiedCriticPayload>(raw) {
        let passes = if !parsed.passes.is_empty() {
            parsed.passes
        } else if !parsed.issues.is_empty() || !parsed.summary.is_empty() {
            let mut grouped: BTreeMap<String, Vec<SepiaFinding>> = BTreeMap::new();
            for iss in parsed.issues {
                grouped.entry(iss.pass).or_default().push(SepiaFinding {
                    line: iss.line_start.or(iss.line),
                    quote: iss.quote,
                    issue: iss.diagnosis,
                    suggestion: iss.suggestion,
                });
            }
            if grouped.is_empty() {
                vec![SepiaPassResult {
                    pass_name: "Critic Summary".to_string(),
                    summary: parsed.summary,
                    findings: vec![],
                }]
            } else {
                grouped
                    .into_iter()
                    .map(|(pass_name, findings)| SepiaPassResult {
                        pass_name,
                        summary: parsed.summary.clone(),
                        findings,
                    })
                    .collect()
            }
        } else {
            vec![SepiaPassResult {
                pass_name: "Critic Summary".to_string(),
                summary: strip_think_and_fences(raw),
                findings: vec![],
            }]
        };

        let reactions_vec: Vec<ReaderReaction> = if !parsed.reader_reactions.is_empty() {
            parsed.reader_reactions
        } else {
            let default_score = parsed.overall_score.map(|s| s.round() as i32).unwrap_or(8);
            parsed
                .persona_notes
                .into_iter()
                .map(|p| ReaderReaction {
                    persona: p.persona,
                    score: p.score.map(|s| s.round() as i32).unwrap_or(default_score),
                    comment: p.comment,
                    drop_risk: p.drop_risk.unwrap_or_else(|| "low".to_string()),
                })
                .collect()
        };

        let reactions = if include_readers && !reactions_vec.is_empty() {
            Some(reactions_vec)
        } else {
            None
        };
        return (passes, reactions);
    }

    (
        vec![SepiaPassResult {
            pass_name: "Critic Summary".to_string(),
            summary: strip_think_and_fences(raw),
            findings: vec![],
        }],
        None,
    )
}

/// Parses structured `{ hunks: [...] }` JSON (from `adversarial_cut.md` / `annotate_revise.md`)
/// and applies each hunk deterministically to `original` to produce `(revised, hunks)`.
/// Falls back to full-prose diffing if LLM returned full revised prose instead of JSON hunks.
pub fn parse_hunks_or_revised_prose(
    original: &str,
    raw_llm_output: &str,
    default_reason: &str,
) -> (String, Vec<DiffHunk>) {
    #[derive(Deserialize)]
    struct RawHunk {
        #[serde(default)]
        id: String,
        #[serde(default, alias = "line_start")]
        start_line: usize,
        #[serde(default, alias = "line_end")]
        end_line: usize,
        #[serde(default, alias = "original")]
        original_text: String,
        #[serde(default, alias = "revised")]
        revised_text: String,
        #[serde(default)]
        reason: String,
    }
    #[derive(Deserialize)]
    struct HunksEnvelope {
        #[serde(default)]
        hunks: Vec<RawHunk>,
    }

    if let Ok(env) = parse_llm_json::<HunksEnvelope>(raw_llm_output) {
        if !env.hunks.is_empty() {
            let mut revised = original.to_string();
            let mut hunks = Vec::with_capacity(env.hunks.len());
            for (idx, h) in env.hunks.into_iter().enumerate() {
                if !h.original_text.is_empty() && revised.contains(&h.original_text) {
                    revised = revised.replacen(&h.original_text, &h.revised_text, 1);
                }
                hunks.push(DiffHunk {
                    id: if h.id.is_empty() {
                        format!("hunk_{:03}", idx + 1)
                    } else {
                        h.id
                    },
                    start_line: h.start_line.max(1),
                    end_line: h.end_line.max(h.start_line).max(1),
                    original_text: h.original_text,
                    revised_text: h.revised_text,
                    reason: if h.reason.is_empty() {
                        default_reason.to_string()
                    } else {
                        h.reason
                    },
                });
            }
            return (revised, hunks);
        }
    }

    let revised = strip_think_and_fences(raw_llm_output);
    let hunks = compute_diff_hunks(original, &revised, default_reason);
    (revised, hunks)
}

/// Parses extracted events supporting BOTH `"events"` and `"proposed_events"` (`extract_events.md`).
pub fn parse_extracted_events(
    raw: &str,
    chapter_index: u32,
    default_world_time: f64,
) -> Vec<WorldEvent> {
    #[derive(Deserialize)]
    struct RawEvent {
        event_type: EventType,
        #[serde(default)]
        chapter_index: Option<u32>,
        #[serde(default)]
        world_time: Option<f64>,
        #[serde(default)]
        summary: String,
        #[serde(default)]
        payload: serde_json::Value,
        #[serde(default)]
        source_quote: Option<String>,
    }
    #[derive(Deserialize)]
    struct ExtractEnvelope {
        #[serde(default, alias = "proposed_events")]
        events: Vec<RawEvent>,
    }

    let map_raw = |r: RawEvent| {
        let mut ev = WorldEvent::new(
            r.event_type,
            r.chapter_index.unwrap_or(chapter_index),
            r.world_time.unwrap_or(default_world_time),
            r.summary,
            r.payload,
        );
        ev.source_quote = r.source_quote;
        ev
    };

    match parse_llm_json::<ExtractEnvelope>(raw) {
        Ok(env) if !env.events.is_empty() => env.events.into_iter().map(map_raw).collect(),
        _ => parse_llm_json::<Vec<RawEvent>>(raw)
            .unwrap_or_default()
            .into_iter()
            .map(map_raw)
            .collect(),
    }
}

/// Parses WorldTick output supporting BOTH `"events"` and `"proposed_events"` (`world_tick.md`).
pub fn parse_world_tick_output(
    raw: &str,
    default_chapter: u32,
    to_world_time: f64,
) -> (String, Vec<WorldEvent>) {
    #[derive(Deserialize)]
    struct RawTickEvent {
        #[serde(default = "default_offscreen")]
        event_type: EventType,
        #[serde(default)]
        chapter_index: Option<u32>,
        #[serde(default)]
        world_time: Option<f64>,
        #[serde(default)]
        summary: String,
        #[serde(default)]
        payload: serde_json::Value,
        #[serde(default)]
        source_quote: Option<String>,
    }
    fn default_offscreen() -> EventType {
        EventType::OffscreenEvent
    }
    #[derive(Deserialize)]
    struct TickResp {
        #[serde(default)]
        reasoning: String,
        #[serde(default, alias = "proposed_events")]
        events: Vec<RawTickEvent>,
    }

    if let Ok(parsed) = parse_llm_json::<TickResp>(raw) {
        let events: Vec<WorldEvent> = parsed
            .events
            .into_iter()
            .map(|e| {
                let mut ev = WorldEvent::new(
                    e.event_type,
                    e.chapter_index.unwrap_or(default_chapter),
                    e.world_time.unwrap_or(to_world_time),
                    e.summary,
                    e.payload,
                );
                ev.source_quote = e.source_quote;
                ev
            })
            .collect();
        let reasoning = if parsed.reasoning.is_empty() && !events.is_empty() {
            format!("Simulated {} off-screen world event(s).", events.len())
        } else {
            parsed.reasoning
        };
        return (reasoning, events);
    }

    (strip_think_and_fences(raw), vec![])
}

/// Parses ArcPlan output supporting BOTH `{ title, summary, goals }`
/// AND `config-templates/prompts/plan_arc.md` `{ arc_id, title, start_chapter, end_chapter, core_conflict, arc_payoff, chapters }`.
pub fn parse_arc_output(
    raw: &str,
    volume_id: &str,
    default_start: u32,
    num_chapters: u32,
) -> ArcPlan {
    #[derive(Deserialize)]
    struct RawArcChapter {
        #[serde(default)]
        chapter_index: u32,
        #[serde(default)]
        title: String,
        #[serde(default)]
        goal: String,
    }
    #[derive(Deserialize)]
    struct UnifiedArcJson {
        #[serde(default)]
        arc_id: String,
        #[serde(default)]
        title: String,
        #[serde(default)]
        start_chapter: Option<u32>,
        #[serde(default)]
        end_chapter: Option<u32>,
        #[serde(default)]
        summary: String,
        #[serde(default)]
        core_conflict: String,
        #[serde(default)]
        arc_payoff: String,
        #[serde(default)]
        goals: Vec<String>,
        #[serde(default)]
        chapters: Vec<RawArcChapter>,
    }

    if let Ok(parsed) = parse_llm_json::<UnifiedArcJson>(raw) {
        let start_ch = parsed.start_chapter.unwrap_or(default_start);
        let end_ch = parsed
            .end_chapter
            .unwrap_or(start_ch + num_chapters.saturating_sub(1));
        let summary = if !parsed.summary.trim().is_empty() {
            parsed.summary
        } else {
            let mut parts = Vec::new();
            if !parsed.core_conflict.trim().is_empty() {
                parts.push(format!("核心冲突：{}", parsed.core_conflict.trim()));
            }
            if !parsed.arc_payoff.trim().is_empty() {
                parts.push(format!("弧尾兑现：{}", parsed.arc_payoff.trim()));
            }
            parts.join("\n")
        };
        let goals = if !parsed.goals.is_empty() {
            parsed.goals
        } else {
            parsed
                .chapters
                .into_iter()
                .map(|c| {
                    if !c.goal.trim().is_empty() {
                        format!("Ch{:03} {}: {}", c.chapter_index, c.title, c.goal)
                    } else {
                        format!("Ch{:03} {}", c.chapter_index, c.title)
                    }
                })
                .collect()
        };
        return ArcPlan {
            id: if !parsed.arc_id.trim().is_empty() {
                parsed.arc_id
            } else {
                format!("arc_{}", &uuid::Uuid::new_v4().to_string()[..8])
            },
            volume_id: volume_id.to_string(),
            title: if parsed.title.trim().is_empty() {
                format!("Arc Ch{}-{}", start_ch, end_ch)
            } else {
                parsed.title
            },
            start_chapter: start_ch,
            end_chapter: end_ch,
            summary,
            goals,
            status: "active".to_string(),
        };
    }

    ArcPlan {
        id: format!("arc_{}", &uuid::Uuid::new_v4().to_string()[..8]),
        volume_id: volume_id.to_string(),
        title: format!("Arc Ch{}-{}", default_start, default_start + num_chapters - 1),
        start_chapter: default_start,
        end_chapter: default_start + num_chapters.saturating_sub(1),
        summary: strip_think_and_fences(raw),
        goals: vec![],
        status: "active".to_string(),
    }
}

/// Parses Branch Forecast options tolerating float `tension_score` and optional `blueprint_draft`.
/// Synthesizes `blueprint_draft` using top-level `opening_hook`/`closing_hook` and monotonic `inferred_world_time`
/// when `blueprint_draft` is omitted, and drops any malformed options missing title or summary.
pub fn parse_branch_options(
    raw: &str,
    chapter_index: u32,
    inferred_world_time: f64,
) -> Vec<BranchOption> {
    #[derive(Deserialize)]
    struct RawBranchOpt {
        #[serde(default)]
        id: String,
        #[serde(default)]
        title: String,
        #[serde(default)]
        summary: String,
        #[serde(default)]
        character_cost: String,
        #[serde(default)]
        tension_score: f64,
        #[serde(default)]
        foreshadow_impact: String,
        #[serde(default)]
        opening_hook: String,
        #[serde(default)]
        closing_hook: String,
        #[serde(default)]
        blueprint_draft: Option<SceneBlueprint>,
    }
    #[derive(Deserialize)]
    struct BranchEnvelope {
        #[serde(default)]
        options: Vec<RawBranchOpt>,
    }

    let raw_opts = parse_llm_json::<BranchEnvelope>(raw)
        .map(|e| e.options)
        .or_else(|_| parse_llm_json::<Vec<RawBranchOpt>>(raw))
        .unwrap_or_default();

    raw_opts
        .into_iter()
        .filter(|o| !o.title.trim().is_empty() && !o.summary.trim().is_empty())
        .enumerate()
        .map(|(idx, o)| {
            let mut bp = match o.blueprint_draft {
                Some(mut existing) => {
                    existing.chapter_index = chapter_index;
                    if existing.world_time <= 0.0
                        && !existing.narrative_mode.eq_ignore_ascii_case("flashback")
                    {
                        existing.world_time = inferred_world_time;
                    }
                    if existing.title.trim().is_empty() {
                        existing.title = o.title.trim().to_string();
                    }
                    if existing.opening_hook.trim().is_empty() && !o.opening_hook.trim().is_empty()
                    {
                        existing.opening_hook = o.opening_hook.trim().to_string();
                    }
                    if existing.closing_hook.trim().is_empty() && !o.closing_hook.trim().is_empty()
                    {
                        existing.closing_hook = o.closing_hook.trim().to_string();
                    }
                    if existing.notes.trim().is_empty() {
                        existing.notes = o.summary.trim().to_string();
                    }
                    existing
                }
                None => {
                    let mut synth = SceneBlueprint::empty(chapter_index);
                    synth.title = o.title.trim().to_string();
                    synth.world_time = inferred_world_time;
                    synth.opening_hook = o.opening_hook.trim().to_string();
                    synth.closing_hook = o.closing_hook.trim().to_string();
                    synth.notes = o.summary.trim().to_string();
                    synth
                }
            };
            bp.chapter_index = chapter_index;

            let open_hook = if !o.opening_hook.trim().is_empty() {
                Some(o.opening_hook.trim().to_string())
            } else if !bp.opening_hook.trim().is_empty() {
                Some(bp.opening_hook.clone())
            } else {
                None
            };
            let close_hook = if !o.closing_hook.trim().is_empty() {
                Some(o.closing_hook.trim().to_string())
            } else if !bp.closing_hook.trim().is_empty() {
                Some(bp.closing_hook.clone())
            } else {
                None
            };

            BranchOption {
                id: if o.id.trim().is_empty() {
                    format!("opt_{}", idx + 1)
                } else {
                    o.id.trim().to_string()
                },
                title: o.title.trim().to_string(),
                summary: o.summary.trim().to_string(),
                character_cost: o.character_cost.trim().to_string(),
                tension_score: (o.tension_score.round() as i32).clamp(1, 10),
                foreshadow_impact: o.foreshadow_impact.trim().to_string(),
                opening_hook: open_hook,
                closing_hook: close_hook,
                blueprint_draft: bp,
            }
        })
        .collect()
}

/// Parses Short-Story polish output supporting `{ revised?, hunks?, blurb_pack: String | Object }`.
pub fn parse_short_polish_output(original: &str, raw: &str) -> (String, Vec<DiffHunk>, String) {
    #[derive(Deserialize)]
    struct PolishEnvelope {
        #[serde(default)]
        revised: Option<String>,
        #[serde(default)]
        hunks: Vec<serde_json::Value>,
        #[serde(default)]
        blurb_pack: Option<serde_json::Value>,
    }

    if let Ok(env) = parse_llm_json::<PolishEnvelope>(raw) {
        let blurb_str = match env.blurb_pack {
            Some(serde_json::Value::String(s)) => s,
            Some(serde_json::Value::Object(map)) => {
                let mut lines = Vec::new();
                if let Some(titles) = map.get("titles").and_then(|v| v.as_array()) {
                    let ts: Vec<&str> = titles.iter().filter_map(|t| t.as_str()).collect();
                    if !ts.is_empty() {
                        lines.push(format!("### 备选标题\n- {}", ts.join("\n- ")));
                    }
                }
                if let Some(hb) = map.get("hook_blurb").and_then(|v| v.as_str()) {
                    lines.push(format!("### 简介\n{}", hb));
                }
                if let Some(pts) = map.get("selling_points").and_then(|v| v.as_array()) {
                    let ps: Vec<&str> = pts.iter().filter_map(|p| p.as_str()).collect();
                    if !ps.is_empty() {
                        lines.push(format!("### 卖点\n- {}", ps.join("\n- ")));
                    }
                }
                lines.join("\n\n")
            }
            _ => String::new(),
        };

        if !env.hunks.is_empty() {
            let hunks_json = serde_json::json!({ "hunks": env.hunks }).to_string();
            let (revised, hunks) =
                parse_hunks_or_revised_prose(original, &hunks_json, "Short-story de-AI polish");
            return (revised, hunks, blurb_str);
        }
        if let Some(rev) = env.revised {
            let hunks = compute_diff_hunks(original, &rev, "Short-story de-AI polish");
            return (rev, hunks, blurb_str);
        }
    }

    let revised = strip_think_and_fences(raw);
    let hunks = compute_diff_hunks(original, &revised, "Short-story de-AI polish");
    (revised, hunks, String::new())
}

/// Parses Book Deconstructor output supporting `deconstruct_book.md` JSON (`report_md` + structured `chunks`)
/// as well as raw Markdown fallback.
pub fn parse_deconstruct_output(ref_id: &str, raw: &str) -> (String, Vec<ReferenceChunk>) {
    #[derive(Deserialize)]
    struct RawChunk {
        #[serde(default)]
        id: String,
        #[serde(default)]
        category: String,
        #[serde(default)]
        title: String,
        #[serde(default)]
        content: String,
        #[serde(default)]
        craft_pattern: String,
        #[serde(default)]
        transfer_caveat: String,
        #[serde(default)]
        tags: Vec<String>,
    }
    #[derive(Deserialize)]
    struct DeconstructJson {
        #[serde(default)]
        report_md: String,
        #[serde(default)]
        chunks: Vec<RawChunk>,
    }

    if let Ok(parsed) = parse_llm_json::<DeconstructJson>(raw) {
        if !parsed.report_md.trim().is_empty() || !parsed.chunks.is_empty() {
            let chunks: Vec<ReferenceChunk> = parsed
                .chunks
                .into_iter()
                .enumerate()
                .map(|(idx, c)| {
                    let body = if !c.content.trim().is_empty() {
                        c.content
                    } else if !c.transfer_caveat.trim().is_empty() {
                        format!(
                            "技法模式：{}\n迁移边界：{}",
                            c.craft_pattern.trim(),
                            c.transfer_caveat.trim()
                        )
                    } else {
                        c.craft_pattern
                    };
                    ReferenceChunk {
                        id: if c.id.is_empty() {
                            format!("{}_craft_{:02}", ref_id, idx + 1)
                        } else {
                            format!("{}_{}", ref_id, c.id)
                        },
                        ref_id: ref_id.to_string(),
                        category: if c.category.is_empty() {
                            "style_craft".to_string()
                        } else {
                            c.category
                        },
                        title: c.title,
                        content: body,
                        tags: c.tags,
                    }
                })
                .collect();
            let report = if parsed.report_md.trim().is_empty() {
                strip_think_and_fences(raw)
            } else {
                parsed.report_md
            };
            let final_chunks = if chunks.is_empty() {
                parse_deconstruct_chunks(ref_id, &report)
            } else {
                chunks
            };
            return (report, final_chunks);
        }
    }

    let report = strip_think_and_fences(raw);
    let chunks = parse_deconstruct_chunks(ref_id, &report);
    (report, chunks)
}

/// Runs Layer 2 cross-model Sepia 3-Pass Narrative Critic + optional Multi-Reader Personas.
pub async fn run_sepia_critic(
    data_dir: &Path,
    config: &ConfigStore,
    llm: &LlmRouter,
    book_id: &str,
    chapter_index: u32,
    draft_text: &str,
    run_reader_sim: bool,
) -> AppResult<(Vec<SepiaPassResult>, Option<Vec<ReaderReaction>>, UsageMetrics)> {
    let bdir = book_dir(data_dir, book_id)?;
    let snap = config.snapshot();
    let bdir_load = bdir.clone();
    let (book_cfg, canon, used_tokens) = tokio::task::spawn_blocking(move || -> AppResult<_> {
        let cfg = load_book_config_sync(&bdir_load)?;
        let canon = load_canon_sync(&bdir_load)?;
        let used = chapter_tokens_used_sync(&bdir_load, chapter_index);
        Ok((cfg, canon, used))
    })
    .await??;

    let mut sys = snap
        .prompts
        .get("critic_sepia")
        .map(|s| strip_dynamic_template_tail(s))
        .unwrap_or_else(|| {
            "You are an independent literary critic performing a 3-pass Sepia narrative audit. Return strictly JSON."
                .to_string()
        });
    if let Some(sepia_skill) = snap.skills.get("sepia-deai") {
        sys.push_str("\n\n");
        sys.push_str(sepia_skill);
    }

    let numbered_lines: String = draft_text
        .lines()
        .enumerate()
        .map(|(i, l)| format!("{:03}| {}", i + 1, l))
        .collect::<Vec<_>>()
        .join("\n");

    let mut voice_ref = String::new();
    for ch in &canon.characters {
        voice_ref.push_str(&format!("- {}: {}\n", ch.name, ch.voice_fingerprint));
    }

    let user = format!(
        "Character Voice Fingerprints:\n{}\n\nInclude multi-reader personas (veteran reader, fast-paced platform reader, literary editor): {}\n\nChapter {} Draft (with line numbers):\n{}",
        voice_ref, run_reader_sim, chapter_index, numbered_lines
    );

    let resp = llm
        .complete(LlmRequest {
            role: "critic".to_string(),
            immutable_system_prefix: sys,
            dynamic_user_prompt: user,
            logical_session_id: chapter_session_id(book_id, chapter_index),
            temperature_override: Some(0.25),
            reasoning_effort_override: None,
            max_tokens_override: None,
            chapter_tokens_so_far: used_tokens,
            book_max_tokens_per_chapter: book_cfg.max_tokens_per_chapter,
        })
        .await?;

    let bdir_log = bdir.clone();
    let book_id_s = book_id.to_string();
    let usage_c = resp.usage.clone();
    let _ = tokio::task::spawn_blocking(move || {
        log_run_usage_sync(
            &bdir_log,
            &book_id_s,
            Some(chapter_index),
            "review_sepia_critic",
            &usage_c,
            "ok",
        )
    })
    .await;

    let (passes, reactions) = parse_critic_output(&resp.content, run_reader_sim);
    Ok((passes, reactions, resp.usage))
}

/// Collapses extraneous blank lines between consecutive narrative paragraphs when Rule 152 is enabled,
/// preserving markdown headings (`# ...`) and explicit scene breaks (`***` / `---`).
pub fn normalize_rule152_paragraphs(text: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    let mut prev_was_structural = true;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if prev_was_structural && !out.is_empty() && !out.last().unwrap().trim().is_empty() {
                out.push("");
            }
            continue;
        }
        let is_structural = trimmed.starts_with('#') || trimmed == "***" || trimmed == "---";
        out.push(line);
        prev_was_structural = is_structural;
    }
    let mut joined = out.join("\n");
    if text.ends_with('\n') && !joined.ends_with('\n') {
        joined.push('\n');
    }
    joined
}

/// Runs Adversarial Cut Diff: trims bloat/explainer prose and returns Red/Green Hunk Diffs.
pub async fn run_adversarial_cut(
    data_dir: &Path,
    config: &ConfigStore,
    llm: &LlmRouter,
    book_id: &str,
    chapter_index: u32,
    target_cut_words: u32,
) -> AppResult<(String, String, String, Vec<DiffHunk>, usize, UsageMetrics)> {
    let bdir = book_dir(data_dir, book_id)?;
    let bdir_load = bdir.clone();
    let (original, book_cfg, used_tokens) = tokio::task::spawn_blocking(move || -> AppResult<_> {
        let orig = read_chapter_content_sync(&bdir_load, chapter_index)?;
        let cfg = load_book_config_sync(&bdir_load)?;
        let used = chapter_tokens_used_sync(&bdir_load, chapter_index);
        Ok((orig, cfg, used))
    })
    .await??;

    if original.trim().is_empty() {
        return Err(AppError::BadRequest(format!(
            "Chapter {} is empty; write or save a draft before running cut-diff",
            chapter_index
        )));
    }
    let snap = config.snapshot();

    let sys = snap
        .prompts
        .get("adversarial_cut")
        .map(|s| strip_dynamic_template_tail(s))
        .unwrap_or_else(|| {
            "You are a ruthless adversarial line editor. Output structured JSON {\"hunks\": [{\"id\", \"line_start\", \"line_end\", \"original\", \"revised\", \"reason\"}]}."
                .to_string()
        });

    let numbered: String = original
        .lines()
        .enumerate()
        .map(|(i, l)| format!("{:03}| {}", i + 1, l))
        .collect::<Vec<_>>()
        .join("\n");

    let user = format!(
        "Target reduction: approximately {} words.\nPreserve exact plot facts, names, and paragraph structure.\n\nOriginal Chapter {} (with line numbers):\n{}",
        target_cut_words, chapter_index, numbered
    );

    let resp = llm
        .complete(LlmRequest {
            role: "de_ai".to_string(),
            immutable_system_prefix: sys,
            dynamic_user_prompt: user,
            logical_session_id: chapter_session_id(book_id, chapter_index),
            temperature_override: Some(0.35),
            reasoning_effort_override: None,
            max_tokens_override: None,
            chapter_tokens_so_far: used_tokens,
            book_max_tokens_per_chapter: book_cfg.max_tokens_per_chapter,
        })
        .await?;

    let (mut revised, mut hunks) =
        parse_hunks_or_revised_prose(&original, &resp.content, "Adversarial cut: tighten prose");
    if book_cfg.zero_blank_lines_in_narrative {
        let normalized = normalize_rule152_paragraphs(&revised);
        if normalized != revised {
            revised = normalized;
            hunks = compute_diff_hunks(&original, &revised, "Adversarial cut: tighten prose");
        }
    }
    let orig_words = count_words(&original);
    let rev_words = count_words(&revised);
    let total_cut = orig_words.saturating_sub(rev_words);

    let bdir_log = bdir.clone();
    let book_id_s = book_id.to_string();
    let usage_c = resp.usage.clone();
    let rec = tokio::task::spawn_blocking(move || {
        log_run_usage_sync(
            &bdir_log,
            &book_id_s,
            Some(chapter_index),
            "adversarial_cut",
            &usage_c,
            "ok",
        )
    })
    .await??;

    Ok((rec.run_id, original, revised, hunks, total_cut, resp.usage))
}

/// Runs Batch Inline Annotation Revision and returns Red/Green Hunk Diffs.
pub async fn run_annotate_revise(
    data_dir: &Path,
    config: &ConfigStore,
    llm: &LlmRouter,
    book_id: &str,
    chapter_index: u32,
    annotations: &[InlineAnnotation],
) -> AppResult<(String, String, String, Vec<DiffHunk>, UsageMetrics)> {
    let bdir = book_dir(data_dir, book_id)?;
    let bdir_load = bdir.clone();
    let (original, book_cfg, used_tokens) = tokio::task::spawn_blocking(move || -> AppResult<_> {
        let orig = read_chapter_content_sync(&bdir_load, chapter_index)?;
        let cfg = load_book_config_sync(&bdir_load)?;
        let used = chapter_tokens_used_sync(&bdir_load, chapter_index);
        Ok((orig, cfg, used))
    })
    .await??;

    if original.trim().is_empty() {
        return Err(AppError::BadRequest("Chapter draft is empty".to_string()));
    }
    let snap = config.snapshot();

    let sys = snap
        .prompts
        .get("annotate_revise")
        .map(|s| strip_dynamic_template_tail(s))
        .unwrap_or_else(|| {
            "You are a precision manuscript reviser. Apply ONLY the author's inline annotations and return JSON {\"hunks\": [...]}."
                .to_string()
        });

    let numbered: String = original
        .lines()
        .enumerate()
        .map(|(i, l)| format!("{:03}| {}", i + 1, l))
        .collect::<Vec<_>>()
        .join("\n");
    let ann_json = serde_json::to_string_pretty(annotations)?;
    let user = format!(
        "Author Inline Annotations:\n{}\n\nOriginal Chapter {} (with line numbers):\n{}",
        ann_json, chapter_index, numbered
    );

    let resp = llm
        .complete(LlmRequest {
            role: "writer".to_string(),
            immutable_system_prefix: sys,
            dynamic_user_prompt: user,
            logical_session_id: chapter_session_id(book_id, chapter_index),
            temperature_override: Some(0.45),
            reasoning_effort_override: None,
            max_tokens_override: None,
            chapter_tokens_so_far: used_tokens,
            book_max_tokens_per_chapter: book_cfg.max_tokens_per_chapter,
        })
        .await?;

    let (mut revised, mut hunks) = parse_hunks_or_revised_prose(
        &original,
        &resp.content,
        "Applied inline author annotation",
    );
    if book_cfg.zero_blank_lines_in_narrative {
        let normalized = normalize_rule152_paragraphs(&revised);
        if normalized != revised {
            revised = normalized;
            hunks = compute_diff_hunks(&original, &revised, "Applied inline author annotation");
        }
    }

    let bdir_log = bdir.clone();
    let book_id_s = book_id.to_string();
    let usage_c = resp.usage.clone();
    let rec = tokio::task::spawn_blocking(move || {
        log_run_usage_sync(
            &bdir_log,
            &book_id_s,
            Some(chapter_index),
            "annotate_revise",
            &usage_c,
            "ok",
        )
    })
    .await??;

    Ok((rec.run_id, original, revised, hunks, resp.usage))
}

/// Extracts proposed WorldEvents from a chapter draft and runs all 5 Rust conservation solvers against them.
pub async fn run_extract_events(
    data_dir: &Path,
    config: &ConfigStore,
    llm: &LlmRouter,
    book_id: &str,
    chapter_index: u32,
) -> AppResult<(String, Vec<WorldEvent>, ReviewReport, UsageMetrics)> {
    let bdir = book_dir(data_dir, book_id)?;
    let bdir_load = bdir.clone();
    let (draft, book_cfg, canon, existing_events, existing_chapters, bp, used_tokens, world_time) =
        tokio::task::spawn_blocking(move || -> AppResult<_> {
            let draft = read_chapter_content_sync(&bdir_load, chapter_index)?;
            let book_cfg = load_book_config_sync(&bdir_load)?;
            let canon = load_canon_sync(&bdir_load)?;
            let existing_events = read_events_sync(&bdir_load.join("events.jsonl"))?;
            let conn = open_db_sync(&db_path_for(&bdir_load))?;
            let existing_chapters = list_chapters_sync(&conn)?;
            let bp = load_blueprint_sync(&bdir_load, chapter_index)?;
            let used = chapter_tokens_used_sync(&bdir_load, chapter_index);
            let world_time = bp
                .as_ref()
                .map(|b| b.world_time)
                .or_else(|| {
                    existing_chapters
                        .iter()
                        .find(|c| c.chapter_index == chapter_index)
                        .map(|c| c.world_time)
                })
                .unwrap_or_else(|| infer_default_world_time_sync(&bdir_load, chapter_index));
            Ok((
                draft,
                book_cfg,
                canon,
                existing_events,
                existing_chapters,
                bp,
                used,
                world_time,
            ))
        })
        .await??;

    let snap = config.snapshot();
    let sys = snap
        .prompts
        .get("extract_events")
        .map(|s| strip_dynamic_template_tail(s))
        .unwrap_or_else(|| {
            "Extract atomic world-state deltas from the chapter text. Return strictly JSON with `proposed_events`."
                .to_string()
        });

    let known_chars: Vec<String> = canon
        .characters
        .iter()
        .map(|c| format!("{} ({})", c.id, c.name))
        .collect();
    let known_locs: Vec<String> = canon
        .locations
        .nodes
        .iter()
        .map(|l| format!("{} ({})", l.id, l.name))
        .collect();

    let user = format!(
        "Chapter: {}, world_time: {}\nKnown Characters: {}\nKnown Locations: {}\n\nChapter Text:\n{}",
        chapter_index,
        world_time,
        known_chars.join(", "),
        known_locs.join(", "),
        draft
    );

    let resp = llm
        .complete(LlmRequest {
            role: "extractor".to_string(),
            immutable_system_prefix: sys,
            dynamic_user_prompt: user,
            logical_session_id: chapter_session_id(book_id, chapter_index),
            temperature_override: Some(0.1),
            reasoning_effort_override: None,
            max_tokens_override: None,
            chapter_tokens_so_far: used_tokens,
            book_max_tokens_per_chapter: book_cfg.max_tokens_per_chapter,
        })
        .await?;

    let mut proposed = parse_extracted_events(&resp.content, chapter_index, world_time);

    if !proposed
        .iter()
        .any(|e| e.event_type == EventType::ChapterSummary)
    {
        let excerpt: String = draft.chars().take(180).collect();
        proposed.push(WorldEvent::new(
            EventType::ChapterSummary,
            chapter_index,
            world_time,
            format!("Ch{:03} summary: {}", chapter_index, excerpt),
            serde_json::json!({
                "pov": bp.as_ref().map(|b| b.pov.clone()).unwrap_or_default(),
                "strand": bp.as_ref().map(|b| b.strand.clone()).unwrap_or_default(),
                "status": "finalized"
            }),
        ));
    }

    let solver_check = run_all_solvers(&SolverInput {
        book_cfg: &book_cfg,
        canon: &canon,
        existing_events: &existing_events,
        existing_chapters: &existing_chapters,
        chapter_index,
        world_time,
        blueprint: bp.as_ref(),
        draft_text: &draft,
        proposed_events: &proposed,
        ack_advisory_codes: &[],
        enforce_word_count: false,
    });

    let bdir_log = bdir.clone();
    let book_id_s = book_id.to_string();
    let usage_c = resp.usage.clone();
    let rec = tokio::task::spawn_blocking(move || {
        log_run_usage_sync(
            &bdir_log,
            &book_id_s,
            Some(chapter_index),
            "extract_events",
            &usage_c,
            "ok",
        )
    })
    .await??;

    Ok((rec.run_id, proposed, solver_check, resp.usage))
}

/// Runs WorldTick off-screen evolution (pure function proposing `OFFSCREEN_EVENT` + faction/character deltas).
pub async fn run_world_tick(
    data_dir: &Path,
    config: &ConfigStore,
    llm: &LlmRouter,
    book_id: &str,
    from_world_time: f64,
    to_world_time: f64,
    focus_factions: &[String],
    trigger_reason: Option<&str>,
) -> AppResult<WorldTickProposal> {
    let bdir = book_dir(data_dir, book_id)?;
    let bdir_load = bdir.clone();
    let (canon, events) = tokio::task::spawn_blocking(move || -> AppResult<_> {
        let canon = load_canon_sync(&bdir_load)?;
        let events = read_events_sync(&bdir_load.join("events.jsonl"))?;
        Ok((canon, events))
    })
    .await??;

    let state = replay_world_state(&canon, &events, SliceQuery::WorldTime(from_world_time));
    let snap = config.snapshot();

    let sys = snap
        .prompts
        .get("world_tick")
        .map(|s| strip_dynamic_template_tail(s))
        .unwrap_or_else(|| {
            "Simulate off-screen world evolution between from_world_time and to_world_time. Return strictly JSON with `proposed_events`."
                .to_string()
        });

    let user = format!(
        "Interval: world_time {} -> {}\nFocus Factions: {:?}\nReason: {}\nCurrent World Snapshot:\n{}\nFactions Goals:\n{}",
        from_world_time,
        to_world_time,
        focus_factions,
        trigger_reason.unwrap_or("Time passage between scenes/arcs"),
        serde_json::to_string_pretty(&state)?,
        serde_json::to_string_pretty(&canon.factions)?
    );

    let resp = llm
        .complete(LlmRequest {
            role: "world_tick".to_string(),
            immutable_system_prefix: sys,
            dynamic_user_prompt: user,
            logical_session_id: format!("nf-{book_id}-worldtick"),
            temperature_override: Some(0.45),
            reasoning_effort_override: None,
            max_tokens_override: None,
            chapter_tokens_so_far: 0,
            book_max_tokens_per_chapter: 500_000,
        })
        .await?;

    let bdir_log = bdir.clone();
    let book_id_s = book_id.to_string();
    let usage_c = resp.usage.clone();
    let _ = tokio::task::spawn_blocking(move || {
        log_run_usage_sync(&bdir_log, &book_id_s, None, "world_tick", &usage_c, "ok")
    })
    .await;

    let (reasoning, proposed_events) =
        parse_world_tick_output(&resp.content, state.chapter_index, to_world_time);

    Ok(WorldTickProposal {
        id: format!("tick_{}", &uuid::Uuid::new_v4().to_string()[..8]),
        from_world_time,
        to_world_time,
        status: "pending".to_string(),
        created_at: chrono::Utc::now().to_rfc3339(),
        reasoning,
        proposed_events,
    })
}

/// Generates 2–3 isolated Branching Forecast options for a chapter without mutating canon.
pub async fn run_branch_forecast(
    data_dir: &Path,
    config: &ConfigStore,
    llm: &LlmRouter,
    book_id: &str,
    chapter_index: u32,
    num_options: usize,
    prompt_hint: Option<&str>,
) -> AppResult<BranchSet> {
    let bdir = book_dir(data_dir, book_id)?;
    let snap = config.snapshot();
    let data_dir_c = data_dir.to_path_buf();
    let bdir_load = bdir.clone();
    let snap_c = snap.clone();
    let hint_owned = prompt_hint.map(|s| s.to_string());

    let (events_len, pack, inferred_world_time) =
        tokio::task::spawn_blocking(move || -> AppResult<_> {
            let events = read_events_sync(&bdir_load.join("events.jsonl"))?;
            let inferred_wt = infer_default_world_time_sync(&bdir_load, chapter_index);
            let pack = build_context_pack_sync(
                &data_dir_c,
                &bdir_load,
                &snap_c,
                chapter_index,
                &HashSet::new(),
                &HashSet::new(),
                hint_owned.as_deref(),
            )?;
            Ok((events.len(), pack, inferred_wt))
        })
        .await??;

    let (prefix, suffix) = pack.render_prompts();

    let sys = snap
        .prompts
        .get("branch_forecast")
        .map(|s| strip_dynamic_template_tail(s))
        .unwrap_or_else(|| {
            "Generate 3 contrasting Chinese narrative branch options for the upcoming chapter. Return strictly JSON with `options`."
                .to_string()
        });

    // Prefix-Cache alignment: keep immutable book canon `prefix` inside `immutable_system_prefix`!
    let full_system_prefix = if prefix.trim().is_empty() {
        sys
    } else {
        format!("{sys}\n\n{prefix}")
    };

    let user = format!(
        "请为第 {} 章构思 {} 条截然不同的中文剧情走向。\n作者方向提示：{}\n\n当前章节动态上下文：\n{}",
        chapter_index,
        num_options.clamp(2, 3),
        prompt_hint.unwrap_or("顺着上一章自然推进，突出人物抉择代价与冲突张力"),
        suffix
    );

    let resp = llm
        .complete(LlmRequest {
            role: "planner".to_string(),
            immutable_system_prefix: full_system_prefix,
            dynamic_user_prompt: user,
            logical_session_id: chapter_session_id(book_id, chapter_index),
            temperature_override: Some(0.75),
            reasoning_effort_override: None,
            max_tokens_override: None,
            chapter_tokens_so_far: 0,
            book_max_tokens_per_chapter: 500_000,
        })
        .await?;

    let bdir_log = bdir.clone();
    let book_id_s = book_id.to_string();
    let usage_c = resp.usage.clone();
    let _ = tokio::task::spawn_blocking(move || {
        log_run_usage_sync(
            &bdir_log,
            &book_id_s,
            Some(chapter_index),
            "branch_forecast",
            &usage_c,
            "ok",
        )
    })
    .await;

    if resp.content.trim().is_empty() {
        return Err(AppError::LlmError(
            "剧情走向生成结果为空或格式异常，请稍后重试。".to_string(),
        ));
    }

    let options = parse_branch_options(&resp.content, chapter_index, inferred_world_time);
    if options.is_empty() {
        return Err(AppError::LlmError(
            "剧情走向生成结果为空或格式异常，请稍后重试。".to_string(),
        ));
    }

    Ok(BranchSet {
        id: format!("br_{}", &uuid::Uuid::new_v4().to_string()[..8]),
        chapter_index,
        base_event_count: events_len,
        stale: false,
        selected_option_id: None,
        created_at: chrono::Utc::now().to_rfc3339(),
        options,
    })
}

/// Generates a rolling ArcPlan via the planner model.
pub async fn run_generate_arc(
    data_dir: &Path,
    config: &ConfigStore,
    llm: &LlmRouter,
    book_id: &str,
    volume_id: &str,
    focus: Option<&str>,
    num_chapters: u32,
) -> AppResult<ArcPlan> {
    let bdir = book_dir(data_dir, book_id)?;
    let snap = config.snapshot();
    let bdir_load = bdir.clone();
    let (compass, canon, next_start) = tokio::task::spawn_blocking(move || -> AppResult<_> {
        let compass = std::fs::read_to_string(bdir_load.join("compass.md")).unwrap_or_default();
        let canon = load_canon_sync(&bdir_load)?;
        let conn = open_db_sync(&db_path_for(&bdir_load))?;
        let chapters = list_chapters_sync(&conn)?;
        let next_start = chapters
            .last()
            .map(|c| c.chapter_index + 1)
            .unwrap_or(1);
        Ok((compass, canon, next_start))
    })
    .await??;

    let sys = snap
        .prompts
        .get("plan_arc")
        .map(|s| strip_dynamic_template_tail(s))
        .unwrap_or_else(|| {
            "Plan the next rolling story arc (5-12 chapters) aligned with the Compass and World Laws. Return strictly JSON."
                .to_string()
        });

    let user = format!(
        "Book Compass:\n{}\n\nWorld: {}\nStart Chapter: {}, Length: {} chapters\nFocus: {}",
        compass,
        canon.world_laws.world_name,
        next_start,
        num_chapters,
        focus.unwrap_or("Natural escalation from current world state")
    );

    let resp = llm
        .complete(LlmRequest {
            role: "planner".to_string(),
            immutable_system_prefix: sys,
            dynamic_user_prompt: user,
            logical_session_id: format!("nf-{book_id}-arc"),
            temperature_override: Some(0.6),
            reasoning_effort_override: None,
            max_tokens_override: None,
            chapter_tokens_so_far: 0,
            book_max_tokens_per_chapter: 500_000,
        })
        .await?;

    let bdir_log = bdir.clone();
    let book_id_s = book_id.to_string();
    let usage_c = resp.usage.clone();
    let _ = tokio::task::spawn_blocking(move || {
        log_run_usage_sync(&bdir_log, &book_id_s, None, "plan_arc", &usage_c, "ok")
    })
    .await;

    Ok(parse_arc_output(
        &resp.content,
        volume_id,
        next_start,
        num_chapters,
    ))
}

/// Polishes a short story and produces a blurb/selling-point pack + Red/Green Hunk Diffs.
pub async fn run_short_story_polish(
    data_dir: &Path,
    config: &ConfigStore,
    llm: &LlmRouter,
    book_id: &str,
    plan: &ShortStoryPlan,
) -> AppResult<(String, Vec<DiffHunk>, String, UsageMetrics)> {
    let bdir = book_dir(data_dir, book_id)?;
    let bdir_load = bdir.clone();
    let original = tokio::task::spawn_blocking(move || read_chapter_content_sync(&bdir_load, 1))
        .await??;

    if original.trim().is_empty() {
        return Err(AppError::BadRequest(
            "Draft the short story first before polishing".to_string(),
        ));
    }
    let snap = config.snapshot();
    let sys = snap
        .prompts
        .get("short_story")
        .map(|s| strip_dynamic_template_tail(s))
        .unwrap_or_else(|| {
            "Polish this short story for tight twist payoff, sharp pacing, and zero AI-cliché filler. Return strictly JSON."
                .to_string()
        });

    let user = format!(
        "stage = \"polish\"\nStory Core: {}\nOpening Hook: {}\n\nDraft:\n{}",
        plan.story_core, plan.opening_hook, original
    );

    let resp = llm
        .complete(LlmRequest {
            role: "de_ai".to_string(),
            immutable_system_prefix: sys,
            dynamic_user_prompt: user,
            logical_session_id: format!("nf-{book_id}-short"),
            temperature_override: Some(0.45),
            reasoning_effort_override: None,
            max_tokens_override: None,
            chapter_tokens_so_far: 0,
            book_max_tokens_per_chapter: 500_000,
        })
        .await?;

    let bdir_log = bdir.clone();
    let book_id_s = book_id.to_string();
    let usage_c = resp.usage.clone();
    let _ = tokio::task::spawn_blocking(move || {
        log_run_usage_sync(&bdir_log, &book_id_s, Some(1), "short_polish", &usage_c, "ok")
    })
    .await;

    let (revised, hunks, blurb_pack) = parse_short_polish_output(&original, &resp.content);
    Ok((revised, hunks, blurb_pack, resp.usage))
}

/// Extracts structured craft chunks from Markdown deconstruction output (fallback).
pub fn parse_deconstruct_chunks(ref_id: &str, report_md: &str) -> Vec<ReferenceChunk> {
    let mut chunks = Vec::new();
    let categories = [
        ("opening_hook", "开篇"),
        ("pacing_curve", "情绪"),
        ("foreshadow_chain", "伏笔"),
        ("style_craft", "文风"),
    ];
    let sections: Vec<&str> = report_md.split("\n## ").collect();
    for (idx, sec) in sections.iter().enumerate() {
        let trimmed = sec.trim();
        if trimmed.len() < 40 {
            continue;
        }
        let first_line = trimmed
            .lines()
            .next()
            .unwrap_or("Craft Note")
            .trim_start_matches('#')
            .trim();
        let cat = categories
            .iter()
            .find(|(_, kw)| first_line.contains(*kw))
            .map(|(c, _)| *c)
            .unwrap_or("style_craft");
        chunks.push(ReferenceChunk {
            id: format!("{}_craft_{:02}", ref_id, idx + 1),
            ref_id: ref_id.to_string(),
            category: cat.to_string(),
            title: first_line.to_string(),
            content: trimmed.chars().take(1500).collect(),
            tags: vec![cat.to_string()],
        });
    }
    chunks
}
