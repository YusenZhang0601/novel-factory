use crate::error::{AppError, AppResult};
use crate::models::book::{BookConfig, BookDetail, BookKind, BookSummary, ChapterMeta, ChapterStatus};
use crate::models::canon::{CanonBundle, Character, Faction, LocationGraph, WorldLaws};
use crate::models::plan::{ArcPlan, BranchSet, SceneBlueprint, ShortStoryPlan, VolumePlan, WorldTickProposal};
use crate::models::review::{RunRecord, UsageMetrics};
use crate::storage::{
    atomic_write_sync, count_words,
    events::read_events_sync,
    sha256_hex,
    sqlite::{db_path_for, get_chapter_meta_sync, list_chapters_sync, open_db_sync, record_run_usage_sync, upsert_chapter_sync},
    validate_safe_id,
};
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};

pub fn books_root(data_dir: &Path) -> PathBuf {
    data_dir.join("books")
}

pub fn book_dir(data_dir: &Path, book_id: &str) -> AppResult<PathBuf> {
    validate_safe_id(book_id, "book_id")?;
    Ok(books_root(data_dir).join(book_id))
}

pub fn chapter_md_path(bdir: &Path, chapter_index: u32) -> PathBuf {
    bdir.join("manuscripts")
        .join(format!("ch{:03}.md", chapter_index))
}

pub fn chapter_meta_path(bdir: &Path, chapter_index: u32) -> PathBuf {
    bdir.join("manuscripts")
        .join(format!("ch{:03}.meta.json", chapter_index))
}

pub fn create_book_sync(
    data_dir: &Path,
    id: &str,
    title: &str,
    kind: BookKind,
    genre: &str,
    description: Option<&str>,
    custom_cfg: Option<BookConfig>,
) -> AppResult<BookDetail> {
    let bdir = book_dir(data_dir, id)?;
    if bdir.exists() {
        return Err(AppError::conflict(
            "BOOK_EXISTS",
            format!("Book '{id}' already exists"),
        ));
    }

    for sub in [
        "canon/factions",
        "canon/characters",
        "plans/volumes",
        "plans/arcs",
        "plans/blueprints",
        "plans/branches",
        "plans/world_ticks",
        "manuscripts",
        "runs",
        ".derived",
    ] {
        std::fs::create_dir_all(bdir.join(sub))?;
    }

    let mut cfg = custom_cfg.unwrap_or_else(|| BookConfig::default_for(id, title, kind, genre));
    cfg.id = id.to_string();
    cfg.title = title.to_string();
    if let Some(d) = description {
        cfg.description = d.to_string();
    }

    let cfg_toml = toml::to_string_pretty(&cfg)
        .map_err(|e| AppError::Internal(format!("Serialize book.toml failed: {e}")))?;
    atomic_write_sync(&bdir.join("book.toml"), cfg_toml.as_bytes())?;

    let compass = format!(
        "# {} — Compass\n\n## Core Premise\n{}\n\n## Endgame Direction\n(To be refined as the world evolves)\n",
        title,
        if cfg.description.is_empty() {
            "Define the central conflict and dramatic question here."
        } else {
            &cfg.description
        }
    );
    atomic_write_sync(&bdir.join("compass.md"), compass.as_bytes())?;

    let world_laws = WorldLaws {
        world_name: title.to_string(),
        setting_type: genre.to_string(),
        ..Default::default()
    };
    let wl_toml = toml::to_string_pretty(&world_laws)
        .map_err(|e| AppError::Internal(format!("Serialize world_laws.toml failed: {e}")))?;
    atomic_write_sync(&bdir.join("canon").join("world_laws.toml"), wl_toml.as_bytes())?;

    let locs = LocationGraph::default();
    let loc_toml = toml::to_string_pretty(&locs)
        .map_err(|e| AppError::Internal(format!("Serialize locations.toml failed: {e}")))?;
    atomic_write_sync(&bdir.join("canon").join("locations.toml"), loc_toml.as_bytes())?;

    let style_bible = format!(
        "# {} — Style Bible & ADRs\n\nRecord voice guidelines, sensory motifs, and architectural narrative decisions here.\n",
        title
    );
    atomic_write_sync(
        &bdir.join("canon").join("style_bible.md"),
        style_bible.as_bytes(),
    )?;

    // Initialize empty events.jsonl & state.db
    atomic_write_sync(&bdir.join("events.jsonl"), b"")?;
    let _conn = open_db_sync(&db_path_for(&bdir))?;

    load_book_detail_sync(data_dir, id)
}

