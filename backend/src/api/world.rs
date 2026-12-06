use crate::error::{AppError, AppResult};
use crate::models::canon::{CanonBundle, Character, Faction, LocationGraph, WorldLaws};
use crate::models::event::WorldEvent;
use crate::models::review::ImpactReport;
use crate::storage::{
    atomic_write_sync,
    book_fs::{book_dir, load_canon_sync},
    events::read_events_sync,
    validate_safe_id,
};
use crate::world::replay::{
    analyze_chapter_impact, replay_concepts, replay_foreshadow_ledger, replay_secrets_matrix,
    replay_world_state, ConceptEntry, ForeshadowEntry, SecretEntry, SliceQuery, WorldStateSnapshot,
};
use crate::AppState;
use axum::{
    extract::{Path, Query, State},
    Json,
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Deserialize)]
pub struct SliceParams {
    pub chapter: Option<u32>,
    pub world_time: Option<f64>,
}

impl SliceParams {
    fn to_slice_query(&self, events: &[WorldEvent]) -> SliceQuery {
        match (self.chapter, self.world_time) {
            (Some(c), Some(t)) => SliceQuery::Dual {
                chapter: c,
                world_time: t,
            },
            (None, Some(t)) => SliceQuery::WorldTime(t),
            (Some(c), None) => SliceQuery::Chapter(c),
            (None, None) => {
                let latest = events.iter().map(|e| e.chapter_index).max().unwrap_or(0);
                SliceQuery::Chapter(latest)
            }
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct ImpactParams {
    pub chapter: u32,
}

#[derive(Debug, Deserialize)]
pub struct EventsParams {
    pub chapter: Option<u32>,
    #[serde(default = "default_events_limit")]
    pub limit: usize,
}

fn default_events_limit() -> usize {
    200
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct StyleBibleUpdate {
    pub style_bible_md: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SecretsResponse {
    pub secrets: Vec<SecretEntry>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ForeshadowsResponse {
    pub foreshadows: Vec<ForeshadowEntry>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ConceptsResponse {
    pub concepts: Vec<ConceptEntry>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct EventsResponse {
    pub events: Vec<WorldEvent>,
}

#[utoipa::path(
    get,
    path = "/api/v1/books/{id}/canon",
    params(("id" = String, Path)),
    responses((status = 200, body = CanonBundle)),
    tag = "World"
)]
pub async fn get_canon(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> AppResult<Json<CanonBundle>> {
    let data_dir = state.data_dir.clone();
    let canon = tokio::task::spawn_blocking(move || -> AppResult<CanonBundle> {
        let dir = book_dir(&data_dir, &id)?;
        load_canon_sync(&dir)
    })
    .await??;
    Ok(Json(canon))
}

#[utoipa::path(
    put,
    path = "/api/v1/books/{id}/canon/world-laws",
    params(("id" = String, Path)),
    request_body = WorldLaws,
    responses((status = 200, body = WorldLaws)),
    tag = "World"
)]
pub async fn put_world_laws(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(laws): Json<WorldLaws>,
) -> AppResult<Json<WorldLaws>> {
    let data_dir = state.data_dir.clone();
    let laws_c = laws.clone();
    tokio::task::spawn_blocking(move || -> AppResult<()> {
        let dir = book_dir(&data_dir, &id)?;
        let raw = toml::to_string_pretty(&laws_c)
            .map_err(|e| AppError::Internal(format!("Serialize world_laws: {e}")))?;
        atomic_write_sync(&dir.join("canon/world_laws.toml"), raw.as_bytes())
    })
    .await??;
    Ok(Json(laws))
}

#[utoipa::path(
    put,
    path = "/api/v1/books/{id}/canon/locations",
    params(("id" = String, Path)),
    request_body = LocationGraph,
    responses((status = 200, body = LocationGraph)),
    tag = "World"
)]
pub async fn put_locations(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(locs): Json<LocationGraph>,
) -> AppResult<Json<LocationGraph>> {
    let data_dir = state.data_dir.clone();
    let locs_c = locs.clone();
    tokio::task::spawn_blocking(move || -> AppResult<()> {
        let dir = book_dir(&data_dir, &id)?;
        let raw = toml::to_string_pretty(&locs_c)
            .map_err(|e| AppError::Internal(format!("Serialize locations: {e}")))?;
        atomic_write_sync(&dir.join("canon/locations.toml"), raw.as_bytes())
    })
    .await??;
    Ok(Json(locs))
}

#[utoipa::path(
    put,
    path = "/api/v1/books/{id}/canon/style-bible",
    params(("id" = String, Path)),
    request_body = StyleBibleUpdate,
    responses((status = 200, body = StyleBibleUpdate)),
    tag = "World"
)]
pub async fn put_style_bible(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<StyleBibleUpdate>,
) -> AppResult<Json<StyleBibleUpdate>> {
    let data_dir = state.data_dir.clone();
    let text = req.style_bible_md.clone();
    tokio::task::spawn_blocking(move || -> AppResult<()> {
        let dir = book_dir(&data_dir, &id)?;
        atomic_write_sync(&dir.join("canon/style_bible.md"), text.as_bytes())
    })
    .await??;
    Ok(Json(req))
}

#[utoipa::path(
    put,
    path = "/api/v1/books/{id}/canon/factions/{fid}",
    params(("id" = String, Path), ("fid" = String, Path)),
    request_body = Faction,
    responses((status = 200, body = Faction)),
    tag = "World"
)]
pub async fn put_faction(
    State(state): State<AppState>,
    Path((id, fid)): Path<(String, String)>,
    Json(mut faction): Json<Faction>,
) -> AppResult<Json<Faction>> {
    validate_safe_id(&fid, "faction_id")?;
    faction.id = fid.clone();
    let data_dir = state.data_dir.clone();
    let f_c = faction.clone();
    tokio::task::spawn_blocking(move || -> AppResult<()> {
        let dir = book_dir(&data_dir, &id)?;
        let raw = toml::to_string_pretty(&f_c)
            .map_err(|e| AppError::Internal(format!("Serialize faction: {e}")))?;
        atomic_write_sync(
            &dir.join("canon/factions").join(format!("{fid}.toml")),
            raw.as_bytes(),
        )
    })
    .await??;
    Ok(Json(faction))
}

