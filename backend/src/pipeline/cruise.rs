use crate::config::ConfigStore;
use crate::llm::{LlmRequest, LlmRouter};
use crate::models::book::ChapterStatus;
use crate::models::event::{EventType, WorldEvent};
use crate::pipeline::context_pack::build_context_pack_sync;
use crate::pipeline::workflows::{chapter_session_id, run_extract_events};
use crate::storage::{
    book_fs::{
        book_dir, chapter_tokens_used_sync, load_blueprint_sync, load_book_config_sync,
        load_canon_sync, log_run_usage_sync, save_chapter_draft_sync,
    },
    events::{append_events_sync, read_events_sync},
    sqlite::{db_path_for, list_chapters_sync, open_db_sync, project_events_sync},
    BookLocks,
};
use crate::world::solver::{run_all_solvers, SolverInput};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::RwLock;
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CruiseLogEntry {
    pub timestamp: String,
    pub chapter_index: u32,
    pub level: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CruiseState {
    pub book_id: String,
    /// idle | running | paused | stopped | completed | error
    pub status: String,
    pub current_chapter: u32,
    pub start_chapter: u32,
    pub end_chapter: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pause_reason: Option<String>,
    pub steering_queue: Vec<String>,
    pub logs: Vec<CruiseLogEntry>,
    pub tokens_used: u64,
}

impl CruiseState {
    pub fn idle(book_id: &str) -> Self {
        Self {
            book_id: book_id.to_string(),
            status: "idle".to_string(),
            current_chapter: 0,
            start_chapter: 0,
            end_chapter: 0,
            pause_reason: None,
            steering_queue: vec![],
            logs: vec![],
            tokens_used: 0,
        }
    }
}

#[derive(Clone, Default)]
pub struct CruiseManager {
    states: Arc<RwLock<HashMap<String, CruiseState>>>,
    steering: Arc<RwLock<HashMap<String, VecDeque<String>>>>,
}

impl CruiseManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn status(&self, book_id: &str) -> CruiseState {
        let map = self.states.read().await;
        map.get(book_id)
            .cloned()
            .unwrap_or_else(|| CruiseState::idle(book_id))
    }

    pub async fn pause(&self, book_id: &str, reason: Option<String>) -> CruiseState {
        let mut map = self.states.write().await;
        let st = map
            .entry(book_id.to_string())
            .or_insert_with(|| CruiseState::idle(book_id));
        if st.status == "running" {
            st.status = "paused".to_string();
            st.pause_reason = reason.or_else(|| Some("Paused by director".to_string()));
        }
        st.clone()
    }

    pub async fn resume(&self, book_id: &str) -> CruiseState {
        let mut map = self.states.write().await;
        let st = map
            .entry(book_id.to_string())
            .or_insert_with(|| CruiseState::idle(book_id));
        if st.status == "paused" {
            st.status = "running".to_string();
            st.pause_reason = None;
        }
        st.clone()
    }

    pub async fn stop(&self, book_id: &str) -> CruiseState {
        let mut map = self.states.write().await;
        let st = map
            .entry(book_id.to_string())
            .or_insert_with(|| CruiseState::idle(book_id));
        st.status = "stopped".to_string();
        st.pause_reason = Some("Stopped by director".to_string());
        st.clone()
    }

    pub async fn steer(&self, book_id: &str, instruction: String) -> CruiseState {
        {
            let mut qmap = self.steering.write().await;
            qmap.entry(book_id.to_string())
                .or_default()
                .push_back(instruction.clone());
        }
        let mut map = self.states.write().await;
        let st = map
            .entry(book_id.to_string())
            .or_insert_with(|| CruiseState::idle(book_id));
        st.steering_queue.push(instruction.clone());
        st.logs.push(CruiseLogEntry {
            timestamp: chrono::Utc::now().to_rfc3339(),
            chapter_index: st.current_chapter,
            level: "steer".to_string(),
            message: format!("Director steering queued: {}", instruction),
        });
        st.clone()
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn start(
        &self,
        data_dir: PathBuf,
        config: ConfigStore,
        llm: LlmRouter,
        locks: BookLocks,
        book_id: String,
        start_chapter: u32,
        end_chapter: u32,
        max_tokens_per_chapter: Option<u64>,
        auto_finalize: bool,
        max_retries: u32,
    ) -> CruiseState {
        let initial = CruiseState {
            book_id: book_id.clone(),
            status: "running".to_string(),
            current_chapter: start_chapter,
            start_chapter,
            end_chapter,
            pause_reason: None,
            steering_queue: vec![],
            logs: vec![CruiseLogEntry {
                timestamp: chrono::Utc::now().to_rfc3339(),
                chapter_index: start_chapter,
                level: "info".to_string(),
                message: format!(
                    "Auto Cruise started for ch{:03}..=ch{:03} (auto_finalize={})",
                    start_chapter, end_chapter, auto_finalize
                ),
            }],
            tokens_used: 0,
        };
        {
            let mut map = self.states.write().await;
            map.insert(book_id.clone(), initial.clone());
        }

        let mgr = self.clone();
        tokio::spawn(async move {
            mgr.run_loop(
                data_dir,
                config,
                llm,
                locks,
                book_id,
                start_chapter,
                end_chapter,
                max_tokens_per_chapter,
                auto_finalize,
                max_retries.max(1),
            )
            .await;
        });

        initial
    }

    #[allow(clippy::too_many_arguments)]
    async fn run_loop(
        self,
        data_dir: PathBuf,
        config: ConfigStore,
        llm: LlmRouter,
        locks: BookLocks,
        book_id: String,
        start_chapter: u32,
        end_chapter: u32,
        max_tokens_override: Option<u64>,
        auto_finalize: bool,
        max_retries: u32,
    ) {
        for ch in start_chapter..=end_chapter {
            // Poll pause/stop state cleanly
            loop {
                let st = self.status(&book_id).await;
                if st.status == "stopped" {
                    return;
                }
                if st.status == "paused" {
                    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                    continue;
                }
                break;
            }

            self.push_log(&book_id, ch, "info", format!("Starting chapter {:03}", ch))
                .await;

            // Dequeue live steering instructions
            let steering_note = {
                let mut qmap = self.steering.write().await;
                let mut notes = Vec::new();
                if let Some(q) = qmap.get_mut(&book_id) {
                    while let Some(item) = q.pop_front() {
                        notes.push(item);
                    }
                }
                if notes.is_empty() {
                    None
                } else {
                    Some(notes.join("\n"))
                }
            };

            let bdir = match book_dir(&data_dir, &book_id) {
                Ok(d) => d,
                Err(e) => {
                    self.set_paused(&book_id, format!("Invalid book dir: {e}")).await;
                    return;
                }
            };

            let snap = config.snapshot();
            let bdir_cfg = bdir.clone();
            let book_cfg = match tokio::task::spawn_blocking(move || load_book_config_sync(&bdir_cfg))
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.to_string()))
            {
                Ok(c) => c,
                Err(e) => {
                    self.set_paused(&book_id, format!("Load book config failed: {e}")).await;
                    return;
                }
            };
            let budget = max_tokens_override.unwrap_or(book_cfg.max_tokens_per_chapter);

            let mut chapter_passed = false;
            for attempt in 1..=max_retries {
                let bdir_used = bdir.clone();
                let used = tokio::task::spawn_blocking(move || chapter_tokens_used_sync(&bdir_used, ch))
                    .await
                    .unwrap_or(0);
                if used >= budget {
                    self.set_paused(
                        &book_id,
                        format!(
                            "Token circuit breaker tripped on ch{:03} ({} >= {})",
                            ch, used, budget
                        ),
                    )
                    .await;
                    return;
                }

                let dd_c = data_dir.clone();
                let bd_c = bdir.clone();
                let sn_c = snap.clone();
                let st_c = steering_note.clone();
                let pack = match tokio::task::spawn_blocking(move || {
                    build_context_pack_sync(
                        &dd_c,
                        &bd_c,
                        &sn_c,
                        ch,
                        &HashSet::new(),
                        &HashSet::new(),
                        st_c.as_deref(),
                    )
                })
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.to_string()))
                {
                    Ok(p) => p,
                    Err(e) => {
                        self.set_paused(&book_id, format!("Context pack failed: {e}")).await;
                        return;
                    }
                };
                let (prefix, suffix) = pack.render_prompts();

                let resp = match llm
                    .complete(LlmRequest {
                        role: "writer".to_string(),
                        immutable_system_prefix: prefix,
                        dynamic_user_prompt: suffix,
                        logical_session_id: chapter_session_id(&book_id, ch),
                        temperature_override: None,
                        reasoning_effort_override: None,
                        max_tokens_override: None,
                        chapter_tokens_so_far: used,
                        book_max_tokens_per_chapter: budget,
                    })
                    .await
                {
                    Ok(r) => r,
                    Err(e) => {
                        self.set_paused(
                            &book_id,
                            format!("LLM draft failed on ch{:03} attempt {}: {e}", ch, attempt),
                        )
                        .await;
                        return;
                    }
                };

                self.add_tokens(&book_id, resp.usage.input_tokens + resp.usage.output_tokens)
                    .await;

                // Save draft and run Layer 1 deterministic conservation solvers inside spawn_blocking
                let book_lock = locks.lock_for(&book_id).await;
                let _guard = book_lock.lock().await;
                let bdir_c = bdir.clone();
                let content_c = resp.content.clone();
                let usage_c = resp.usage.clone();
                let book_id_c = book_id.clone();
                let book_cfg_c = book_cfg.clone();

                let eval_res = tokio::task::spawn_blocking(move || -> Result<_, String> {
                    let _ = log_run_usage_sync(
                        &bdir_c,
                        &book_id_c,
                        Some(ch),
                        "cruise_draft",
                        &usage_c,
                        "ok",
                    );
                    save_chapter_draft_sync(&bdir_c, ch, None, &content_c, None, None, None)
                        .map_err(|e| e.to_string())?;
                    let canon = load_canon_sync(&bdir_c).unwrap_or_default();
                    let events = read_events_sync(&bdir_c.join("events.jsonl")).unwrap_or_default();
                    let chapters = open_db_sync(&db_path_for(&bdir_c))
                        .and_then(|c| list_chapters_sync(&c))
                        .unwrap_or_default();
                    let bp = load_blueprint_sync(&bdir_c, ch).ok().flatten();
                    let world_time = bp.as_ref().map(|b| b.world_time).unwrap_or(ch as f64);
                    let report = run_all_solvers(&SolverInput {
                        book_cfg: &book_cfg_c,
                        canon: &canon,
                        existing_events: &events,
                        existing_chapters: &chapters,
                        chapter_index: ch,
                        world_time,
                        blueprint: bp.as_ref(),
                        draft_text: &content_c,
                        proposed_events: &[],
                        ack_advisory_codes: &[],
                        enforce_word_count: true,
                    });
                    Ok((report, world_time))
                })
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r);

                let (report, world_time) = match eval_res {
                    Ok(v) => v,
                    Err(e) => {
                        self.set_paused(&book_id, format!("Save/solver failed: {e}")).await;
                        return;
                    }
                };

                if report.passed_blocking {
                    chapter_passed = true;
                    if auto_finalize {
                        // Drop draft lock while calling LLM extractor, then re-acquire lock for atomic commit
                        drop(_guard);
                        if let Ok((_, proposed, solver_rep, _)) =
                            run_extract_events(&data_dir, &config, &llm, &book_id, ch).await
                        {
                            if solver_rep.passed_blocking {
                                let commit_lock = locks.lock_for(&book_id).await;
                                let _commit_guard = commit_lock.lock().await;
                                let bdir_f = bdir.clone();
                                let content_f = resp.content.clone();
                                let mut to_commit = proposed;
                                if !to_commit.iter().any(|e| e.event_type == EventType::ChapterSummary) {
                                    to_commit.push(WorldEvent::new(
                                        EventType::ChapterSummary,
                                        ch,
                                        world_time,
                                        format!("Auto Cruise finalized ch{:03}", ch),
                                        serde_json::json!({ "status": ChapterStatus::Finalized.as_str() }),
                                    ));
                                }
                                let _ = tokio::task::spawn_blocking(move || {
                                    let _ = append_events_sync(&bdir_f.join("events.jsonl"), &to_commit);
                                    if let Ok(mut conn) = open_db_sync(&db_path_for(&bdir_f)) {
                                        let _ = project_events_sync(&mut conn, &to_commit);
                                        if let Ok(Some(mut meta)) =
                                            crate::storage::sqlite::get_chapter_meta_sync(&conn, ch)
                                        {
                                            meta.status = ChapterStatus::Finalized;
                                            meta.updated_at = chrono::Utc::now().to_rfc3339();
                                            if let Ok(bytes) = serde_json::to_vec_pretty(&meta) {
                                                let _ = crate::storage::atomic_write_sync(
                                                    &crate::storage::book_fs::chapter_meta_path(&bdir_f, ch),
                                                    &bytes,
                                                );
                                            }
                                            let _ = crate::storage::sqlite::upsert_chapter_sync(
                                                &mut conn,
                                                &meta,
                                                &content_f,
                                            );
                                        }
                                    }
                                })
                                .await;
                            }
                        }
                    }
                    self.push_log(
                        &book_id,
                        ch,
                        "ok",
                        format!("Chapter {:03} passed all Blocking solvers on attempt {}", ch, attempt),
                    )
                    .await;
                    break;
                } else {
                    self.push_log(
                        &book_id,
                        ch,
                        "warn",
                        format!(
                            "Chapter {:03} attempt {} failed {} blocking check(s)",
                            ch,
                            attempt,
                            report.blocking.len()
                        ),
                    )
                    .await;
                }
            }

            if !chapter_passed {
                self.set_paused(
                    &book_id,
                    format!(
                        "Blocking solver errors persisted on ch{:03} after {} retries — awaiting human review",
                        ch, max_retries
                    ),
                )
                .await;
                return;
            }
        }

        let mut map = self.states.write().await;
        if let Some(st) = map.get_mut(&book_id) {
            st.status = "completed".to_string();
            st.pause_reason = None;
            st.logs.push(CruiseLogEntry {
                timestamp: chrono::Utc::now().to_rfc3339(),
                chapter_index: end_chapter,
                level: "ok".to_string(),
                message: "Auto Cruise range completed cleanly.".to_string(),
            });
        }
    }

    async fn push_log(&self, book_id: &str, ch: u32, level: &str, msg: String) {
        let mut map = self.states.write().await;
        if let Some(st) = map.get_mut(book_id) {
            st.current_chapter = ch;
            st.logs.push(CruiseLogEntry {
                timestamp: chrono::Utc::now().to_rfc3339(),
                chapter_index: ch,
                level: level.to_string(),
                message: msg,
            });
        }
    }

    async fn set_paused(&self, book_id: &str, reason: String) {
        let mut map = self.states.write().await;
        if let Some(st) = map.get_mut(book_id) {
            st.status = "paused".to_string();
            st.pause_reason = Some(reason.clone());
            st.logs.push(CruiseLogEntry {
                timestamp: chrono::Utc::now().to_rfc3339(),
                chapter_index: st.current_chapter,
                level: "error".to_string(),
                message: reason,
            });
        }
    }

    async fn add_tokens(&self, book_id: &str, tokens: u64) {
        let mut map = self.states.write().await;
        if let Some(st) = map.get_mut(book_id) {
            st.tokens_used += tokens;
        }
    }
}
