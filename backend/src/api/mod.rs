pub mod books;
pub mod config;
pub mod planner;
pub mod references;
pub mod short_story;
pub mod studio;
pub mod world;

use crate::error::AppError;
use crate::AppState;
use axum::{
    extract::{Request, State},
    http::{header, StatusCode, Uri},
    middleware::{self, Next},
    response::{Html, IntoResponse, Response},
    routing::{get, post, put},
    Json, Router,
};
use tower_http::cors::{Any, CorsLayer};
use utoipa::OpenApi;

#[cfg(feature = "embed-frontend")]
#[derive(rust_embed::Embed)]
#[folder = "../frontend/dist"]
struct EmbeddedFrontend;

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Novel Factory API",
        version = "0.2.1",
        description = "Stateless Rust World-Simulation (Fabula) & Narrative Craft (Sjuzhet) API — Dual-Citizen Human/Agent Workbench",
        license(name = "AGPL-3.0-or-later")
    ),
    paths(
        config::health,
        config::global_usage,
        books::list_books,
        books::create_book,
        books::get_book,
        books::delete_book,
        books::import_book,
        books::rebuild_index,
        books::export_book,
        books::publish_queue,
        books::lock_published,
        planner::get_plans,
        planner::put_compass,
        planner::put_volume,
        planner::put_arc,
        planner::generate_arc,
        planner::get_blueprint,
        planner::put_blueprint,
        planner::forecast_branches,
        planner::select_branch,
        planner::trigger_world_tick,
        planner::approve_world_tick,
        studio::list_chapters,
        studio::get_chapter,
        studio::put_chapter,
        studio::reopen_chapter,
        studio::get_context_pack,
        studio::draft_chapter_sse,
        studio::review_chapter,
        studio::cut_diff_chapter,
        studio::annotate_revise_chapter,
        studio::extract_events_chapter,
        studio::commit_chapter,
        studio::quick_finalize_chapter,
        studio::get_chapter_workspace_state,
        studio::start_forecast_task,
        studio::start_draft_task,
        studio::start_polish_task,
        studio::start_finalize_task,
        studio::cancel_chapter_task,
        studio::dismiss_chapter_task,
        studio::cruise_start,
        studio::cruise_status,
        studio::cruise_pause,
        studio::cruise_resume,
        studio::cruise_stop,
        studio::cruise_steer,
        world::get_canon,
        world::put_world_laws,
        world::put_locations,
        world::put_style_bible,
        world::put_faction,
        world::put_character,
        world::get_world_state,
        world::get_secrets,
        world::get_foreshadows,
        world::get_concepts,
        world::get_impact,
        world::get_events,
        short_story::get_short_plan,
        short_story::put_short_plan,
        short_story::draft_short_sse,
        short_story::polish_short,
        short_story::promote_short_to_long,
        references::list_references,
        references::create_reference,
        references::get_reference,
        references::analyze_reference_sse,
        references::bind_references,
        config::get_models_config,
        config::put_models_config,
        config::get_prompts,
        config::put_prompt,
        config::get_skills,
        config::put_skill,
        config::get_genres,
        config::put_genre,
    ),
    components(schemas(
        crate::error::ErrorBody,
        crate::models::book::BookKind,
        crate::models::book::ChapterStatus,
        crate::models::book::BookConfig,
        crate::models::book::ChapterMeta,
        crate::models::book::BookSummary,
        crate::models::book::BookDetail,
        crate::models::canon::CalendarSpec,
        crate::models::canon::WorldLawRule,
        crate::models::canon::WorldLaws,
        crate::models::canon::LocationNode,
        crate::models::canon::TravelEdge,
        crate::models::canon::LocationGraph,
        crate::models::canon::Faction,
        crate::models::canon::PersonalitySliders,
        crate::models::canon::CharacterTimelineMilestone,
        crate::models::canon::Character,
        crate::models::canon::CanonBundle,
        crate::models::event::EventType,
        crate::models::event::WorldEvent,
        crate::models::plan::VolumePlan,
        crate::models::plan::ArcPlan,
        crate::models::plan::SceneItem,
        crate::models::plan::SceneBlueprint,
        crate::models::plan::BranchOption,
        crate::models::plan::BranchSet,
        crate::models::plan::WorldTickProposal,
        crate::models::plan::EmotionBeat,
        crate::models::plan::ShortStoryPlan,
        crate::models::review::Severity,
        crate::models::review::DiagnosticIssue,
        crate::models::review::SepiaPassResult,
        crate::models::review::SepiaFinding,
        crate::models::review::ReaderReaction,
        crate::models::review::UsageMetrics,
        crate::models::review::SolverSummary,
        crate::models::review::ReviewReport,
        crate::models::review::DiffHunk,
        crate::models::review::InlineAnnotation,
        crate::models::review::AffectedChapter,
        crate::models::review::ImpactReport,
        crate::models::review::RunRecord,
        crate::models::reference::ReferenceMeta,
        crate::models::reference::ReferenceChunk,
        crate::config::NamedTextFile,
        crate::config::models_yaml::LlmProtocol,
        crate::config::models_yaml::ModelPricing,
        crate::config::models_yaml::ProviderConfig,
        crate::config::models_yaml::RoleRoute,
        crate::config::models_yaml::ModelsConfig,
        crate::storage::sqlite::FtsHit,
        crate::storage::sqlite::RebuildStats,
        crate::storage::importer::ImportChapterInput,
        crate::storage::importer::ImportBookRequest,
        crate::storage::importer::ImportBookResponse,
        crate::world::replay::CharacterSnapshot,
        crate::world::replay::FactionSnapshot,
        crate::world::replay::LocationSnapshot,
        crate::world::replay::ItemSnapshot,
        crate::world::replay::WorldStateSnapshot,
        crate::world::replay::CharKnowledgeRecord,
        crate::world::replay::SecretEntry,
        crate::world::replay::ForeshadowHistoryItem,
        crate::world::replay::ForeshadowEntry,
        crate::world::replay::ConceptEntry,
        crate::pipeline::context_pack::ContextSection,
        crate::pipeline::context_pack::ContextPack,
        crate::pipeline::cruise::CruiseLogEntry,
        crate::pipeline::cruise::CruiseState,
        crate::pipeline::tasks::ChapterTaskState,
        crate::pipeline::tasks::ChapterWorkspaceState,
        books::BooksListResponse,
        books::CreateBookRequest,
        books::DeletedResponse,
        books::PublishQueueResponse,
        books::LockPublishedRequest,
        books::LockPublishedResponse,
        planner::PlansOverviewResponse,
        planner::UpdateCompassRequest,
        planner::SavedResponse,
        planner::GenerateArcRequest,
        planner::BranchForecastRequest,
        planner::SelectBranchRequest,
        planner::SelectBranchResponse,
        planner::WorldTickRequest,
        planner::ApproveWorldTickRequest,
        planner::ApproveWorldTickResponse,
        studio::ChaptersListResponse,
        studio::ChapterDetailResponse,
        studio::SaveChapterRequest,
        studio::ReopenChapterRequest,
        studio::ReopenChapterResponse,
        studio::DraftChapterRequest,
        studio::ReviewChapterRequest,
        studio::CutDiffRequest,
        studio::CutDiffResponse,
        studio::AnnotateReviseRequest,
        studio::AnnotateReviseResponse,
        studio::ExtractEventsResponse,
        studio::CommitChapterRequest,
        studio::CommitChapterResponse,
        studio::QuickFinalizeRequest,
        studio::QuickFinalizeResponse,
        studio::StartForecastTaskRequest,
        studio::StartDraftTaskRequest,
        studio::StartPolishTaskRequest,
        studio::DismissTaskResponse,
        studio::CruiseStartRequest,
        studio::CruiseSteerRequest,
        studio::CruiseSteerResponse,
        world::StyleBibleUpdate,
        world::SecretsResponse,
        world::ForeshadowsResponse,
        world::ConceptsResponse,
        world::EventsResponse,
        short_story::ShortPolishResponse,
        short_story::PromoteShortRequest,
        references::ReferencesListResponse,
        references::CreateReferenceRequest,
        references::ReferenceDetailResponse,
        references::BindReferencesRequest,
        references::BindReferencesResponse,
        config::HealthResponse,
        config::RoleUsageSummary,
        config::BookUsageSummary,
        config::GlobalUsageResponse,
        config::ModelsConfigResponse,
        config::UpdateModelsYamlRequest,
        config::PromptsListResponse,
        config::SkillsListResponse,
        config::GenresListResponse,
        config::UpdateTextContentRequest,
        config::UpdatedTextResponse,
    ))
)]
pub struct ApiDoc;

