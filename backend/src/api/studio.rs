use crate::error::{AppError, AppResult};
use crate::llm::{LlmRequest, StreamDelta};
use crate::models::book::{ChapterMeta, ChapterStatus};
use crate::models::event::{EventType, WorldEvent};
use crate::models::plan::SceneBlueprint;
use crate::models::review::{
    DiagnosticIssue, DiffHunk, ImpactReport, InlineAnnotation, ReviewReport, RunRecord, Severity,
    UsageMetrics,
};
use crate::pipeline::context_pack::{build_context_pack_sync, ContextPack};
use crate::pipeline::cruise::CruiseState;
use crate::pipeline::tasks::{
    ChapterTaskState, ChapterWorkspaceState, TaskBeginResult, TASK_KIND_DRAFT, TASK_KIND_FINALIZE,
    TASK_KIND_FORECAST, TASK_KIND_POLISH,
};
use crate::pipeline::workflows::{
    chapter_session_id, run_adversarial_cut, run_annotate_revise, run_branch_forecast,
    run_extract_events, run_sepia_critic,
};
use crate::storage::{
    atomic_write_sync,
    book_fs::{
        book_dir, chapter_meta_path, chapter_tokens_used_sync, infer_default_world_time_sync,
        list_runs_for_book_sync, load_blueprint_sync, load_book_config_sync, load_canon_sync,
        load_latest_valid_branches_sync, log_run_usage_sync, read_chapter_content_sync,
        save_chapter_draft_sync,
    },
    count_words,
    events::{append_events_sync, read_events_sync},
    sha256_hex,
    sqlite::{
        db_path_for, get_chapter_meta_sync, list_chapters_sync, open_db_sync, project_events_sync,
        upsert_chapter_sync,
    },
};
use crate::world::replay::analyze_chapter_impact;
use crate::world::solver::{run_all_solvers, SolverInput};
use crate::AppState;
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::sse::{Event as SseEvent, KeepAlive, Sse},
    Json,
};
use futures_util::Stream;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::convert::Infallible;
use utoipa::ToSchema;

