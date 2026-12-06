use crate::error::{AppError, AppResult};
use crate::models::book::{BookKind, ChapterMeta, ChapterStatus};
use crate::models::event::{EventType, WorldEvent};
use crate::storage::{
    atomic_write_sync,
    book_fs::{book_dir, chapter_md_path, chapter_meta_path, create_book_sync},
    count_words,
    events::append_events_sync,
    sha256_hex,
    sqlite::{extract_heading_title, parse_chapter_num_from_stem, rebuild_index_sync},
};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ImportChapterInput {
    pub number: u32,
    #[serde(default)]
    pub title: String,
    pub content: String,
    #[serde(default)]
    pub status: Option<ChapterStatus>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ImportBookRequest {
    pub book_id: String,
    pub title: String,
    #[serde(default)]
    pub genre: Option<String>,
    #[serde(default)]
    pub source_dir: Option<String>,
    #[serde(default)]
    pub chapters: Option<Vec<ImportChapterInput>>,
    #[serde(default)]
    pub frozen_upto: Option<u32>,
    #[serde(default)]
    pub finalized_upto: Option<u32>,
    #[serde(default = "default_true")]
    pub strip_graph_links: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ImportBookResponse {
    pub book_id: String,
    pub imported_count: usize,
    pub frozen_count: usize,
    pub finalized_count: usize,
    pub draft_count: usize,
    pub stripped_graph_links_count: usize,
}

/// Strips legacy `<!-- GRAPH-LINKS:START -->...<!-- GRAPH-LINKS:END -->` blocks cleanly
/// without altering any genuine literary prose.
pub fn strip_legacy_graph_links(input: &str) -> (String, bool) {
    static BLOCK_RE: OnceLock<Regex> = OnceLock::new();
    static SINGLE_RE: OnceLock<Regex> = OnceLock::new();

    let block_re = BLOCK_RE.get_or_init(|| {
        Regex::new(r"(?s)\r?\n*<!--\s*GRAPH-LINKS:START\s*-->.*?<!--\s*GRAPH-LINKS:END\s*-->\r?\n*")
            .unwrap()
    });
    let single_re =
        SINGLE_RE.get_or_init(|| Regex::new(r"(?m)^\s*<!--\s*GRAPH-LINKS[^>]*-->\s*\r?\n?").unwrap());

    let mut stripped = false;
    let mut out = input.to_string();
    if block_re.is_match(&out) {
        out = block_re.replace_all(&out, "\n").to_string();
        stripped = true;
    }
    if single_re.is_match(&out) {
        out = single_re.replace_all(&out, "").to_string();
        stripped = true;
    }

    if stripped {
        out = out.trim_end().to_string();
        if !out.is_empty() {
            out.push('\n');
        }
    }
    (out, stripped)
}

/// Discovers chapter files inside a source directory (supports flat folder, `chapters/`,
/// `manuscripts/`, or `01_manuscript_正文/chapters/`). Strictly READ-ONLY on `source_dir`.
fn discover_chapter_files(source_dir: &Path) -> AppResult<Vec<(u32, String, PathBuf)>> {
    if !source_dir.exists() || !source_dir.is_dir() {
        return Err(AppError::BadRequest(format!(
            "source_dir does not exist or is not a directory: {}",
            source_dir.display()
        )));
    }

    let candidates = [
        source_dir.join("01_manuscript_正文").join("chapters"),
        source_dir.join("manuscripts"),
        source_dir.join("chapters"),
        source_dir.to_path_buf(),
    ];

    let target_dir = candidates
        .into_iter()
        .find(|p| p.exists() && p.is_dir() && has_markdown_or_txt(p))
        .ok_or_else(|| {
            AppError::BadRequest(format!(
                "No .md/.txt chapter files found under {}",
                source_dir.display()
            ))
        })?;

    let mut found = Vec::new();
    for entry in std::fs::read_dir(&target_dir)? {
        let p = entry?.path();
        if !p.is_file() {
            continue;
        }
        let ext = p
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase());
        if !matches!(ext.as_deref(), Some("md") | Some("txt")) {
            continue;
        }
        let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        if let Some(num) = parse_chapter_num_from_stem(stem) {
            let title = extract_title_from_stem(stem, num);
            found.push((num, title, p));
        }
    }
    found.sort_by_key(|(n, _, _)| *n);
    Ok(found)
}

fn has_markdown_or_txt(dir: &Path) -> bool {
    std::fs::read_dir(dir)
        .ok()
        .map(|it| {
            it.filter_map(|e| e.ok())
                .any(|e| {
                    matches!(
                        e.path()
                            .extension()
                            .and_then(|x| x.to_str())
                            .map(|x| x.to_ascii_lowercase())
                            .as_deref(),
                        Some("md") | Some("txt")
                    )
                })
        })
        .unwrap_or(false)
}

fn extract_title_from_stem(stem: &str, num: u32) -> String {
    if let Some((_, rest)) = stem.split_once('_') {
        if !rest.trim().is_empty() {
            return rest.trim().to_string();
        }
    }
    if let Some((_, rest)) = stem.split_once(' ') {
        if !rest.trim().is_empty() {
            return rest.trim().to_string();
        }
    }
    format!("第{}章", num)
}

/// Performs lossless import into `/data/books/{book_id}` (never mutating `source_dir`).
pub fn import_book_sync(data_dir: &Path, req: &ImportBookRequest) -> AppResult<ImportBookResponse> {
    let bdir = book_dir(data_dir, &req.book_id)?;
    let genre = req.genre.as_deref().unwrap_or("historical_intrigue");

    if !bdir.exists() {
        create_book_sync(
            data_dir,
            &req.book_id,
            &req.title,
            BookKind::LongForm,
            genre,
            Some("Imported manuscript archive"),
            None,
        )?;
    }

    let mut chapters_to_write: Vec<(u32, String, String, Option<ChapterStatus>)> = Vec::new();

    if let Some(ref src) = req.source_dir {
        let discovered = discover_chapter_files(Path::new(src))?;
        for (num, stem_title, path) in discovered {
            let raw = std::fs::read_to_string(&path)?;
            let heading = extract_heading_title(&raw);
            let title = heading.unwrap_or(stem_title);
            chapters_to_write.push((num, title, raw, None));
        }
    }

    if let Some(ref inline_chapters) = req.chapters {
        for ch in inline_chapters {
            let title = if ch.title.trim().is_empty() {
                extract_heading_title(&ch.content).unwrap_or_else(|| format!("第{}章", ch.number))
            } else {
                ch.title.clone()
            };
            chapters_to_write.push((ch.number, title, ch.content.clone(), ch.status.clone()));
        }
    }

    if chapters_to_write.is_empty() {
        return Err(AppError::BadRequest(
            "Provide either a valid source_dir or non-empty chapters list".to_string(),
        ));
    }

    chapters_to_write.sort_by_key(|(n, _, _, _)| *n);

    let mut frozen_count = 0usize;
    let mut finalized_count = 0usize;
    let mut draft_count = 0usize;
    let mut stripped_count = 0usize;
    let mut events_to_append: Vec<WorldEvent> = Vec::new();
    let now = chrono::Utc::now().to_rfc3339();

    for (num, title, raw_content, explicit_status) in &chapters_to_write {
        let (clean_content, was_stripped) = if req.strip_graph_links {
            strip_legacy_graph_links(raw_content)
        } else {
            (raw_content.clone(), false)
        };
        if was_stripped {
            stripped_count += 1;
        }

        let status = if let Some(st) = explicit_status {
            st.clone()
        } else if req.frozen_upto.map(|u| *num <= u).unwrap_or(false) {
            ChapterStatus::PublishedFrozen
        } else if req.finalized_upto.map(|u| *num <= u).unwrap_or(false) {
            ChapterStatus::Finalized
        } else {
            ChapterStatus::Draft
        };

        match status {
            ChapterStatus::PublishedFrozen => frozen_count += 1,
            ChapterStatus::Finalized => finalized_count += 1,
            ChapterStatus::Draft => draft_count += 1,
        }

        let sha = sha256_hex(clean_content.as_bytes());
        let words = count_words(&clean_content);

        atomic_write_sync(&chapter_md_path(&bdir, *num), clean_content.as_bytes())?;

        let meta = ChapterMeta {
            chapter_index: *num,
            title: title.clone(),
            status: status.clone(),
            world_time: *num as f64,
            pov: String::new(),
            strand: String::new(),
            word_count: words,
            sha256: sha.clone(),
            updated_at: now.clone(),
            published_platform: if status == ChapterStatus::PublishedFrozen {
                Some("imported_published".to_string())
            } else {
                None
            },
            published_at: if status == ChapterStatus::PublishedFrozen {
                Some(now.clone())
            } else {
                None
            },
        };
        let meta_bytes = serde_json::to_vec_pretty(&meta)?;
        atomic_write_sync(&chapter_meta_path(&bdir, *num), &meta_bytes)?;

        // Append deterministic summary/lock events so rebuilding from events.jsonl preserves exact status
        if status == ChapterStatus::Finalized || status == ChapterStatus::PublishedFrozen {
            let excerpt: String = clean_content.chars().take(180).collect();
            events_to_append.push(WorldEvent::new(
                EventType::ChapterSummary,
                *num,
                *num as f64,
                format!("Imported ch{:03}: {}", num, title),
                serde_json::json!({
                    "title": title,
                    "status": status.as_str(),
                    "word_count": words,
                    "sha256": sha,
                    "excerpt": excerpt,
                }),
            ));
        }
        if status == ChapterStatus::PublishedFrozen {
            events_to_append.push(WorldEvent::new(
                EventType::PublishLocked,
                *num,
                *num as f64,
                format!("Imported published_frozen constitution lock for ch{:03}", num),
                serde_json::json!({
                    "platform": "imported_published",
                    "published_at": now,
                    "content_sha256": sha,
                }),
            ));
        }
    }

    append_events_sync(&bdir.join("events.jsonl"), &events_to_append)?;
    rebuild_index_sync(&req.book_id, &bdir)?;

    Ok(ImportBookResponse {
        book_id: req.book_id.clone(),
        imported_count: chapters_to_write.len(),
        frozen_count,
        finalized_count,
        draft_count,
        stripped_graph_links_count: stripped_count,
    })
}
