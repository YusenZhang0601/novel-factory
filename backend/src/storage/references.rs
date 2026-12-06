use crate::error::{AppError, AppResult};
use crate::models::reference::{ReferenceChunk, ReferenceMeta};
use crate::storage::{atomic_write_sync, validate_safe_id};
use base64::Engine;
use regex::Regex;
use rusqlite::{params, Connection};
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub fn ref_root(data_dir: &Path) -> PathBuf {
    data_dir.join("reference_library")
}

pub fn ref_dir(data_dir: &Path, ref_id: &str) -> AppResult<PathBuf> {
    validate_safe_id(ref_id, "ref_id")?;
    Ok(ref_root(data_dir).join(ref_id))
}

pub fn ref_fts_db_path(data_dir: &Path) -> PathBuf {
    ref_root(data_dir).join(".derived_refs.db")
}

fn open_ref_db_sync(data_dir: &Path) -> AppResult<Connection> {
    let p = ref_fts_db_path(data_dir);
    if let Some(parent) = p.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let conn = Connection::open(p)?;
    conn.execute_batch(
        "PRAGMA journal_mode=WAL;
         PRAGMA synchronous=FULL;
         CREATE VIRTUAL TABLE IF NOT EXISTS reference_chunks_fts USING fts5(
            chunk_id UNINDEXED,
            ref_id UNINDEXED,
            category UNINDEXED,
            title,
            content,
            tokenize='unicode61'
         );",
    )?;
    Ok(conn)
}

/// Extracts plain text from an EPUB zip archive in-memory (pure Rust, zero external tools).
pub fn extract_epub_text(bytes: &[u8]) -> AppResult<String> {
    static TAG_RE: OnceLock<Regex> = OnceLock::new();
    let tag_re = TAG_RE.get_or_init(|| Regex::new(r"(?s)<[^>]+>").unwrap());

    let cursor = Cursor::new(bytes);
    let mut archive = zip::ZipArchive::new(cursor)
        .map_err(|e| AppError::BadRequest(format!("Invalid EPUB archive: {e}")))?;

    let mut html_names: Vec<String> = Vec::new();
    for i in 0..archive.len() {
        if let Ok(file) = archive.by_index(i) {
            let name = file.name().to_string();
            let lower = name.to_ascii_lowercase();
            if lower.ends_with(".xhtml") || lower.ends_with(".html") || lower.ends_with(".htm") {
                html_names.push(name);
            }
        }
    }
    html_names.sort();

    let mut out = String::new();
    for name in html_names {
        let mut f = archive
            .by_name(&name)
            .map_err(|e| AppError::BadRequest(format!("EPUB read entry failed: {e}")))?;
        let mut raw = String::new();
        let _ = f.read_to_string(&mut raw);
        let stripped = tag_re.replace_all(&raw, "\n");
        for line in stripped.lines() {
            let t = line.trim();
            if !t.is_empty() {
                out.push_str(t);
                out.push('\n');
            }
        }
        out.push('\n');
    }
    Ok(out)
}