async fn openapi_json() -> impl IntoResponse {
    Json(ApiDoc::openapi())
}

async fn docs_html() -> Html<&'static str> {
    Html(
        r#"<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>Novel Factory API Docs</title>
  <style>
    body { margin: 0; font-family: system-ui, -apple-system, sans-serif; background: #0f172a; color: #e2e8f0; }
    .fallback { max-width: 960px; margin: 2rem auto; padding: 1.5rem; }
    a { color: #38bdf8; }
    pre { background: #1e293b; padding: 1rem; border-radius: 8px; overflow: auto; font-size: 13px; }
  </style>
</head>
<body>
  <script id="api-reference" data-url="/openapi.json"></script>
  <script src="https://cdn.jsdelivr.net/npm/@scalar/api-reference"></script>
  <noscript>
    <div class="fallback">
      <h1>Novel Factory OpenAPI 3.1</h1>
      <p>Download raw spec at <a href="/openapi.json">/openapi.json</a>.</p>
    </div>
  </noscript>
</body>
</html>"#,
    )
}

/// Optional Bearer Auth guard (enabled ONLY when `NOVEL_FACTORY_API_KEY` env var is non-empty).
/// `/api/v1/health`, `/openapi.json`, `/docs`, and frontend static assets remain accessible.
async fn optional_bearer_guard(
    State(state): State<AppState>,
    req: Request,
    next: Next,
) -> Result<Response, AppError> {
    if let Some(ref expected) = state.api_key {
        let path = req.uri().path();
        if path.starts_with("/api/v1/") && path != "/api/v1/health" {
            let auth = req
                .headers()
                .get(header::AUTHORIZATION)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("");
            let token = auth.strip_prefix("Bearer ").unwrap_or("");
            if token != expected.as_str() {
                return Err(AppError::Unauthorized(
                    "Missing or invalid Bearer token (NOVEL_FACTORY_API_KEY is enabled)".to_string(),
                ));
            }
        }
    }
    Ok(next.run(req).await)
}

/// Serves embedded `frontend/dist` (when built with `--features embed-frontend`) or disk `frontend_dir` with SPA fallback.
async fn serve_spa(State(state): State<AppState>, uri: Uri) -> Response {
    let raw_path = uri.path().trim_start_matches('/');
    // Never serve SPA HTML for unknown `/api/...` routes!
    if raw_path.starts_with("api/") {
        return (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({
                "code": "NOT_FOUND",
                "message": format!("API endpoint '/{raw_path}' not found")
            })),
        )
            .into_response();
    }

    // Reject backslashes (Windows path separator traversal) and unsafe path components upfront
    if raw_path.contains('\\') {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({
                "code": "INVALID_PATH",
                "message": "Backslash path separators are forbidden"
            })),
        )
            .into_response();
    }
    let rel_path = std::path::Path::new(raw_path);
    for comp in rel_path.components() {
        if matches!(
            comp,
            std::path::Component::ParentDir
                | std::path::Component::RootDir
                | std::path::Component::Prefix(_)
        ) {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({
                    "code": "INVALID_PATH",
                    "message": "Path traversal components are forbidden"
                })),
            )
                .into_response();
        }
    }

    // 1. Try disk frontend directory first if configured and present (with canonical path jail)
    if let Some(ref fdir) = state.frontend_dir {
        if let Ok(canon_fdir) = fdir.canonicalize() {
            let candidate = if raw_path.is_empty() {
                canon_fdir.join("index.html")
            } else {
                let p = canon_fdir.join(rel_path);
                match p.canonicalize() {
                    Ok(cp) if cp.is_file() && cp.starts_with(&canon_fdir) => cp,
                    _ => canon_fdir.join("index.html"),
                }
            };
            if let Ok(canon_cand) = candidate.canonicalize() {
                if canon_cand.starts_with(&canon_fdir) {
                    if let Ok(bytes) = tokio::fs::read(&canon_cand).await {
                        let mime = mime_guess::from_path(&canon_cand)
                            .first_or_octet_stream()
                            .to_string();
                        return ([(header::CONTENT_TYPE, mime)], bytes).into_response();
                    }
                }
            }
        }
    }

    // 2. Try compiled-in rust-embed assets
    #[cfg(feature = "embed-frontend")]
    {
        let target = if raw_path.is_empty() {
            "index.html"
        } else {
            raw_path
        };
        if let Some(file) = EmbeddedFrontend::get(target) {
            let mime = mime_guess::from_path(target)
                .first_or_octet_stream()
                .to_string();
            return ([(header::CONTENT_TYPE, mime)], file.data.into_owned()).into_response();
        }
        if let Some(index) = EmbeddedFrontend::get("index.html") {
            return (
                [(header::CONTENT_TYPE, "text/html; charset=utf-8".to_string())],
                index.data.into_owned(),
            )
                .into_response();
        }
    }

    (
        StatusCode::OK,
        Html(
            "<h1>Novel Factory API Kernel</h1><p>Frontend assets not mounted. Visit <a href=\"/docs\">/docs</a> or <a href=\"/openapi.json\">/openapi.json</a>.</p>",
        ),
    )
        .into_response()
}

