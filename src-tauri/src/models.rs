use serde::{Deserialize, Serialize};

/// 备忘录核心数据结构（与 AGENTS.md 数据模型及前端 TypeScript 类型严格一致）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Note {
    pub id: String,
    pub folder_id: Option<String>,
    pub content: String,
    pub is_pinned: bool,
    #[serde(default)]
    pub pinned_at: Option<i64>,
    pub version: i64,
    pub updated_at: i64,
    pub deleted_at: Option<i64>,
}

/// 文件夹核心数据结构
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Folder {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub color: Option<String>,
    pub sort_order: i64,
    pub updated_at: i64,
    pub deleted_at: Option<i64>,
}

/// 本地图片/附件存储数据结构（Local-First 离线可用）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Attachment {
    pub id: String,
    pub note_id: String,
    pub mime_type: String,
    pub data_base64: String,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub created_at: i64,
}

/// 备忘录列表查询参数
#[derive(Debug, Clone, Default, Deserialize)]
pub struct NoteQuery {
    pub folder_id: Option<String>,
    pub pinned_only: Option<bool>,
    pub trashed: Option<bool>,
    pub search: Option<String>,
}

/// 创建备忘录请求体
#[derive(Debug, Clone, Deserialize)]
pub struct CreateNoteInput {
    pub folder_id: Option<String>,
    pub content: Option<String>,
    pub is_pinned: Option<bool>,
}

/// 更新备忘录内容请求体
#[derive(Debug, Clone, Deserialize)]
pub struct UpdateNoteInput {
    pub id: String,
    pub content: String,
}

/// 保存本地图片附件请求体
#[derive(Debug, Clone, Deserialize)]
pub struct SaveAttachmentInput {
    pub note_id: String,
    pub mime_type: String,
    pub data_base64: String,
    pub width: Option<i64>,
    pub height: Option<i64>,
}

/// 本地全库备份数据包（用于 JSON 导出与离线迁移导入）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupBundle {
    pub schema_version: i64,
    pub exported_at: i64,
    pub folders: Vec<Folder>,
    pub notes: Vec<Note>,
    pub attachments: Vec<Attachment>,
}

/// 备份导入结果统计
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ImportSummary {
    pub folders_imported: usize,
    pub notes_imported: usize,
    pub attachments_imported: usize,
}

/// 云端同步状态（供前端侧边栏图标与同步弹窗展示）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SyncStatus {
    pub configured: bool,
    /// disconnected | idle | syncing | offline | error
    pub state: String,
    pub server_url: Option<String>,
    pub email: Option<String>,
    pub user_id: Option<String>,
    pub device_id: String,
    pub pending_count: usize,
    pub last_synced_at: Option<i64>,
    pub last_server_seq: i64,
    pub ws_connected: bool,
    pub last_error: Option<String>,
}

/// 云端同步完成后推送给前端的事件载荷（sync-updated）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SyncUpdatedPayload {
    pub pulled_folders: usize,
    pub pulled_notes: usize,
    pub conflicts: usize,
}

/// 客户端持久化同步凭证与游标（仅后端内部使用）
#[derive(Debug, Clone, Default)]
pub struct SyncConfigState {
    pub server_url: Option<String>,
    pub user_id: Option<String>,
    pub email: Option<String>,
    pub device_id: String,
    pub access_token: Option<String>,
    pub refresh_token: Option<String>,
    pub last_server_seq: i64,
    pub last_synced_at: Option<i64>,
}

impl SyncConfigState {
    pub fn is_logged_in(&self) -> bool {
        self.server_url.as_deref().is_some_and(|s| !s.is_empty())
            && self.access_token.as_deref().is_some_and(|s| !s.is_empty())
            && self.refresh_token.as_deref().is_some_and(|s| !s.is_empty())
    }
}

/// 尚未下载二进制的远端附件元信息（按需懒加载用）
#[derive(Debug, Clone)]
pub struct RemoteAttachmentMeta {
    pub id: String,
    pub note_id: String,
    pub mime_type: String,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub created_at: i64,
}

/// 持久化前端界面与面板状态（写入本地 SQLite app_meta，不参与云同步）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UiState {
    pub sidebar_open: bool,
    pub sidebar_width: i64,
    pub list_width: i64,
    pub pinned_open: bool,
    pub active_nav: String,
    pub active_note_id: Option<String>,
    /// system | light | dark
    pub theme: String,
}

/// 桌面端窗口尺寸与位置状态（仅本地持久化，用于重启恢复窗口几何形态）
#[cfg(any(desktop, test))]
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WindowState {
    pub width: f64,
    pub height: f64,
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub maximized: bool,
}
