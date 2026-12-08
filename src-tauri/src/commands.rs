use std::path::{Path, PathBuf};
use std::sync::Mutex;

use tauri::{AppHandle, Manager, State};

use crate::db::Database;
use crate::models::{
    Attachment, BackupBundle, CreateNoteInput, Folder, ImportSummary, Note, NoteQuery,
    SaveAttachmentInput, UpdateNoteInput,
};

pub struct AppState {
    pub db: Mutex<Database>,
}

fn lock_db<'a>(state: &'a State<'_, AppState>) -> Result<std::sync::MutexGuard<'a, Database>, String> {
    state
        .db
        .lock()
        .map_err(|_| "数据库锁异常，请重试".to_string())
}

#[tauri::command]
pub fn list_folders(state: State<'_, AppState>) -> Result<Vec<Folder>, String> {
    lock_db(&state)?.list_folders()
}

#[tauri::command]
pub fn create_folder(
    state: State<'_, AppState>,
    name: String,
    color: Option<String>,
) -> Result<Folder, String> {
    lock_db(&state)?.create_folder(&name, color.as_deref())
}

#[tauri::command]
pub fn rename_folder(
    state: State<'_, AppState>,
    id: String,
    name: String,
) -> Result<Folder, String> {
    lock_db(&state)?.rename_folder(&id, &name)
}

#[tauri::command]
pub fn update_folder_color(
    state: State<'_, AppState>,
    id: String,
    color: Option<String>,
) -> Result<Folder, String> {
    lock_db(&state)?.update_folder_color(&id, color.as_deref())
}

#[tauri::command]
pub fn delete_folder(state: State<'_, AppState>, id: String) -> Result<(), String> {
    lock_db(&state)?.delete_folder(&id)
}

#[tauri::command]
pub fn list_notes(state: State<'_, AppState>, query: Option<NoteQuery>) -> Result<Vec<Note>, String> {
    lock_db(&state)?.list_notes(&query.unwrap_or_default())
}

#[tauri::command]
pub fn get_note(state: State<'_, AppState>, id: String) -> Result<Option<Note>, String> {
    lock_db(&state)?.get_note(&id)
}

#[tauri::command]
pub fn create_note(
    state: State<'_, AppState>,
    input: CreateNoteInput,
) -> Result<Note, String> {
    lock_db(&state)?.create_note(&input)
}

#[tauri::command]
pub fn update_note(
    state: State<'_, AppState>,
    input: UpdateNoteInput,
) -> Result<Note, String> {
    lock_db(&state)?.update_note(&input.id, &input.content)
}

#[tauri::command]
pub fn toggle_pin_note(state: State<'_, AppState>, id: String) -> Result<Note, String> {
    lock_db(&state)?.toggle_pin_note(&id)
}

#[tauri::command]
pub fn move_note_folder(
    state: State<'_, AppState>,
    id: String,
    folder_id: Option<String>,
) -> Result<Note, String> {
    lock_db(&state)?.move_note_folder(&id, folder_id.as_deref())
}

#[tauri::command]
pub fn soft_delete_note(state: State<'_, AppState>, id: String) -> Result<(), String> {
    lock_db(&state)?.soft_delete_note(&id)
}

#[tauri::command]
pub fn restore_note(state: State<'_, AppState>, id: String) -> Result<Note, String> {
    lock_db(&state)?.restore_note(&id)
}

#[tauri::command]
pub fn purge_note(state: State<'_, AppState>, id: String) -> Result<(), String> {
    lock_db(&state)?.purge_note(&id)
}

#[tauri::command]
pub fn empty_trash(state: State<'_, AppState>) -> Result<usize, String> {
    lock_db(&state)?.empty_trash()
}

#[tauri::command]
pub fn batch_soft_delete_notes(
    state: State<'_, AppState>,
    ids: Vec<String>,
) -> Result<usize, String> {
    lock_db(&state)?.batch_soft_delete_notes(&ids)
}

#[tauri::command]
pub fn batch_restore_notes(
    state: State<'_, AppState>,
    ids: Vec<String>,
) -> Result<usize, String> {
    lock_db(&state)?.batch_restore_notes(&ids)
}

#[tauri::command]
pub fn batch_purge_notes(state: State<'_, AppState>, ids: Vec<String>) -> Result<usize, String> {
    lock_db(&state)?.batch_purge_notes(&ids)
}

#[tauri::command]
pub fn save_attachment(
    state: State<'_, AppState>,
    input: SaveAttachmentInput,
) -> Result<Attachment, String> {
    lock_db(&state)?.save_attachment(&input)
}

#[tauri::command]
pub fn get_attachment(
    state: State<'_, AppState>,
    id: String,
) -> Result<Option<Attachment>, String> {
    lock_db(&state)?.get_attachment(&id)
}

#[tauri::command]
pub fn delete_attachment(state: State<'_, AppState>, id: String) -> Result<(), String> {
    lock_db(&state)?.delete_attachment(&id)
}

#[tauri::command]
pub fn export_backup_json(state: State<'_, AppState>) -> Result<BackupBundle, String> {
    lock_db(&state)?.export_backup()
}

#[tauri::command]
pub fn import_backup_json(
    state: State<'_, AppState>,
    bundle: BackupBundle,
) -> Result<ImportSummary, String> {
    lock_db(&state)?.import_backup(&bundle)
}

fn sanitize_export_filename(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0' => '_',
            _ if c.is_control() => '_',
            _ => c,
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    if trimmed.is_empty() {
        "oneMemo-export.txt".to_string()
    } else {
        trimmed.to_string()
    }
}

fn resolve_unique_path(dir: &Path, filename: &str) -> PathBuf {
    let candidate = dir.join(filename);
    if !candidate.exists() {
        return candidate;
    }

    let path = Path::new(filename);
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("oneMemo-export");
    let ext = path.extension().and_then(|e| e.to_str());

    for idx in 1..=999 {
        let next_name = match ext {
            Some(e) if !e.is_empty() => format!("{stem} ({idx}).{e}"),
            _ => format!("{stem} ({idx})"),
        };
        let next_path = dir.join(next_name);
        if !next_path.exists() {
            return next_path;
        }
    }

    candidate
}

#[tauri::command]
pub fn save_export_file(
    app: AppHandle,
    filename: String,
    content: String,
) -> Result<String, String> {
    let target_dir = app
        .path()
        .download_dir()
        .or_else(|_| app.path().document_dir())
        .or_else(|_| app.path().app_data_dir())
        .map_err(|e| format!("无法定位导出目录: {e}"))?;

    std::fs::create_dir_all(&target_dir).map_err(|e| format!("无法创建导出目录: {e}"))?;

    let safe_name = sanitize_export_filename(&filename);
    let dest_path = resolve_unique_path(&target_dir, &safe_name);

    std::fs::write(&dest_path, content.as_bytes()).map_err(|e| format!("写入导出文件失败: {e}"))?;

    Ok(dest_path.to_string_lossy().into_owned())
}
