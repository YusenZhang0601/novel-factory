use crate::error::{AppError, AppResult};
use crate::models::event::WorldEvent;
use crate::models::plan::{ArcPlan, BranchSet, SceneBlueprint, VolumePlan, WorldTickProposal};
use crate::pipeline::workflows::{run_branch_forecast, run_generate_arc, run_world_tick};
use crate::storage::{
    atomic_write_sync,
    book_fs::{
        book_dir, load_arcs_sync, load_blueprint_sync, load_blueprints_sync, load_branches_sync,
        load_volumes_sync, load_world_ticks_sync, save_blueprint_sync,
    },
    events::{append_events_sync, read_events_sync},
    sqlite::{db_path_for, open_db_sync, project_events_sync},
    validate_safe_id,
};
use crate::AppState;
use axum::{
    extract::{Path, State},
    Json,
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Serialize, ToSchema)]
pub struct PlansOverviewResponse {
    pub compass_md: String,
    pub volumes: Vec<VolumePlan>,
    pub arcs: Vec<ArcPlan>,
    pub blueprints: Vec<SceneBlueprint>,
    pub branches: Vec<BranchSet>,
    pub world_ticks: Vec<WorldTickProposal>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateCompassRequest {
    pub compass_md: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SavedResponse {
    pub saved: bool,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct GenerateArcRequest {
    #[serde(default)]
    pub volume_id: Option<String>,
    #[serde(default)]
    pub focus: Option<String>,
    #[serde(default = "default_arc_len")]
    pub num_chapters: u32,
}

fn default_arc_len() -> u32 {
    8
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct BranchForecastRequest {
    pub chapter_index: u32,
    #[serde(default = "default_branch_count")]
    pub num_options: usize,
    #[serde(default)]
    pub prompt_hint: Option<String>,
}

fn default_branch_count() -> usize {
    3
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SelectBranchRequest {
    pub option_id: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SelectBranchResponse {
    pub selected_option_id: String,
    pub blueprint: SceneBlueprint,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct WorldTickRequest {
    pub from_world_time: f64,
    pub to_world_time: f64,
    #[serde(default)]
    pub focus_factions: Vec<String>,
    #[serde(default)]
    pub trigger_reason: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ApproveWorldTickRequest {
    #[serde(default)]
    pub event_ids: Option<Vec<String>>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ApproveWorldTickResponse {
    pub committed_count: usize,
    pub events: Vec<WorldEvent>,
}

#[utoipa::path(
    get,
    path = "/api/v1/books/{id}/plans",
    params(("id" = String, Path, description = "Book ID")),
    responses((status = 200, body = PlansOverviewResponse)),
    tag = "Planner"
)]
pub async fn get_plans(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> AppResult<Json<PlansOverviewResponse>> {
    let data_dir = state.data_dir.clone();
    let out = tokio::task::spawn_blocking(move || -> AppResult<PlansOverviewResponse> {
        let dir = book_dir(&data_dir, &id)?;
        let compass_md = std::fs::read_to_string(dir.join("compass.md")).unwrap_or_default();
        let volumes = load_volumes_sync(&dir)?;
        let arcs = load_arcs_sync(&dir)?;
        let blueprints = load_blueprints_sync(&dir)?;
        let events = read_events_sync(&dir.join("events.jsonl"))?;
        let mut branches = load_branches_sync(&dir)?;
        for b in &mut branches {
            if b.base_event_count < events.len() && b.selected_option_id.is_none() {
                b.stale = true;
            }
        }
        let world_ticks = load_world_ticks_sync(&dir)?;
        Ok(PlansOverviewResponse {
            compass_md,
            volumes,
            arcs,
            blueprints,
            branches,
            world_ticks,
        })
    })
    .await??;
    Ok(Json(out))
}

#[utoipa::path(
    put,
    path = "/api/v1/books/{id}/plans/compass",
    params(("id" = String, Path, description = "Book ID")),
    request_body = UpdateCompassRequest,
    responses((status = 200, body = SavedResponse)),
    tag = "Planner"
)]
pub async fn put_compass(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<UpdateCompassRequest>,
) -> AppResult<Json<SavedResponse>> {
    let data_dir = state.data_dir.clone();
    tokio::task::spawn_blocking(move || -> AppResult<()> {
        let dir = book_dir(&data_dir, &id)?;
        atomic_write_sync(&dir.join("compass.md"), req.compass_md.as_bytes())
    })
    .await??;
    Ok(Json(SavedResponse { saved: true }))
}

#[utoipa::path(
    put,
    path = "/api/v1/books/{id}/plans/volume/{vol_id}",
    params(("id" = String, Path), ("vol_id" = String, Path)),
    request_body = VolumePlan,
    responses((status = 200, body = VolumePlan)),
    tag = "Planner"
)]
pub async fn put_volume(
    State(state): State<AppState>,
    Path((id, vol_id)): Path<(String, String)>,
    Json(mut vol): Json<VolumePlan>,
) -> AppResult<Json<VolumePlan>> {
    validate_safe_id(&vol_id, "volume_id")?;
    vol.id = vol_id.clone();
    let data_dir = state.data_dir.clone();
    let vol_c = vol.clone();
    tokio::task::spawn_blocking(move || -> AppResult<()> {
        let dir = book_dir(&data_dir, &id)?;
        let bytes = serde_json::to_vec_pretty(&vol_c)?;
        atomic_write_sync(&dir.join("plans/volumes").join(format!("{vol_id}.json")), &bytes)
    })
    .await??;
    Ok(Json(vol))
}

#[utoipa::path(
    put,
    path = "/api/v1/books/{id}/plans/arc/{arc_id}",
    params(("id" = String, Path), ("arc_id" = String, Path)),
    request_body = ArcPlan,
    responses((status = 200, body = ArcPlan)),
    tag = "Planner"
)]
pub async fn put_arc(
    State(state): State<AppState>,
    Path((id, arc_id)): Path<(String, String)>,
    Json(mut arc): Json<ArcPlan>,
) -> AppResult<Json<ArcPlan>> {
    validate_safe_id(&arc_id, "arc_id")?;
    arc.id = arc_id.clone();
    let data_dir = state.data_dir.clone();
    let arc_c = arc.clone();
    tokio::task::spawn_blocking(move || -> AppResult<()> {
        let dir = book_dir(&data_dir, &id)?;
        let bytes = serde_json::to_vec_pretty(&arc_c)?;
        atomic_write_sync(&dir.join("plans/arcs").join(format!("{arc_id}.json")), &bytes)
    })
    .await??;
    Ok(Json(arc))
}

#[utoipa::path(
    post,
    path = "/api/v1/books/{id}/plans/arc/generate",
    params(("id" = String, Path)),
    request_body = GenerateArcRequest,
    responses((status = 200, body = ArcPlan)),
    tag = "Planner"
)]
pub async fn generate_arc(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<GenerateArcRequest>,
) -> AppResult<Json<ArcPlan>> {
    let vol_id = req.volume_id.unwrap_or_else(|| "vol_1".to_string());
    let arc = run_generate_arc(
        &state.data_dir,
        &state.config,
        &state.llm,
        &id,
        &vol_id,
        req.focus.as_deref(),
        req.num_chapters,
    )
    .await?;

    let data_dir = state.data_dir.clone();
    let arc_c = arc.clone();
    tokio::task::spawn_blocking(move || -> AppResult<()> {
        let dir = book_dir(&data_dir, &id)?;
        let bytes = serde_json::to_vec_pretty(&arc_c)?;
        atomic_write_sync(&dir.join("plans/arcs").join(format!("{}.json", arc_c.id)), &bytes)
    })
    .await??;
    Ok(Json(arc))
}

