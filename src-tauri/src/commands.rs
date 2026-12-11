use base64::Engine as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use sync_protocol::HealthResponse;
use tauri::{AppHandle, Manager, State};

use crate::db::Database;
use crate::models::{
    Attachment, BackupBundle, CreateNoteInput, Folder, ImportSummary, Note, NoteQuery,
    SaveAttachmentInput, SyncStatus, UiState, UpdateNoteInput,
};
use crate::sync::SyncEngine;

pub struct AppState {
    pub db: Arc<Mutex<Database>>,
    pub sync: SyncEngine,
}

fn lock_db<'a>(
    state: &'a State<'_, AppState>,
) -> Result<std::sync::MutexGuard<'a, Database>, String> {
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
    let created = lock_db(&state)?.create_folder(&name, color.as_deref())?;
    state.sync.notify_local_change();
    Ok(created)
}

#[tauri::command]
pub fn rename_folder(
    state: State<'_, AppState>,
    id: String,
    name: String,
) -> Result<Folder, String> {
    let updated = lock_db(&state)?.rename_folder(&id, &name)?;
    state.sync.notify_local_change();
    Ok(updated)
}

#[tauri::command]
pub fn update_folder_color(
    state: State<'_, AppState>,
    id: String,
    color: Option<String>,
) -> Result<Folder, String> {
    let updated = lock_db(&state)?.update_folder_color(&id, color.as_deref())?;
    state.sync.notify_local_change();
    Ok(updated)
}

#[tauri::command]
pub fn delete_folder(state: State<'_, AppState>, id: String) -> Result<(), String> {
    lock_db(&state)?.delete_folder(&id)?;
    state.sync.notify_local_change();
    Ok(())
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
    let created = lock_db(&state)?.create_note(&input)?;
    state.sync.notify_local_change();
    Ok(created)
}

#[tauri::command]
pub fn update_note(
    state: State<'_, AppState>,
    input: UpdateNoteInput,
) -> Result<Note, String> {
    let updated = lock_db(&state)?.update_note(&input.id, &input.content)?;
    state.sync.notify_local_change();
    Ok(updated)
}

#[tauri::command]
pub fn toggle_pin_note(state: State<'_, AppState>, id: String) -> Result<Note, String> {
    let updated = lock_db(&state)?.toggle_pin_note(&id)?;
    state.sync.notify_local_change();
    Ok(updated)
}

#[tauri::command]
pub fn move_note_folder(
    state: State<'_, AppState>,
    id: String,
    folder_id: Option<String>,
) -> Result<Note, String> {
    let updated = lock_db(&state)?.move_note_folder(&id, folder_id.as_deref())?;
    state.sync.notify_local_change();
    Ok(updated)
}

#[tauri::command]
pub fn soft_delete_note(state: State<'_, AppState>, id: String) -> Result<(), String> {
    lock_db(&state)?.soft_delete_note(&id)?;
    state.sync.notify_local_change();
    Ok(())
}

#[tauri::command]
pub fn restore_note(state: State<'_, AppState>, id: String) -> Result<Note, String> {
    let restored = lock_db(&state)?.restore_note(&id)?;
    state.sync.notify_local_change();
    Ok(restored)
}

#[tauri::command]
pub fn purge_note(state: State<'_, AppState>, id: String) -> Result<(), String> {
    lock_db(&state)?.purge_note(&id)?;
    state.sync.notify_local_change();
    Ok(())
}

#[tauri::command]
pub fn empty_trash(state: State<'_, AppState>) -> Result<usize, String> {
    let count = lock_db(&state)?.empty_trash()?;
    if count > 0 {
        state.sync.notify_local_change();
    }
    Ok(count)
}

#[tauri::command]
pub fn batch_soft_delete_notes(
    state: State<'_, AppState>,
    ids: Vec<String>,
) -> Result<usize, String> {
    let count = lock_db(&state)?.batch_soft_delete_notes(&ids)?;
    if count > 0 {
        state.sync.notify_local_change();
    }
    Ok(count)
}

#[tauri::command]
pub fn batch_restore_notes(
    state: State<'_, AppState>,
    ids: Vec<String>,
) -> Result<usize, String> {
    let count = lock_db(&state)?.batch_restore_notes(&ids)?;
    if count > 0 {
        state.sync.notify_local_change();
    }
    Ok(count)
}

#[tauri::command]
pub fn batch_purge_notes(state: State<'_, AppState>, ids: Vec<String>) -> Result<usize, String> {
    let count = lock_db(&state)?.batch_purge_notes(&ids)?;
    if count > 0 {
        state.sync.notify_local_change();
    }
    Ok(count)
}

#[tauri::command]
pub fn save_attachment(
    state: State<'_, AppState>,
    input: SaveAttachmentInput,
) -> Result<Attachment, String> {
    let saved = lock_db(&state)?.save_attachment(&input)?;
    state.sync.notify_local_change();
    Ok(saved)
}

