use crate::error::{AppError, AppResult};
use crate::models::book::{BookConfig, BookDetail, BookKind, BookSummary, ChapterMeta, ChapterStatus};
use crate::models::event::{EventType, WorldEvent};
use crate::storage::{
    atomic_write_sync,
    book_fs::{
        book_dir, chapter_meta_path, create_book_sync, list_books_sync, load_book_detail_sync,
        read_chapter_content_sync,
    },
    events::append_events_sync,
    exporter::export_book_sync,
    importer::{import_book_sync, ImportBookRequest, ImportBookResponse},
    sha256_hex,
    sqlite::{
        db_path_for, get_chapter_meta_sync, list_chapters_sync, open_db_sync, project_events_sync,
        rebuild_index_sync, upsert_chapter_sync, RebuildStats,
    },
};
use crate::AppState;
use axum::{
    extract::{Path, Query, State},
    http::{header, StatusCode},
    response::IntoResponse,
    Json,
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Serialize, ToSchema)]
pub struct BooksListResponse {
    pub books: Vec<BookSummary>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateBookRequest {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub kind: BookKind,
    #[serde(default = "default_genre")]
    pub genre: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub config: Option<BookConfig>,
}

fn default_genre() -> String {
    "historical_intrigue".to_string()
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DeletedResponse {
    pub deleted: bool,
}

#[derive(Debug, Deserialize)]
pub struct ExportQuery {
    #[serde(default = "default_md")]
    pub format: String,
    #[serde(default = "default_from")]
    pub from: u32,
    #[serde(default = "default_to")]
    pub to: u32,
}

fn default_md() -> String {
    "md".to_string()
}
fn default_from() -> u32 {
    1
}
fn default_to() -> u32 {
    999_999
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PublishQueueResponse {
    pub chapters: Vec<ChapterMeta>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct LockPublishedRequest {
    pub platform: String,
    pub published_at: String,
    pub content_sha256: String,
    #[serde(default)]
    pub external_url: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct LockPublishedResponse {
    pub locked: bool,
    pub status: ChapterStatus,
    pub sha256: String,
}

#[utoipa::path(
    get,
    path = "/api/v1/books",
    responses((status = 200, body = BooksListResponse)),
    tag = "Books"
)]
pub async fn list_books(State(state): State<AppState>) -> AppResult<Json<BooksListResponse>> {
    let data_dir = state.data_dir.clone();
    let books = tokio::task::spawn_blocking(move || list_books_sync(&data_dir)).await??;
    Ok(Json(BooksListResponse { books }))
}

#[utoipa::path(
    post,
    path = "/api/v1/books",
    request_body = CreateBookRequest,
    responses((status = 201, body = BookDetail)),
    tag = "Books"
)]
pub async fn create_book(
    State(state): State<AppState>,
    Json(req): Json<CreateBookRequest>,
) -> AppResult<(StatusCode, Json<BookDetail>)> {
    let lock = state.locks.lock_for(&req.id).await;
    let _guard = lock.lock().await;
    let data_dir = state.data_dir.clone();
    let detail = tokio::task::spawn_blocking(move || {
        create_book_sync(
            &data_dir,
            &req.id,
            &req.title,
            req.kind,
            &req.genre,
            req.description.as_deref(),
            req.config,
        )
    })
    .await??;
    Ok((StatusCode::CREATED, Json(detail)))
}

#[utoipa::path(
    get,
    path = "/api/v1/books/{id}",
    params(("id" = String, Path, description = "Book ID")),
    responses((status = 200, body = BookDetail)),
    tag = "Books"
)]
pub async fn get_book(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> AppResult<Json<BookDetail>> {
    let data_dir = state.data_dir.clone();
    let detail = tokio::task::spawn_blocking(move || load_book_detail_sync(&data_dir, &id)).await??;
    Ok(Json(detail))
}

#[utoipa::path(
    delete,
    path = "/api/v1/books/{id}",
    params(("id" = String, Path, description = "Book ID")),
    responses((status = 200, body = DeletedResponse)),
    tag = "Books"
)]
pub async fn delete_book(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> AppResult<Json<DeletedResponse>> {
    let lock = state.locks.lock_for(&id).await;
    let _guard = lock.lock().await;
    let data_dir = state.data_dir.clone();
    tokio::task::spawn_blocking(move || -> AppResult<()> {
        let dir = book_dir(&data_dir, &id)?;
        if !dir.exists() {
            return Err(AppError::NotFound(format!("Book '{id}' not found")));
        }
        std::fs::remove_dir_all(dir)?;
        Ok(())
    })
    .await??;
    Ok(Json(DeletedResponse { deleted: true }))
}

#[utoipa::path(
    post,
    path = "/api/v1/books/import",
    request_body = ImportBookRequest,
    responses((status = 200, body = ImportBookResponse)),
    tag = "Books"
)]
pub async fn import_book(
    State(state): State<AppState>,
    Json(req): Json<ImportBookRequest>,
) -> AppResult<Json<ImportBookResponse>> {
    let lock = state.locks.lock_for(&req.book_id).await;
    let _guard = lock.lock().await;
    let data_dir = state.data_dir.clone();
    let res = tokio::task::spawn_blocking(move || import_book_sync(&data_dir, &req)).await??;
    Ok(Json(res))
}