pub fn build_router(state: AppState) -> Router {
    let api_routes = Router::new()
        // System & Health
        .route("/health", get(config::health))
        .route("/usage", get(config::global_usage))
        // Books & Importer & Export & Publish Bridge
        .route("/books", get(books::list_books).post(books::create_book))
        .route("/books/import", post(books::import_book))
        .route("/books/{id}", get(books::get_book).delete(books::delete_book))
        .route("/books/{id}/rebuild-index", post(books::rebuild_index))
        .route("/books/{id}/export", get(books::export_book))
        .route("/books/{id}/publish-queue", get(books::publish_queue))
        .route(
            "/books/{id}/chapters/{n}/lock-published",
            post(books::lock_published),
        )
        // Planner, Compass, Branches, WorldTick
        .route("/books/{id}/plans", get(planner::get_plans))
        .route("/books/{id}/plans/compass", put(planner::put_compass))
        .route(
            "/books/{id}/plans/volume/{vol_id}",
            put(planner::put_volume),
        )
        .route("/books/{id}/plans/arc/{arc_id}", put(planner::put_arc))
        .route(
            "/books/{id}/plans/arc/generate",
            post(planner::generate_arc),
        )
        .route(
            "/books/{id}/chapters/{n}/blueprint",
            get(planner::get_blueprint).put(planner::put_blueprint),
        )
        .route(
            "/books/{id}/branches/forecast",
            post(planner::forecast_branches),
        )
        .route(
            "/books/{id}/branches/{branch_set_id}/select",
            post(planner::select_branch),
        )
        .route("/books/{id}/world-tick", post(planner::trigger_world_tick))
        .route(
            "/books/{id}/world-tick/{tick_id}/approve",
            post(planner::approve_world_tick),
        )
        // Chapter Studio, SSE, Review, Diffs, Commit, Auto Cruise
        .route("/books/{id}/chapters", get(studio::list_chapters))
        .route(
            "/books/{id}/chapters/{n}",
            get(studio::get_chapter).put(studio::put_chapter),
        )
        .route(
            "/books/{id}/chapters/{n}/reopen",
            post(studio::reopen_chapter),
        )
        .route(
            "/books/{id}/chapters/{n}/context-pack",
            get(studio::get_context_pack),
        )
        .route(
            "/books/{id}/chapters/{n}/draft",
            post(studio::draft_chapter_sse),
        )
        .route(
            "/books/{id}/chapters/{n}/review",
            post(studio::review_chapter),
        )
        .route(
            "/books/{id}/chapters/{n}/cut-diff",
            post(studio::cut_diff_chapter),
        )
        .route(
            "/books/{id}/chapters/{n}/annotate-revise",
            post(studio::annotate_revise_chapter),
        )
        .route(
            "/books/{id}/chapters/{n}/extract-events",
            post(studio::extract_events_chapter),
        )
        .route(
            "/books/{id}/chapters/{n}/commit",
            post(studio::commit_chapter),
        )
        .route(
            "/books/{id}/chapters/{n}/quick-finalize",
            post(studio::quick_finalize_chapter),
        )
        .route(
            "/books/{id}/chapters/{n}/workspace-state",
            get(studio::get_chapter_workspace_state),
        )
        .route(
            "/books/{id}/chapters/{n}/tasks/forecast",
            post(studio::start_forecast_task),
        )
        .route(
            "/books/{id}/chapters/{n}/tasks/draft",
            post(studio::start_draft_task),
        )
        .route(
            "/books/{id}/chapters/{n}/tasks/polish",
            post(studio::start_polish_task),
        )
        .route(
            "/books/{id}/chapters/{n}/tasks/finalize",
            post(studio::start_finalize_task),
        )
        .route(
            "/books/{id}/chapters/{n}/tasks/{kind}/cancel",
            post(studio::cancel_chapter_task),
        )
        .route(
            "/books/{id}/chapters/{n}/tasks/{kind}/dismiss",
            post(studio::dismiss_chapter_task),
        )
        .route("/books/{id}/cruise/start", post(studio::cruise_start))
        .route("/books/{id}/cruise/status", get(studio::cruise_status))
        .route("/books/{id}/cruise/pause", post(studio::cruise_pause))
        .route("/books/{id}/cruise/resume", post(studio::cruise_resume))
        .route("/books/{id}/cruise/stop", post(studio::cruise_stop))
        .route("/books/{id}/cruise/steer", post(studio::cruise_steer))
        // World Engine, Time-Slider Replay, Secrets, Foreshadows, Concepts, Impact, Canon
        .route("/books/{id}/canon", get(world::get_canon))
        .route("/books/{id}/canon/world-laws", put(world::put_world_laws))
        .route("/books/{id}/canon/locations", put(world::put_locations))
        .route("/books/{id}/canon/style-bible", put(world::put_style_bible))
        .route(
            "/books/{id}/canon/factions/{fid}",
            put(world::put_faction),
        )
        .route(
            "/books/{id}/canon/characters/{cid}",
            put(world::put_character),
        )
        .route("/books/{id}/state", get(world::get_world_state))
        .route("/books/{id}/secrets", get(world::get_secrets))
        .route("/books/{id}/foreshadows", get(world::get_foreshadows))
        .route("/books/{id}/concepts", get(world::get_concepts))
        .route("/books/{id}/impact", get(world::get_impact))
        .route("/books/{id}/events", get(world::get_events))
        // Short-Story Workshop
        .route(
            "/books/{id}/short",
            get(short_story::get_short_plan).put(short_story::put_short_plan),
        )
        .route("/books/{id}/short/draft", post(short_story::draft_short_sse))
        .route("/books/{id}/short/polish", post(short_story::polish_short))
        .route(
            "/books/{id}/short/promote",
            post(short_story::promote_short_to_long),
        )
        // Book Deconstructor & Reference Library
        .route(
            "/references",
            get(references::list_references).post(references::create_reference),
        )
        .route("/references/{ref_id}", get(references::get_reference))
        .route(
            "/references/{ref_id}/analyze",
            post(references::analyze_reference_sse),
        )
        .route(
            "/books/{id}/references/bind",
            post(references::bind_references),
        )
        // Hot-Reload Craft & Model Config
        .route(
            "/config/models",
            get(config::get_models_config).put(config::put_models_config),
        )
        .route("/config/prompts", get(config::get_prompts))
        .route("/config/prompts/{name}", put(config::put_prompt))
        .route("/config/skills", get(config::get_skills))
        .route("/config/skills/{name}", put(config::put_skill))
        .route("/config/genres", get(config::get_genres))
        .route("/config/genres/{name}", put(config::put_genre));

    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    Router::new()
        .nest("/api/v1", api_routes)
        .route("/openapi.json", get(openapi_json))
        .route("/docs", get(docs_html))
        .fallback(serve_spa)
        .layer(middleware::from_fn_with_state(
            state.clone(),
            optional_bearer_guard,
        ))
        .layer(cors)
        .with_state(state)
}
