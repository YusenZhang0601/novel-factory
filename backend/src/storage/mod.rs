pub mod book_fs;
pub mod events;
pub mod exporter;
pub mod importer;
pub mod references;
pub mod sqlite;

use crate::error::{AppError, AppResult};
use regex::Regex;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use tokio::sync::Mutex;

/// Strictly validates IDs (`book_id`, `ref_id`, `entity_id`, `prompt_name`, `skill_name`) to block path traversal.
pub fn validate_safe_id(id: &str, label: &str) -> AppResult<()> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"^[a-zA-Z0-9][a-zA-Z0-9_-]{0,63}$").unwrap());
    if !re.is_match(id) {
        return Err(AppError::BadRequest(format!(
            "Invalid {label} '{id}': must match ^[a-zA-Z0-9][a-zA-Z0-9_-]{{0,63}}$"
        )));
    }
    Ok(())
}

/// Computes lowercase SHA-256 hex digest of bytes.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

/// Atomic durable file write: write to temp sibling -> flush -> sync_all -> rename.
pub fn atomic_write_sync(path: &Path, data: &[u8]) -> AppResult<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("file");
    let tmp_name = format!(".{}.{}.tmp", file_name, uuid::Uuid::new_v4());
    let tmp_path = path.with_file_name(tmp_name);

    {
        let mut f = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&tmp_path)?;
        f.write_all(data)?;
        f.flush()?;
        f.sync_all()?;
    }

    std::fs::rename(&tmp_path, path)?;
    Ok(())
}

/// Async wrapper around `atomic_write_sync` using `spawn_blocking` so Tokio workers never stall on `fsync`.
pub async fn atomic_write(path: PathBuf, data: Vec<u8>) -> AppResult<()> {
    tokio::task::spawn_blocking(move || atomic_write_sync(&path, &data)).await?
}

/// Counts CJK characters + whitespace-separated Latin/alphanumeric words cleanly.
pub fn count_words(text: &str) -> usize {
    let mut cjk = 0usize;
    let mut in_ascii_word = false;
    let mut ascii_words = 0usize;

    for ch in text.chars() {
        if is_cjk(ch) {
            cjk += 1;
            if in_ascii_word {
                in_ascii_word = false;
            }
        } else if ch.is_ascii_alphanumeric() {
            if !in_ascii_word {
                ascii_words += 1;
                in_ascii_word = true;
            }
        } else {
            in_ascii_word = false;
        }
    }
    cjk + ascii_words
}

pub fn is_cjk(ch: char) -> bool {
    matches!(
        ch as u32,
        0x4E00..=0x9FFF
            | 0x3400..=0x4DBF
            | 0x20000..=0x2A6DF
            | 0x2A700..=0x2B73F
            | 0x2B740..=0x2B81F
            | 0x2B820..=0x2CEAF
            | 0xF900..=0xFAFF
    )
}

/// Per-book async write lock registry to prevent concurrent mutation races on `events.jsonl` and `state.db`.
#[derive(Clone, Default)]
pub struct BookLocks {
    inner: Arc<Mutex<HashMap<String, Arc<Mutex<()>>>>>,
}

impl BookLocks {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn lock_for(&self, book_id: &str) -> Arc<Mutex<()>> {
        let mut map = self.inner.lock().await;
        map.entry(book_id.to_string())
            .or_insert_with(|| Arc::new(Mutex::new(())))
            .clone()
    }
}
