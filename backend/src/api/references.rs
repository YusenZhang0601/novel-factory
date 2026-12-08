use crate::error::AppResult;
use crate::llm::{LlmRequest, StreamDelta};
use crate::models::reference::{ReferenceChunk, ReferenceMeta};
use crate::pipeline::workflows::{parse_deconstruct_output, strip_dynamic_template_tail};
use crate::storage::{
    book_fs::{book_dir, load_book_config_sync, save_book_config_sync},
    references::{
        create_reference_sync, list_references_sync, load_reference_chunks_sync,
        load_reference_meta_sync, ref_dir, save_reference_analysis_sync,
    },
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
pub struct ReferencesListResponse {
    pub references: Vec<ReferenceMeta>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateReferenceRequest {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default = "default_txt")]
    pub format: String,
    #[serde(default)]
    pub content_text: Option<String>,
    #[serde(default)]
    pub content_base64: Option<String>,
}

fn default_txt() -> String {
    "txt".to_string()
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ReferenceDetailResponse {
    pub meta: ReferenceMeta,
    pub report_md: String,
    pub chunks: Vec<ReferenceChunk>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct BindReferencesRequest {
    pub ref_ids: Vec<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct BindReferencesResponse {
    pub bound_references: Vec<String>,
}

#[utoipa::path(
    get,
    path = "/api/v1/references",
    responses((status = 200, body = ReferencesListResponse)),
    tag = "References"
)]
pub async fn list_references(
    State(state): State<AppState>,
) -> AppResult<Json<ReferencesListResponse>> {
    let data_dir = state.data_dir.clone();
    let references = tokio::task::spawn_blocking(move || list_references_sync(&data_dir)).await??;
    Ok(Json(ReferencesListResponse { references }))
}

#[utoipa::path(
    post,
    path = "/api/v1/references",
    request_body = CreateReferenceRequest,
    responses((status = 201, body = ReferenceMeta)),
    tag = "References"
)]
pub async fn create_reference(
    State(state): State<AppState>,
    Json(req): Json<CreateReferenceRequest>,
) -> AppResult<Json<ReferenceMeta>> {
    let data_dir = state.data_dir.clone();
    let meta = tokio::task::spawn_blocking(move || {
        create_reference_sync(
            &data_dir,
            &req.id,
            &req.title,
            req.author.as_deref(),
            &req.format,
            req.content_text.as_deref(),
            req.content_base64.as_deref(),
        )
    })
    .await??;
    Ok(Json(meta))
}

#[utoipa::path(
    get,
    path = "/api/v1/references/{ref_id}",
    params(("ref_id" = String, Path)),
    responses((status = 200, body = ReferenceDetailResponse)),
    tag = "References"
)]
pub async fn get_reference(
    State(state): State<AppState>,
    Path(ref_id): Path<String>,
) -> AppResult<Json<ReferenceDetailResponse>> {
    let data_dir = state.data_dir.clone();
    let detail = tokio::task::spawn_blocking(move || -> AppResult<ReferenceDetailResponse> {
        let meta = load_reference_meta_sync(&data_dir, &ref_id)?;
        let dir = ref_dir(&data_dir, &ref_id)?;
        let report_md = std::fs::read_to_string(dir.join("report.md")).unwrap_or_default();
        let chunks = load_reference_chunks_sync(&data_dir, &ref_id)?;
        Ok(ReferenceDetailResponse {
            meta,
            report_md,
            chunks,
        })
    })
    .await??;
    Ok(Json(detail))
}

