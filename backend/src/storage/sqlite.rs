use crate::error::{AppError, AppResult};
use crate::models::book::{ChapterMeta, ChapterStatus};
use crate::models::event::{EventType, WorldEvent};
use crate::models::review::UsageMetrics;
use crate::storage::{count_words, events::read_events_sync, sha256_hex};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct FtsHit {
    pub id: String,
    pub chapter_index: u32,
    pub title: String,
    pub snippet: String,
    pub source_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RebuildStats {
    pub book_id: String,
    pub events_replayed: usize,
    pub chapters_indexed: usize,
    pub fts_docs: usize,
    pub duration_ms: u64,
    pub db_sha256: String,
}

/// Opens SQLite connection with WAL + synchronous=FULL + busy_timeout.
pub fn open_db_sync(db_path: &Path) -> AppResult<Connection> {
    if let Some(parent) = db_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let conn = Connection::open(db_path)?;
    conn.execute_batch(
        "PRAGMA journal_mode=WAL;
         PRAGMA synchronous=FULL;
         PRAGMA foreign_keys=ON;
         PRAGMA busy_timeout=5000;",
    )?;
    init_schema_sync(&conn)?;
    Ok(conn)
}

pub fn init_schema_sync(conn: &Connection) -> AppResult<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS chapters (
            chapter_index INTEGER PRIMARY KEY,
            title TEXT NOT NULL,
            status TEXT NOT NULL DEFAULT 'draft',
            world_time REAL NOT NULL DEFAULT 0.0,
            pov TEXT NOT NULL DEFAULT '',
            strand TEXT NOT NULL DEFAULT '',
            word_count INTEGER NOT NULL DEFAULT 0,
            sha256 TEXT NOT NULL DEFAULT '',
            updated_at TEXT NOT NULL DEFAULT '',
            published_platform TEXT,
            published_at TEXT
        );

        CREATE TABLE IF NOT EXISTS events (
            seq INTEGER PRIMARY KEY AUTOINCREMENT,
            id TEXT NOT NULL UNIQUE,
            event_type TEXT NOT NULL,
            chapter_index INTEGER NOT NULL,
            world_time REAL NOT NULL,
            created_at TEXT NOT NULL,
            summary TEXT NOT NULL,
            payload_json TEXT NOT NULL,
            source_quote TEXT
        );

        CREATE INDEX IF NOT EXISTS idx_events_chapter ON events(chapter_index);
        CREATE INDEX IF NOT EXISTS idx_events_world_time ON events(world_time);
        CREATE INDEX IF NOT EXISTS idx_events_type ON events(event_type);

        CREATE VIRTUAL TABLE IF NOT EXISTS manuscripts_fts USING fts5(
            chapter_index UNINDEXED,
            title,
            content,
            tokenize='unicode61'
        );

        CREATE VIRTUAL TABLE IF NOT EXISTS events_fts USING fts5(
            event_id UNINDEXED,
            chapter_index UNINDEXED,
            event_type UNINDEXED,
            summary,
            payload_text,
            tokenize='unicode61'
        );

        CREATE TABLE IF NOT EXISTS runs_usage (
            run_id TEXT PRIMARY KEY,
            chapter_index INTEGER,
            step TEXT NOT NULL,
            provider TEXT NOT NULL,
            model TEXT NOT NULL,
            role TEXT NOT NULL,
            input_tokens INTEGER NOT NULL,
            cached_tokens INTEGER NOT NULL,
            output_tokens INTEGER NOT NULL,
            latency_ms INTEGER NOT NULL,
            cost_usd REAL NOT NULL,
            created_at TEXT NOT NULL,
            status TEXT NOT NULL DEFAULT 'ok'
        );",
    )?;
    Ok(())
}

pub fn db_path_for(book_dir: &Path) -> PathBuf {
    book_dir.join(".derived").join("state.db")
}

