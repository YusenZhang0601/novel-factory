use crate::api::studio::QuickFinalizeResponse;
use crate::error::{AppError, AppResult};
use crate::models::plan::BranchSet;
use crate::models::review::DiffHunk;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::{watch, RwLock};
use utoipa::ToSchema;

pub const TASK_KIND_FORECAST: &str = "forecast";
pub const TASK_KIND_DRAFT: &str = "draft";
pub const TASK_KIND_POLISH: &str = "polish";
pub const TASK_KIND_FINALIZE: &str = "finalize";

pub fn validate_task_kind(kind: &str) -> AppResult<()> {
    match kind {
        TASK_KIND_FORECAST | TASK_KIND_DRAFT | TASK_KIND_POLISH | TASK_KIND_FINALIZE => Ok(()),
        other => Err(AppError::BadRequest(format!(
            "Invalid task kind '{other}': expected forecast, draft, polish, or finalize"
        ))),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ChapterTaskState {
    pub task_id: String,
    pub book_id: String,
    pub chapter_index: u32,
    /// forecast | draft | polish | finalize
    pub kind: String,
    /// running | completed | failed | cancelled
    pub status: String,
    pub stage: String,
    pub started_at: String,
    pub updated_at: String,
    pub elapsed_ms: u64,
    pub word_count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub partial_content: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch_set: Option<BranchSet>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diff_title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diff_hunks: Option<Vec<DiffHunk>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_words_cut: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finalize_result: Option<QuickFinalizeResponse>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ChapterWorkspaceState {
    pub book_id: String,
    pub chapter_index: u32,
    pub tasks: Vec<ChapterTaskState>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latest_branches: Option<BranchSet>,
}

struct ManagedTask {
    state: ChapterTaskState,
    started_instant: Instant,
    cancel_tx: watch::Sender<bool>,
}

impl ManagedTask {
    fn snapshot(&self) -> ChapterTaskState {
        let mut s = self.state.clone();
        if s.status == "running" {
            s.elapsed_ms = self.started_instant.elapsed().as_millis() as u64;
        }
        s
    }
}

pub enum TaskBeginResult {
    AlreadyRunning(ChapterTaskState),
    Started {
        state: ChapterTaskState,
        cancel_rx: watch::Receiver<bool>,
    },
}

type TaskKey = (String, u32, String);

/// Thread-safe server-side manager for long-running chapter tasks (`forecast`, `draft`, `polish`, `finalize`).
/// Survives browser tab switches, reloads, and route unmounts cleanly.
#[derive(Clone, Default)]
pub struct ChapterTaskManager {
    inner: Arc<RwLock<HashMap<TaskKey, ManagedTask>>>,
}

impl ChapterTaskManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Atomically checks deduplication and chapter-level mutual exclusion, then registers a running task.
    pub async fn try_begin(
        &self,
        book_id: &str,
        chapter_index: u32,
        kind: &str,
        initial_stage: impl Into<String>,
    ) -> AppResult<TaskBeginResult> {
        validate_task_kind(kind)?;
        let mut map = self.inner.write().await;

        let key = (book_id.to_string(), chapter_index, kind.to_string());
        if let Some(existing) = map.get(&key) {
            if existing.state.status == "running" {
                return Ok(TaskBeginResult::AlreadyRunning(existing.snapshot()));
            }
        }

        // Enforce mutual exclusion on the same chapter:
        // - `finalize` cannot run concurrently with `draft` or `polish`
        // - `draft` and `polish` cannot run concurrently with `finalize` or each other
        let is_running = |other_kind: &str| -> bool {
            map.get(&(book_id.to_string(), chapter_index, other_kind.to_string()))
                .map(|t| t.state.status == "running")
                .unwrap_or(false)
        };

        match kind {
            TASK_KIND_FINALIZE => {
                if is_running(TASK_KIND_DRAFT) || is_running(TASK_KIND_POLISH) {
                    return Err(AppError::conflict(
                        "CHAPTER_TASK_CONFLICT",
                        "当前章节正在生成或精修中，请等待完成后再定稿。",
                    ));
                }
            }
            TASK_KIND_DRAFT => {
                if is_running(TASK_KIND_FINALIZE) || is_running(TASK_KIND_POLISH) {
                    return Err(AppError::conflict(
                        "CHAPTER_TASK_CONFLICT",
                        "当前章节正在精修或定稿中，请等待当前任务完成。",
                    ));
                }
            }
            TASK_KIND_POLISH => {
                if is_running(TASK_KIND_FINALIZE) || is_running(TASK_KIND_DRAFT) {
                    return Err(AppError::conflict(
                        "CHAPTER_TASK_CONFLICT",
                        "当前章节正在起草或定稿中，请等待当前任务完成。",
                    ));
                }
            }
            _ => {}
        }

        let now = chrono::Utc::now().to_rfc3339();
        let (cancel_tx, cancel_rx) = watch::channel(false);
        let state = ChapterTaskState {
            task_id: format!("tsk_{}", &uuid::Uuid::new_v4().to_string()[..12]),
            book_id: book_id.to_string(),
            chapter_index,
            kind: kind.to_string(),
            status: "running".to_string(),
            stage: initial_stage.into(),
            started_at: now.clone(),
            updated_at: now,
            elapsed_ms: 0,
            word_count: 0,
            partial_content: None,
            error: None,
            branch_set: None,
            diff_title: None,
            diff_hunks: None,
            total_words_cut: None,
            finalize_result: None,
        };

        map.insert(
            key,
            ManagedTask {
                state: state.clone(),
                started_instant: Instant::now(),
                cancel_tx,
            },
        );

        Ok(TaskBeginResult::Started { state, cancel_rx })
    }

    pub async fn list_for_chapter(
        &self,
        book_id: &str,
        chapter_index: u32,
    ) -> Vec<ChapterTaskState> {
        let map = self.inner.read().await;
        let order = [
            TASK_KIND_FORECAST,
            TASK_KIND_DRAFT,
            TASK_KIND_POLISH,
            TASK_KIND_FINALIZE,
        ];
        let mut out = Vec::new();
        for kind in order {
            if let Some(entry) = map.get(&(book_id.to_string(), chapter_index, kind.to_string())) {
                out.push(entry.snapshot());
            }
        }
        out
    }

    pub async fn update_draft_progress(
        &self,
        book_id: &str,
        chapter_index: u32,
        task_id: &str,
        partial_content: String,
        word_count: usize,
        stage: String,
    ) {
        let mut map = self.inner.write().await;
        if let Some(entry) = map.get_mut(&(
            book_id.to_string(),
            chapter_index,
            TASK_KIND_DRAFT.to_string(),
        )) {
            if entry.state.task_id == task_id && entry.state.status == "running" {
                entry.state.partial_content = Some(partial_content);
                entry.state.word_count = word_count;
                entry.state.stage = stage;
                entry.state.updated_at = chrono::Utc::now().to_rfc3339();
                entry.state.elapsed_ms = entry.started_instant.elapsed().as_millis() as u64;
            }
        }
    }

    pub async fn complete_forecast(
        &self,
        book_id: &str,
        chapter_index: u32,
        task_id: &str,
        branch_set: BranchSet,
    ) {
        let mut map = self.inner.write().await;
        if let Some(entry) = map.get_mut(&(
            book_id.to_string(),
            chapter_index,
            TASK_KIND_FORECAST.to_string(),
        )) {
            if entry.state.task_id == task_id && entry.state.status == "running" {
                entry.state.status = "completed".to_string();
                entry.state.stage = "已为你构思好剧情走向".to_string();
                entry.state.branch_set = Some(branch_set);
                entry.state.updated_at = chrono::Utc::now().to_rfc3339();
                entry.state.elapsed_ms = entry.started_instant.elapsed().as_millis() as u64;
            }
        }
    }

    pub async fn complete_draft(
        &self,
        book_id: &str,
        chapter_index: u32,
        task_id: &str,
        final_content: String,
        word_count: usize,
        was_cancelled: bool,
    ) {
        let mut map = self.inner.write().await;
        if let Some(entry) = map.get_mut(&(
            book_id.to_string(),
            chapter_index,
            TASK_KIND_DRAFT.to_string(),
        )) {
            if entry.state.task_id == task_id {
                if was_cancelled || entry.state.status == "cancelled" {
                    entry.state.status = "cancelled".to_string();
                    entry.state.stage = "已暂停生成，当前正文已自动保存".to_string();
                } else {
                    entry.state.status = "completed".to_string();
                    entry.state.stage = format!("第 {} 章已起草完成（{} 字）", chapter_index, word_count);
                }
                entry.state.partial_content = Some(final_content);
                entry.state.word_count = word_count;
                entry.state.updated_at = chrono::Utc::now().to_rfc3339();
                entry.state.elapsed_ms = entry.started_instant.elapsed().as_millis() as u64;
            }
        }
    }

    pub async fn complete_polish(
        &self,
        book_id: &str,
        chapter_index: u32,
        task_id: &str,
        diff_title: String,
        diff_hunks: Vec<DiffHunk>,
        total_words_cut: Option<usize>,
    ) {
        let mut map = self.inner.write().await;
        if let Some(entry) = map.get_mut(&(
            book_id.to_string(),
            chapter_index,
            TASK_KIND_POLISH.to_string(),
        )) {
            if entry.state.task_id == task_id && entry.state.status == "running" {
                entry.state.status = "completed".to_string();
                entry.state.stage = format!("已生成 {} 处修改建议", diff_hunks.len());
                entry.state.diff_title = Some(diff_title);
                entry.state.diff_hunks = Some(diff_hunks);
                entry.state.total_words_cut = total_words_cut;
                entry.state.updated_at = chrono::Utc::now().to_rfc3339();
                entry.state.elapsed_ms = entry.started_instant.elapsed().as_millis() as u64;
            }
        }
    }

    pub async fn complete_finalize(
        &self,
        book_id: &str,
        chapter_index: u32,
        task_id: &str,
        result: QuickFinalizeResponse,
    ) {
        let mut map = self.inner.write().await;
        if let Some(entry) = map.get_mut(&(
            book_id.to_string(),
            chapter_index,
            TASK_KIND_FINALIZE.to_string(),
        )) {
            if entry.state.task_id == task_id && entry.state.status == "running" {
                entry.state.status = "completed".to_string();
                entry.state.stage = if result.finalized {
                    "定稿完成，故事记忆已更新".to_string()
                } else {
                    format!("发现 {} 处逻辑穿帮，请先处理", result.blocking_issues.len())
                };
                entry.state.finalize_result = Some(result);
                entry.state.updated_at = chrono::Utc::now().to_rfc3339();
                entry.state.elapsed_ms = entry.started_instant.elapsed().as_millis() as u64;
            }
        }
    }

    pub async fn fail(
        &self,
        book_id: &str,
        chapter_index: u32,
        kind: &str,
        task_id: &str,
        err_msg: String,
    ) {
        let mut map = self.inner.write().await;
        if let Some(entry) = map.get_mut(&(book_id.to_string(), chapter_index, kind.to_string())) {
            if entry.state.task_id == task_id && entry.state.status == "running" {
                entry.state.status = "failed".to_string();
                entry.state.stage = "任务未能完成".to_string();
                entry.state.error = Some(err_msg);
                entry.state.updated_at = chrono::Utc::now().to_rfc3339();
                entry.state.elapsed_ms = entry.started_instant.elapsed().as_millis() as u64;
            }
        }
    }

    pub async fn mark_cancelled(
        &self,
        book_id: &str,
        chapter_index: u32,
        kind: &str,
        task_id: &str,
        stage: impl Into<String>,
    ) {
        let mut map = self.inner.write().await;
        if let Some(entry) = map.get_mut(&(book_id.to_string(), chapter_index, kind.to_string())) {
            if entry.state.task_id == task_id {
                entry.state.status = "cancelled".to_string();
                entry.state.stage = stage.into();
                entry.state.updated_at = chrono::Utc::now().to_rfc3339();
                entry.state.elapsed_ms = entry.started_instant.elapsed().as_millis() as u64;
            }
        }
    }

    pub async fn cancel(
        &self,
        book_id: &str,
        chapter_index: u32,
        kind: &str,
    ) -> AppResult<ChapterTaskState> {
        validate_task_kind(kind)?;
        let mut map = self.inner.write().await;
        let entry = map
            .get_mut(&(book_id.to_string(), chapter_index, kind.to_string()))
            .ok_or_else(|| {
                AppError::NotFound(format!(
                    "No '{kind}' task found for {book_id} chapter {chapter_index}"
                ))
            })?;
        if entry.state.status == "running" {
            let _ = entry.cancel_tx.send(true);
            if kind == TASK_KIND_DRAFT {
                // Keep `status = "running"` until the draft worker finishes atomic disk save
                // and calls `complete_draft(..., was_cancelled=true)` so mutual exclusion & readback stay race-free!
                entry.state.stage = "正在暂停并保存已写正文…".to_string();
            } else {
                entry.state.status = "cancelled".to_string();
                entry.state.stage = "任务已取消".to_string();
            }
            entry.state.updated_at = chrono::Utc::now().to_rfc3339();
            entry.state.elapsed_ms = entry.started_instant.elapsed().as_millis() as u64;
        }
        Ok(entry.snapshot())
    }

    pub async fn dismiss(&self, book_id: &str, chapter_index: u32, kind: &str) -> AppResult<bool> {
        validate_task_kind(kind)?;
        let mut map = self.inner.write().await;
        let key = (book_id.to_string(), chapter_index, kind.to_string());
        if let Some(entry) = map.get(&key) {
            if entry.state.status == "running" {
                return Ok(false);
            }
            map.remove(&key);
            return Ok(true);
        }
        Ok(false)
    }
}
