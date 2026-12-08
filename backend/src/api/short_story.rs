use crate::error::AppResult;
use crate::llm::{LlmRequest, StreamDelta};
use crate::models::book::{BookDetail, BookKind};
use crate::models::plan::ShortStoryPlan;
use crate::models::review::{DiffHunk, UsageMetrics};
use crate::pipeline::workflows::run_short_story_polish;
use crate::storage::{
    atomic_write_sync,
    book_fs::{
        book_dir, create_book_sync, load_book_config_sync, load_short_plan_sync,
        log_run_usage_sync, read_chapter_content_sync, save_chapter_draft_sync,
        save_short_plan_sync,
    },
    count_words,
};
use crate::AppState;
use axum::{
    extract::{Path, State},
    response::sse::{Event as SseEvent, KeepAlive, Sse},
    Json,
};
use futures_util::Stream;
use serde::{Deserialize, Serialize};
use std::convert::Infallible;
use utoipa::ToSchema;

#[derive(Debug, Serialize, ToSchema)]
pub struct ShortPolishResponse {
    pub revised: String,
    pub hunks: Vec<DiffHunk>,
    pub blurb_pack: String,
    pub usage: UsageMetrics,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct PromoteShortRequest {
    pub new_book_id: String,
    pub title: String,
}

#[utoipa::path(
    get,
    path = "/api/v1/books/{id}/short",
    params(("id" = String, Path)),
    responses((status = 200, body = ShortStoryPlan)),
    tag = "ShortStory"
)]
pub async fn get_short_plan(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> AppResult<Json<ShortStoryPlan>> {
    let data_dir = state.data_dir.clone();
    let plan = tokio::task::spawn_blocking(move || -> AppResult<ShortStoryPlan> {
        let dir = book_dir(&data_dir, &id)?;
        load_short_plan_sync(&dir)
    })
    .await??;
    Ok(Json(plan))
}

#[utoipa::path(
    put,
    path = "/api/v1/books/{id}/short",
    params(("id" = String, Path)),
    request_body = ShortStoryPlan,
    responses((status = 200, body = ShortStoryPlan)),
    tag = "ShortStory"
)]
pub async fn put_short_plan(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(plan): Json<ShortStoryPlan>,
) -> AppResult<Json<ShortStoryPlan>> {
    let data_dir = state.data_dir.clone();
    let plan_c = plan.clone();
    tokio::task::spawn_blocking(move || -> AppResult<()> {
        let dir = book_dir(&data_dir, &id)?;
        save_short_plan_sync(&dir, &plan_c)
    })
    .await??;
    Ok(Json(plan))
}

