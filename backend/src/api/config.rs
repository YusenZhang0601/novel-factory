use crate::config::models_yaml::ModelsConfig;
use crate::config::NamedTextFile;
use crate::error::AppResult;
use crate::models::review::RunRecord;
use crate::storage::book_fs::{book_dir, list_books_sync, list_runs_for_book_sync};
use crate::AppState;
use axum::{
    extract::{Path, State},
    Json,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use utoipa::ToSchema;

#[derive(Debug, Serialize, ToSchema)]
pub struct HealthResponse {
    pub status: String,
    pub version: String,
    pub data_dir: String,
    pub auth_enabled: bool,
    pub books_count: usize,
    pub uptime_secs: u64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RoleUsageSummary {
    pub role: String,
    pub runs: usize,
    pub input_tokens: u64,
    pub cached_tokens: u64,
    pub output_tokens: u64,
    pub cost_usd: f64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct BookUsageSummary {
    pub book_id: String,
    pub runs: usize,
    pub input_tokens: u64,
    pub cached_tokens: u64,
    pub output_tokens: u64,
    pub cost_usd: f64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct GlobalUsageResponse {
    pub total_input_tokens: u64,
    pub total_cached_tokens: u64,
    pub total_output_tokens: u64,
    pub cache_hit_rate: f64,
    pub total_cost_usd: f64,
    pub by_role: Vec<RoleUsageSummary>,
    pub by_book: Vec<BookUsageSummary>,
    pub recent_runs: Vec<RunRecord>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ModelsConfigResponse {
    pub raw_yaml: String,
    pub parsed: ModelsConfig,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateModelsYamlRequest {
    pub raw_yaml: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PromptsListResponse {
    pub prompts: Vec<NamedTextFile>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SkillsListResponse {
    pub skills: Vec<NamedTextFile>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct GenresListResponse {
    pub genres: Vec<NamedTextFile>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateTextContentRequest {
    pub content: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct UpdatedTextResponse {
    pub name: String,
    pub saved: bool,
    pub lines: usize,
    pub content: String,
}

#[utoipa::path(
    get,
    path = "/api/v1/health",
    responses((status = 200, body = HealthResponse)),
    tag = "System"
)]
pub async fn health(State(state): State<AppState>) -> AppResult<Json<HealthResponse>> {
    let data_dir = state.data_dir.clone();
    let books_count = tokio::task::spawn_blocking(move || {
        list_books_sync(&data_dir).map(|b| b.len()).unwrap_or(0)
    })
    .await
    .unwrap_or(0);

    Ok(Json(HealthResponse {
        status: "ok".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        data_dir: state.data_dir.display().to_string(),
        auth_enabled: state.api_key.is_some(),
        books_count,
        uptime_secs: state.started_at.elapsed().as_secs(),
    }))
}

#[utoipa::path(
    get,
    path = "/api/v1/usage",
    responses((status = 200, body = GlobalUsageResponse)),
    tag = "System"
)]
pub async fn global_usage(State(state): State<AppState>) -> AppResult<Json<GlobalUsageResponse>> {
    let data_dir = state.data_dir.clone();
    let resp = tokio::task::spawn_blocking(move || -> AppResult<GlobalUsageResponse> {
        let books = list_books_sync(&data_dir)?;
        let mut total_in = 0u64;
        let mut total_cached = 0u64;
        let mut total_out = 0u64;
        let mut total_cost = 0.0f64;

        let mut role_map: BTreeMap<String, RoleUsageSummary> = BTreeMap::new();
        let mut book_list: Vec<BookUsageSummary> = Vec::new();
        let mut all_runs: Vec<RunRecord> = Vec::new();

        for b in books {
            if let Ok(bdir) = book_dir(&data_dir, &b.id) {
                let runs = list_runs_for_book_sync(&bdir, None).unwrap_or_default();
                let mut b_in = 0u64;
                let mut b_cached = 0u64;
                let mut b_out = 0u64;
                let mut b_cost = 0.0f64;

                for r in &runs {
                    total_in += r.usage.input_tokens;
                    total_cached += r.usage.cached_tokens;
                    total_out += r.usage.output_tokens;
                    total_cost += r.usage.cost_usd;

                    b_in += r.usage.input_tokens;
                    b_cached += r.usage.cached_tokens;
                    b_out += r.usage.output_tokens;
                    b_cost += r.usage.cost_usd;

                    let re = role_map.entry(r.usage.role.clone()).or_insert(RoleUsageSummary {
                        role: r.usage.role.clone(),
                        runs: 0,
                        input_tokens: 0,
                        cached_tokens: 0,
                        output_tokens: 0,
                        cost_usd: 0.0,
                    });
                    re.runs += 1;
                    re.input_tokens += r.usage.input_tokens;
                    re.cached_tokens += r.usage.cached_tokens;
                    re.output_tokens += r.usage.output_tokens;
                    re.cost_usd += r.usage.cost_usd;
                }

                book_list.push(BookUsageSummary {
                    book_id: b.id,
                    runs: runs.len(),
                    input_tokens: b_in,
                    cached_tokens: b_cached,
                    output_tokens: b_out,
                    cost_usd: b_cost,
                });
                all_runs.extend(runs);
            }
        }

        all_runs.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        all_runs.truncate(50);

        let cache_hit_rate = if total_in > 0 {
            ((total_cached as f64 / total_in as f64) * 1000.0).round() / 10.0
        } else {
            0.0
        };

        Ok(GlobalUsageResponse {
            total_input_tokens: total_in,
            total_cached_tokens: total_cached,
            total_output_tokens: total_out,
            cache_hit_rate,
            total_cost_usd: (total_cost * 100_000.0).round() / 100_000.0,
            by_role: role_map.into_values().collect(),
            by_book: book_list,
            recent_runs: all_runs,
        })
    })
    .await??;

    Ok(Json(resp))
}

#[utoipa::path(
    get,
    path = "/api/v1/config/models",
    responses((status = 200, body = ModelsConfigResponse)),
    tag = "Config"
)]
pub async fn get_models_config(
    State(state): State<AppState>,
) -> AppResult<Json<ModelsConfigResponse>> {
    let snap = state.config.snapshot();
    Ok(Json(ModelsConfigResponse {
        raw_yaml: snap.models_raw_yaml,
        parsed: snap.models,
    }))
}

#[utoipa::path(
    put,
    path = "/api/v1/config/models",
    request_body = UpdateModelsYamlRequest,
    responses((status = 200, body = ModelsConfigResponse)),
    tag = "Config"
)]
pub async fn put_models_config(
    State(state): State<AppState>,
    Json(req): Json<UpdateModelsYamlRequest>,
) -> AppResult<Json<ModelsConfigResponse>> {
    let cfg = state.config.clone();
    let raw = req.raw_yaml.clone();
    let parsed = tokio::task::spawn_blocking(move || cfg.update_models_yaml(&raw)).await??;
    Ok(Json(ModelsConfigResponse {
        raw_yaml: req.raw_yaml,
        parsed,
    }))
}

#[utoipa::path(
    get,
    path = "/api/v1/config/prompts",
    responses((status = 200, body = PromptsListResponse)),
    tag = "Config"
)]
pub async fn get_prompts(State(state): State<AppState>) -> AppResult<Json<PromptsListResponse>> {
    let snap = state.config.snapshot();
    let prompts = snap
        .prompts
        .into_iter()
        .map(|(name, content)| {
            let lines = content.lines().count();
            NamedTextFile {
                name,
                content,
                lines,
            }
        })
        .collect();
    Ok(Json(PromptsListResponse { prompts }))
}

#[utoipa::path(
    put,
    path = "/api/v1/config/prompts/{name}",
    params(("name" = String, Path)),
    request_body = UpdateTextContentRequest,
    responses((status = 200, body = UpdatedTextResponse)),
    tag = "Config"
)]
pub async fn put_prompt(
    State(state): State<AppState>,
    Path(name): Path<String>,
    Json(req): Json<UpdateTextContentRequest>,
) -> AppResult<Json<UpdatedTextResponse>> {
    let lines = req.content.lines().count();
    let content_out = req.content.clone();
    let cfg = state.config.clone();
    let name_c = name.clone();
    tokio::task::spawn_blocking(move || cfg.update_prompt(&name_c, &req.content)).await??;
    Ok(Json(UpdatedTextResponse {
        name,
        saved: true,
        lines,
        content: content_out,
    }))
}

