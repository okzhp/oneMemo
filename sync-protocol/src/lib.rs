use serde::{Deserialize, Serialize};

/// 服务端健康检查与注册能力响应
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HealthResponse {
    pub status: String,
    pub version: String,
    pub allow_register: bool,
    pub invite_code_required: bool,
}

/// 用户注册请求
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegisterRequest {
    pub email: String,
    pub password: String,
    #[serde(default)]
    pub invite_code: Option<String>,
    pub device_id: String,
    pub device_name: String,
}

/// 用户登录请求
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoginRequest {
    pub email: String,
    pub password: String,
    pub device_id: String,
    pub device_name: String,
}

/// 刷新访问令牌请求
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RefreshRequest {
    pub refresh_token: String,
    pub device_id: String,
}

/// 登出请求（吊销当前设备的 refresh_token）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogoutRequest {
    pub refresh_token: String,
}

/// 认证成功响应（双 Token 机制）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AuthResponse {
    pub user_id: String,
    pub email: String,
    pub access_token: String,
    pub refresh_token: String,
    pub expires_in_secs: i64,
}

/// 云端同步文件夹实体（预留 encryption_version 支持后续 E2EE 平滑升级）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SyncFolder {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub color: Option<String>,
    pub sort_order: i64,
    pub version: i64,
    pub updated_at: i64,
    #[serde(default)]
    pub deleted_at: Option<i64>,
    pub server_seq: i64,
    #[serde(default)]
    pub encryption_version: i64,
}

/// 云端同步备忘录实体（含软删除 deleted_at 与彻底删除墓碑 purged_at）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SyncNote {
    pub id: String,
    #[serde(default)]
    pub folder_id: Option<String>,
    pub content: String,
    pub is_pinned: bool,
    #[serde(default)]
    pub pinned_at: Option<i64>,
    pub version: i64,
    pub updated_at: i64,
    #[serde(default)]
    pub deleted_at: Option<i64>,
    #[serde(default)]
    pub purged_at: Option<i64>,
    pub server_seq: i64,
    #[serde(default)]
    pub encryption_version: i64,
}

/// 云端图片附件元信息（二进制数据通过 /api/v1/attachments/:id 独立收发）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SyncAttachmentMeta {
    pub id: String,
    pub note_id: String,
    pub mime_type: String,
    pub size_bytes: i64,
    pub sha256: String,
    #[serde(default)]
    pub width: Option<i64>,
    #[serde(default)]
    pub height: Option<i64>,
    pub created_at: i64,
    #[serde(default)]
    pub deleted_at: Option<i64>,
    pub server_seq: i64,
    #[serde(default)]
    pub encryption_version: i64,
}

/// 客户端推送的文件夹变更项
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FolderPushItem {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub color: Option<String>,
    pub sort_order: i64,
    pub base_version: i64,
    pub updated_at: i64,
    #[serde(default)]
    pub deleted_at: Option<i64>,
    #[serde(default)]
    pub encryption_version: i64,
}

/// 客户端推送的备忘录变更项
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NotePushItem {
    pub id: String,
    #[serde(default)]
    pub folder_id: Option<String>,
    pub content: String,
    pub is_pinned: bool,
    #[serde(default)]
    pub pinned_at: Option<i64>,
    pub base_version: i64,
    pub updated_at: i64,
    #[serde(default)]
    pub deleted_at: Option<i64>,
    #[serde(default)]
    pub purged_at: Option<i64>,
    #[serde(default)]
    pub encryption_version: i64,
}

/// 客户端推送的附件删除墓碑
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AttachmentDeleteItem {
    pub id: String,
    pub deleted_at: i64,
}

/// 批量推送本地 Outbox 变更请求
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SyncPushRequest {
    pub device_id: String,
    #[serde(default)]
    pub folders: Vec<FolderPushItem>,
    #[serde(default)]
    pub notes: Vec<NotePushItem>,
    #[serde(default)]
    pub deleted_attachments: Vec<AttachmentDeleteItem>,
}

/// 文件夹推送成功回执
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FolderPushAck {
    pub id: String,
    pub version: i64,
    pub server_seq: i64,
}

/// 备忘录推送成功回执
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NotePushAck {
    pub id: String,
    pub version: i64,
    pub server_seq: i64,
}

/// 备忘录离线冲突项（服务端返回最新版本，客户端保留冲突副本后覆盖对齐）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NotePushConflict {
    pub id: String,
    pub server_note: SyncNote,
}

/// 批量推送响应
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct SyncPushResponse {
    pub server_seq: i64,
    #[serde(default)]
    pub accepted_folders: Vec<FolderPushAck>,
    /// 文件夹按 LWW 或重名归一化后与客户端不同步的最终状态
    #[serde(default)]
    pub resolved_folders: Vec<SyncFolder>,
    #[serde(default)]
    pub accepted_notes: Vec<NotePushAck>,
    #[serde(default)]
    pub note_conflicts: Vec<NotePushConflict>,
}

/// 按 server_seq 增量拉取响应
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct SyncPullResponse {
    pub server_seq: i64,
    pub has_more: bool,
    #[serde(default)]
    pub folders: Vec<SyncFolder>,
    #[serde(default)]
    pub notes: Vec<SyncNote>,
    #[serde(default)]
    pub attachments: Vec<SyncAttachmentMeta>,
}

/// 附件上传响应
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AttachmentUploadResponse {
    pub attachment: SyncAttachmentMeta,
}

/// 服务端 -> 客户端 WebSocket 消息
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WsServerMessage {
    SyncHint {
        server_seq: i64,
        #[serde(default)]
        origin_device_id: Option<String>,
    },
    Pong,
}

/// 客户端 -> 服务端 WebSocket 消息
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WsClientMessage {
    Ping,
}

/// 统一错误响应体
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ApiErrorBody {
    pub error: String,
}