#[utoipa::path(
    post,
    path = "/api/v1/books/{id}/short/draft",
    params(("id" = String, Path)),
    responses((status = 200, description = "SSE stream of drafted short story")),
    tag = "ShortStory"
)]
pub async fn draft_short_sse(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> AppResult<Sse<impl Stream<Item = Result<SseEvent, Infallible>>>> {
    let data_dir = state.data_dir.clone();
    let id_c = id.clone();
    let (bdir, plan, cfg) = tokio::task::spawn_blocking(move || -> AppResult<_> {
        let dir = book_dir(&data_dir, &id_c)?;
        let plan = load_short_plan_sync(&dir)?;
        let cfg = load_book_config_sync(&dir)?;
        Ok((dir, plan, cfg))
    })
    .await??;

    let snap = state.config.snapshot();
    let sys = snap
        .prompts
        .get("short_story")
        .map(|s| crate::pipeline::workflows::strip_dynamic_template_tail(s))
        .unwrap_or_else(|| {
            "Write a high-density, sharp-twist short story strictly following the emotion curve and opening hook. Output pure engaging narrative prose."
                .to_string()
        });
    let user = format!(
        "stage = \"draft\"\nTitle: {}\nStory Core: {}\nOpening Hook: {}\nProtagonist Contrast: {}\nEmotion Beats:\n{}",
        cfg.title,
        plan.story_core,
        plan.opening_hook,
        plan.protagonist_contrast,
        serde_json::to_string_pretty(&plan.beats)?
    );

    let mut rx = state
        .llm
        .stream_complete(LlmRequest {
            role: "writer".to_string(),
            immutable_system_prefix: sys,
            dynamic_user_prompt: user,
            logical_session_id: format!("nf-{id}-short"),
            temperature_override: Some(0.8),
            reasoning_effort_override: None,
            max_tokens_override: None,
            chapter_tokens_so_far: 0,
            book_max_tokens_per_chapter: 500_000,
        })
        .await?;

    let locks = state.locks.clone();
    let stream = async_stream::stream! {
        let mut acc = String::new();
        while let Some(delta) = rx.recv().await {
            match delta {
                StreamDelta::Token(t) => {
                    acc.push_str(&t);
                    yield Ok(SseEvent::default().event("token").data(serde_json::json!({ "text": t }).to_string()));
                }
                StreamDelta::Reasoning(_) => {}
                StreamDelta::Done(resp) => {
                    let final_text = if resp.content.is_empty() { acc.clone() } else { resp.content };
                    let words = count_words(&final_text);
                    let lock = locks.lock_for(&id).await;
                    let _guard = lock.lock().await;
                    let bdir_s = bdir.clone();
                    let id_s = id.clone();
                    let txt_s = final_text.clone();
                    let usage_s = resp.usage.clone();
                    let _ = tokio::task::spawn_blocking(move || {
                        let _ = save_chapter_draft_sync(&bdir_s, 1, None, &txt_s, Some(1.0), None, None);
                        let _ = log_run_usage_sync(&bdir_s, &id_s, Some(1), "short_draft_sse", &usage_s, "ok");
                    })
                    .await;
                    yield Ok(SseEvent::default().event("done").data(serde_json::json!({
                        "content": final_text,
                        "word_count": words,
                        "usage": resp.usage
                    }).to_string()));
                }
                StreamDelta::Error(msg) => {
                    yield Ok(SseEvent::default().event("error").data(serde_json::json!({ "message": msg }).to_string()));
                }
            }
        }
    };

    Ok(Sse::new(stream).keep_alive(KeepAlive::default()))
}

#[utoipa::path(
    post,
    path = "/api/v1/books/{id}/short/polish",
    params(("id" = String, Path)),
    responses((status = 200, body = ShortPolishResponse)),
    tag = "ShortStory"
)]
pub async fn polish_short(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> AppResult<Json<ShortPolishResponse>> {
    let data_dir = state.data_dir.clone();
    let id_c = id.clone();
    let mut plan = tokio::task::spawn_blocking(move || -> AppResult<ShortStoryPlan> {
        let dir = book_dir(&data_dir, &id_c)?;
        load_short_plan_sync(&dir)
    })
    .await??;

    let (revised, hunks, blurb_pack, usage) =
        run_short_story_polish(&state.data_dir, &state.config, &state.llm, &id, &plan).await?;

    if !blurb_pack.is_empty() {
        plan.blurb_pack = blurb_pack.clone();
        let data_dir2 = state.data_dir.clone();
        let id2 = id.clone();
        let _ = tokio::task::spawn_blocking(move || {
            if let Ok(dir) = book_dir(&data_dir2, &id2) {
                let _ = save_short_plan_sync(&dir, &plan);
            }
        })
        .await;
    }

    Ok(Json(ShortPolishResponse {
        revised,
        hunks,
        blurb_pack,
        usage,
    }))
}

#[utoipa::path(
    post,
    path = "/api/v1/books/{id}/short/promote",
    params(("id" = String, Path)),
    request_body = PromoteShortRequest,
    responses((status = 201, body = BookDetail)),
    tag = "ShortStory"
)]
pub async fn promote_short_to_long(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<PromoteShortRequest>,
) -> AppResult<Json<BookDetail>> {
    let lock = state.locks.lock_for(&req.new_book_id).await;
    let _guard = lock.lock().await;
    let data_dir = state.data_dir.clone();

    let detail = tokio::task::spawn_blocking(move || -> AppResult<BookDetail> {
        let src_dir = book_dir(&data_dir, &id)?;
        let src_cfg = load_book_config_sync(&src_dir)?;
        let src_plan = load_short_plan_sync(&src_dir)?;
        let src_prose = read_chapter_content_sync(&src_dir, 1)?;

        let new_detail = create_book_sync(
            &data_dir,
            &req.new_book_id,
            &req.title,
            BookKind::LongForm,
            &src_cfg.genre,
            Some(&src_plan.story_core),
            None,
        )?;
        let dst_dir = book_dir(&data_dir, &req.new_book_id)?;
        let compass = format!(
            "# {} — Compass (Promoted from Short Story '{}')\n\n## Core Premise\n{}\n\n## Opening Hook\n{}\n\n## Protagonist Contrast\n{}\n",
            req.title, id, src_plan.story_core, src_plan.opening_hook, src_plan.protagonist_contrast
        );
        atomic_write_sync(&dst_dir.join("compass.md"), compass.as_bytes())?;
        if !src_prose.trim().is_empty() {
            let _ = save_chapter_draft_sync(&dst_dir, 1, Some("第1章（短篇原型）".to_string()), &src_prose, Some(1.0), None, None);
        }
        Ok(new_detail)
    })
    .await??;

    Ok(Json(detail))
}