/// Upserts a single chapter row + refreshes its FTS5 entry atomically.
pub fn upsert_chapter_sync(
    conn: &mut Connection,
    meta: &ChapterMeta,
    content: &str,
) -> AppResult<()> {
    let tx = conn.transaction()?;
    tx.execute(
        "INSERT INTO chapters (
            chapter_index, title, status, world_time, pov, strand, word_count, sha256, updated_at, published_platform, published_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
         ON CONFLICT(chapter_index) DO UPDATE SET
            title = excluded.title,
            status = excluded.status,
            world_time = excluded.world_time,
            pov = excluded.pov,
            strand = excluded.strand,
            word_count = excluded.word_count,
            sha256 = excluded.sha256,
            updated_at = excluded.updated_at,
            published_platform = COALESCE(excluded.published_platform, chapters.published_platform),
            published_at = COALESCE(excluded.published_at, chapters.published_at)",
        params![
            meta.chapter_index as i64,
            meta.title,
            meta.status.as_str(),
            meta.world_time,
            meta.pov,
            meta.strand,
            meta.word_count as i64,
            meta.sha256,
            meta.updated_at,
            meta.published_platform,
            meta.published_at,
        ],
    )?;

    tx.execute(
        "DELETE FROM manuscripts_fts WHERE chapter_index = ?1",
        params![meta.chapter_index as i64],
    )?;
    tx.execute(
        "INSERT INTO manuscripts_fts (chapter_index, title, content) VALUES (?1, ?2, ?3)",
        params![meta.chapter_index as i64, meta.title, content],
    )?;
    tx.commit()?;
    Ok(())
}

/// Inserts new events into SQLite projection + `events_fts` atomically (idempotent via INSERT OR IGNORE).
pub fn project_events_sync(conn: &mut Connection, events: &[WorldEvent]) -> AppResult<()> {
    if events.is_empty() {
        return Ok(());
    }
    let tx = conn.transaction()?;
    for ev in events {
        let payload_json = serde_json::to_string(&ev.payload)?;
        let inserted = tx.execute(
            "INSERT OR IGNORE INTO events (
                id, event_type, chapter_index, world_time, created_at, summary, payload_json, source_quote
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                ev.id,
                ev.event_type.as_str(),
                ev.chapter_index as i64,
                ev.world_time,
                ev.created_at,
                ev.summary,
                payload_json,
                ev.source_quote,
            ],
        )?;
        if inserted > 0 {
            tx.execute(
                "INSERT INTO events_fts (event_id, chapter_index, event_type, summary, payload_text)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    ev.id,
                    ev.chapter_index as i64,
                    ev.event_type.as_str(),
                    ev.summary,
                    payload_json,
                ],
            )?;
        }

        // Apply lifecycle status projections from immutable events
        match ev.event_type {
            EventType::ChapterSummary => {
                let pov = ev
                    .payload
                    .get("pov")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let strand = ev
                    .payload
                    .get("strand")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let status = ev
                    .payload
                    .get("status")
                    .and_then(|v| v.as_str())
                    .unwrap_or("finalized");
                let title = ev
                    .payload
                    .get("title")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                tx.execute(
                    "UPDATE chapters SET
                        status = CASE WHEN status = 'published_frozen' THEN 'published_frozen' ELSE ?2 END,
                        world_time = ?3,
                        pov = CASE WHEN ?4 != '' THEN ?4 ELSE pov END,
                        strand = CASE WHEN ?5 != '' THEN ?5 ELSE strand END,
                        title = CASE WHEN ?6 != '' THEN ?6 ELSE title END
                     WHERE chapter_index = ?1",
                    params![
                        ev.chapter_index as i64,
                        status,
                        ev.world_time,
                        pov,
                        strand,
                        title
                    ],
                )?;
            }
            EventType::PublishLocked => {
                let platform = ev
                    .payload
                    .get("platform")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string());
                let published_at = ev
                    .payload
                    .get("published_at")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string());
                tx.execute(
                    "UPDATE chapters SET
                        status = 'published_frozen',
                        published_platform = COALESCE(?2, published_platform),
                        published_at = COALESCE(?3, published_at)
                     WHERE chapter_index = ?1",
                    params![ev.chapter_index as i64, platform, published_at],
                )?;
            }
            _ => {}
        }
    }
    tx.commit()?;
    Ok(())
}

/// Records an LLM run usage row into SQLite projection.
pub fn record_run_usage_sync(
    conn: &Connection,
    run_id: &str,
    chapter_index: Option<u32>,
    step: &str,
    usage: &UsageMetrics,
    created_at: &str,
    status: &str,
) -> AppResult<()> {
    conn.execute(
        "INSERT OR REPLACE INTO runs_usage (
            run_id, chapter_index, step, provider, model, role,
            input_tokens, cached_tokens, output_tokens, latency_ms, cost_usd, created_at, status
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
        params![
            run_id,
            chapter_index.map(|c| c as i64),
            step,
            usage.provider,
            usage.model,
            usage.role,
            usage.input_tokens as i64,
            usage.cached_tokens as i64,
            usage.output_tokens as i64,
            usage.latency_ms as i64,
            usage.cost_usd,
            created_at,
            status,
        ],
    )?;
    Ok(())
}