#[derive(Debug, Serialize, ToSchema)]
pub struct ChaptersListResponse {
    pub chapters: Vec<ChapterMeta>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ChapterDetailResponse {
    pub meta: ChapterMeta,
    pub content: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blueprint: Option<SceneBlueprint>,
    pub runs: Vec<RunRecord>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SaveChapterRequest {
    #[serde(default)]
    pub title: Option<String>,
    pub content: String,
    #[serde(default)]
    pub world_time: Option<f64>,
    #[serde(default)]
    pub pov: Option<String>,
    #[serde(default)]
    pub strand: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ReopenChapterRequest {
    #[serde(default)]
    pub acknowledge_impact: bool,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ReopenChapterResponse {
    pub reopened: bool,
    pub impact: ImpactReport,
}

#[derive(Debug, Deserialize)]
pub struct ContextPackQuery {
    #[serde(default)]
    pub exclude_recalls: Option<String>,
    #[serde(default)]
    pub exclude_refs: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct DraftChapterRequest {
    #[serde(default)]
    pub exclude_recalls: Vec<String>,
    #[serde(default)]
    pub exclude_refs: Vec<String>,
    #[serde(default)]
    pub steering_note: Option<String>,
    #[serde(default)]
    pub role: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ReviewChapterRequest {
    #[serde(default)]
    pub run_llm_critic: bool,
    #[serde(default)]
    pub run_reader_sim: bool,
    #[serde(default)]
    pub ack_advisory_codes: Vec<String>,
    #[serde(default)]
    pub proposed_events: Vec<WorldEvent>,
    #[serde(default = "default_true")]
    pub enforce_word_count: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CutDiffRequest {
    #[serde(default = "default_cut_words")]
    pub target_cut_words: u32,
}

fn default_cut_words() -> u32 {
    400
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CutDiffResponse {
    pub run_id: String,
    pub original: String,
    pub revised: String,
    pub hunks: Vec<DiffHunk>,
    pub total_words_cut: usize,
    pub usage: UsageMetrics,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct AnnotateReviseRequest {
    pub annotations: Vec<InlineAnnotation>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AnnotateReviseResponse {
    pub run_id: String,
    pub original: String,
    pub revised: String,
    pub hunks: Vec<DiffHunk>,
    pub usage: UsageMetrics,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ExtractEventsResponse {
    pub run_id: String,
    pub proposed_events: Vec<WorldEvent>,
    pub solver_check: ReviewReport,
    pub usage: UsageMetrics,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CommitChapterRequest {
    #[serde(default)]
    pub events: Vec<WorldEvent>,
    #[serde(default = "default_true")]
    pub finalize: bool,
    #[serde(default)]
    pub ack_advisory_codes: Vec<String>,
    #[serde(default)]
    pub summary: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CommitChapterResponse {
    pub committed: bool,
    pub chapter_status: ChapterStatus,
    pub committed_events_count: usize,
    pub sha256: String,
}

#[derive(Debug, Deserialize, Default, ToSchema)]
pub struct QuickFinalizeRequest {
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub ack_advisory: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct QuickFinalizeResponse {
    pub finalized: bool,
    pub chapter_index: u32,
    pub status: ChapterStatus,
    pub sha256: String,
    pub events_committed: usize,
    pub blocking_issues: Vec<DiagnosticIssue>,
    pub advisory_issues: Vec<DiagnosticIssue>,
    pub summary: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage: Option<UsageMetrics>,
}

#[derive(Debug, Deserialize, Default, ToSchema)]
pub struct StartForecastTaskRequest {
    #[serde(default)]
    pub num_options: Option<usize>,
    #[serde(default)]
    pub prompt_hint: Option<String>,
}

#[derive(Debug, Deserialize, Default, ToSchema)]
pub struct StartDraftTaskRequest {
    #[serde(default)]
    pub steering_note: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct StartPolishTaskRequest {
    /// "cut" | "annotate"
    pub mode: String,
    #[serde(default)]
    pub target_cut_words: Option<u32>,
    #[serde(default)]
    pub annotations: Option<Vec<InlineAnnotation>>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DismissTaskResponse {
    pub dismissed: bool,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CruiseStartRequest {
    pub start_chapter: u32,
    pub end_chapter: u32,
    #[serde(default)]
    pub max_tokens_per_chapter: Option<u64>,
    #[serde(default)]
    pub auto_finalize: bool,
    #[serde(default = "default_retries")]
    pub max_retries: u32,
}

fn default_retries() -> u32 {
    2
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CruiseSteerRequest {
    pub instruction: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CruiseSteerResponse {
    pub accepted: bool,
    pub impact_note: String,
    pub state: CruiseState,
}

#[utoipa::path(
    get,
    path = "/api/v1/books/{id}/chapters",
    params(("id" = String, Path)),
    responses((status = 200, body = ChaptersListResponse)),
    tag = "Studio"
)]
pub async fn list_chapters(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> AppResult<Json<ChaptersListResponse>> {
    let data_dir = state.data_dir.clone();
    let chapters = tokio::task::spawn_blocking(move || -> AppResult<Vec<ChapterMeta>> {
        let dir = book_dir(&data_dir, &id)?;
        let conn = open_db_sync(&db_path_for(&dir))?;
        list_chapters_sync(&conn)
    })
    .await??;
    Ok(Json(ChaptersListResponse { chapters }))
}

#[utoipa::path(
    get,
    path = "/api/v1/books/{id}/chapters/{n}",
    params(("id" = String, Path), ("n" = u32, Path)),
    responses((status = 200, body = ChapterDetailResponse)),
    tag = "Studio"
)]
pub async fn get_chapter(
    State(state): State<AppState>,
    Path((id, n)): Path<(String, u32)>,
) -> AppResult<Json<ChapterDetailResponse>> {
    let data_dir = state.data_dir.clone();
    let out = tokio::task::spawn_blocking(move || -> AppResult<ChapterDetailResponse> {
        let dir = book_dir(&data_dir, &id)?;
        let content = read_chapter_content_sync(&dir, n)?;
        let conn = open_db_sync(&db_path_for(&dir))?;
        let meta = get_chapter_meta_sync(&conn, n)?.unwrap_or_else(|| ChapterMeta {
            chapter_index: n,
            title: format!("第{}章", n),
            status: ChapterStatus::Draft,
            world_time: infer_default_world_time_sync(&dir, n),
            pov: String::new(),
            strand: String::new(),
            word_count: count_words(&content),
            sha256: sha256_hex(content.as_bytes()),
            updated_at: chrono::Utc::now().to_rfc3339(),
            published_platform: None,
            published_at: None,
        });
        let blueprint = load_blueprint_sync(&dir, n)?;
        let runs = list_runs_for_book_sync(&dir, Some(n))?;
        Ok(ChapterDetailResponse {
            meta,
            content,
            blueprint,
            runs,
        })
    })
    .await??;
    Ok(Json(out))
}

#[utoipa::path(
    put,
    path = "/api/v1/books/{id}/chapters/{n}",
    params(("id" = String, Path), ("n" = u32, Path)),
    request_body = SaveChapterRequest,
    responses((status = 200, body = ChapterMeta)),
    tag = "Studio"
)]
pub async fn put_chapter(
    State(state): State<AppState>,
    Path((id, n)): Path<(String, u32)>,
    Json(req): Json<SaveChapterRequest>,
) -> AppResult<Json<ChapterMeta>> {
    let lock = state.locks.lock_for(&id).await;
    let _guard = lock.lock().await;
    let data_dir = state.data_dir.clone();
    let meta = tokio::task::spawn_blocking(move || -> AppResult<ChapterMeta> {
        let dir = book_dir(&data_dir, &id)?;
        save_chapter_draft_sync(
            &dir,
            n,
            req.title,
            &req.content,
            req.world_time,
            req.pov,
            req.strand,
        )
    })
    .await??;
    Ok(Json(meta))
}

#[utoipa::path(
    post,
    path = "/api/v1/books/{id}/chapters/{n}/reopen",
    params(("id" = String, Path), ("n" = u32, Path)),
    request_body = ReopenChapterRequest,
    responses((status = 200, body = ReopenChapterResponse)),
    tag = "Studio"
)]
pub async fn reopen_chapter(
    State(state): State<AppState>,
    Path((id, n)): Path<(String, u32)>,
    Json(req): Json<ReopenChapterRequest>,
) -> AppResult<Json<ReopenChapterResponse>> {
    let lock = state.locks.lock_for(&id).await;
    let _guard = lock.lock().await;
    let data_dir = state.data_dir.clone();

    let out = tokio::task::spawn_blocking(move || -> AppResult<ReopenChapterResponse> {
        let dir = book_dir(&data_dir, &id)?;
        let mut conn = open_db_sync(&db_path_for(&dir))?;
        let existing = get_chapter_meta_sync(&conn, n)?
            .ok_or_else(|| AppError::NotFound(format!("Chapter {} not found", n)))?;
        if existing.status == ChapterStatus::PublishedFrozen {
            return Err(AppError::conflict(
                "CHAPTER_PUBLISHED_FROZEN",
                format!(
                    "Chapter {} is published_frozen and cannot be reopened",
                    n
                ),
            ));
        }

        let events = read_events_sync(&dir.join("events.jsonl"))?;
        let impact = analyze_chapter_impact(&events, n);

        if !impact.affected_chapters.is_empty() && !req.acknowledge_impact {
            return Err(AppError::unprocessable(
                "IMPACT_ACK_REQUIRED",
                format!(
                    "Reopening chapter {} affects {} downstream chapter(s); pass acknowledge_impact=true to proceed",
                    n,
                    impact.affected_chapters.len()
                ),
                Some(serde_json::to_value(&impact)?),
            ));
        }

        let content = read_chapter_content_sync(&dir, n)?;
        let mut updated = existing;
        updated.status = ChapterStatus::Draft;
        updated.updated_at = chrono::Utc::now().to_rfc3339();

        // Append durable reopen event to events.jsonl so deleting & rebuilding state.db preserves Draft status!
        let reopen_ev = WorldEvent::new(
            EventType::ChapterSummary,
            n,
            updated.world_time,
            format!("Reopened chapter {:03} to draft for revision", n),
            serde_json::json!({
                "title": updated.title,
                "pov": updated.pov,
                "strand": updated.strand,
                "status": ChapterStatus::Draft.as_str(),
                "reopened": true,
            }),
        );
        append_events_sync(&dir.join("events.jsonl"), std::slice::from_ref(&reopen_ev))?;
        atomic_write_sync(&chapter_meta_path(&dir, n), &serde_json::to_vec_pretty(&updated)?)?;
        upsert_chapter_sync(&mut conn, &updated, &content)?;
        project_events_sync(&mut conn, std::slice::from_ref(&reopen_ev))?;

        Ok(ReopenChapterResponse {
            reopened: true,
            impact,
        })
    })
    .await??;

    Ok(Json(out))
}

#[utoipa::path(
    get,
    path = "/api/v1/books/{id}/chapters/{n}/context-pack",
    params(
        ("id" = String, Path),
        ("n" = u32, Path),
        ("exclude_recalls" = Option<String>, Query),
        ("exclude_refs" = Option<String>, Query)
    ),
    responses((status = 200, body = ContextPack)),
    tag = "Studio"
)]
pub async fn get_context_pack(
    State(state): State<AppState>,
    Path((id, n)): Path<(String, u32)>,
    Query(q): Query<ContextPackQuery>,
) -> AppResult<Json<ContextPack>> {
    let data_dir = state.data_dir.clone();
    let snap = state.config.snapshot();
    let excl_recalls: HashSet<String> = q
        .exclude_recalls
        .unwrap_or_default()
        .split(',')
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.trim().to_string())
        .collect();
    let excl_refs: HashSet<String> = q
        .exclude_refs
        .unwrap_or_default()
        .split(',')
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.trim().to_string())
        .collect();

    let pack = tokio::task::spawn_blocking(move || -> AppResult<ContextPack> {
        let dir = book_dir(&data_dir, &id)?;
        build_context_pack_sync(&data_dir, &dir, &snap, n, &excl_recalls, &excl_refs, None)
    })
    .await??;

    Ok(Json(pack))
}

#[utoipa::path(
    post,
    path = "/api/v1/books/{id}/chapters/{n}/draft",
    params(("id" = String, Path), ("n" = u32, Path)),
    request_body = DraftChapterRequest,
    responses((status = 200, description = "SSE stream of drafted chapter tokens")),
    tag = "Studio"
)]
pub async fn draft_chapter_sse(
    State(state): State<AppState>,
    Path((id, n)): Path<(String, u32)>,
    Json(req): Json<DraftChapterRequest>,
) -> AppResult<Sse<impl Stream<Item = Result<SseEvent, Infallible>>>> {
    let data_dir = state.data_dir.clone();
    let snap = state.config.snapshot();
    let excl_recalls: HashSet<String> = req.exclude_recalls.into_iter().collect();
    let excl_refs: HashSet<String> = req.exclude_refs.into_iter().collect();
    let steering = req.steering_note.clone();
    let id_c = id.clone();

    let (bdir, pack, book_cfg, used_tokens) =
        tokio::task::spawn_blocking(move || -> AppResult<_> {
            let dir = book_dir(&data_dir, &id_c)?;
            let conn = open_db_sync(&db_path_for(&dir))?;
            if let Some(meta) = get_chapter_meta_sync(&conn, n)? {
                if meta.status == ChapterStatus::PublishedFrozen {
                    return Err(AppError::conflict(
                        "CHAPTER_PUBLISHED_FROZEN",
                        format!("Chapter {} is published_frozen and cannot be drafted over", n),
                    ));
                }
                if meta.status == ChapterStatus::Finalized {
                    return Err(AppError::conflict(
                        "CHAPTER_FINALIZED_REOPEN_REQUIRED",
                        format!("Chapter {} is finalized; reopen with impact analysis before drafting", n),
                    ));
                }
            }
            let cfg = load_book_config_sync(&dir)?;
            let used = chapter_tokens_used_sync(&dir, n);
            let pack = build_context_pack_sync(
                &data_dir,
                &dir,
                &snap,
                n,
                &excl_recalls,
                &excl_refs,
                steering.as_deref(),
            )?;
            Ok((dir, pack, cfg, used))
        })
        .await??;

    let (prefix, suffix) = pack.render_prompts();
    let role = req.role.unwrap_or_else(|| "writer".to_string());
    let mut rx = state
        .llm
        .stream_complete(LlmRequest {
            role,
            immutable_system_prefix: prefix,
            dynamic_user_prompt: suffix,
            logical_session_id: chapter_session_id(&id, n),
            temperature_override: None,
            reasoning_effort_override: None,
            max_tokens_override: None,
            chapter_tokens_so_far: used_tokens,
            book_max_tokens_per_chapter: book_cfg.max_tokens_per_chapter,
        })
        .await?;

    let locks = state.locks.clone();
    let prefix_hash = pack.prefix_hash.clone();
    let est_hit = pack.estimated_cache_hit_pct;

    let stream = async_stream::stream! {
        let meta_payload = serde_json::json!({
            "book_id": id,
            "chapter_index": n,
            "prefix_hash": prefix_hash,
            "estimated_cache_hit_pct": est_hit
        });
        yield Ok(SseEvent::default().event("meta").data(meta_payload.to_string()));

        let mut acc = String::new();
        while let Some(delta) = rx.recv().await {
            match delta {
                StreamDelta::Token(t) => {
                    acc.push_str(&t);
                    let data = serde_json::json!({ "text": t }).to_string();
                    yield Ok(SseEvent::default().event("token").data(data));
                }
                StreamDelta::Reasoning(_) => {
                    // Reasoning content is cleanly separated from prose output!
                }
                StreamDelta::Done(resp) => {
                    let final_text = if resp.content.is_empty() { acc.clone() } else { resp.content };
                    let words = count_words(&final_text);
                    let lock = locks.lock_for(&id).await;
                    let _guard = lock.lock().await;
                    let bdir_s = bdir.clone();
                    let id_s = id.clone();
                    let text_s = final_text.clone();
                    let usage_s = resp.usage.clone();

                    let run_id = tokio::task::spawn_blocking(move || -> String {
                        let _ = save_chapter_draft_sync(&bdir_s, n, None, &text_s, None, None, None);
                        log_run_usage_sync(&bdir_s, &id_s, Some(n), "draft_sse", &usage_s, "ok")
                            .map(|r| r.run_id)
                            .unwrap_or_default()
                    })
                    .await
                    .unwrap_or_default();

                    let done_payload = serde_json::json!({
                        "content": final_text,
                        "word_count": words,
                        "usage": resp.usage,
                        "run_id": run_id
                    });
                    yield Ok(SseEvent::default().event("done").data(done_payload.to_string()));
                }
                StreamDelta::Error(msg) => {
                    // Crash-safe partial draft persistence so interrupted drafts are never lost!
                    if !acc.trim().is_empty() {
                        let lock = locks.lock_for(&id).await;
                        let _guard = lock.lock().await;
                        let bdir_s = bdir.clone();
                        let partial = acc.clone();
                        let _ = tokio::task::spawn_blocking(move || {
                            save_chapter_draft_sync(&bdir_s, n, None, &partial, None, None, None)
                        })
                        .await;
                    }
                    let err_payload = serde_json::json!({ "message": msg }).to_string();
                    yield Ok(SseEvent::default().event("error").data(err_payload));
                }
            }
        }
    };

    Ok(Sse::new(stream).keep_alive(KeepAlive::default()))
}

#[utoipa::path(
    post,
    path = "/api/v1/books/{id}/chapters/{n}/review",
    params(("id" = String, Path), ("n" = u32, Path)),
    request_body = ReviewChapterRequest,
    responses((status = 200, body = ReviewReport)),
    tag = "Studio"
)]
pub async fn review_chapter(
    State(state): State<AppState>,
    Path((id, n)): Path<(String, u32)>,
    Json(req): Json<ReviewChapterRequest>,
) -> AppResult<Json<ReviewReport>> {
    let data_dir = state.data_dir.clone();
    let id_c = id.clone();
    let ack_c = req.ack_advisory_codes.clone();
    let prop_c = req.proposed_events.clone();
    let enforce_wc = req.enforce_word_count;

    let (mut report, draft_text) =
        tokio::task::spawn_blocking(move || -> AppResult<(ReviewReport, String)> {
            let dir = book_dir(&data_dir, &id_c)?;
            let book_cfg = load_book_config_sync(&dir)?;
            let canon = load_canon_sync(&dir)?;
            let events = read_events_sync(&dir.join("events.jsonl"))?;
            let conn = open_db_sync(&db_path_for(&dir))?;
            let chapters = list_chapters_sync(&conn)?;
            let bp = load_blueprint_sync(&dir, n)?;
            let draft = read_chapter_content_sync(&dir, n)?;
            let world_time = bp
                .as_ref()
                .map(|b| b.world_time)
                .or_else(|| chapters.iter().find(|c| c.chapter_index == n).map(|c| c.world_time))
                .unwrap_or_else(|| infer_default_world_time_sync(&dir, n));

            let rep = run_all_solvers(&SolverInput {
                book_cfg: &book_cfg,
                canon: &canon,
                existing_events: &events,
                existing_chapters: &chapters,
                chapter_index: n,
                world_time,
                blueprint: bp.as_ref(),
                draft_text: &draft,
                proposed_events: &prop_c,
                ack_advisory_codes: &ack_c,
                enforce_word_count: enforce_wc,
            });
            Ok((rep, draft))
        })
        .await??;

    if req.run_llm_critic && !draft_text.trim().is_empty() {
        let (passes, reactions, usage) = run_sepia_critic(
            &state.data_dir,
            &state.config,
            &state.llm,
            &id,
            n,
            &draft_text,
            req.run_reader_sim,
        )
        .await?;
        report.sepia_passes = Some(passes);
        report.reader_reactions = reactions;
        report.usage = Some(usage);
    }

    Ok(Json(report))
}

#[utoipa::path(
    post,
    path = "/api/v1/books/{id}/chapters/{n}/cut-diff",
    params(("id" = String, Path), ("n" = u32, Path)),
    request_body = CutDiffRequest,
    responses((status = 200, body = CutDiffResponse)),
    tag = "Studio"
)]
pub async fn cut_diff_chapter(
    State(state): State<AppState>,
    Path((id, n)): Path<(String, u32)>,
    Json(req): Json<CutDiffRequest>,
) -> AppResult<Json<CutDiffResponse>> {
    let (run_id, original, revised, hunks, total_words_cut, usage) = run_adversarial_cut(
        &state.data_dir,
        &state.config,
        &state.llm,
        &id,
        n,
        req.target_cut_words,
    )
    .await?;
    Ok(Json(CutDiffResponse {
        run_id,
        original,
        revised,
        hunks,
        total_words_cut,
        usage,
    }))
}

#[utoipa::path(
    post,
    path = "/api/v1/books/{id}/chapters/{n}/annotate-revise",
    params(("id" = String, Path), ("n" = u32, Path)),
    request_body = AnnotateReviseRequest,
    responses((status = 200, body = AnnotateReviseResponse)),
    tag = "Studio"
)]
pub async fn annotate_revise_chapter(
    State(state): State<AppState>,
    Path((id, n)): Path<(String, u32)>,
    Json(req): Json<AnnotateReviseRequest>,
) -> AppResult<Json<AnnotateReviseResponse>> {
    let (run_id, original, revised, hunks, usage) = run_annotate_revise(
        &state.data_dir,
        &state.config,
        &state.llm,
        &id,
        n,
        &req.annotations,
    )
    .await?;
    Ok(Json(AnnotateReviseResponse {
        run_id,
        original,
        revised,
        hunks,
        usage,
    }))
}

