use crate::error::{AppError, AppResult};
use crate::models::event::WorldEvent;
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};

/// Synchronous append-only write of events to `events.jsonl` with `flush()` + `sync_all()`.
/// Must only be called inside `spawn_blocking` while holding the per-book write lock.
pub fn append_events_sync(events_path: &Path, events: &[WorldEvent]) -> AppResult<()> {
    if events.is_empty() {
        return Ok(());
    }
    if let Some(parent) = events_path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(events_path)?;

    for ev in events {
        let line = serde_json::to_string(ev)?;
        file.write_all(line.as_bytes())?;
        file.write_all(b"\n")?;
    }
    file.flush()?;
    file.sync_all()?;
    Ok(())
}

/// Reads all events from `events.jsonl` in exact append order.
/// Tolerates a missing file (returns empty Vec) and gracefully skips blank lines.
pub fn read_events_sync(events_path: &Path) -> AppResult<Vec<WorldEvent>> {
    if !events_path.exists() {
        return Ok(Vec::new());
    }
    let file = File::open(events_path)?;
    let reader = BufReader::new(file);
    let mut out = Vec::new();
    for (idx, line_res) in reader.lines().enumerate() {
        let line = line_res?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let ev: WorldEvent = serde_json::from_str(trimmed).map_err(|e| {
            AppError::Internal(format!(
                "Corrupt JSONL at {}:{} ({e})",
                events_path.display(),
                idx + 1
            ))
        })?;
        out.push(ev);
    }
    Ok(out)
}

/// Async append-only event writer (offloaded to `spawn_blocking`).
pub async fn append_events(events_path: PathBuf, events: Vec<WorldEvent>) -> AppResult<()> {
    tokio::task::spawn_blocking(move || append_events_sync(&events_path, &events)).await?
}

/// Async event reader (offloaded to `spawn_blocking`).
pub async fn read_events(events_path: PathBuf) -> AppResult<Vec<WorldEvent>> {
    tokio::task::spawn_blocking(move || read_events_sync(&events_path)).await?
}