#[utoipa::path(
    get,
    path = "/api/v1/config/skills",
    responses((status = 200, body = SkillsListResponse)),
    tag = "Config"
)]
pub async fn get_skills(State(state): State<AppState>) -> AppResult<Json<SkillsListResponse>> {
    let snap = state.config.snapshot();
    let skills = snap
        .skills
        .into_iter()
        .map(|(name, content)| {
            let lines = content.lines().count();
            NamedTextFile {
                name,
                content,
                lines,
            }
        })
        .collect();
    Ok(Json(SkillsListResponse { skills }))
}

#[utoipa::path(
    put,
    path = "/api/v1/config/skills/{name}",
    params(("name" = String, Path)),
    request_body = UpdateTextContentRequest,
    responses((status = 200, body = UpdatedTextResponse)),
    tag = "Config"
)]
pub async fn put_skill(
    State(state): State<AppState>,
    Path(name): Path<String>,
    Json(req): Json<UpdateTextContentRequest>,
) -> AppResult<Json<UpdatedTextResponse>> {
    let lines = req.content.lines().count();
    let content_out = req.content.clone();
    let cfg = state.config.clone();
    let name_c = name.clone();
    tokio::task::spawn_blocking(move || cfg.update_skill(&name_c, &req.content)).await??;
    Ok(Json(UpdatedTextResponse {
        name,
        saved: true,
        lines,
        content: content_out,
    }))
}

#[utoipa::path(
    get,
    path = "/api/v1/config/genres",
    responses((status = 200, body = GenresListResponse)),
    tag = "Config"
)]
pub async fn get_genres(State(state): State<AppState>) -> AppResult<Json<GenresListResponse>> {
    let snap = state.config.snapshot();
    let genres = snap
        .genres
        .into_iter()
        .map(|(name, content)| {
            let lines = content.lines().count();
            NamedTextFile {
                name,
                content,
                lines,
            }
        })
        .collect();
    Ok(Json(GenresListResponse { genres }))
}

#[utoipa::path(
    put,
    path = "/api/v1/config/genres/{name}",
    params(("name" = String, Path)),
    request_body = UpdateTextContentRequest,
    responses((status = 200, body = UpdatedTextResponse)),
    tag = "Config"
)]
pub async fn put_genre(
    State(state): State<AppState>,
    Path(name): Path<String>,
    Json(req): Json<UpdateTextContentRequest>,
) -> AppResult<Json<UpdatedTextResponse>> {
    let lines = req.content.lines().count();
    let content_out = req.content.clone();
    let cfg = state.config.clone();
    let name_c = name.clone();
    tokio::task::spawn_blocking(move || cfg.update_genre(&name_c, &req.content)).await??;
    Ok(Json(UpdatedTextResponse {
        name,
        saved: true,
        lines,
        content: content_out,
    }))
}