#[utoipa::path(
    post,
    path = "/api/v1/books/{id}/chapters/{n}/extract-events",
    params(("id" = String, Path), ("n" = u32, Path)),
    responses((status = 200, body = ExtractEventsResponse)),
    tag = "Studio"
)]
pub async fn extract_events_chapter(
    State(state): State<AppState>,
    Path((id, n)): Path<(String, u32)>,
) -> AppResult<Json<ExtractEventsResponse>> {
    let (run_id, proposed_events, solver_check, usage) =
        run_extract_events(&state.data_dir, &state.config, &state.llm, &id, n).await?;
    Ok(Json(ExtractEventsResponse {
        run_id,
        proposed_events,
        solver_check,
        usage,
    }))
}

#[utoipa::path(
    post,
    path = "/api/v1/books/{id}/chapters/{n}/commit",
    params(("id" = String, Path), ("n" = u32, Path)),
    request_body = CommitChapterRequest,
    responses((status = 200, body = CommitChapterResponse)),
    tag = "Studio"
)]
pub async fn commit_chapter(
    State(state): State<AppState>,
    Path((id, n)): Path<(String, u32)>,
    Json(req): Json<CommitChapterRequest>,
) -> AppResult<Json<CommitChapterResponse>> {
    let lock = state.locks.lock_for(&id).await;
    let _guard = lock.lock().await;
    let data_dir = state.data_dir.clone();

    let out = tokio::task::spawn_blocking(move || -> AppResult<CommitChapterResponse> {
        let dir = book_dir(&data_dir, &id)?;
        let mut conn = open_db_sync(&db_path_for(&dir))?;
        let existing_meta = get_chapter_meta_sync(&conn, n)?;
        if let Some(ref em) = existing_meta {
            if em.status == ChapterStatus::PublishedFrozen {
                return Err(AppError::conflict(
                    "CHAPTER_PUBLISHED_FROZEN",
                    format!("Chapter {} is published_frozen and cannot be committed", n),
                ));
            }
        }

        let book_cfg = load_book_config_sync(&dir)?;
        let canon = load_canon_sync(&dir)?;
        let existing_events = read_events_sync(&dir.join("events.jsonl"))?;
        let existing_chapters = list_chapters_sync(&conn)?;
        let bp = load_blueprint_sync(&dir, n)?;
        let draft = read_chapter_content_sync(&dir, n)?;
        let world_time = bp
            .as_ref()
            .map(|b| b.world_time)
            .or_else(|| existing_meta.as_ref().map(|m| m.world_time))
            .unwrap_or_else(|| infer_default_world_time_sync(&dir, n));

        // Enforce ALL 5 Deterministic World-Law Conservation Solvers before atomic commit!
        let report = run_all_solvers(&SolverInput {
            book_cfg: &book_cfg,
            canon: &canon,
            existing_events: &existing_events,
            existing_chapters: &existing_chapters,
            chapter_index: n,
            world_time,
            blueprint: bp.as_ref(),
            draft_text: &draft,
            proposed_events: &req.events,
            ack_advisory_codes: &req.ack_advisory_codes,
            enforce_word_count: false,
        });

        if !report.passed_blocking {
            return Err(AppError::unprocessable(
                "BLOCKING_SOLVER_VIOLATION",
                format!(
                    "Commit rejected: {} blocking World-Law conservation violation(s) remain",
                    report.blocking.len()
                ),
                Some(serde_json::to_value(&report)?),
            ));
        }

        let mut events_to_write = req.events;
        for ev in &mut events_to_write {
            ev.chapter_index = n;
            if ev.id.is_empty() {
                ev.id = uuid::Uuid::new_v4().to_string();
            }
            if ev.created_at.is_empty() {
                ev.created_at = chrono::Utc::now().to_rfc3339();
            }
        }

        let new_status = if req.finalize {
            ChapterStatus::Finalized
        } else {
            ChapterStatus::Draft
        };

        let sha = sha256_hex(draft.as_bytes());
        let title = existing_meta
            .as_ref()
            .map(|m| m.title.clone())
            .or_else(|| bp.as_ref().map(|b| b.title.clone()))
            .unwrap_or_else(|| format!("第{}章", n));

        if req.finalize
            && !events_to_write
                .iter()
                .any(|e| e.event_type == EventType::ChapterSummary)
        {
            let summary_text = req
                .summary
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| draft.chars().take(180).collect());
            events_to_write.push(WorldEvent::new(
                EventType::ChapterSummary,
                n,
                world_time,
                summary_text,
                serde_json::json!({
                    "title": title,
                    "pov": bp.as_ref().map(|b| b.pov.clone()).unwrap_or_default(),
                    "strand": bp.as_ref().map(|b| b.strand.clone()).unwrap_or_default(),
                    "status": new_status.as_str(),
                    "sha256": sha,
                }),
            ));
        }

        append_events_sync(&dir.join("events.jsonl"), &events_to_write)?;

        let meta = ChapterMeta {
            chapter_index: n,
            title,
            status: new_status.clone(),
            world_time,
            pov: bp
                .as_ref()
                .map(|b| b.pov.clone())
                .or_else(|| existing_meta.as_ref().map(|m| m.pov.clone()))
                .unwrap_or_default(),
            strand: bp
                .as_ref()
                .map(|b| b.strand.clone())
                .or_else(|| existing_meta.as_ref().map(|m| m.strand.clone()))
                .unwrap_or_default(),
            word_count: count_words(&draft),
            sha256: sha.clone(),
            updated_at: chrono::Utc::now().to_rfc3339(),
            published_platform: None,
            published_at: None,
        };
        atomic_write_sync(&chapter_meta_path(&dir, n), &serde_json::to_vec_pretty(&meta)?)?;
        upsert_chapter_sync(&mut conn, &meta, &draft)?;
        project_events_sync(&mut conn, &events_to_write)?;

        Ok(CommitChapterResponse {
            committed: true,
            chapter_status: new_status,
            committed_events_count: events_to_write.len(),
            sha256: sha,
        })
    })
    .await??;

    Ok(Json(out))
}