#[utoipa::path(
    get,
    path = "/api/v1/books/{id}/chapters/{n}/blueprint",
    params(("id" = String, Path), ("n" = u32, Path)),
    responses((status = 200, body = SceneBlueprint)),
    tag = "Planner"
)]
pub async fn get_blueprint(
    State(state): State<AppState>,
    Path((id, n)): Path<(String, u32)>,
) -> AppResult<Json<SceneBlueprint>> {
    let data_dir = state.data_dir.clone();
    let bp = tokio::task::spawn_blocking(move || -> AppResult<SceneBlueprint> {
        let dir = book_dir(&data_dir, &id)?;
        Ok(load_blueprint_sync(&dir, n)?.unwrap_or_else(|| {
            let mut empty = SceneBlueprint::empty(n);
            empty.world_time = crate::storage::book_fs::infer_default_world_time_sync(&dir, n);
            empty
        }))
    })
    .await??;
    Ok(Json(bp))
}

#[utoipa::path(
    put,
    path = "/api/v1/books/{id}/chapters/{n}/blueprint",
    params(("id" = String, Path), ("n" = u32, Path)),
    request_body = SceneBlueprint,
    responses((status = 200, body = SceneBlueprint)),
    tag = "Planner"
)]
pub async fn put_blueprint(
    State(state): State<AppState>,
    Path((id, n)): Path<(String, u32)>,
    Json(mut bp): Json<SceneBlueprint>,
) -> AppResult<Json<SceneBlueprint>> {
    bp.chapter_index = n;
    let data_dir = state.data_dir.clone();
    let bp_c = bp.clone();
    tokio::task::spawn_blocking(move || -> AppResult<()> {
        let dir = book_dir(&data_dir, &id)?;
        save_blueprint_sync(&dir, &bp_c)
    })
    .await??;
    Ok(Json(bp))
}