#[tauri::command]
pub async fn get_attachment(
    state: State<'_, AppState>,
    id: String,
) -> Result<Option<Attachment>, String> {
    state.sync.get_or_fetch_attachment(&id).await
}

#[tauri::command]
pub fn delete_attachment(state: State<'_, AppState>, id: String) -> Result<(), String> {
    lock_db(&state)?.delete_attachment(&id)?;
    state.sync.notify_local_change();
    Ok(())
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
    let summary = lock_db(&state)?.import_backup(&bundle)?;
    if summary.folders_imported > 0 || summary.notes_imported > 0 || summary.attachments_imported > 0
    {
        state.sync.notify_local_change();
    }
    Ok(summary)
}

// ---------------- Cloud Sync Commands ----------------

#[tauri::command]
pub fn get_sync_status(state: State<'_, AppState>) -> Result<SyncStatus, String> {
    state.sync.get_status()
}

#[tauri::command]
pub async fn sync_check_server(
    state: State<'_, AppState>,
    server_url: String,
) -> Result<HealthResponse, String> {
    state.sync.check_server(&server_url).await
}

#[tauri::command]
pub async fn sync_register(
    state: State<'_, AppState>,
    server_url: String,
    email: String,
    password: String,
    invite_code: Option<String>,
) -> Result<SyncStatus, String> {
    state
        .sync
        .register(&server_url, &email, &password, invite_code)
        .await
}

#[tauri::command]
pub async fn sync_login(
    state: State<'_, AppState>,
    server_url: String,
    email: String,
    password: String,
) -> Result<SyncStatus, String> {
    state.sync.login(&server_url, &email, &password).await
}

#[tauri::command]
pub async fn sync_logout(state: State<'_, AppState>) -> Result<SyncStatus, String> {
    state.sync.logout().await
}

#[tauri::command]
pub async fn sync_now(state: State<'_, AppState>) -> Result<SyncStatus, String> {
    state.sync.sync_now().await
}

#[tauri::command]
pub fn get_ui_state(state: State<'_, AppState>) -> Result<Option<UiState>, String> {
    lock_db(&state)?.get_ui_state()
}

#[tauri::command]
pub fn save_ui_state(state: State<'_, AppState>, ui_state: UiState) -> Result<(), String> {
    lock_db(&state)?.save_ui_state(&ui_state)
}

// ---------------- File Export ----------------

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

// ---------------- Native Image Clipboard ----------------

#[tauri::command]
pub fn copy_image_to_clipboard(png_base64: String) -> Result<(), String> {
    let raw = base64::engine::general_purpose::STANDARD
        .decode(png_base64.trim())
        .map_err(|e| format!("图片数据解码失败: {e}"))?;

    #[cfg(target_os = "macos")]
    {
        let tmp_path = std::env::temp_dir().join(format!(
            "onememo-clip-{}.png",
            uuid::Uuid::new_v4()
        ));
        std::fs::write(&tmp_path, &raw).map_err(|e| format!("写入临时图片失败: {e}"))?;
        let escaped = tmp_path
            .to_string_lossy()
            .replace('\\', "\\\\")
            .replace('"', "\\\"");
        let script = format!("set the clipboard to (read (POSIX file \"{escaped}\") as «class PNGf»)");
        let output = std::process::Command::new("osascript")
            .arg("-e")
            .arg(&script)
            .output();
        let _ = std::fs::remove_file(&tmp_path);
        match output {
            Ok(out) if out.status.success() => Ok(()),
            Ok(out) => Err(format!(
                "写入系统剪贴板失败: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            )),
            Err(e) => Err(format!("调用系统剪贴板失败: {e}")),
        }
    }

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let tmp_path = std::env::temp_dir().join(format!(
            "onememo-clip-{}.png",
            uuid::Uuid::new_v4()
        ));
        std::fs::write(&tmp_path, &raw).map_err(|e| format!("写入临时图片失败: {e}"))?;
        let escaped = tmp_path.to_string_lossy().replace('\'', "''");
        let ps_cmd = format!(
            "Add-Type -AssemblyName System.Windows.Forms; Add-Type -AssemblyName System.Drawing; $img = [System.Drawing.Image]::FromFile('{escaped}'); [System.Windows.Forms.Clipboard]::SetImage($img); $img.Dispose()"
        );
        let output = std::process::Command::new("powershell")
            .args(["-NoProfile", "-STA", "-WindowStyle", "Hidden", "-Command", &ps_cmd])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
        let _ = std::fs::remove_file(&tmp_path);
        match output {
            Ok(out) if out.status.success() => Ok(()),
            Ok(out) => Err(format!(
                "写入系统剪贴板失败: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            )),
            Err(e) => Err(format!("调用系统剪贴板失败: {e}")),
        }
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = raw;
        Err("当前平台请使用浏览器剪贴板写入图片".to_string())
    }
}