#[utoipa::path(
    post,
    path = "/api/v1/books/{id}/chapters/{n}/quick-finalize",
    params(("id" = String, Path), ("n" = u32, Path)),
    request_body = QuickFinalizeRequest,
    responses((status = 200, body = QuickFinalizeResponse)),
    tag = "Studio"
)]
pub async fn quick_finalize_chapter(
    State(state): State<AppState>,
    Path((id, n)): Path<(String, u32)>,
    Json(req): Json<QuickFinalizeRequest>,
) -> AppResult<Json<QuickFinalizeResponse>> {
    let resp = execute_quick_finalize(&state, id, n, req, None).await?;
    Ok(Json(resp))
}

/// Core reusable `quick-finalize` implementation shared by the synchronous endpoint and background finalize task.
/// Honors optional `cancel_rx` across Phase 2 (LLM extraction) AND Phase 3 (under per-book lock before disk mutation).
pub async fn execute_quick_finalize(
    state: &AppState,
    id: String,
    n: u32,
    req: QuickFinalizeRequest,
    mut cancel_rx: Option<tokio::sync::watch::Receiver<bool>>,
) -> AppResult<QuickFinalizeResponse> {
    enum Phase1Outcome {
        EarlyReturn(QuickFinalizeResponse),
        Proceed {
            report: ReviewReport,
            draft: String,
            sha: String,
            world_time: f64,
            title: String,
            pov: String,
            strand: String,
        },
    }

    // Phase 1: Under per-book lock, verify guards, optionally save draft, and run L1 deterministic solvers
    let phase1 = {
        let lock = state.locks.lock_for(&id).await;
        let _guard = lock.lock().await;
        let data_dir = state.data_dir.clone();
        let id_c = id.clone();
        let req_content = req.content.clone();
        let req_title = req.title.clone();
        let ack_advisory = req.ack_advisory;

        tokio::task::spawn_blocking(move || -> AppResult<Phase1Outcome> {
            let dir = book_dir(&data_dir, &id_c)?;
            let conn = open_db_sync(&db_path_for(&dir))?;
            let existing_meta = get_chapter_meta_sync(&conn, n)?;

            if let Some(ref em) = existing_meta {
                if em.status == ChapterStatus::PublishedFrozen {
                    return Err(AppError::conflict(
                        "CHAPTER_PUBLISHED_FROZEN",
                        format!("Chapter {} is published_frozen and physically read-only", n),
                    ));
                }
                if em.status == ChapterStatus::Finalized {
                    if req_content.is_some() {
                        return Err(AppError::conflict(
                            "CHAPTER_FINALIZED_REOPEN_REQUIRED",
                            format!(
                                "Chapter {} is already finalized; reopen before editing its content",
                                n
                            ),
                        ));
                    }
                    // Idempotent no-op for repeated quick-finalize on an already-finalized chapter (zero duplicate events!)
                    return Ok(Phase1Outcome::EarlyReturn(QuickFinalizeResponse {
                        finalized: true,
                        chapter_index: n,
                        status: ChapterStatus::Finalized,
                        sha256: em.sha256.clone(),
                        events_committed: 0,
                        blocking_issues: vec![],
                        advisory_issues: vec![],
                        summary: format!("Chapter {} is already finalized", n),
                        usage: None,
                    }));
                }
            }

            if let Some(ref content_text) = req_content {
                save_chapter_draft_sync(&dir, n, req_title.clone(), content_text, None, None, None)?;
            }

            let meta_now = get_chapter_meta_sync(&conn, n)?;
            let draft = read_chapter_content_sync(&dir, n)?;
            let sha = sha256_hex(draft.as_bytes());
            let cur_status = meta_now
                .as_ref()
                .map(|m| m.status.clone())
                .unwrap_or(ChapterStatus::Draft);

            // Reject empty / whitespace-only drafts before calling LLM or finalizing
            if draft.trim().is_empty() {
                return Ok(Phase1Outcome::EarlyReturn(QuickFinalizeResponse {
                    finalized: false,
                    chapter_index: n,
                    status: cur_status,
                    sha256: sha,
                    events_committed: 0,
                    blocking_issues: vec![DiagnosticIssue {
                        code: "EMPTY_CHAPTER_DRAFT".to_string(),
                        solver: "chronology_and_format".to_string(),
                        severity: Severity::Blocking,
                        message: format!("Chapter {} draft is empty and cannot be finalized", n),
                        line: None,
                        excerpt: None,
                        suggestion: Some("Write or generate chapter prose before finalizing.".to_string()),
                        acknowledged: false,
                    }],
                    advisory_issues: vec![],
                    summary: String::new(),
                    usage: None,
                }));
            }

            let book_cfg = load_book_config_sync(&dir)?;
            let canon = load_canon_sync(&dir)?;
            let existing_events = read_events_sync(&dir.join("events.jsonl"))?;
            let existing_chapters = list_chapters_sync(&conn)?;
            let bp = load_blueprint_sync(&dir, n)?;
            let world_time = bp
                .as_ref()
                .map(|b| b.world_time)
                .or_else(|| meta_now.as_ref().map(|m| m.world_time))
                .unwrap_or_else(|| infer_default_world_time_sync(&dir, n));

            let mut report = run_all_solvers(&SolverInput {
                book_cfg: &book_cfg,
                canon: &canon,
                existing_events: &existing_events,
                existing_chapters: &existing_chapters,
                chapter_index: n,
                world_time,
                blueprint: bp.as_ref(),
                draft_text: &draft,
                proposed_events: &[],
                ack_advisory_codes: &[],
                enforce_word_count: false,
            });
            if ack_advisory {
                for adv in &mut report.advisory {
                    adv.acknowledged = true;
                }
            }

            if !report.passed_blocking {
                return Ok(Phase1Outcome::EarlyReturn(QuickFinalizeResponse {
                    finalized: false,
                    chapter_index: n,
                    status: cur_status,
                    sha256: sha,
                    events_committed: 0,
                    blocking_issues: report.blocking,
                    advisory_issues: report.advisory,
                    summary: String::new(),
                    usage: None,
                }));
            }

            let title = req_title
                .filter(|t| !t.trim().is_empty())
                .or_else(|| meta_now.as_ref().map(|m| m.title.clone()))
                .or_else(|| bp.as_ref().map(|b| b.title.clone()))
                .unwrap_or_else(|| format!("第{}章", n));
            let pov = bp
                .as_ref()
                .map(|b| b.pov.clone())
                .or_else(|| meta_now.as_ref().map(|m| m.pov.clone()))
                .unwrap_or_default();
            let strand = bp
                .as_ref()
                .map(|b| b.strand.clone())
                .or_else(|| meta_now.as_ref().map(|m| m.strand.clone()))
                .unwrap_or_default();

            Ok(Phase1Outcome::Proceed {
                report,
                draft,
                sha,
                world_time,
                title,
                pov,
                strand,
            })
        })
        .await??
    };

    let (report, draft, sha, world_time, title, pov, strand) = match phase1 {
        Phase1Outcome::EarlyReturn(early) => return Ok(early),
        Phase1Outcome::Proceed {
            report,
            draft,
            sha,
            world_time,
            title,
            pov,
            strand,
        } => (report, draft, sha, world_time, title, pov, strand),
    };

    // Check cancellation before starting Phase 2 LLM extraction
    if cancel_rx.as_ref().map(|r| *r.borrow()).unwrap_or(false) {
        return Err(AppError::conflict("TASK_CANCELLED", "定稿任务已取消"));
    }

    // Phase 2: Silently extract structured WorldEvents outside lock; abort immediately on cancel_rx
    let mut events_to_commit: Vec<WorldEvent> = Vec::new();
    let mut llm_usage: Option<UsageMetrics> = None;
    if !draft.trim().is_empty() {
        let extract_fut = run_extract_events(&state.data_dir, &state.config, &state.llm, &id, n);
        let extract_res = if let Some(ref mut rx) = cancel_rx {
            tokio::select! {
                _ = rx.changed() => {
                    return Err(AppError::conflict("TASK_CANCELLED", "定稿任务已取消"));
                }
                res = extract_fut => res,
            }
        } else {
            extract_fut.await
        };
        if let Ok((_, proposed, solver_rep, usage)) = extract_res {
            llm_usage = Some(usage);
            if solver_rep.passed_blocking && !proposed.is_empty() {
                events_to_commit = proposed;
            }
        }
    }

    // Phase 3: Re-acquire per-book lock, re-check cancellation + frozen/finalized/SHA guards (TOCTOU safe), and atomically commit + fsync
    let lock = state.locks.lock_for(&id).await;
    let _guard = lock.lock().await;
    if cancel_rx.as_ref().map(|r| *r.borrow()).unwrap_or(false) {
        return Err(AppError::conflict("TASK_CANCELLED", "定稿任务已取消"));
    }
    let data_dir = state.data_dir.clone();
    let id_c = id.clone();
    let advisory_issues = report.advisory;

    let resp = tokio::task::spawn_blocking(move || -> AppResult<QuickFinalizeResponse> {
        let dir = book_dir(&data_dir, &id_c)?;
        let mut conn = open_db_sync(&db_path_for(&dir))?;
        if let Some(em) = get_chapter_meta_sync(&conn, n)? {
            if em.status == ChapterStatus::PublishedFrozen {
                return Err(AppError::conflict(
                    "CHAPTER_PUBLISHED_FROZEN",
                    format!("Chapter {} became published_frozen concurrently", n),
                ));
            }
            if em.status == ChapterStatus::Finalized {
                // Concurrent double-click already finalized this chapter — return idempotently with 0 duplicate events!
                return Ok(QuickFinalizeResponse {
                    finalized: true,
                    chapter_index: n,
                    status: ChapterStatus::Finalized,
                    sha256: em.sha256,
                    events_committed: 0,
                    blocking_issues: vec![],
                    advisory_issues,
                    summary: format!("Chapter {} was finalized concurrently", n),
                    usage: llm_usage,
                });
            }
        }

        let current_draft = read_chapter_content_sync(&dir, n)?;
        let final_sha = sha256_hex(current_draft.as_bytes());
        if final_sha != sha {
            return Err(AppError::conflict(
                "CHAPTER_MODIFIED_CONCURRENTLY",
                format!(
                    "Chapter {} changed while finalizing; retry quick-finalize to validate latest text",
                    n
                ),
            ));
        }
        let now = chrono::Utc::now().to_rfc3339();

        for ev in &mut events_to_commit {
            ev.chapter_index = n;
            if ev.id.is_empty() {
                ev.id = uuid::Uuid::new_v4().to_string();
            }
            if ev.created_at.is_empty() {
                ev.created_at = now.clone();
            }
            if ev.event_type == EventType::ChapterSummary {
                if !ev.payload.is_object() {
                    ev.payload = serde_json::json!({});
                }
                if let Some(obj) = ev.payload.as_object_mut() {
                    obj.insert(
                        "status".to_string(),
                        serde_json::json!(ChapterStatus::Finalized.as_str()),
                    );
                    obj.insert("sha256".to_string(), serde_json::json!(final_sha));
                    if !title.is_empty() {
                        obj.insert("title".to_string(), serde_json::json!(title));
                    }
                }
            }
        }

        let summary_text = if let Some(sum_ev) = events_to_commit
            .iter()
            .find(|e| e.event_type == EventType::ChapterSummary)
        {
            sum_ev.summary.clone()
        } else {
            let excerpt: String = current_draft
                .lines()
                .filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'))
                .collect::<Vec<_>>()
                .join(" ")
                .chars()
                .take(180)
                .collect();
            let fallback_summary = if excerpt.is_empty() {
                format!("第{}章 {}", n, title)
            } else {
                excerpt
            };
            events_to_commit.push(WorldEvent::new(
                EventType::ChapterSummary,
                n,
                world_time,
                fallback_summary.clone(),
                serde_json::json!({
                    "title": title,
                    "pov": pov,
                    "strand": strand,
                    "status": ChapterStatus::Finalized.as_str(),
                    "sha256": final_sha,
                }),
            ));
            fallback_summary
        };

        append_events_sync(&dir.join("events.jsonl"), &events_to_commit)?;

        let meta = ChapterMeta {
            chapter_index: n,
            title,
            status: ChapterStatus::Finalized,
            world_time,
            pov,
            strand,
            word_count: count_words(&current_draft),
            sha256: final_sha.clone(),
            updated_at: now,
            published_platform: None,
            published_at: None,
        };
        atomic_write_sync(
            &chapter_meta_path(&dir, n),
            &serde_json::to_vec_pretty(&meta)?,
        )?;
        upsert_chapter_sync(&mut conn, &meta, &current_draft)?;
        project_events_sync(&mut conn, &events_to_commit)?;

        Ok(QuickFinalizeResponse {
            finalized: true,
            chapter_index: n,
            status: ChapterStatus::Finalized,
            sha256: final_sha,
            events_committed: events_to_commit.len(),
            blocking_issues: vec![],
            advisory_issues,
            summary: summary_text,
            usage: llm_usage,
        })
    })
    .await??;

    Ok(resp)
}

