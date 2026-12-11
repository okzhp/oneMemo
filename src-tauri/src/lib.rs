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

#[cfg(desktop)]
use std::sync::atomic::{AtomicU64, Ordering};
#[cfg(desktop)]
use std::time::Duration;
#[cfg(desktop)]
use crate::models::WindowState;

#[cfg(desktop)]
const MIN_WINDOW_WIDTH: f64 = 580.0;
#[cfg(desktop)]
const MIN_WINDOW_HEIGHT: f64 = 350.0;
#[cfg(desktop)]
const DEFAULT_WINDOW_WIDTH: f64 = 1080.0;
#[cfg(desktop)]
const DEFAULT_WINDOW_HEIGHT: f64 = 720.0;

#[cfg(desktop)]
fn is_position_visible_on_monitors(
    x: i32,
    y: i32,
    phys_w: i32,
    phys_h: i32,
    monitors: &[tauri::Monitor],
) -> bool {
    if monitors.is_empty() {
        return false;
    }
    let min_visible_x = phys_w.clamp(1, 80);
    let min_visible_y = phys_h.clamp(1, 60);
    monitors.iter().any(|m| {
        let pos = m.position();
        let size = m.size();
        let mx1 = pos.x;
        let my1 = pos.y;
        let mx2 = pos.x.saturating_add(size.width as i32);
        let my2 = pos.y.saturating_add(size.height as i32);

        let wx2 = x.saturating_add(phys_w);
        let wy2 = y.saturating_add(phys_h);

        let overlap_x = wx2.min(mx2) - x.max(mx1);
        let overlap_y = wy2.min(my2) - y.max(my1);
        overlap_x >= min_visible_x && overlap_y >= min_visible_y
    })
}

#[cfg(desktop)]
fn setup_desktop_window_persistence(window: tauri::WebviewWindow, db: Arc<Mutex<Database>>) {
    let saved_window = db
        .lock()
        .ok()
        .and_then(|g| g.get_window_state().ok().flatten());

    let mut current_state = saved_window.clone().unwrap_or(WindowState {
        width: DEFAULT_WINDOW_WIDTH,
        height: DEFAULT_WINDOW_HEIGHT,
        x: None,
        y: None,
        maximized: false,
    });
    current_state.width = current_state.width.clamp(MIN_WINDOW_WIDTH, 10_000.0);
    current_state.height = current_state.height.clamp(MIN_WINDOW_HEIGHT, 10_000.0);

    if let Some(saved) = saved_window {
        let width = saved.width.clamp(MIN_WINDOW_WIDTH, 10_000.0);
        let height = saved.height.clamp(MIN_WINDOW_HEIGHT, 10_000.0);
        let _ = window.set_size(tauri::Size::Logical(tauri::LogicalSize::new(width, height)));

        if let (Some(x), Some(y)) = (saved.x, saved.y) {
            let scale = window.scale_factor().unwrap_or(1.0);
            let phys_w = (width * scale).round() as i32;
            let phys_h = (height * scale).round() as i32;
            let monitors = window.available_monitors().unwrap_or_default();
            if is_position_visible_on_monitors(x, y, phys_w, phys_h, &monitors) {
                let _ = window.set_position(tauri::Position::Physical(
                    tauri::PhysicalPosition::new(x, y),
                ));
            }
        }

        if saved.maximized {
            let _ = window.maximize();
        }
    }

    let state_slot = Arc::new(Mutex::new(current_state));
    let flush_gen = Arc::new(AtomicU64::new(0));
    let window_for_events = window.clone();

    window.on_window_event(move |event| match event {
        tauri::WindowEvent::Resized(size) => {
            if size.width == 0 || size.height == 0 {
                return;
            }
            if window_for_events.is_minimized().unwrap_or(false) {
                return;
            }
            let maximized = window_for_events.is_maximized().unwrap_or(false);
            if let Ok(mut guard) = state_slot.lock() {
                guard.maximized = maximized;
                if !maximized {
                    let scale = window_for_events.scale_factor().unwrap_or(1.0);
                    let logical = size.to_logical::<f64>(scale);
                    if logical.width >= MIN_WINDOW_WIDTH && logical.height >= MIN_WINDOW_HEIGHT {
                        guard.width = logical.width.round();
                        guard.height = logical.height.round();
                    }
                    if let Ok(pos) = window_for_events.outer_position() {
                        guard.x = Some(pos.x);
                        guard.y = Some(pos.y);
                    }
                }
            }
            schedule_window_state_flush(&db, &state_slot, &flush_gen);
        }
        tauri::WindowEvent::Moved(pos) => {
            if window_for_events.is_minimized().unwrap_or(false)
                || window_for_events.is_maximized().unwrap_or(false)
            {
                return;
            }
            if let Ok(mut guard) = state_slot.lock() {
                guard.x = Some(pos.x);
                guard.y = Some(pos.y);
            }
            schedule_window_state_flush(&db, &state_slot, &flush_gen);
        }
        tauri::WindowEvent::CloseRequested { .. } | tauri::WindowEvent::Destroyed => {
            flush_window_state_now(&db, &state_slot);
        }
        _ => {}
    });
}

#[cfg(desktop)]
fn flush_window_state_now(db: &Arc<Mutex<Database>>, state_slot: &Arc<Mutex<WindowState>>) {
    let snapshot = match state_slot.lock() {
        Ok(guard) => guard.clone(),
        Err(_) => return,
    };
    if let Ok(db_guard) = db.lock() {
        let _ = db_guard.save_window_state(&snapshot);
    }
}

#[cfg(desktop)]
fn schedule_window_state_flush(
    db: &Arc<Mutex<Database>>,
    state_slot: &Arc<Mutex<WindowState>>,
    flush_gen: &Arc<AtomicU64>,
) {
    let ticket = flush_gen.fetch_add(1, Ordering::SeqCst) + 1;
    let db = Arc::clone(db);
    let state_slot = Arc::clone(state_slot);
    let flush_gen = Arc::clone(flush_gen);

    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(280)).await;
        if flush_gen.load(Ordering::SeqCst) == ticket {
            flush_window_state_now(&db, &state_slot);
        }
    });
}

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

            #[cfg(desktop)]
            if let Some(window) = app.get_webview_window("main") {
                setup_desktop_window_persistence(window, Arc::clone(&db));
            }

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
            commands::copy_image_to_clipboard,
            commands::get_sync_status,
            commands::sync_check_server,
            commands::sync_register,
            commands::sync_login,
            commands::sync_logout,
            commands::sync_now,
            commands::get_ui_state,
            commands::save_ui_state,
        ])
        .run(tauri::generate_context!())
        .expect("error while running oneMemo application");
}