pub fn create_reference_sync(
    data_dir: &Path,
    id: &str,
    title: &str,
    author: Option<&str>,
    format: &str,
    content_text: Option<&str>,
    content_base64: Option<&str>,
) -> AppResult<ReferenceMeta> {
    let dir = ref_dir(data_dir, id)?;
    std::fs::create_dir_all(&dir)?;

    let text = match format.to_ascii_lowercase().as_str() {
        "epub" => {
            let b64 = content_base64.ok_or_else(|| {
                AppError::BadRequest("EPUB import requires content_base64".to_string())
            })?;
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(b64.trim())
                .map_err(|e| AppError::BadRequest(format!("Invalid base64: {e}")))?;
            extract_epub_text(&bytes)?
        }
        "txt" | "md" | "markdown" => {
            if let Some(txt) = content_text {
                txt.to_string()
            } else if let Some(b64) = content_base64 {
                let bytes = base64::engine::general_purpose::STANDARD
                    .decode(b64.trim())
                    .map_err(|e| AppError::BadRequest(format!("Invalid base64: {e}")))?;
                String::from_utf8(bytes)
                    .map_err(|e| AppError::BadRequest(format!("Invalid UTF-8 text: {e}")))?
            } else {
                return Err(AppError::BadRequest(
                    "Provide content_text or content_base64".to_string(),
                ));
            }
        }
        other => {
            return Err(AppError::BadRequest(format!(
                "Unsupported reference format '{other}'; expected txt, md, or epub"
            )))
        }
    };

    atomic_write_sync(&dir.join("source.txt"), text.as_bytes())?;

    // Auto-create baseline chunks from the opening & structural slices so FTS5 works immediately
    let initial_chunks = build_initial_chunks(id, &text);
    save_reference_chunks_sync(data_dir, id, &initial_chunks)?;

    let meta = ReferenceMeta {
        id: id.to_string(),
        title: title.to_string(),
        author: author.unwrap_or("").to_string(),
        format: format.to_string(),
        char_count: text.chars().count(),
        analyzed: false,
        chunks_count: initial_chunks.len(),
        created_at: chrono::Utc::now().to_rfc3339(),
    };

    let meta_toml = toml::to_string_pretty(&meta)
        .map_err(|e| AppError::Internal(format!("Serialize meta.toml failed: {e}")))?;
    atomic_write_sync(&dir.join("meta.toml"), meta_toml.as_bytes())?;
    atomic_write_sync(
        &dir.join("report.md"),
        format!("# {} — Reference Analysis\n\n(Pending LLM deconstruction)\n", title).as_bytes(),
    )?;

    Ok(meta)
}

fn build_initial_chunks(ref_id: &str, text: &str) -> Vec<ReferenceChunk> {
    let chars: Vec<char> = text.chars().collect();
    let mut chunks = Vec::new();
    let step = 1200;
    for (idx, slice) in chars.chunks(step).take(8).enumerate() {
        let body: String = slice.iter().collect();
        chunks.push(ReferenceChunk {
            id: format!("{}_raw_{:02}", ref_id, idx + 1),
            ref_id: ref_id.to_string(),
            category: if idx == 0 {
                "opening_hook".to_string()
            } else {
                "style_craft".to_string()
            },
            title: format!("Excerpt #{}", idx + 1),
            content: body,
            tags: vec!["excerpt".to_string()],
        });
    }
    chunks
}

pub fn save_reference_chunks_sync(
    data_dir: &Path,
    ref_id: &str,
    chunks: &[ReferenceChunk],
) -> AppResult<()> {
    let dir = ref_dir(data_dir, ref_id)?;
    let mut jsonl = String::new();
    for ch in chunks {
        jsonl.push_str(&serde_json::to_string(ch)?);
        jsonl.push('\n');
    }
    atomic_write_sync(&dir.join("chunks.jsonl"), jsonl.as_bytes())?;

    let mut conn = open_ref_db_sync(data_dir)?;
    let tx = conn.transaction()?;
    tx.execute(
        "DELETE FROM reference_chunks_fts WHERE ref_id = ?1",
        params![ref_id],
    )?;
    for ch in chunks {
        tx.execute(
            "INSERT INTO reference_chunks_fts (chunk_id, ref_id, category, title, content)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![ch.id, ch.ref_id, ch.category, ch.title, ch.content],
        )?;
    }
    tx.commit()?;
    Ok(())
}

pub fn save_reference_analysis_sync(
    data_dir: &Path,
    ref_id: &str,
    report_md: &str,
    chunks: &[ReferenceChunk],
) -> AppResult<ReferenceMeta> {
    let dir = ref_dir(data_dir, ref_id)?;
    atomic_write_sync(&dir.join("report.md"), report_md.as_bytes())?;
    if !chunks.is_empty() {
        save_reference_chunks_sync(data_dir, ref_id, chunks)?;
    }
    let mut meta = load_reference_meta_sync(data_dir, ref_id)?;
    meta.analyzed = true;
    if !chunks.is_empty() {
        meta.chunks_count = chunks.len();
    }
    let meta_toml = toml::to_string_pretty(&meta)
        .map_err(|e| AppError::Internal(format!("Serialize meta.toml failed: {e}")))?;
    atomic_write_sync(&dir.join("meta.toml"), meta_toml.as_bytes())?;
    Ok(meta)
}

