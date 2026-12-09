mod commands;
mod db;
mod models;
mod sync;
mod sync_db;

use std::sync::{Arc, Mutex};

use tauri::Manager;

use crate::commands::AppState;
use crate::db::Database;
use crate::sync::SyncEngine;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let app_data_dir = app
                .path()
                .app_data_dir()
                .map_err(|e| format!("failed to resolve app data dir: {e}"))?;
            let db_path = app_data_dir.join("onememo.db");
            let database = Database::open(&db_path)?;
            let db = Arc::new(Mutex::new(database));
            let sync = SyncEngine::new(Arc::clone(&db), app.handle().clone());
            app.manage(AppState { db, sync });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_folders,
            commands::create_folder,
            commands::rename_folder,
            commands::update_folder_color,
            commands::delete_folder,
            commands::list_notes,
            commands::get_note,
            commands::create_note,
            commands::update_note,
            commands::toggle_pin_note,
            commands::move_note_folder,
            commands::soft_delete_note,
            commands::restore_note,
            commands::purge_note,
            commands::empty_trash,
            commands::batch_soft_delete_notes,
            commands::batch_restore_notes,
            commands::batch_purge_notes,
            commands::save_attachment,
            commands::get_attachment,
            commands::delete_attachment,
            commands::export_backup_json,
            commands::import_backup_json,
            commands::save_export_file,
            commands::get_sync_status,
            commands::sync_check_server,
            commands::sync_register,
            commands::sync_login,
            commands::sync_logout,
            commands::sync_now,
        ])
        .run(tauri::generate_context!())
        .expect("error while running oneMemo application");
}