pub fn load_book_config_sync(bdir: &Path) -> AppResult<BookConfig> {
    let path = bdir.join("book.toml");
    if !path.exists() {
        return Err(AppError::NotFound(format!(
            "Book config not found at {}",
            path.display()
        )));
    }
    let raw = std::fs::read_to_string(&path)?;
    toml::from_str(&raw).map_err(|e| AppError::Internal(format!("Invalid book.toml: {e}")))
}

pub fn save_book_config_sync(bdir: &Path, cfg: &BookConfig) -> AppResult<()> {
    let raw = toml::to_string_pretty(cfg)
        .map_err(|e| AppError::Internal(format!("Serialize book.toml failed: {e}")))?;
    atomic_write_sync(&bdir.join("book.toml"), raw.as_bytes())
}

pub fn list_books_sync(data_dir: &Path) -> AppResult<Vec<BookSummary>> {
    let root = books_root(data_dir);
    if !root.exists() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for entry in std::fs::read_dir(&root)? {
        let entry = entry?;
        let path = entry.path();
        if !path.is_dir() || !path.join("book.toml").exists() {
            continue;
        }
        if let Some(id) = path.file_name().and_then(|s| s.to_str()) {
            if let Ok(detail) = load_book_detail_sync(data_dir, id) {
                out.push(detail.summary);
            }
        }
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(out)
}

pub fn load_book_detail_sync(data_dir: &Path, book_id: &str) -> AppResult<BookDetail> {
    let bdir = book_dir(data_dir, book_id)?;
    if !bdir.exists() {
        return Err(AppError::NotFound(format!("Book '{book_id}' not found")));
    }
    let cfg = load_book_config_sync(&bdir)?;
    let compass_md = std::fs::read_to_string(bdir.join("compass.md")).unwrap_or_default();

    let db_path = db_path_for(&bdir);
    let conn = open_db_sync(&db_path)?;
    let chapters = list_chapters_sync(&conn)?;

    let mut frozen_count = 0;
    let mut finalized_count = 0;
    let mut draft_count = 0;
    let mut total_words = 0;
    let mut latest_updated = String::new();
    for ch in &chapters {
        match ch.status {
            ChapterStatus::PublishedFrozen => frozen_count += 1,
            ChapterStatus::Finalized => finalized_count += 1,
            ChapterStatus::Draft => draft_count += 1,
        }
        total_words += ch.word_count;
        if ch.updated_at > latest_updated {
            latest_updated = ch.updated_at.clone();
        }
    }

    let arcs = load_arcs_sync(&bdir)?;
    let current_arc = arcs
        .iter()
        .find(|a| a.status != "completed")
        .or_else(|| arcs.last())
        .map(|a| a.title.clone())
        .unwrap_or_default();

    if latest_updated.is_empty() {
        latest_updated = chrono::Utc::now().to_rfc3339();
    }

    let summary = BookSummary {
        id: cfg.id.clone(),
        title: cfg.title.clone(),
        kind: cfg.kind.clone(),
        genre: cfg.genre.clone(),
        author: cfg.author.clone(),
        chapters_total: chapters.len(),
        frozen_count,
        finalized_count,
        draft_count,
        current_arc,
        total_words,
        updated_at: latest_updated,
    };

    let bound_references = cfg.bound_references.clone();
    Ok(BookDetail {
        summary,
        book_toml: cfg,
        compass_md,
        chapters,
        bound_references,
    })
}

pub fn load_canon_sync(bdir: &Path) -> AppResult<CanonBundle> {
    let canon_dir = bdir.join("canon");
    let world_laws: WorldLaws = if canon_dir.join("world_laws.toml").exists() {
        let raw = std::fs::read_to_string(canon_dir.join("world_laws.toml"))?;
        toml::from_str(&raw)
            .map_err(|e| AppError::Internal(format!("Invalid world_laws.toml: {e}")))?
    } else {
        WorldLaws::default()
    };

    let locations: LocationGraph = if canon_dir.join("locations.toml").exists() {
        let raw = std::fs::read_to_string(canon_dir.join("locations.toml"))?;
        toml::from_str(&raw)
            .map_err(|e| AppError::Internal(format!("Invalid locations.toml: {e}")))?
    } else {
        LocationGraph::default()
    };

    let mut factions = Vec::new();
    let factions_dir = canon_dir.join("factions");
    if factions_dir.exists() {
        for entry in std::fs::read_dir(&factions_dir)? {
            let p = entry?.path();
            if p.extension().and_then(|e| e.to_str()) == Some("toml") {
                let raw = std::fs::read_to_string(&p)?;
                let f: Faction = toml::from_str(&raw).map_err(|e| {
                    AppError::Internal(format!("Invalid faction {}: {e}", p.display()))
                })?;
                factions.push(f);
            }
        }
    }
    factions.sort_by(|a, b| a.id.cmp(&b.id));

    let mut characters = Vec::new();
    let chars_dir = canon_dir.join("characters");
    if chars_dir.exists() {
        for entry in std::fs::read_dir(&chars_dir)? {
            let p = entry?.path();
            if p.extension().and_then(|e| e.to_str()) == Some("toml") {
                let raw = std::fs::read_to_string(&p)?;
                let c: Character = toml::from_str(&raw).map_err(|e| {
                    AppError::Internal(format!("Invalid character {}: {e}", p.display()))
                })?;
                characters.push(c);
            }
        }
    }
    characters.sort_by(|a, b| a.id.cmp(&b.id));

    let style_bible_md =
        std::fs::read_to_string(canon_dir.join("style_bible.md")).unwrap_or_default();

    Ok(CanonBundle {
        world_laws,
        locations,
        factions,
        characters,
        style_bible_md,
    })
}

/// Infers a monotonic default `world_time` for chapter `chapter_index` when no explicit
/// `world_time`, existing `ChapterMeta`, or `SceneBlueprint` exists:
/// `max(max_chapter_world_time_before_n, max_event_world_time_before_n) + 1.0`,
/// falling back to `chapter_index as f64` ONLY if no prior chapters/events exist.
pub fn infer_default_world_time_sync(bdir: &Path, chapter_index: u32) -> f64 {
    let mut max_t = f64::NEG_INFINITY;

    if let Ok(conn) = open_db_sync(&db_path_for(bdir)) {
        if let Ok(chapters) = list_chapters_sync(&conn) {
            for c in chapters {
                if c.chapter_index < chapter_index && c.world_time.is_finite() {
                    max_t = max_t.max(c.world_time);
                }
            }
        }
    }

    if let Ok(events) = read_events_sync(&bdir.join("events.jsonl")) {
        for ev in events {
            if ev.chapter_index < chapter_index && ev.world_time.is_finite() {
                max_t = max_t.max(ev.world_time);
            }
        }
    }

    if max_t.is_finite() {
        ((max_t + 1.0) * 100.0).round() / 100.0
    } else {
        chapter_index as f64
    }
}

pub fn save_chapter_draft_sync(
    bdir: &Path,
    chapter_index: u32,
    title: Option<String>,
    content: &str,
    world_time: Option<f64>,
    pov: Option<String>,
    strand: Option<String>,
) -> AppResult<ChapterMeta> {
    let mut conn = open_db_sync(&db_path_for(bdir))?;
    let existing = get_chapter_meta_sync(&conn, chapter_index)?;

    if let Some(ref ex) = existing {
        if ex.status == ChapterStatus::PublishedFrozen {
            return Err(AppError::conflict(
                "CHAPTER_PUBLISHED_FROZEN",
                format!(
                    "Chapter {} is published_frozen and physically read-only",
                    chapter_index
                ),
            ));
        }
        if ex.status == ChapterStatus::Finalized {
            return Err(AppError::conflict(
                "CHAPTER_FINALIZED_REOPEN_REQUIRED",
                format!(
                    "Chapter {} is finalized; run impact analysis and call /reopen before editing",
                    chapter_index
                ),
            ));
        }
    }

    let md_path = chapter_md_path(bdir, chapter_index);
    atomic_write_sync(&md_path, content.as_bytes())?;

    let sha = sha256_hex(content.as_bytes());
    let words = count_words(content);
    let now = chrono::Utc::now().to_rfc3339();

    let resolved_title = title
        .filter(|t| !t.trim().is_empty())
        .or_else(|| existing.as_ref().map(|e| e.title.clone()))
        .or_else(|| crate::storage::sqlite::extract_heading_title(content))
        .unwrap_or_else(|| format!("第{}章", chapter_index));

    let meta = ChapterMeta {
        chapter_index,
        title: resolved_title,
        status: existing
            .as_ref()
            .map(|e| e.status.clone())
            .unwrap_or(ChapterStatus::Draft),
        world_time: world_time
            .or_else(|| existing.as_ref().map(|e| e.world_time))
            .unwrap_or_else(|| infer_default_world_time_sync(bdir, chapter_index)),
        pov: pov
            .or_else(|| existing.as_ref().map(|e| e.pov.clone()))
            .unwrap_or_default(),
        strand: strand
            .or_else(|| existing.as_ref().map(|e| e.strand.clone()))
            .unwrap_or_default(),
        word_count: words,
        sha256: sha,
        updated_at: now,
        published_platform: existing.as_ref().and_then(|e| e.published_platform.clone()),
        published_at: existing.as_ref().and_then(|e| e.published_at.clone()),
    };

    let meta_bytes = serde_json::to_vec_pretty(&meta)?;
    atomic_write_sync(&chapter_meta_path(bdir, chapter_index), &meta_bytes)?;
    upsert_chapter_sync(&mut conn, &meta, content)?;
    Ok(meta)
}

pub fn read_chapter_content_sync(bdir: &Path, chapter_index: u32) -> AppResult<String> {
    let md_path = chapter_md_path(bdir, chapter_index);
    if !md_path.exists() {
        return Ok(String::new());
    }
    Ok(std::fs::read_to_string(md_path)?)
}

pub fn load_volumes_sync(bdir: &Path) -> AppResult<Vec<VolumePlan>> {
    load_json_dir_sync(&bdir.join("plans/volumes"))
}

pub fn load_arcs_sync(bdir: &Path) -> AppResult<Vec<ArcPlan>> {
    load_json_dir_sync(&bdir.join("plans/arcs"))
}

pub fn load_blueprints_sync(bdir: &Path) -> AppResult<Vec<SceneBlueprint>> {
    let mut bps: Vec<SceneBlueprint> = load_json_dir_sync(&bdir.join("plans/blueprints"))?;
    bps.sort_by_key(|b| b.chapter_index);
    Ok(bps)
}

pub fn load_blueprint_sync(bdir: &Path, chapter_index: u32) -> AppResult<Option<SceneBlueprint>> {
    let path = bdir
        .join("plans/blueprints")
        .join(format!("ch{:03}.json", chapter_index));
    if !path.exists() {
        return Ok(None);
    }
    let raw = std::fs::read_to_string(path)?;
    Ok(Some(serde_json::from_str(&raw)?))
}

pub fn save_blueprint_sync(bdir: &Path, bp: &SceneBlueprint) -> AppResult<()> {
    let path = bdir
        .join("plans/blueprints")
        .join(format!("ch{:03}.json", bp.chapter_index));
    let raw = serde_json::to_vec_pretty(bp)?;
    atomic_write_sync(&path, &raw)
}

pub fn load_branches_sync(bdir: &Path) -> AppResult<Vec<BranchSet>> {
    load_json_dir_sync(&bdir.join("plans/branches"))
}

/// Returns the newest valid persisted `BranchSet` for `chapter_index`, ignoring corrupted
/// legacy sets whose options all have empty `summary`, and annotating `stale` accurately.
pub fn load_latest_valid_branches_sync(
    bdir: &Path,
    chapter_index: u32,
) -> AppResult<Option<BranchSet>> {
    let events_len = read_events_sync(&bdir.join("events.jsonl"))
        .map(|v| v.len())
        .unwrap_or(0);
    let mut valid: Vec<BranchSet> = load_branches_sync(bdir)?
        .into_iter()
        .filter(|bs| bs.chapter_index == chapter_index)
        .filter(|bs| {
            bs.options
                .iter()
                .any(|o| !o.title.trim().is_empty() && !o.summary.trim().is_empty())
        })
        .collect();
    valid.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    let mut latest = match valid.into_iter().next() {
        Some(b) => b,
        None => return Ok(None),
    };
    if latest.base_event_count < events_len && latest.selected_option_id.is_none() {
        latest.stale = true;
    }
    Ok(Some(latest))
}

pub fn load_world_ticks_sync(bdir: &Path) -> AppResult<Vec<WorldTickProposal>> {
    load_json_dir_sync(&bdir.join("plans/world_ticks"))
}

pub fn load_short_plan_sync(bdir: &Path) -> AppResult<ShortStoryPlan> {
    let path = bdir.join("plans/short_story.json");
    if !path.exists() {
        return Ok(ShortStoryPlan::default());
    }
    let raw = std::fs::read_to_string(path)?;
    Ok(serde_json::from_str(&raw)?)
}

pub fn save_short_plan_sync(bdir: &Path, plan: &ShortStoryPlan) -> AppResult<()> {
    let raw = serde_json::to_vec_pretty(plan)?;
    atomic_write_sync(&bdir.join("plans/short_story.json"), &raw)
}

fn load_json_dir_sync<T: serde::de::DeserializeOwned>(dir: &Path) -> AppResult<Vec<T>> {
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)?
        .filter_map(|e| e.ok().map(|x| x.path()))
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("json"))
        .collect();
    entries.sort();
    let mut out = Vec::new();
    for p in entries {
        if let Ok(raw) = std::fs::read_to_string(&p) {
            if let Ok(val) = serde_json::from_str::<T>(&raw) {
                out.push(val);
            }
        }
    }
    Ok(out)
}