#[utoipa::path(
    put,
    path = "/api/v1/books/{id}/canon/characters/{cid}",
    params(("id" = String, Path), ("cid" = String, Path)),
    request_body = Character,
    responses((status = 200, body = Character)),
    tag = "World"
)]
pub async fn put_character(
    State(state): State<AppState>,
    Path((id, cid)): Path<(String, String)>,
    Json(mut ch): Json<Character>,
) -> AppResult<Json<Character>> {
    validate_safe_id(&cid, "character_id")?;
    ch.id = cid.clone();
    let data_dir = state.data_dir.clone();
    let c_c = ch.clone();
    tokio::task::spawn_blocking(move || -> AppResult<()> {
        let dir = book_dir(&data_dir, &id)?;
        let raw = toml::to_string_pretty(&c_c)
            .map_err(|e| AppError::Internal(format!("Serialize character: {e}")))?;
        atomic_write_sync(
            &dir.join("canon/characters").join(format!("{cid}.toml")),
            raw.as_bytes(),
        )
    })
    .await??;
    Ok(Json(ch))
}

#[utoipa::path(
    get,
    path = "/api/v1/books/{id}/state",
    params(
        ("id" = String, Path),
        ("chapter" = Option<u32>, Query),
        ("world_time" = Option<f64>, Query)
    ),
    responses((status = 200, body = WorldStateSnapshot)),
    tag = "World"
)]
pub async fn get_world_state(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<SliceParams>,
) -> AppResult<Json<WorldStateSnapshot>> {
    let data_dir = state.data_dir.clone();
    let snap = tokio::task::spawn_blocking(move || -> AppResult<WorldStateSnapshot> {
        let dir = book_dir(&data_dir, &id)?;
        let canon = load_canon_sync(&dir)?;
        let events = read_events_sync(&dir.join("events.jsonl"))?;
        let sq = q.to_slice_query(&events);
        Ok(replay_world_state(&canon, &events, sq))
    })
    .await??;
    Ok(Json(snap))
}