#[utoipa::path(
    get,
    path = "/api/v1/books/{id}/chapters/{n}/workspace-state",
    params(("id" = String, Path), ("n" = u32, Path)),
    responses((status = 200, body = ChapterWorkspaceState)),
    tag = "Studio"
)]
pub async fn get_chapter_workspace_state(
    State(state): State<AppState>,
    Path((id, n)): Path<(String, u32)>,
) -> AppResult<Json<ChapterWorkspaceState>> {
    let data_dir = state.data_dir.clone();
    let id_c = id.clone();
    let latest_branches = tokio::task::spawn_blocking(move || -> AppResult<_> {
        let dir = book_dir(&data_dir, &id_c)?;
        if !dir.exists() {
            return Err(AppError::NotFound(format!("Book '{id_c}' not found")));
        }
        load_latest_valid_branches_sync(&dir, n)
    })
    .await??;

    let tasks = state.tasks.list_for_chapter(&id, n).await;
    Ok(Json(ChapterWorkspaceState {
        book_id: id,
        chapter_index: n,
        tasks,
        latest_branches,
    }))
}

#[utoipa::path(
    post,
    path = "/api/v1/books/{id}/chapters/{n}/tasks/forecast",
    params(("id" = String, Path), ("n" = u32, Path)),
    request_body = StartForecastTaskRequest,
    responses((status = 202, body = ChapterTaskState)),
    tag = "Studio"
)]
pub async fn start_forecast_task(
    State(state): State<AppState>,
    Path((id, n)): Path<(String, u32)>,
    Json(req): Json<StartForecastTaskRequest>,
) -> AppResult<(StatusCode, Json<ChapterTaskState>)> {
    let data_dir = state.data_dir.clone();
    let id_check = id.clone();
    tokio::task::spawn_blocking(move || -> AppResult<()> {
        let dir = book_dir(&data_dir, &id_check)?;
        if !dir.exists() {
            return Err(AppError::NotFound(format!("Book '{id_check}' not found")));
        }
        Ok(())
    })
    .await??;

    let begin = state
        .tasks
        .try_begin(&id, n, TASK_KIND_FORECAST, "正在构思 3 个剧情走向…")
        .await?;

    let (task_state, mut cancel_rx) = match begin {
        TaskBeginResult::AlreadyRunning(existing) => {
            return Ok((StatusCode::ACCEPTED, Json(existing)));
        }
        TaskBeginResult::Started { state, cancel_rx } => (state, cancel_rx),
    };

    let st = state.clone();
    let book_id = id.clone();
    let task_id = task_state.task_id.clone();
    let num_options = req.num_options.unwrap_or(3).clamp(2, 3);
    let hint = req.prompt_hint;

    tokio::spawn(async move {
        let fut = run_branch_forecast(
            &st.data_dir,
            &st.config,
            &st.llm,
            &book_id,
            n,
            num_options,
            hint.as_deref(),
        );
        let outcome = tokio::select! {
            _ = cancel_rx.changed() => return,
            res = fut => res,
        };

        if *cancel_rx.borrow() {
            return;
        }

        match outcome {
            Ok(branch_set) => {
                let data_dir_s = st.data_dir.clone();
                let book_id_s = book_id.clone();
                let bs_save = branch_set.clone();
                let persist_res = tokio::task::spawn_blocking(move || -> AppResult<()> {
                    let dir = book_dir(&data_dir_s, &book_id_s)?;
                    let bytes = serde_json::to_vec_pretty(&bs_save)?;
                    atomic_write_sync(
                        &dir.join("plans/branches").join(format!("{}.json", bs_save.id)),
                        &bytes,
                    )
                })
                .await;
                match persist_res {
                    Ok(Ok(())) => {
                        st.tasks
                            .complete_forecast(&book_id, n, &task_id, branch_set)
                            .await;
                    }
                    Ok(Err(e)) => {
                        st.tasks
                            .fail(&book_id, n, TASK_KIND_FORECAST, &task_id, e.to_string())
                            .await;
                    }
                    Err(e) => {
                        st.tasks
                            .fail(&book_id, n, TASK_KIND_FORECAST, &task_id, e.to_string())
                            .await;
                    }
                }
            }
            Err(e) => {
                st.tasks
                    .fail(&book_id, n, TASK_KIND_FORECAST, &task_id, e.to_string())
                    .await;
            }
        }
    });

    Ok((StatusCode::ACCEPTED, Json(task_state)))
}