/// Appends a run usage record durably to `runs/usage.jsonl` + SQLite `runs_usage`.
pub fn log_run_usage_sync(
    bdir: &Path,
    book_id: &str,
    chapter_index: Option<u32>,
    step: &str,
    usage: &UsageMetrics,
    status: &str,
) -> AppResult<RunRecord> {
    let rec = RunRecord {
        run_id: uuid::Uuid::new_v4().to_string(),
        book_id: book_id.to_string(),
        chapter_index,
        step: step.to_string(),
        created_at: chrono::Utc::now().to_rfc3339(),
        usage: usage.clone(),
        status: status.to_string(),
    };

    let usage_path = bdir.join("runs").join("usage.jsonl");
    if let Some(p) = usage_path.parent() {
        std::fs::create_dir_all(p)?;
    }
    let mut f = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&usage_path)?;
    let line = serde_json::to_string(&rec)?;
    f.write_all(line.as_bytes())?;
    f.write_all(b"\n")?;
    f.flush()?;
    f.sync_all()?;

    let conn = open_db_sync(&db_path_for(bdir))?;
    record_run_usage_sync(
        &conn,
        &rec.run_id,
        chapter_index,
        step,
        usage,
        &rec.created_at,
        status,
    )?;
    Ok(rec)
}

pub fn list_runs_for_book_sync(bdir: &Path, chapter_filter: Option<u32>) -> AppResult<Vec<RunRecord>> {
    let usage_path = bdir.join("runs").join("usage.jsonl");
    if !usage_path.exists() {
        return Ok(Vec::new());
    }
    let raw = std::fs::read_to_string(usage_path)?;
    let mut out = Vec::new();
    for line in raw.lines() {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        if let Ok(rec) = serde_json::from_str::<RunRecord>(t) {
            if chapter_filter.is_none() || rec.chapter_index == chapter_filter {
                out.push(rec);
            }
        }
    }
    out.reverse();
    Ok(out)
}

/// Computes total tokens used so far on a specific chapter (for circuit breaker enforcement).
pub fn chapter_tokens_used_sync(bdir: &Path, chapter_index: u32) -> u64 {
    list_runs_for_book_sync(bdir, Some(chapter_index))
        .unwrap_or_default()
        .into_iter()
        .map(|r| r.usage.input_tokens + r.usage.output_tokens)
        .sum()
}