#[utoipa::path(
    post,
    path = "/api/v1/books/{id}/branches/forecast",
    params(("id" = String, Path)),
    request_body = BranchForecastRequest,
    responses((status = 200, body = BranchSet)),
    tag = "Planner"
)]
pub async fn forecast_branches(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<BranchForecastRequest>,
) -> AppResult<Json<BranchSet>> {
    let branch_set = run_branch_forecast(
        &state.data_dir,
        &state.config,
        &state.llm,
        &id,
        req.chapter_index,
        req.num_options,
        req.prompt_hint.as_deref(),
    )
    .await?;

    let data_dir = state.data_dir.clone();
    let bs_c = branch_set.clone();
    tokio::task::spawn_blocking(move || -> AppResult<()> {
        let dir = book_dir(&data_dir, &id)?;
        let bytes = serde_json::to_vec_pretty(&bs_c)?;
        atomic_write_sync(
            &dir.join("plans/branches").join(format!("{}.json", bs_c.id)),
            &bytes,
        )
    })
    .await??;

    Ok(Json(branch_set))
}

#[utoipa::path(
    post,
    path = "/api/v1/books/{id}/branches/{branch_set_id}/select",
    params(("id" = String, Path), ("branch_set_id" = String, Path)),
    request_body = SelectBranchRequest,
    responses((status = 200, body = SelectBranchResponse)),
    tag = "Planner"
)]
pub async fn select_branch(
    State(state): State<AppState>,
    Path((id, branch_set_id)): Path<(String, String)>,
    Json(req): Json<SelectBranchRequest>,
) -> AppResult<Json<SelectBranchResponse>> {
    validate_safe_id(&branch_set_id, "branch_set_id")?;
    let data_dir = state.data_dir.clone();

    let resp = tokio::task::spawn_blocking(move || -> AppResult<SelectBranchResponse> {
        let dir = book_dir(&data_dir, &id)?;
        let p = dir
            .join("plans/branches")
            .join(format!("{branch_set_id}.json"));
        if !p.exists() {
            return Err(AppError::NotFound(format!(
                "BranchSet '{branch_set_id}' not found"
            )));
        }
        let mut bs: BranchSet = serde_json::from_str(&std::fs::read_to_string(&p)?)?;
        let opt = bs
            .options
            .iter()
            .find(|o| o.id == req.option_id)
            .cloned()
            .ok_or_else(|| {
                AppError::NotFound(format!("Option '{}' not found in branch set", req.option_id))
            })?;
        bs.selected_option_id = Some(req.option_id.clone());
        atomic_write_sync(&p, &serde_json::to_vec_pretty(&bs)?)?;
        save_blueprint_sync(&dir, &opt.blueprint_draft)?;
        Ok(SelectBranchResponse {
            selected_option_id: req.option_id,
            blueprint: opt.blueprint_draft,
        })
    })
    .await??;

    Ok(Json(resp))
}