#[utoipa::path(
    post,
    path = "/api/v1/books/{id}/chapters/{n}/tasks/draft",
    params(("id" = String, Path), ("n" = u32, Path)),
    request_body = StartDraftTaskRequest,
    responses((status = 202, body = ChapterTaskState)),
    tag = "Studio"
)]
pub async fn start_draft_task(
    State(state): State<AppState>,
    Path((id, n)): Path<(String, u32)>,
    Json(req): Json<StartDraftTaskRequest>,
) -> AppResult<(StatusCode, Json<ChapterTaskState>)> {
    let data_dir = state.data_dir.clone();
    let snap = state.config.snapshot();
    let id_check = id.clone();
    let steering = req.steering_note.clone();

    let (bdir, pack, book_cfg, used_tokens) =
        tokio::task::spawn_blocking(move || -> AppResult<_> {
            let dir = book_dir(&data_dir, &id_check)?;
            if !dir.exists() {
                return Err(AppError::NotFound(format!("Book '{id_check}' not found")));
            }
            let conn = open_db_sync(&db_path_for(&dir))?;
            if let Some(meta) = get_chapter_meta_sync(&conn, n)? {
                if meta.status == ChapterStatus::PublishedFrozen {
                    return Err(AppError::conflict(
                        "CHAPTER_PUBLISHED_FROZEN",
                        format!("Chapter {} is published_frozen and cannot be drafted over", n),
                    ));
                }
                if meta.status == ChapterStatus::Finalized {
                    return Err(AppError::conflict(
                        "CHAPTER_FINALIZED_REOPEN_REQUIRED",
                        format!("Chapter {} is finalized; reopen before drafting", n),
                    ));
                }
            }
            let cfg = load_book_config_sync(&dir)?;
            let used = chapter_tokens_used_sync(&dir, n);
            let pack = build_context_pack_sync(
                &data_dir,
                &dir,
                &snap,
                n,
                &HashSet::new(),
                &HashSet::new(),
                steering.as_deref(),
            )?;
            Ok((dir, pack, cfg, used))
        })
        .await??;

    let begin = state
        .tasks
        .try_begin(
            &id,
            n,
            TASK_KIND_DRAFT,
            format!("正在为你顺笔起草第 {} 章…", n),
        )
        .await?;

    let (task_state, mut cancel_rx) = match begin {
        TaskBeginResult::AlreadyRunning(existing) => {
            return Ok((StatusCode::ACCEPTED, Json(existing)));
        }
        TaskBeginResult::Started { state, cancel_rx } => (state, cancel_rx),
    };

    let (prefix, suffix) = pack.render_prompts();
    let st = state.clone();
    let book_id = id.clone();
    let task_id = task_state.task_id.clone();
    let req_title = req.title;

    tokio::spawn(async move {
        if *cancel_rx.borrow() {
            st.tasks
                .complete_draft(&book_id, n, &task_id, String::new(), 0, true)
                .await;
            return;
        }

        let stream_fut = st.llm.stream_complete(LlmRequest {
            role: "writer".to_string(),
            immutable_system_prefix: prefix,
            dynamic_user_prompt: suffix,
            logical_session_id: chapter_session_id(&book_id, n),
            temperature_override: None,
            reasoning_effort_override: None,
            max_tokens_override: None,
            chapter_tokens_so_far: used_tokens,
            book_max_tokens_per_chapter: book_cfg.max_tokens_per_chapter,
        });

        let rx_res = tokio::select! {
            _ = cancel_rx.changed() => {
                st.tasks
                    .complete_draft(&book_id, n, &task_id, String::new(), 0, true)
                    .await;
                return;
            }
            res = stream_fut => res,
        };

        let mut rx = match rx_res {
            Ok(r) => r,
            Err(e) => {
                st.tasks
                    .fail(&book_id, n, TASK_KIND_DRAFT, &task_id, e.to_string())
                    .await;
                return;
            }
        };

        let mut acc = String::new();
        let mut final_usage: Option<UsageMetrics> = None;
        let mut was_cancelled = false;
        let mut stream_error: Option<String> = None;

        loop {
            tokio::select! {
                _ = cancel_rx.changed() => {
                    was_cancelled = true;
                    break;
                }
                maybe_delta = rx.recv() => {
                    match maybe_delta {
                        Some(StreamDelta::Token(t)) => {
                            acc.push_str(&t);
                            let wc = count_words(&acc);
                            st.tasks
                                .update_draft_progress(
                                    &book_id,
                                    n,
                                    &task_id,
                                    acc.clone(),
                                    wc,
                                    format!("正在为你顺笔起草第 {} 章…", n),
                                )
                                .await;
                        }
                        Some(StreamDelta::Reasoning(_)) => {}
                        Some(StreamDelta::Done(resp)) => {
                            if !resp.content.is_empty() {
                                acc = resp.content;
                            }
                            final_usage = Some(resp.usage);
                            break;
                        }
                        Some(StreamDelta::Error(msg)) => {
                            stream_error = Some(msg);
                            break;
                        }
                        None => break,
                    }
                }
            }
        }

        // Persist non-empty text atomically on BOTH normal completion AND cancellation/partial error
        if !acc.trim().is_empty() {
            let lock = st.locks.lock_for(&book_id).await;
            let _guard = lock.lock().await;
            let bdir_s = bdir.clone();
            let bid_s = book_id.clone();
            let text_s = acc.clone();
            let title_s = req_title.clone();
            let usage_s = final_usage.clone();

            let _ = tokio::task::spawn_blocking(move || -> AppResult<()> {
                let conn = open_db_sync(&db_path_for(&bdir_s))?;
                if let Some(meta) = get_chapter_meta_sync(&conn, n)? {
                    if meta.status == ChapterStatus::PublishedFrozen
                        || meta.status == ChapterStatus::Finalized
                    {
                        return Ok(());
                    }
                }
                save_chapter_draft_sync(&bdir_s, n, title_s, &text_s, None, None, None)?;
                if let Some(u) = usage_s {
                    let _ = log_run_usage_sync(
                        &bdir_s,
                        &bid_s,
                        Some(n),
                        if was_cancelled { "draft_task_cancelled" } else { "draft_task" },
                        &u,
                        "ok",
                    );
                }
                Ok(())
            })
            .await;
        }

        if let Some(err_msg) = stream_error {
            if !was_cancelled {
                st.tasks
                    .fail(&book_id, n, TASK_KIND_DRAFT, &task_id, err_msg)
                    .await;
                return;
            }
        }

        let wc = count_words(&acc);
        st.tasks
            .complete_draft(&book_id, n, &task_id, acc, wc, was_cancelled)
            .await;
    });

    Ok((StatusCode::ACCEPTED, Json(task_state)))
}