#[utoipa::path(
    get,
    path = "/api/v1/books/{id}/secrets",
    params(
        ("id" = String, Path),
        ("chapter" = Option<u32>, Query),
        ("world_time" = Option<f64>, Query)
    ),
    responses((status = 200, body = SecretsResponse)),
    tag = "World"
)]
pub async fn get_secrets(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<SliceParams>,
) -> AppResult<Json<SecretsResponse>> {
    let data_dir = state.data_dir.clone();
    let secrets = tokio::task::spawn_blocking(move || -> AppResult<Vec<SecretEntry>> {
        let dir = book_dir(&data_dir, &id)?;
        let events = read_events_sync(&dir.join("events.jsonl"))?;
        let sq = q.to_slice_query(&events);
        Ok(replay_secrets_matrix(&events, sq))
    })
    .await??;
    Ok(Json(SecretsResponse { secrets }))
}

#[utoipa::path(
    get,
    path = "/api/v1/books/{id}/foreshadows",
    params(("id" = String, Path)),
    responses((status = 200, body = ForeshadowsResponse)),
    tag = "World"
)]
pub async fn get_foreshadows(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> AppResult<Json<ForeshadowsResponse>> {
    let data_dir = state.data_dir.clone();
    let foreshadows = tokio::task::spawn_blocking(move || -> AppResult<Vec<ForeshadowEntry>> {
        let dir = book_dir(&data_dir, &id)?;
        let events = read_events_sync(&dir.join("events.jsonl"))?;
        let latest_ch = events.iter().map(|e| e.chapter_index).max().unwrap_or(0);
        Ok(replay_foreshadow_ledger(&events, latest_ch))
    })
    .await??;
    Ok(Json(ForeshadowsResponse { foreshadows }))
}

#[utoipa::path(
    get,
    path = "/api/v1/books/{id}/concepts",
    params(
        ("id" = String, Path),
        ("chapter" = Option<u32>, Query),
        ("world_time" = Option<f64>, Query)
    ),
    responses((status = 200, body = ConceptsResponse)),
    tag = "World"
)]
pub async fn get_concepts(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<SliceParams>,
) -> AppResult<Json<ConceptsResponse>> {
    let data_dir = state.data_dir.clone();
    let concepts = tokio::task::spawn_blocking(move || -> AppResult<Vec<ConceptEntry>> {
        let dir = book_dir(&data_dir, &id)?;
        let events = read_events_sync(&dir.join("events.jsonl"))?;
        let sq = q.to_slice_query(&events);
        Ok(replay_concepts(&events, sq))
    })
    .await??;
    Ok(Json(ConceptsResponse { concepts }))
}

#[utoipa::path(
    get,
    path = "/api/v1/books/{id}/impact",
    params(("id" = String, Path), ("chapter" = u32, Query)),
    responses((status = 200, body = ImpactReport)),
    tag = "World"
)]
pub async fn get_impact(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<ImpactParams>,
) -> AppResult<Json<ImpactReport>> {
    let data_dir = state.data_dir.clone();
    let report = tokio::task::spawn_blocking(move || -> AppResult<ImpactReport> {
        let dir = book_dir(&data_dir, &id)?;
        let events = read_events_sync(&dir.join("events.jsonl"))?;
        Ok(analyze_chapter_impact(&events, q.chapter))
    })
    .await??;
    Ok(Json(report))
}

#[utoipa::path(
    get,
    path = "/api/v1/books/{id}/events",
    params(
        ("id" = String, Path),
        ("chapter" = Option<u32>, Query),
        ("limit" = Option<usize>, Query)
    ),
    responses((status = 200, body = EventsResponse)),
    tag = "World"
)]
pub async fn get_events(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<EventsParams>,
) -> AppResult<Json<EventsResponse>> {
    let data_dir = state.data_dir.clone();
    let events = tokio::task::spawn_blocking(move || -> AppResult<Vec<WorldEvent>> {
        let dir = book_dir(&data_dir, &id)?;
        let all = read_events_sync(&dir.join("events.jsonl"))?;
        let filtered: Vec<WorldEvent> = all
            .into_iter()
            .filter(|e| q.chapter.map(|c| e.chapter_index == c).unwrap_or(true))
            .rev()
            .take(q.limit)
            .collect();
        Ok(filtered)
    })
    .await??;
    Ok(Json(EventsResponse { events }))
}
