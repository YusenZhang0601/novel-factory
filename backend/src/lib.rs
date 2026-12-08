pub mod api;
pub mod config;
pub mod error;
pub mod llm;
pub mod models;
pub mod pipeline;
pub mod storage;
pub mod world;

use crate::config::ConfigStore;
use crate::error::AppResult;
use crate::llm::LlmRouter;
use crate::pipeline::cruise::CruiseManager;
use crate::pipeline::tasks::ChapterTaskManager;
use crate::storage::BookLocks;
use std::path::PathBuf;
use std::time::Instant;

#[derive(Clone)]
pub struct AppState {
    pub data_dir: PathBuf,
    pub frontend_dir: Option<PathBuf>,
    pub api_key: Option<String>,
    pub config: ConfigStore,
    pub llm: LlmRouter,
    pub locks: BookLocks,
    pub cruise: CruiseManager,
    pub tasks: ChapterTaskManager,
    pub started_at: Instant,
}

impl AppState {
    pub fn init(
        data_dir: PathBuf,
        templates_dir: Option<PathBuf>,
        frontend_dir: Option<PathBuf>,
        api_key: Option<String>,
    ) -> AppResult<Self> {
        std::fs::create_dir_all(data_dir.join("books"))?;
        std::fs::create_dir_all(data_dir.join("reference_library"))?;
        let config = ConfigStore::load_and_watch(&data_dir, templates_dir.as_deref())?;
        let llm = LlmRouter::new(config.clone());
        Ok(Self {
            data_dir,
            frontend_dir,
            api_key: api_key.filter(|k| !k.trim().is_empty()),
            config,
            llm,
            locks: BookLocks::new(),
            cruise: CruiseManager::new(),
            tasks: ChapterTaskManager::new(),
            started_at: Instant::now(),
        })
    }
}
