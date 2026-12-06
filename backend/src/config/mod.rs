pub mod models_yaml;

use crate::error::{AppError, AppResult};
use crate::storage::{atomic_write_sync, validate_safe_id};
use models_yaml::ModelsConfig;
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use tracing::{info, warn};
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct NamedTextFile {
    pub name: String,
    pub content: String,
    pub lines: usize,
}

#[derive(Debug, Clone, Default)]
pub struct ConfigSnapshot {
    pub models_raw_yaml: String,
    pub models: ModelsConfig,
    pub prompts: BTreeMap<String, String>,
    pub skills: BTreeMap<String, String>,
    pub genres: BTreeMap<String, String>,
}

/// Hot-reloading external craft & model configuration store backed by `/data/config/`.
#[derive(Clone)]
pub struct ConfigStore {
    config_dir: PathBuf,
    snapshot: Arc<RwLock<ConfigSnapshot>>,
    _watcher: Arc<RwLock<Option<RecommendedWatcher>>>,
}

impl ConfigStore {
    pub fn load_and_watch(data_dir: &Path, templates_dir: Option<&Path>) -> AppResult<Self> {
        let config_dir = data_dir.join("config");
        ensure_config_bootstrapped(&config_dir, templates_dir)?;

        let initial = load_snapshot_sync(&config_dir)?;
        let snapshot = Arc::new(RwLock::new(initial));

        let watch_dir = config_dir.clone();
        let snap_clone = snapshot.clone();
        let watcher_res = notify::recommended_watcher(move |res: Result<Event, notify::Error>| {
            if let Ok(ev) = res {
                if !ev.paths.is_empty() {
                    if let Ok(new_snap) = load_snapshot_sync(&watch_dir) {
                        if let Ok(mut guard) = snap_clone.write() {
                            *guard = new_snap;
                            info!("Hot-reloaded external craft/model configuration");
                        }
                    }
                }
            }
        });

        let watcher = match watcher_res {
            Ok(mut w) => {
                if let Err(e) = w.watch(&config_dir, RecursiveMode::Recursive) {
                    warn!("Failed to watch config dir {}: {e}", config_dir.display());
                    None
                } else {
                    Some(w)
                }
            }
            Err(e) => {
                warn!("Failed to initialize config hot-reload watcher: {e}");
                None
            }
        };

        Ok(Self {
            config_dir,
            snapshot,
            _watcher: Arc::new(RwLock::new(watcher)),
        })
    }