#[utoipa::path(
    post,
    path = "/api/v1/books/{id}/world-tick",
    params(("id" = String, Path)),
    request_body = WorldTickRequest,
    responses((status = 200, body = WorldTickProposal)),
    tag = "Planner"
)]
pub async fn trigger_world_tick(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<WorldTickRequest>,
) -> AppResult<Json<WorldTickProposal>> {
    let tick = run_world_tick(
        &state.data_dir,
        &state.config,
        &state.llm,
        &id,
        req.from_world_time,
        req.to_world_time,
        &req.focus_factions,
        req.trigger_reason.as_deref(),
    )
    .await?;

    let data_dir = state.data_dir.clone();
    let tick_c = tick.clone();
    tokio::task::spawn_blocking(move || -> AppResult<()> {
        let dir = book_dir(&data_dir, &id)?;
        let bytes = serde_json::to_vec_pretty(&tick_c)?;
        atomic_write_sync(
            &dir.join("plans/world_ticks").join(format!("{}.json", tick_c.id)),
            &bytes,
        )
    })
    .await??;

    Ok(Json(tick))
}

#[utoipa::path(
    post,
    path = "/api/v1/books/{id}/world-tick/{tick_id}/approve",
    params(("id" = String, Path), ("tick_id" = String, Path)),
    request_body = ApproveWorldTickRequest,
    responses((status = 200, body = ApproveWorldTickResponse)),
    tag = "Planner"
)]
pub async fn approve_world_tick(
    State(state): State<AppState>,
    Path((id, tick_id)): Path<(String, String)>,
    Json(req): Json<ApproveWorldTickRequest>,
) -> AppResult<Json<ApproveWorldTickResponse>> {
    validate_safe_id(&tick_id, "tick_id")?;
    let lock = state.locks.lock_for(&id).await;
    let _guard = lock.lock().await;
    let data_dir = state.data_dir.clone();

    let out = tokio::task::spawn_blocking(move || -> AppResult<ApproveWorldTickResponse> {
        let dir = book_dir(&data_dir, &id)?;
        let p = dir.join("plans/world_ticks").join(format!("{tick_id}.json"));
        if !p.exists() {
            return Err(AppError::NotFound(format!("WorldTick '{tick_id}' not found")));
        }
        let mut tick: WorldTickProposal = serde_json::from_str(&std::fs::read_to_string(&p)?)?;
        let chosen: Vec<WorldEvent> = match req.event_ids {
            Some(ref ids) => tick
                .proposed_events
                .iter()
                .filter(|e| ids.contains(&e.id))
                .cloned()
                .collect(),
            None => tick.proposed_events.clone(),
        };

        append_events_sync(&dir.join("events.jsonl"), &chosen)?;
        let mut conn = open_db_sync(&db_path_for(&dir))?;
        project_events_sync(&mut conn, &chosen)?;

        tick.status = "approved".to_string();
        atomic_write_sync(&p, &serde_json::to_vec_pretty(&tick)?)?;

        Ok(ApproveWorldTickResponse {
            committed_count: chosen.len(),
            events: chosen,
        })
    })
    .await??;

    Ok(Json(out))
}