#[utoipa::path(
    post,
    path = "/api/v1/books/{id}/chapters/{n}/tasks/polish",
    params(("id" = String, Path), ("n" = u32, Path)),
    request_body = StartPolishTaskRequest,
    responses((status = 202, body = ChapterTaskState)),
    tag = "Studio"
)]
pub async fn start_polish_task(
    State(state): State<AppState>,
    Path((id, n)): Path<(String, u32)>,
    Json(req): Json<StartPolishTaskRequest>,
) -> AppResult<(StatusCode, Json<ChapterTaskState>)> {
    let mode = req.mode.trim().to_ascii_lowercase();
    if mode != "cut" && mode != "annotate" {
        return Err(AppError::BadRequest(format!(
            "Invalid polish mode '{}': expected 'cut' or 'annotate'",
            req.mode
        )));
    }
    if mode == "annotate" && req.annotations.as_ref().map(|a| a.is_empty()).unwrap_or(true) {
        return Err(AppError::BadRequest(
            "mode='annotate' requires non-empty annotations".to_string(),
        ));
    }

    let data_dir = state.data_dir.clone();
    let id_check = id.clone();
    tokio::task::spawn_blocking(move || -> AppResult<()> {
        let dir = book_dir(&data_dir, &id_check)?;
        if !dir.exists() {
            return Err(AppError::NotFound(format!("Book '{id_check}' not found")));
        }
        let conn = open_db_sync(&db_path_for(&dir))?;
        if let Some(meta) = get_chapter_meta_sync(&conn, n)? {
            if meta.status == ChapterStatus::PublishedFrozen {
                return Err(AppError::conflict(
                    "CHAPTER_PUBLISHED_FROZEN",
                    format!("Chapter {} is published_frozen and read-only", n),
                ));
            }
            if meta.status == ChapterStatus::Finalized {
                return Err(AppError::conflict(
                    "CHAPTER_FINALIZED_REOPEN_REQUIRED",
                    format!("Chapter {} is finalized; reopen before polishing", n),
                ));
            }
        }
        let draft = read_chapter_content_sync(&dir, n)?;
        if draft.trim().is_empty() {
            return Err(AppError::BadRequest(format!(
                "Chapter {} draft is empty; write prose before polishing",
                n
            )));
        }
        Ok(())
    })
    .await??;

    let stage_text = if mode == "cut" {
        "正在精修润色、收紧冗余段落…"
    } else {
        "正在按你的修改意见打磨对应段落…"
    };
    let begin = state
        .tasks
        .try_begin(&id, n, TASK_KIND_POLISH, stage_text)
        .await?;

    let (task_state, mut cancel_rx) = match begin {
        TaskBeginResult::AlreadyRunning(existing) => {
            return Ok((StatusCode::ACCEPTED, Json(existing)));
        }
        TaskBeginResult::Started { state, cancel_rx } => (state, cancel_rx),
    };

    let st = state.clone();
    let book_id = id.clone();
    let task_id = task_state.task_id.clone();
    let target_cut = req.target_cut_words.unwrap_or(400);
    let annotations = req.annotations.unwrap_or_default();

    tokio::spawn(async move {
        if mode == "cut" {
            let fut = run_adversarial_cut(
                &st.data_dir,
                &st.config,
                &st.llm,
                &book_id,
                n,
                target_cut,
            );
            let outcome = tokio::select! {
                _ = cancel_rx.changed() => return,
                res = fut => res,
            };
            if *cancel_rx.borrow() {
                return;
            }
            match outcome {
                Ok((_, _, _, hunks, words_cut, _)) => {
                    st.tasks
                        .complete_polish(
                            &book_id,
                            n,
                            &task_id,
                            "一键精修去水建议".to_string(),
                            hunks,
                            Some(words_cut),
                        )
                        .await;
                }
                Err(e) => {
                    st.tasks
                        .fail(&book_id, n, TASK_KIND_POLISH, &task_id, e.to_string())
                        .await;
                }
            }
        } else {
            let fut = run_annotate_revise(
                &st.data_dir,
                &st.config,
                &st.llm,
                &book_id,
                n,
                &annotations,
            );
            let outcome = tokio::select! {
                _ = cancel_rx.changed() => return,
                res = fut => res,
            };
            if *cancel_rx.borrow() {
                return;
            }
            match outcome {
                Ok((_, _, _, hunks, _)) => {
                    st.tasks
                        .complete_polish(
                            &book_id,
                            n,
                            &task_id,
                            "按修改意见调整建议".to_string(),
                            hunks,
                            None,
                        )
                        .await;
                }
                Err(e) => {
                    st.tasks
                        .fail(&book_id, n, TASK_KIND_POLISH, &task_id, e.to_string())
                        .await;
                }
            }
        }
    });

    Ok((StatusCode::ACCEPTED, Json(task_state)))
}

