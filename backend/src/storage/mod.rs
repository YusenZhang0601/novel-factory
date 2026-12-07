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

/// Cross-platform durable file replacement.
/// - Unix: atomic POSIX `rename(2)` over existing destination.
/// - Windows: retries transient sharing/AV-scanner locks (`ERROR_SHARING_VIOLATION` / `ERROR_ACCESS_DENIED`)
///   and handles existing-destination replacement cleanly without losing the source file.
pub fn replace_file_atomic_sync(tmp_path: &Path, dest_path: &Path) -> AppResult<()> {
    #[cfg(not(windows))]
    {
        std::fs::rename(tmp_path, dest_path).map_err(|e| {
            let _ = std::fs::remove_file(tmp_path);
            AppError::Internal(format!(
                "Failed to atomically replace {} with {}: {e}",
                dest_path.display(),
                tmp_path.display()
            ))
        })?;
        Ok(())
    }

    #[cfg(windows)]
    {
        let mut last_err: Option<std::io::Error> = None;
        for attempt in 0..8u64 {
            match std::fs::rename(tmp_path, dest_path) {
                Ok(()) => return Ok(()),
                Err(e) => {
                    let kind = e.kind();
                    let raw_os = e.raw_os_error();
                    let is_transient = matches!(
                        kind,
                        std::io::ErrorKind::PermissionDenied
                            | std::io::ErrorKind::AlreadyExists
                            | std::io::ErrorKind::WouldBlock
                    ) || matches!(raw_os, Some(5) | Some(32) | Some(183));
                    last_err = Some(e);
                    if !is_transient {
                        break;
                    }
                    // On ERROR_ALREADY_EXISTS (183) where rename did not overwrite, remove target before retry
                    if raw_os == Some(183) || kind == std::io::ErrorKind::AlreadyExists {
                        let _ = std::fs::remove_file(dest_path);
                    }
                    std::thread::sleep(std::time::Duration::from_millis(15 * (attempt + 1)));
                }
            }
        }
        let _ = std::fs::remove_file(tmp_path);
        Err(AppError::Internal(format!(
            "Failed to replace {} on Windows: {}",
            dest_path.display(),
            last_err
                .map(|e| e.to_string())
                .unwrap_or_else(|| "unknown error".to_string())
        )))
    }
}

/// Atomic durable file write: write to temp sibling -> flush -> sync_all -> replace_file_atomic_sync.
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

    replace_file_atomic_sync(&tmp_path, path)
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
