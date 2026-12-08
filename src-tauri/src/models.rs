use serde::{Deserialize, Serialize};

/// 备忘录核心数据结构（与 AGENTS.md 数据模型及前端 TypeScript 类型严格一致）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Note {
    pub id: String,
    pub folder_id: Option<String>,
    pub content: String,
    pub is_pinned: bool,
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