    pub fn snapshot(&self) -> ConfigSnapshot {
        self.snapshot
            .read()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn reload_now(&self) -> AppResult<ConfigSnapshot> {
        let new_snap = load_snapshot_sync(&self.config_dir)?;
        if let Ok(mut guard) = self.snapshot.write() {
            *guard = new_snap.clone();
        }
        Ok(new_snap)
    }

    pub fn update_models_yaml(&self, raw_yaml: &str) -> AppResult<ModelsConfig> {
        let parsed: ModelsConfig = serde_yaml::from_str(raw_yaml)
            .map_err(|e| AppError::BadRequest(format!("Invalid models.yaml: {e}")))?;
        atomic_write_sync(&self.config_dir.join("models.yaml"), raw_yaml.as_bytes())?;
        self.reload_now()?;
        Ok(parsed)
    }

    pub fn update_prompt(&self, name: &str, content: &str) -> AppResult<()> {
        validate_safe_id(name, "prompt_name")?;
        let p = self.config_dir.join("prompts").join(format!("{name}.md"));
        atomic_write_sync(&p, content.as_bytes())?;
        self.reload_now()?;
        Ok(())
    }

    pub fn update_skill(&self, name: &str, content: &str) -> AppResult<()> {
        validate_safe_id(name, "skill_name")?;
        let p = self.config_dir.join("skills").join(name).join("SKILL.md");
        atomic_write_sync(&p, content.as_bytes())?;
        self.reload_now()?;
        Ok(())
    }

    pub fn update_genre(&self, name: &str, content: &str) -> AppResult<()> {
        validate_safe_id(name, "genre_name")?;
        // Validate TOML syntax before saving
        let _: toml::Value = toml::from_str(content)
            .map_err(|e| AppError::BadRequest(format!("Invalid genre TOML: {e}")))?;
        let p = self.config_dir.join("genres").join(format!("{name}.toml"));
        atomic_write_sync(&p, content.as_bytes())?;
        self.reload_now()?;
        Ok(())
    }
}

fn ensure_config_bootstrapped(config_dir: &Path, templates_dir: Option<&Path>) -> AppResult<()> {
    for sub in ["prompts", "skills", "genres"] {
        std::fs::create_dir_all(config_dir.join(sub))?;
    }

    // Seed from config-templates if available and target file is missing
    if let Some(tpl) = templates_dir {
        if tpl.exists() {
            let models_target = config_dir.join("models.yaml");
            if !models_target.exists() {
                let example = tpl.join("models.example.yaml");
                if example.exists() {
                    let _ = std::fs::copy(example, &models_target);
                }
            }
            copy_dir_missing(&tpl.join("prompts"), &config_dir.join("prompts"));
            copy_dir_missing(&tpl.join("skills"), &config_dir.join("skills"));
            copy_dir_missing(&tpl.join("genres"), &config_dir.join("genres"));
        }
    }

    // Ensure a valid default models.yaml exists even without templates_dir
    let models_path = config_dir.join("models.yaml");
    if !models_path.exists() {
        let default_cfg = ModelsConfig::default_config();
        let yaml = serde_yaml::to_string(&default_cfg)
            .map_err(|e| AppError::Internal(format!("Serialize default models.yaml: {e}")))?;
        atomic_write_sync(&models_path, yaml.as_bytes())?;
    }

    Ok(())
}

fn copy_dir_missing(src: &Path, dst: &Path) {
    if !src.exists() {
        return;
    }
    let _ = std::fs::create_dir_all(dst);
    if let Ok(entries) = std::fs::read_dir(src) {
        for entry in entries.flatten() {
            let sp = entry.path();
            let dp = dst.join(entry.file_name());
            if sp.is_dir() {
                copy_dir_missing(&sp, &dp);
            } else if !dp.exists() {
                let _ = std::fs::copy(&sp, &dp);
            }
        }
    }
}

fn load_snapshot_sync(config_dir: &Path) -> AppResult<ConfigSnapshot> {
    let models_path = config_dir.join("models.yaml");
    let models_raw_yaml = if models_path.exists() {
        std::fs::read_to_string(&models_path)?
    } else {
        serde_yaml::to_string(&ModelsConfig::default_config()).unwrap_or_default()
    };
    let models: ModelsConfig = serde_yaml::from_str(&models_raw_yaml)
        .unwrap_or_else(|_| ModelsConfig::default_config());

    let mut prompts = BTreeMap::new();
    let pdir = config_dir.join("prompts");
    if pdir.exists() {
        for entry in std::fs::read_dir(&pdir)?.flatten() {
            let p = entry.path();
            if p.extension().and_then(|e| e.to_str()) == Some("md") {
                if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                    if let Ok(txt) = std::fs::read_to_string(&p) {
                        prompts.insert(stem.to_string(), txt);
                    }
                }
            }
        }
    }

    let mut skills = BTreeMap::new();
    let sdir = config_dir.join("skills");
    if sdir.exists() {
        for entry in std::fs::read_dir(&sdir)?.flatten() {
            let p = entry.path();
            if p.is_dir() {
                let skill_md = p.join("SKILL.md");
                if skill_md.exists() {
                    if let Some(name) = p.file_name().and_then(|s| s.to_str()) {
                        if let Ok(txt) = std::fs::read_to_string(&skill_md) {
                            skills.insert(name.to_string(), txt);
                        }
                    }
                }
            }
        }
    }

    let mut genres = BTreeMap::new();
    let gdir = config_dir.join("genres");
    if gdir.exists() {
        for entry in std::fs::read_dir(&gdir)?.flatten() {
            let p = entry.path();
            if p.extension().and_then(|e| e.to_str()) == Some("toml") {
                if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                    if let Ok(txt) = std::fs::read_to_string(&p) {
                        genres.insert(stem.to_string(), txt);
                    }
                }
            }
        }
    }

    Ok(ConfigSnapshot {
        models_raw_yaml,
        models,
        prompts,
        skills,
        genres,
    })
}