#[utoipa::path(
    post,
    path = "/api/v1/books/{id}/rebuild-index",
    params(("id" = String, Path, description = "Book ID")),
    responses((status = 200, body = RebuildStats)),
    tag = "Books"
)]
pub async fn rebuild_index(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> AppResult<Json<RebuildStats>> {
    let lock = state.locks.lock_for(&id).await;
    let _guard = lock.lock().await;
    let data_dir = state.data_dir.clone();
    let stats = tokio::task::spawn_blocking(move || {
        let dir = book_dir(&data_dir, &id)?;
        if !dir.exists() {
            return Err(AppError::NotFound(format!("Book '{id}' not found")));
        }
        rebuild_index_sync(&id, &dir)
    })
    .await??;
    Ok(Json(stats))
}

#[utoipa::path(
    get,
    path = "/api/v1/books/{id}/export",
    params(
        ("id" = String, Path, description = "Book ID"),
        ("format" = Option<String>, Query, description = "md | txt | epub"),
        ("from" = Option<u32>, Query, description = "Start chapter"),
        ("to" = Option<u32>, Query, description = "End chapter")
    ),
    responses((status = 200, description = "Pure manuscript export")),
    tag = "Export"
)]
pub async fn export_book(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<ExportQuery>,
) -> AppResult<impl IntoResponse> {
    let data_dir = state.data_dir.clone();
    let bundle = tokio::task::spawn_blocking(move || {
        let dir = book_dir(&data_dir, &id)?;
        export_book_sync(&dir, &q.format, q.from, q.to)
    })
    .await??;

    Ok((
        [
            (header::CONTENT_TYPE, bundle.content_type.to_string()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{}\"", bundle.filename),
            ),
        ],
        bundle.bytes,
    ))
}

#[utoipa::path(
    get,
    path = "/api/v1/books/{id}/publish-queue",
    params(("id" = String, Path, description = "Book ID")),
    responses((status = 200, body = PublishQueueResponse)),
    tag = "Publish"
)]
pub async fn publish_queue(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> AppResult<Json<PublishQueueResponse>> {
    let data_dir = state.data_dir.clone();
    let chapters = tokio::task::spawn_blocking(move || -> AppResult<Vec<ChapterMeta>> {
        let dir = book_dir(&data_dir, &id)?;
        let conn = open_db_sync(&db_path_for(&dir))?;
        let all = list_chapters_sync(&conn)?;
        Ok(all
            .into_iter()
            .filter(|c| c.status == ChapterStatus::Finalized)
            .collect())
    })
    .await??;
    Ok(Json(PublishQueueResponse { chapters }))
}

#[utoipa::path(
    post,
    path = "/api/v1/books/{id}/chapters/{n}/lock-published",
    params(
        ("id" = String, Path, description = "Book ID"),
        ("n" = u32, Path, description = "Chapter number")
    ),
    request_body = LockPublishedRequest,
    responses((status = 200, body = LockPublishedResponse)),
    tag = "Publish"
)]
pub async fn lock_published(
    State(state): State<AppState>,
    Path((id, n)): Path<(String, u32)>,
    Json(req): Json<LockPublishedRequest>,
) -> AppResult<Json<LockPublishedResponse>> {
    let lock = state.locks.lock_for(&id).await;
    let _guard = lock.lock().await;
    let data_dir = state.data_dir.clone();

    let res = tokio::task::spawn_blocking(move || -> AppResult<LockPublishedResponse> {
        let dir = book_dir(&data_dir, &id)?;
        let content = read_chapter_content_sync(&dir, n)?;
        if content.is_empty() {
            return Err(AppError::NotFound(format!("Chapter {} has no content", n)));
        }
        let actual_sha = sha256_hex(content.as_bytes());
        if !actual_sha.eq_ignore_ascii_case(req.content_sha256.trim()) {
            return Err(AppError::conflict(
                "SHA256_MISMATCH",
                format!(
                    "Published lock rejected: expected SHA-256 '{}', actual manuscript SHA-256 is '{}'",
                    req.content_sha256, actual_sha
                ),
            ));
        }

        let mut conn = open_db_sync(&db_path_for(&dir))?;
        let existing = get_chapter_meta_sync(&conn, n)?;
        let world_time = existing.as_ref().map(|m| m.world_time).unwrap_or(n as f64);

        let ev = WorldEvent::new(
            EventType::PublishLocked,
            n,
            world_time,
            format!("Published & frozen ch{:03} on {}", n, req.platform),
            serde_json::json!({
                "platform": req.platform,
                "published_at": req.published_at,
                "content_sha256": actual_sha,
                "external_url": req.external_url,
            }),
        );
        append_events_sync(&dir.join("events.jsonl"), std::slice::from_ref(&ev))?;
        project_events_sync(&mut conn, std::slice::from_ref(&ev))?;

        if let Some(mut meta) = get_chapter_meta_sync(&conn, n)? {
            meta.status = ChapterStatus::PublishedFrozen;
            meta.published_platform = Some(req.platform);
            meta.published_at = Some(req.published_at);
            let meta_bytes = serde_json::to_vec_pretty(&meta)?;
            atomic_write_sync(&chapter_meta_path(&dir, n), &meta_bytes)?;
            upsert_chapter_sync(&mut conn, &meta, &content)?;
        }

        Ok(LockPublishedResponse {
            locked: true,
            status: ChapterStatus::PublishedFrozen,
            sha256: actual_sha,
        })
    })
    .await??;

    Ok(Json(res))
}