pub fn list_chapters_sync(conn: &Connection) -> AppResult<Vec<ChapterMeta>> {
    let mut stmt = conn.prepare(
        "SELECT chapter_index, title, status, world_time, pov, strand, word_count, sha256, updated_at, published_platform, published_at
         FROM chapters ORDER BY chapter_index ASC",
    )?;
    let rows = stmt.query_map([], |row| {
        let status_str: String = row.get(2)?;
        Ok(ChapterMeta {
            chapter_index: row.get::<_, i64>(0)? as u32,
            title: row.get(1)?,
            status: ChapterStatus::from_str_lossy(&status_str),
            world_time: row.get(3)?,
            pov: row.get(4)?,
            strand: row.get(5)?,
            word_count: row.get::<_, i64>(6)? as usize,
            sha256: row.get(7)?,
            updated_at: row.get(8)?,
            published_platform: row.get(9)?,
            published_at: row.get(10)?,
        })
    })?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

pub fn get_chapter_meta_sync(
    conn: &Connection,
    chapter_index: u32,
) -> AppResult<Option<ChapterMeta>> {
    let mut stmt = conn.prepare(
        "SELECT chapter_index, title, status, world_time, pov, strand, word_count, sha256, updated_at, published_platform, published_at
         FROM chapters WHERE chapter_index = ?1",
    )?;
    let row = stmt
        .query_row(params![chapter_index as i64], |row| {
            let status_str: String = row.get(2)?;
            Ok(ChapterMeta {
                chapter_index: row.get::<_, i64>(0)? as u32,
                title: row.get(1)?,
                status: ChapterStatus::from_str_lossy(&status_str),
                world_time: row.get(3)?,
                pov: row.get(4)?,
                strand: row.get(5)?,
                word_count: row.get::<_, i64>(6)? as usize,
                sha256: row.get(7)?,
                updated_at: row.get(8)?,
                published_platform: row.get(9)?,
                published_at: row.get(10)?,
            })
        })
        .optional()?;
    Ok(row)
}

/// Queries historical manuscript chunks strictly BEFORE `before_chapter` (No Look-Ahead!) via FTS5.
pub fn search_manuscripts_fts_sync(
    conn: &Connection,
    query_terms: &[String],
    before_chapter: u32,
    limit: usize,
) -> AppResult<Vec<FtsHit>> {
    let cleaned_terms: Vec<String> = query_terms
        .iter()
        .map(|t| {
            t.chars()
                .filter(|c| c.is_alphanumeric() || crate::storage::is_cjk(*c))
                .collect::<String>()
        })
        .filter(|t| t.chars().count() >= 2)
        .take(8)
        .collect();

    if cleaned_terms.is_empty() {
        return Ok(Vec::new());
    }

    let match_expr = cleaned_terms
        .iter()
        .map(|t| format!("\"{}\"", t.replace('"', "")))
        .collect::<Vec<_>>()
        .join(" OR ");

    let mut stmt = conn.prepare(
        "SELECT chapter_index, title, snippet(manuscripts_fts, 2, '[', ']', '...', 48)
         FROM manuscripts_fts
         WHERE manuscripts_fts MATCH ?1 AND CAST(chapter_index AS INTEGER) < ?2
         ORDER BY bm25(manuscripts_fts)
         LIMIT ?3",
    )?;

    let rows = match stmt.query_map(
        params![match_expr, before_chapter as i64, limit as i64],
        |row| {
            let ch: i64 = row.get(0)?;
            let title: String = row.get(1)?;
            let snippet: String = row.get(2)?;
            Ok(FtsHit {
                id: format!("ms_ch{:03}", ch),
                chapter_index: ch as u32,
                title,
                snippet,
                source_type: "manuscript_fts".to_string(),
            })
        },
    ) {
        Ok(r) => r,
        Err(_) => return Ok(Vec::new()),
    };

    let mut hits = Vec::new();
    for r in rows.flatten() {
        hits.push(r);
    }

    // Fallback substring match for CJK queries where unicode61 tokenizer splits whole sentences
    if hits.is_empty() {
        let mut fallback = conn.prepare(
            "SELECT chapter_index, title, content FROM manuscripts_fts
             WHERE CAST(chapter_index AS INTEGER) < ?1
             ORDER BY CAST(chapter_index AS INTEGER) DESC
             LIMIT 30",
        )?;
        let rows = fallback.query_map(params![before_chapter as i64], |row| {
            Ok((
                row.get::<_, i64>(0)? as u32,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?;
        for row in rows.flatten() {
            let (ch, title, content) = row;
            for term in &cleaned_terms {
                if let Some(byte_pos) = content.find(term.as_str()) {
                    let start = content[..byte_pos]
                        .char_indices()
                        .rev()
                        .nth(40)
                        .map(|(i, _)| i)
                        .unwrap_or(0);
                    let end = content[byte_pos..]
                        .char_indices()
                        .nth(120)
                        .map(|(i, _)| byte_pos + i)
                        .unwrap_or(content.len());
                    hits.push(FtsHit {
                        id: format!("ms_ch{:03}", ch),
                        chapter_index: ch,
                        title: title.clone(),
                        snippet: content[start..end].to_string(),
                        source_type: "manuscript_recall".to_string(),
                    });
                    break;
                }
            }
            if hits.len() >= limit {
                break;
            }
        }
    }

    Ok(hits)
}

/// 100% Idempotent Rebuild of `.derived/state.db` purely from immutable files:
/// `manuscripts/`, `events.jsonl`, `plans/`, and `runs/`.
pub fn rebuild_index_sync(book_id: &str, book_dir: &Path) -> AppResult<RebuildStats> {
    let start = std::time::Instant::now();
    let derived_dir = book_dir.join(".derived");
    std::fs::create_dir_all(&derived_dir)?;

    let final_db = derived_dir.join("state.db");
    let tmp_db = derived_dir.join(format!("state.db.rebuild.{}", uuid::Uuid::new_v4()));

    let mut conn = open_db_sync(&tmp_db)?;

    // 1. Read events.jsonl first to build deterministic status/meta map
    let events = read_events_sync(&book_dir.join("events.jsonl"))?;

    // Track metadata inferred from events & blueprints
    let mut event_meta: HashMap<u32, (ChapterStatus, f64, String, String, String, Option<String>, Option<String>)> =
        HashMap::new();
    for ev in &events {
        let entry = event_meta.entry(ev.chapter_index).or_insert_with(|| {
            (
                ChapterStatus::Draft,
                ev.world_time,
                String::new(),
                String::new(),
                String::new(),
                None,
                None,
            )
        });
        match ev.event_type {
            EventType::ChapterSummary => {
                if entry.0 != ChapterStatus::PublishedFrozen {
                    let st = ev
                        .payload
                        .get("status")
                        .and_then(|v| v.as_str())
                        .map(ChapterStatus::from_str_lossy)
                        .unwrap_or(ChapterStatus::Finalized);
                    entry.0 = st;
                }
                entry.1 = ev.world_time;
                if let Some(p) = ev.payload.get("pov").and_then(|v| v.as_str()) {
                    entry.2 = p.to_string();
                }
                if let Some(s) = ev.payload.get("strand").and_then(|v| v.as_str()) {
                    entry.3 = s.to_string();
                }
                if let Some(t) = ev.payload.get("title").and_then(|v| v.as_str()) {
                    if !t.is_empty() {
                        entry.4 = t.to_string();
                    }
                }
            }
            EventType::PublishLocked => {
                entry.0 = ChapterStatus::PublishedFrozen;
                entry.5 = ev
                    .payload
                    .get("platform")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string());
                entry.6 = ev
                    .payload
                    .get("published_at")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string());
            }
            _ => {}
        }
    }

    // 2. Scan manuscripts/chNNN.md (and companion chNNN.meta.json if present)
    let ms_dir = book_dir.join("manuscripts");
    let mut chapter_files: Vec<(u32, PathBuf)> = Vec::new();
    if ms_dir.exists() {
        for entry in std::fs::read_dir(&ms_dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) == Some("md") {
                if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                    if let Some(num) = parse_chapter_num_from_stem(stem) {
                        chapter_files.push((num, path));
                    }
                }
            }
        }
    }
    chapter_files.sort_by_key(|(n, _)| *n);

    let mut chapters_indexed = 0usize;
    for (num, path) in &chapter_files {
        let content = std::fs::read_to_string(path)?;
        let sha = sha256_hex(content.as_bytes());
        let words = count_words(&content);

        // Read optional sidecar metadata if present (e.g. for draft chapters without events yet)
        let meta_path = ms_dir.join(format!("ch{:03}.meta.json", num));
        let sidecar: Option<ChapterMeta> = if meta_path.exists() {
            std::fs::read_to_string(&meta_path)
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
        } else {
            None
        };

        let first_line_title = extract_heading_title(&content).unwrap_or_else(|| format!("第{}章", num));
        let (ev_status, ev_time, ev_pov, ev_strand, ev_title, ev_plat, ev_pub_at) = event_meta
            .get(num)
            .cloned()
            .unwrap_or((
                ChapterStatus::Draft,
                *num as f64,
                String::new(),
                String::new(),
                String::new(),
                None,
                None,
            ));

        // Precedence: events.jsonl lifecycle (PublishLocked > latest ChapterSummary status) > sidecar > draft
        let status = if event_meta.contains_key(num) {
            ev_status
        } else if let Some(ref sc) = sidecar {
            sc.status.clone()
        } else {
            ChapterStatus::Draft
        };

        let title = if !ev_title.is_empty() {
            ev_title
        } else if let Some(ref sc) = sidecar {
            if !sc.title.is_empty() {
                sc.title.clone()
            } else {
                first_line_title
            }
        } else {
            first_line_title
        };

        let pov = if !ev_pov.is_empty() {
            ev_pov
        } else {
            sidecar.as_ref().map(|s| s.pov.clone()).unwrap_or_default()
        };

        let strand = if !ev_strand.is_empty() {
            ev_strand
        } else {
            sidecar.as_ref().map(|s| s.strand.clone()).unwrap_or_default()
        };

        let world_time = if event_meta.contains_key(num) {
            ev_time
        } else {
            sidecar.as_ref().map(|s| s.world_time).unwrap_or(*num as f64)
        };

        let updated_at = sidecar
            .as_ref()
            .map(|s| s.updated_at.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "1970-01-01T00:00:00Z".to_string());

        let meta = ChapterMeta {
            chapter_index: *num,
            title,
            status,
            world_time,
            pov,
            strand,
            word_count: words,
            sha256: sha,
            updated_at,
            published_platform: ev_plat.or_else(|| sidecar.as_ref().and_then(|s| s.published_platform.clone())),
            published_at: ev_pub_at.or_else(|| sidecar.as_ref().and_then(|s| s.published_at.clone())),
        };

        upsert_chapter_sync(&mut conn, &meta, &content)?;
        chapters_indexed += 1;
    }

    // 3. Project all events from events.jsonl
    project_events_sync(&mut conn, &events)?;

    // 4. Re-hydrate run usage ledger from `runs/usage.jsonl` if present
    let usage_jsonl = book_dir.join("runs").join("usage.jsonl");
    if usage_jsonl.exists() {
        if let Ok(raw) = std::fs::read_to_string(&usage_jsonl) {
            for line in raw.lines() {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                if let Ok(rec) = serde_json::from_str::<crate::models::review::RunRecord>(trimmed) {
                    let _ = record_run_usage_sync(
                        &conn,
                        &rec.run_id,
                        rec.chapter_index,
                        &rec.step,
                        &rec.usage,
                        &rec.created_at,
                        &rec.status,
                    );
                }
            }
        }
    }

    // Checkpoint WAL cleanly before closing and swapping
    conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
    drop(conn);

    // Remove stale WAL/SHM siblings of the final DB before atomic rename
    let _ = std::fs::remove_file(derived_dir.join("state.db-wal"));
    let _ = std::fs::remove_file(derived_dir.join("state.db-shm"));
    let _ = std::fs::remove_file(format!("{}-wal", tmp_db.display()));
    let _ = std::fs::remove_file(format!("{}-shm", tmp_db.display()));

    std::fs::rename(&tmp_db, &final_db).map_err(|e| {
        let _ = std::fs::remove_file(&tmp_db);
        AppError::Internal(format!("Failed to swap rebuilt state.db: {e}"))
    })?;

    // Compute deterministic hash of canonical projection tables (chapters + events)
    let verify_conn = open_db_sync(&final_db)?;
    let chapters_list = list_chapters_sync(&verify_conn)?;
    let fts_docs: i64 = verify_conn.query_row(
        "SELECT (SELECT COUNT(*) FROM manuscripts_fts) + (SELECT COUNT(*) FROM events_fts)",
        [],
        |r| r.get(0),
    )?;
    let canonical_dump = serde_json::to_vec(&(&chapters_list, &events))?;
    let db_sha256 = sha256_hex(&canonical_dump);

    Ok(RebuildStats {
        book_id: book_id.to_string(),
        events_replayed: events.len(),
        chapters_indexed,
        fts_docs: fts_docs as usize,
        duration_ms: start.elapsed().as_millis() as u64,
        db_sha256,
    })
}

pub fn parse_chapter_num_from_stem(stem: &str) -> Option<u32> {
    let lower = stem.to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix("ch") {
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if !digits.is_empty() {
            return digits.parse().ok();
        }
    }
    let digits: String = stem.chars().filter(|c| c.is_ascii_digit()).collect();
    if !digits.is_empty() {
        return digits.parse().ok();
    }
    None
}

pub fn extract_heading_title(content: &str) -> Option<String> {
    for line in content.lines().take(5) {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("# ") {
            let cleaned = rest.trim();
            if !cleaned.is_empty() {
                return Some(cleaned.to_string());
            }
        }
    }
    None
}
