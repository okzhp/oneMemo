pub mod auth;
pub mod config;
pub mod db;
pub mod routes;
pub mod ws;

use std::sync::{Arc, Mutex};

use axum::Router;

use crate::config::ServerConfig;
use crate::db::ServerDb;
use crate::routes::{build_router, AppState};
use crate::ws::WsHub;

pub fn create_app(config: ServerConfig) -> Result<Router, String> {
    std::fs::create_dir_all(config.blobs_dir())
        .map_err(|e| format!("failed to create blobs dir: {e}"))?;
    let db = ServerDb::open(&config.db_path())?;
    let state = AppState {
        config: Arc::new(config),
        db: Arc::new(Mutex::new(db)),
        ws_hub: WsHub::new(),
    };
    Ok(build_router(state))
}