#[utoipa::path(
    post,
    path = "/api/v1/references/{ref_id}/analyze",
    params(("ref_id" = String, Path)),
    responses((status = 200, description = "SSE stream of 4-dimension book deconstruction")),
    tag = "References"
)]
pub async fn analyze_reference_sse(
    State(state): State<AppState>,
    Path(ref_id): Path<String>,
) -> AppResult<Sse<impl Stream<Item = Result<SseEvent, Infallible>>>> {
    let data_dir = state.data_dir.clone();
    let ref_id_c = ref_id.clone();
    let (meta, source_excerpt) = tokio::task::spawn_blocking(move || -> AppResult<_> {
        let meta = load_reference_meta_sync(&data_dir, &ref_id_c)?;
        let dir = ref_dir(&data_dir, &ref_id_c)?;
        let full_text = std::fs::read_to_string(dir.join("source.txt")).unwrap_or_default();
        // Send bounded sample (~18,000 chars) covering opening + middle + late sample
        let chars: Vec<char> = full_text.chars().collect();
        let excerpt: String = if chars.len() <= 18_000 {
            full_text
        } else {
            let head: String = chars[..9000].iter().collect();
            let mid_start = chars.len() / 2;
            let mid: String = chars[mid_start..(mid_start + 4500).min(chars.len())]
                .iter()
                .collect();
            let tail: String = chars[chars.len().saturating_sub(4500)..].iter().collect();
            format!(
                "[OPENING]\n{}\n\n[MIDPOINT SAMPLE]\n{}\n\n[LATE SAMPLE]\n{}",
                head, mid, tail
            )
        };
        Ok((meta, excerpt))
    })
    .await??;

    let snap = state.config.snapshot();
    let mut sys = snap
        .prompts
        .get("deconstruct_book")
        .map(|s| strip_dynamic_template_tail(s))
        .unwrap_or_else(|| {
            "Deconstruct this reference fiction work into 4 Markdown sections and reusable craft chunks."
                .to_string()
        });
    if let Some(sk) = snap.skills.get("book-deconstructor") {
        sys.push_str("\n\n");
        sys.push_str(sk);
    }

    let user = format!(
        "Reference Work: {} (Author: {})\n\nText Sample:\n{}",
        meta.title, meta.author, source_excerpt
    );

    let mut rx = state
        .llm
        .stream_complete(LlmRequest {
            role: "deconstructor".to_string(),
            immutable_system_prefix: sys,
            dynamic_user_prompt: user,
            logical_session_id: format!("nf-ref-{ref_id}"),
            temperature_override: Some(0.3),
            reasoning_effort_override: None,
            max_tokens_override: None,
            chapter_tokens_so_far: 0,
            book_max_tokens_per_chapter: 500_000,
        })
        .await?;

    let data_dir_save = state.data_dir.clone();
    let stream = async_stream::stream! {
        yield Ok(SseEvent::default().event("stage").data(serde_json::json!({ "stage": "deconstructing", "ref_id": ref_id }).to_string()));
        let mut acc = String::new();
        while let Some(delta) = rx.recv().await {
            match delta {
                StreamDelta::Token(t) => {
                    acc.push_str(&t);
                    yield Ok(SseEvent::default().event("token").data(serde_json::json!({ "text": t }).to_string()));
                }
                StreamDelta::Reasoning(_) => {}
                StreamDelta::Done(resp) => {
                    let raw_out = if resp.content.is_empty() { acc.clone() } else { resp.content };
                    let (report, chunks) = parse_deconstruct_output(&ref_id, &raw_out);
                    let chunks_count = chunks.len();
                    let dd = data_dir_save.clone();
                    let rid = ref_id.clone();
                    let rep_c = report.clone();
                    let _ = tokio::task::spawn_blocking(move || {
                        save_reference_analysis_sync(&dd, &rid, &rep_c, &chunks)
                    })
                    .await;
                    yield Ok(SseEvent::default().event("done").data(serde_json::json!({
                        "report_md": report,
                        "chunks_count": chunks_count,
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
    path = "/api/v1/books/{id}/references/bind",
    params(("id" = String, Path)),
    request_body = BindReferencesRequest,
    responses((status = 200, body = BindReferencesResponse)),
    tag = "References"
)]
pub async fn bind_references(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<BindReferencesRequest>,
) -> AppResult<Json<BindReferencesResponse>> {
    let lock = state.locks.lock_for(&id).await;
    let _guard = lock.lock().await;
    let data_dir = state.data_dir.clone();
    let ref_ids = req.ref_ids.clone();

    let bound = tokio::task::spawn_blocking(move || -> AppResult<Vec<String>> {
        let dir = book_dir(&data_dir, &id)?;
        let mut cfg = load_book_config_sync(&dir)?;
        cfg.bound_references = ref_ids;
        save_book_config_sync(&dir, &cfg)?;
        Ok(cfg.bound_references)
    })
    .await??;

    Ok(Json(BindReferencesResponse {
        bound_references: bound,
    }))
}