pub fn load_reference_meta_sync(data_dir: &Path, ref_id: &str) -> AppResult<ReferenceMeta> {
    let dir = ref_dir(data_dir, ref_id)?;
    let p = dir.join("meta.toml");
    if !p.exists() {
        return Err(AppError::NotFound(format!("Reference '{ref_id}' not found")));
    }
    let raw = std::fs::read_to_string(p)?;
    toml::from_str(&raw).map_err(|e| AppError::Internal(format!("Invalid meta.toml: {e}")))
}

pub fn load_reference_chunks_sync(data_dir: &Path, ref_id: &str) -> AppResult<Vec<ReferenceChunk>> {
    let dir = ref_dir(data_dir, ref_id)?;
    let p = dir.join("chunks.jsonl");
    if !p.exists() {
        return Ok(Vec::new());
    }
    let raw = std::fs::read_to_string(p)?;
    let mut out = Vec::new();
    for line in raw.lines() {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        if let Ok(c) = serde_json::from_str::<ReferenceChunk>(t) {
            out.push(c);
        }
    }
    Ok(out)
}

pub fn list_references_sync(data_dir: &Path) -> AppResult<Vec<ReferenceMeta>> {
    let root = ref_root(data_dir);
    if !root.exists() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for entry in std::fs::read_dir(&root)? {
        let p = entry?.path();
        if p.is_dir() && p.join("meta.toml").exists() {
            if let Some(id) = p.file_name().and_then(|s| s.to_str()) {
                if let Ok(meta) = load_reference_meta_sync(data_dir, id) {
                    out.push(meta);
                }
            }
        }
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(out)
}

/// Recalls top craft chunks from bound reference IDs (explicitly isolated from book canon truth).
pub fn search_bound_references_sync(
    data_dir: &Path,
    bound_ref_ids: &[String],
    query_terms: &[String],
    limit: usize,
) -> AppResult<Vec<ReferenceChunk>> {
    if bound_ref_ids.is_empty() || limit == 0 {
        return Ok(Vec::new());
    }
    let conn = open_ref_db_sync(data_dir)?;
    let mut results = Vec::new();

    let cleaned: Vec<String> = query_terms
        .iter()
        .map(|t| {
            t.chars()
                .filter(|c| c.is_alphanumeric() || crate::storage::is_cjk(*c))
                .collect::<String>()
        })
        .filter(|t| t.chars().count() >= 2)
        .take(6)
        .collect();

    if !cleaned.is_empty() {
        let expr = cleaned
            .iter()
            .map(|t| format!("\"{}\"", t.replace('"', "")))
            .collect::<Vec<_>>()
            .join(" OR ");
        if let Ok(mut stmt) = conn.prepare(
            "SELECT chunk_id, ref_id, category, title, content FROM reference_chunks_fts
             WHERE reference_chunks_fts MATCH ?1 LIMIT 20",
        ) {
            if let Ok(rows) = stmt.query_map(params![expr], |r| {
                Ok(ReferenceChunk {
                    id: r.get(0)?,
                    ref_id: r.get(1)?,
                    category: r.get(2)?,
                    title: r.get(3)?,
                    content: r.get(4)?,
                    tags: vec![],
                })
            }) {
                for chunk in rows.flatten() {
                    if bound_ref_ids.contains(&chunk.ref_id) {
                        results.push(chunk);
                        if results.len() >= limit {
                            return Ok(results);
                        }
                    }
                }
            }
        }
    }

    // Fallback: return first 1-2 craft chunks from bound references
    for ref_id in bound_ref_ids {
        for ch in load_reference_chunks_sync(data_dir, ref_id).unwrap_or_default() {
            if !results.iter().any(|r| r.id == ch.id) {
                results.push(ch);
                if results.len() >= limit {
                    return Ok(results);
                }
            }
        }
    }
    Ok(results)
}