#[utoipa::path(
    post,
    path = "/api/v1/books/{id}/chapters/{n}/tasks/finalize",
    params(("id" = String, Path), ("n" = u32, Path)),
    request_body = QuickFinalizeRequest,
    responses((status = 202, body = ChapterTaskState)),
    tag = "Studio"
)]
pub async fn start_finalize_task(
    State(state): State<AppState>,
    Path((id, n)): Path<(String, u32)>,
    Json(req): Json<QuickFinalizeRequest>,
) -> AppResult<(StatusCode, Json<ChapterTaskState>)> {
    let data_dir = state.data_dir.clone();
    let id_check = id.clone();
    let req_content_opt = req.content.clone();

    tokio::task::spawn_blocking(move || -> AppResult<()> {
        let dir = book_dir(&data_dir, &id_check)?;
        if !dir.exists() {
            return Err(AppError::NotFound(format!("Book '{id_check}' not found")));
        }
        let conn = open_db_sync(&db_path_for(&dir))?;
        if let Some(meta) = get_chapter_meta_sync(&conn, n)? {
            if meta.status == ChapterStatus::PublishedFrozen {
                return Err(AppError::conflict(
                    "CHAPTER_PUBLISHED_FROZEN",
                    format!("Chapter {} is published_frozen and read-only", n),
                ));
            }
            if meta.status == ChapterStatus::Finalized && req_content_opt.is_some() {
                return Err(AppError::conflict(
                    "CHAPTER_FINALIZED_REOPEN_REQUIRED",
                    format!("Chapter {} is already finalized; reopen before editing", n),
                ));
            }
        }
        let effective_content = match req_content_opt {
            Some(c) => c,
            None => read_chapter_content_sync(&dir, n)?,
        };
        if effective_content.trim().is_empty() {
            return Err(AppError::BadRequest(format!(
                "Chapter {} content is empty and cannot be finalized",
                n
            )));
        }
        Ok(())
    })
    .await??;

    let begin = state
        .tasks
        .try_begin(
            &id,
            n,
            TASK_KIND_FINALIZE,
            "正在核对逻辑并更新故事记忆…",
        )
        .await?;

    let (task_state, cancel_rx) = match begin {
        TaskBeginResult::AlreadyRunning(existing) => {
            return Ok((StatusCode::ACCEPTED, Json(existing)));
        }
        TaskBeginResult::Started { state, cancel_rx } => (state, cancel_rx),
    };

    let st = state.clone();
    let book_id = id.clone();
    let task_id = task_state.task_id.clone();

    tokio::spawn(async move {
        let cancel_check = cancel_rx.clone();
        match execute_quick_finalize(&st, book_id.clone(), n, req, Some(cancel_rx)).await {
            Ok(result) => {
                st.tasks
                    .complete_finalize(&book_id, n, &task_id, result)
                    .await;
            }
            Err(AppError::Conflict { ref code, .. }) if code == "TASK_CANCELLED" => {
                st.tasks
                    .mark_cancelled(&book_id, n, TASK_KIND_FINALIZE, &task_id, "已取消定稿")
                    .await;
            }
            Err(e) => {
                if *cancel_check.borrow() {
                    st.tasks
                        .mark_cancelled(&book_id, n, TASK_KIND_FINALIZE, &task_id, "已取消定稿")
                        .await;
                } else {
                    st.tasks
                        .fail(&book_id, n, TASK_KIND_FINALIZE, &task_id, e.to_string())
                        .await;
                }
            }
        }
    });

    Ok((StatusCode::ACCEPTED, Json(task_state)))
}

#[utoipa::path(
    post,
    path = "/api/v1/books/{id}/chapters/{n}/tasks/{kind}/cancel",
    params(("id" = String, Path), ("n" = u32, Path), ("kind" = String, Path)),
    responses((status = 200, body = ChapterTaskState)),
    tag = "Studio"
)]
pub async fn cancel_chapter_task(
    State(state): State<AppState>,
    Path((id, n, kind)): Path<(String, u32, String)>,
) -> AppResult<Json<ChapterTaskState>> {
    let _ = book_dir(&state.data_dir, &id)?;
    let updated = state.tasks.cancel(&id, n, &kind).await?;
    Ok(Json(updated))
}

#[utoipa::path(
    post,
    path = "/api/v1/books/{id}/chapters/{n}/tasks/{kind}/dismiss",
    params(("id" = String, Path), ("n" = u32, Path), ("kind" = String, Path)),
    responses((status = 200, body = DismissTaskResponse)),
    tag = "Studio"
)]
pub async fn dismiss_chapter_task(
    State(state): State<AppState>,
    Path((id, n, kind)): Path<(String, u32, String)>,
) -> AppResult<Json<DismissTaskResponse>> {
    let _ = book_dir(&state.data_dir, &id)?;
    let dismissed = state.tasks.dismiss(&id, n, &kind).await?;
    Ok(Json(DismissTaskResponse { dismissed }))
}

#[utoipa::path(
    post,
    path = "/api/v1/books/{id}/cruise/start",
    params(("id" = String, Path)),
    request_body = CruiseStartRequest,
    responses((status = 200, body = CruiseState)),
    tag = "Cruise"
)]
pub async fn cruise_start(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<CruiseStartRequest>,
) -> AppResult<Json<CruiseState>> {
    if req.start_chapter == 0 || req.end_chapter < req.start_chapter {
        return Err(AppError::BadRequest(
            "Invalid chapter range for Auto Cruise".to_string(),
        ));
    }
    let st = state
        .cruise
        .start(
            state.data_dir.clone(),
            state.config.clone(),
            state.llm.clone(),
            state.locks.clone(),
            id,
            req.start_chapter,
            req.end_chapter,
            req.max_tokens_per_chapter,
            req.auto_finalize,
            req.max_retries,
        )
        .await;
    Ok(Json(st))
}

#[utoipa::path(
    get,
    path = "/api/v1/books/{id}/cruise/status",
    params(("id" = String, Path)),
    responses((status = 200, body = CruiseState)),
    tag = "Cruise"
)]
pub async fn cruise_status(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> AppResult<Json<CruiseState>> {
    Ok(Json(state.cruise.status(&id).await))
}

#[utoipa::path(
    post,
    path = "/api/v1/books/{id}/cruise/pause",
    params(("id" = String, Path)),
    responses((status = 200, body = CruiseState)),
    tag = "Cruise"
)]
pub async fn cruise_pause(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> AppResult<Json<CruiseState>> {
    Ok(Json(state.cruise.pause(&id, None).await))
}

#[utoipa::path(
    post,
    path = "/api/v1/books/{id}/cruise/resume",
    params(("id" = String, Path)),
    responses((status = 200, body = CruiseState)),
    tag = "Cruise"
)]
pub async fn cruise_resume(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> AppResult<Json<CruiseState>> {
    Ok(Json(state.cruise.resume(&id).await))
}

#[utoipa::path(
    post,
    path = "/api/v1/books/{id}/cruise/stop",
    params(("id" = String, Path)),
    responses((status = 200, body = CruiseState)),
    tag = "Cruise"
)]
pub async fn cruise_stop(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> AppResult<Json<CruiseState>> {
    Ok(Json(state.cruise.stop(&id).await))
}

#[utoipa::path(
    post,
    path = "/api/v1/books/{id}/cruise/steer",
    params(("id" = String, Path)),
    request_body = CruiseSteerRequest,
    responses((status = 200, body = CruiseSteerResponse)),
    tag = "Cruise"
)]
pub async fn cruise_steer(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<CruiseSteerRequest>,
) -> AppResult<Json<CruiseSteerResponse>> {
    let st = state.cruise.steer(&id, req.instruction).await;
    Ok(Json(CruiseSteerResponse {
        accepted: true,
        impact_note: format!(
            "Queued for next chapter boundary (current_chapter={}); canon remains intact.",
            st.current_chapter
        ),
        state: st,
    }))
}
