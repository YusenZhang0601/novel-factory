use novel_factory::{api::build_router, AppState};
use std::net::SocketAddr;
use std::path::PathBuf;
use tracing::info;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("novel_factory=info,tower_http=info")),
        )
        .init();

    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()));

    let data_dir = std::env::var("NOVEL_FACTORY_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            if let Some(ref ed) = exe_dir {
                if ed.join("config-templates").exists() {
                    return ed.join("data");
                }
            }
            PathBuf::from("./data")
        });

    let templates_dir = std::env::var("NOVEL_FACTORY_TEMPLATES_DIR")
        .or_else(|_| std::env::var("NOVEL_FACTORY_CONFIG_SEED_DIR"))
        .map(PathBuf::from)
        .ok()
        .or_else(|| {
            let mut candidates = vec![
                PathBuf::from("/opt/novel-factory/config-templates"),
                PathBuf::from("/app/config-templates"),
                PathBuf::from("../config-templates"),
                PathBuf::from("./config-templates"),
            ];
            if let Some(ref ed) = exe_dir {
                candidates.insert(0, ed.join("config-templates"));
            }
            candidates.into_iter().find(|p| p.exists())
        });

    let frontend_dir = std::env::var("NOVEL_FACTORY_FRONTEND_DIR")
        .map(PathBuf::from)
        .ok()
        .or_else(|| {
            let candidates = [
                PathBuf::from("../frontend/dist"),
                PathBuf::from("./frontend/dist"),
            ];
            candidates.into_iter().find(|p| p.exists())
        });

    let api_key = std::env::var("NOVEL_FACTORY_API_KEY").ok();
    let bind_addr: SocketAddr = std::env::var("NOVEL_FACTORY_BIND")
        .unwrap_or_else(|_| "0.0.0.0:8080".to_string())
        .parse()?;

    let state = AppState::init(data_dir.clone(), templates_dir, frontend_dir, api_key)?;
    let app = build_router(state);

    info!(
        "Novel Factory kernel listening on http://{} (data_dir={})",
        bind_addr,
        data_dir.display()
    );

    let listener = tokio::net::TcpListener::bind(bind_addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}
