use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use axum::{
    body::Bytes,
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Path, Query, State,
    },
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post, put},
    Json, Router,
};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use sync_protocol::{
    ApiErrorBody, AttachmentUploadResponse, AuthResponse, HealthResponse, LoginRequest,
    LogoutRequest, RefreshRequest, RegisterRequest, SyncPullResponse, SyncPushRequest,
    SyncPushResponse, WsClientMessage, WsServerMessage,
};
use tower_http::cors::{Any, CorsLayer};
use tower_http::limit::RequestBodyLimitLayer;

use crate::auth::{
    generate_refresh_token, hash_password, issue_access_token, now_secs, sha256_hex,
    verify_access_token, verify_password, AuthUser,
};
use crate::config::ServerConfig;
use crate::db::ServerDb;
use crate::ws::WsHub;

#[derive(Clone)]
pub struct AppState {
    pub config: Arc<ServerConfig>,
    pub db: Arc<Mutex<ServerDb>>,
    pub ws_hub: WsHub,
}

type ApiResult<T> = Result<T, (StatusCode, Json<ApiErrorBody>)>;

fn err_resp(status: StatusCode, msg: impl Into<String>) -> (StatusCode, Json<ApiErrorBody>) {
    (status, Json(ApiErrorBody { error: msg.into() }))
}

fn lock_db(state: &AppState) -> ApiResult<std::sync::MutexGuard<'_, ServerDb>> {
    state
        .db
        .lock()
        .map_err(|_| err_resp(StatusCode::INTERNAL_SERVER_ERROR, "服务端数据库锁异常"))
}

fn extract_bearer_token(headers: &HeaderMap) -> Option<&str> {
    let raw = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    raw.strip_prefix("Bearer ").map(str::trim).filter(|s| !s.is_empty())
}

fn authenticate_headers(state: &AppState, headers: &HeaderMap) -> ApiResult<AuthUser> {
    let token = extract_bearer_token(headers)
        .ok_or_else(|| err_resp(StatusCode::UNAUTHORIZED, "缺少访问令牌"))?;
    verify_access_token(&state.config.jwt_secret, token)
        .map_err(|_| err_resp(StatusCode::UNAUTHORIZED, "访问令牌无效或已过期"))
}

fn validate_entity_id(id: &str) -> ApiResult<()> {
    let valid = !id.is_empty()
        && id.len() <= 128
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if valid {
        Ok(())
    } else {
        Err(err_resp(StatusCode::BAD_REQUEST, "无效的资源 ID"))
    }
}

pub fn build_router(state: AppState) -> Router {
    let max_body = state.config.max_attachment_bytes + 512 * 1024;
    Router::new()
        .route("/api/v1/health", get(health))
        .route("/api/v1/auth/register", post(register))
        .route("/api/v1/auth/login", post(login))
        .route("/api/v1/auth/refresh", post(refresh))
        .route("/api/v1/auth/logout", post(logout))
        .route("/api/v1/sync/push", post(sync_push))
        .route("/api/v1/sync/pull", get(sync_pull))
        .route(
            "/api/v1/attachments/{id}",
            put(upload_attachment).get(download_attachment),
        )
        .route("/api/v1/ws", get(ws_handler))
        .layer(RequestBodyLimitLayer::new(max_body))
        .layer(CorsLayer::new().allow_origin(Any).allow_methods(Any).allow_headers(Any))
        .with_state(state)
}

async fn health(State(state): State<AppState>) -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        allow_register: state.config.allow_register,
        invite_code_required: state.config.invite_code.is_some(),
    })
}

async fn register(
    State(state): State<AppState>,
    Json(req): Json<RegisterRequest>,
) -> ApiResult<Json<AuthResponse>> {
    if !state.config.allow_register {
        return Err(err_resp(StatusCode::FORBIDDEN, "当前服务器已关闭新用户注册"));
    }
    if let Some(required_code) = &state.config.invite_code {
        let provided = req.invite_code.as_deref().map(str::trim).unwrap_or("");
        if provided != required_code {
            return Err(err_resp(StatusCode::FORBIDDEN, "邀请码无效或未填写"));
        }
    }

    let email = req.email.trim().to_ascii_lowercase();
    if email.len() < 3 || !email.contains('@') || email.len() > 254 {
        return Err(err_resp(StatusCode::BAD_REQUEST, "请输入有效的邮箱地址"));
    }
    if req.password.len() < 8 || req.password.len() > 128 {
        return Err(err_resp(StatusCode::BAD_REQUEST, "密码长度需在 8 到 128 位之间"));
    }

    let password_hash = hash_password(&req.password)
        .map_err(|_| err_resp(StatusCode::INTERNAL_SERVER_ERROR, "密码加密失败"))?;

    let device_id = if req.device_id.trim().is_empty() {
        "unknown-device".to_string()
    } else {
        req.device_id.trim().to_string()
    };
    let device_name = req.device_name.trim().to_string();

    let user = {
        let db = lock_db(&state)?;
        db.create_user(&email, &password_hash)
            .map_err(|msg| err_resp(StatusCode::CONFLICT, msg))?
    };

    let access_token = issue_access_token(
        &state.config.jwt_secret,
        &user.id,
        &user.email,
        &device_id,
        state.config.access_token_ttl_secs,
    )
    .map_err(|_| err_resp(StatusCode::INTERNAL_SERVER_ERROR, "签发访问令牌失败"))?;

    let refresh_token = generate_refresh_token();
    let refresh_hash = sha256_hex(refresh_token.as_bytes());
    let expires_at = now_secs() + state.config.refresh_token_ttl_secs;

    {
        let db = lock_db(&state)?;
        db.insert_refresh_token(&user.id, &device_id, &device_name, &refresh_hash, expires_at)
            .map_err(|msg| err_resp(StatusCode::INTERNAL_SERVER_ERROR, msg))?;
    }

    Ok(Json(AuthResponse {
        user_id: user.id,
        email: user.email,
        access_token,
        refresh_token,
        expires_in_secs: state.config.access_token_ttl_secs,
    }))
}

async fn login(
    State(state): State<AppState>,
    Json(req): Json<LoginRequest>,
) -> ApiResult<Json<AuthResponse>> {
    let email = req.email.trim().to_ascii_lowercase();
    if email.is_empty() || req.password.is_empty() {
        return Err(err_resp(StatusCode::BAD_REQUEST, "邮箱和密码不能为空"));
    }

    let user = {
        let db = lock_db(&state)?;
        db.find_user_by_email(&email)
            .map_err(|msg| err_resp(StatusCode::INTERNAL_SERVER_ERROR, msg))?
    }
    .ok_or_else(|| err_resp(StatusCode::UNAUTHORIZED, "邮箱或密码错误"))?;

    if !verify_password(&req.password, &user.password_hash) {
        return Err(err_resp(StatusCode::UNAUTHORIZED, "邮箱或密码错误"));
    }

    let device_id = if req.device_id.trim().is_empty() {
        "unknown-device".to_string()
    } else {
        req.device_id.trim().to_string()
    };
    let device_name = req.device_name.trim().to_string();

    let access_token = issue_access_token(
        &state.config.jwt_secret,
        &user.id,
        &user.email,
        &device_id,
        state.config.access_token_ttl_secs,
    )
    .map_err(|_| err_resp(StatusCode::INTERNAL_SERVER_ERROR, "签发访问令牌失败"))?;

    let refresh_token = generate_refresh_token();
    let refresh_hash = sha256_hex(refresh_token.as_bytes());
    let expires_at = now_secs() + state.config.refresh_token_ttl_secs;

    {
        let db = lock_db(&state)?;
        db.insert_refresh_token(&user.id, &device_id, &device_name, &refresh_hash, expires_at)
            .map_err(|msg| err_resp(StatusCode::INTERNAL_SERVER_ERROR, msg))?;
    }

    Ok(Json(AuthResponse {
        user_id: user.id,
        email: user.email,
        access_token,
        refresh_token,
        expires_in_secs: state.config.access_token_ttl_secs,
    }))
}

async fn refresh(
    State(state): State<AppState>,
    Json(req): Json<RefreshRequest>,
) -> ApiResult<Json<AuthResponse>> {
    if req.refresh_token.trim().is_empty() {
        return Err(err_resp(StatusCode::BAD_REQUEST, "缺少刷新令牌"));
    }

    let old_hash = sha256_hex(req.refresh_token.trim().as_bytes());
    let record = {
        let db = lock_db(&state)?;
        db.find_refresh_token(&old_hash)
            .map_err(|msg| err_resp(StatusCode::INTERNAL_SERVER_ERROR, msg))?
    }
    .ok_or_else(|| err_resp(StatusCode::UNAUTHORIZED, "刷新令牌无效"))?;

    if record.revoked_at.is_some() || record.expires_at <= now_secs() {
        return Err(err_resp(StatusCode::UNAUTHORIZED, "登录会话已过期，请重新登录"));
    }

    let device_id = if req.device_id.trim().is_empty() {
        record.device_id.clone()
    } else {
        req.device_id.trim().to_string()
    };

    let access_token = issue_access_token(
        &state.config.jwt_secret,
        &record.user_id,
        &record.email,
        &device_id,
        state.config.access_token_ttl_secs,
    )
    .map_err(|_| err_resp(StatusCode::INTERNAL_SERVER_ERROR, "签发访问令牌失败"))?;

    let new_refresh = generate_refresh_token();
    let new_hash = sha256_hex(new_refresh.as_bytes());
    let new_expires_at = now_secs() + state.config.refresh_token_ttl_secs;

    {
        let mut db = lock_db(&state)?;
        db.rotate_refresh_token(
            &old_hash,
            &record.user_id,
            &device_id,
            &new_hash,
            new_expires_at,
        )
        .map_err(|msg| err_resp(StatusCode::INTERNAL_SERVER_ERROR, msg))?;
    }

    Ok(Json(AuthResponse {
        user_id: record.user_id,
        email: record.email,
        access_token,
        refresh_token: new_refresh,
        expires_in_secs: state.config.access_token_ttl_secs,
    }))
}

async fn logout(
    State(state): State<AppState>,
    Json(req): Json<LogoutRequest>,
) -> ApiResult<StatusCode> {
    if !req.refresh_token.trim().is_empty() {
        let hash = sha256_hex(req.refresh_token.trim().as_bytes());
        let db = lock_db(&state)?;
        db.revoke_refresh_token(&hash)
            .map_err(|msg| err_resp(StatusCode::INTERNAL_SERVER_ERROR, msg))?;
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn sync_push(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<SyncPushRequest>,
) -> ApiResult<Json<SyncPushResponse>> {
    let user = authenticate_headers(&state, &headers)?;
    let origin_device = if req.device_id.trim().is_empty() {
        user.device_id.clone()
    } else {
        req.device_id.clone()
    };

    let (resp, mutated) = {
        let mut db = lock_db(&state)?;
        db.push_changes(&user.user_id, &req)
            .map_err(|msg| err_resp(StatusCode::INTERNAL_SERVER_ERROR, msg))?
    };

    if mutated {
        state
            .ws_hub
            .broadcast_sync_hint(&user.user_id, Some(&origin_device), resp.server_seq)
            .await;
    }

    Ok(Json(resp))
}

#[derive(Debug, Deserialize)]
struct PullQuery {
    #[serde(default)]
    cursor: i64,
    #[serde(default = "default_pull_limit")]
    limit: usize,
}

fn default_pull_limit() -> usize {
    200
}

async fn sync_pull(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<PullQuery>,
) -> ApiResult<Json<SyncPullResponse>> {
    let user = authenticate_headers(&state, &headers)?;
    let resp = {
        let db = lock_db(&state)?;
        db.pull_changes(&user.user_id, query.cursor, query.limit)
            .map_err(|msg| err_resp(StatusCode::INTERNAL_SERVER_ERROR, msg))?
    };
    Ok(Json(resp))
}

fn blob_path(state: &AppState, user_id: &str, att_id: &str) -> PathBuf {
    state.config.blobs_dir().join(user_id).join(att_id)
}

async fn upload_attachment(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Bytes,
) -> ApiResult<Json<AttachmentUploadResponse>> {
    let user = authenticate_headers(&state, &headers)?;
    validate_entity_id(&id)?;

    if body.is_empty() {
        return Err(err_resp(StatusCode::BAD_REQUEST, "附件内容为空"));
    }
    if body.len() > state.config.max_attachment_bytes {
        return Err(err_resp(StatusCode::PAYLOAD_TOO_LARGE, "附件超出大小限制"));
    }

    let note_id = headers
        .get("x-note-id")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| err_resp(StatusCode::BAD_REQUEST, "缺少 X-Note-Id 请求头"))?
        .to_string();
    validate_entity_id(&note_id)?;

    let mime_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("application/octet-stream")
        .to_string();

    let width = headers
        .get("x-width")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<i64>().ok());
    let height = headers
        .get("x-height")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<i64>().ok());
    let encryption_version = headers
        .get("x-encryption-version")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(0);

    let digest = sha256_hex(&body);
    let dest = blob_path(&state, &user.user_id, &id);
    if let Some(parent) = dest.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|_| err_resp(StatusCode::INTERNAL_SERVER_ERROR, "创建附件目录失败"))?;
    }
    tokio::fs::write(&dest, &body)
        .await
        .map_err(|_| err_resp(StatusCode::INTERNAL_SERVER_ERROR, "写入附件文件失败"))?;

    let meta = {
        let mut db = lock_db(&state)?;
        db.upsert_attachment_meta(
            &user.user_id,
            &id,
            &note_id,
            &mime_type,
            body.len() as i64,
            &digest,
            width,
            height,
            encryption_version,
        )
        .map_err(|msg| err_resp(StatusCode::INTERNAL_SERVER_ERROR, msg))?
    };

    state
        .ws_hub
        .broadcast_sync_hint(&user.user_id, Some(&user.device_id), meta.server_seq)
        .await;

    Ok(Json(AttachmentUploadResponse { attachment: meta }))
}

async fn download_attachment(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> ApiResult<Response> {
    let user = authenticate_headers(&state, &headers)?;
    validate_entity_id(&id)?;

    let meta = {
        let db = lock_db(&state)?;
        db.get_attachment_meta(&user.user_id, &id)
            .map_err(|msg| err_resp(StatusCode::INTERNAL_SERVER_ERROR, msg))?
    }
    .ok_or_else(|| err_resp(StatusCode::NOT_FOUND, "附件不存在"))?;

    if meta.deleted_at.is_some() {
        return Err(err_resp(StatusCode::NOT_FOUND, "附件已删除"));
    }

    let etag = format!("\"{}\"", meta.sha256);
    if let Some(if_none_match) = headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
    {
        if if_none_match.trim() == etag {
            return Ok(StatusCode::NOT_MODIFIED.into_response());
        }
    }

    let path = blob_path(&state, &user.user_id, &id);
    let data = tokio::fs::read(&path)
        .await
        .map_err(|_| err_resp(StatusCode::NOT_FOUND, "附件文件丢失"))?;

    let mut resp_headers = HeaderMap::new();
    if let Ok(val) = meta.mime_type.parse() {
        resp_headers.insert(header::CONTENT_TYPE, val);
    }
    if let Ok(val) = etag.parse() {
        resp_headers.insert(header::ETAG, val);
    }
    if let Ok(val) = "private, max-age=31536000, immutable".parse() {
        resp_headers.insert(header::CACHE_CONTROL, val);
    }
    if let Ok(val) = meta.note_id.parse() {
        resp_headers.insert("x-note-id", val);
    }
    if let Some(w) = meta.width {
        if let Ok(val) = w.to_string().parse() {
            resp_headers.insert("x-width", val);
        }
    }
    if let Some(h) = meta.height {
        if let Ok(val) = h.to_string().parse() {
            resp_headers.insert("x-height", val);
        }
    }

    Ok((StatusCode::OK, resp_headers, data).into_response())
}

#[derive(Debug, Deserialize)]
struct WsQuery {
    token: Option<String>,
}

async fn ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<WsQuery>,
) -> ApiResult<Response> {
    let token = query
        .token
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| extract_bearer_token(&headers))
        .ok_or_else(|| err_resp(StatusCode::UNAUTHORIZED, "缺少 WebSocket 认证令牌"))?;

    let user = verify_access_token(&state.config.jwt_secret, token)
        .map_err(|_| err_resp(StatusCode::UNAUTHORIZED, "WebSocket 令牌无效或已过期"))?;

    Ok(ws.on_upgrade(move |socket| handle_ws_socket(socket, state, user)))
}

async fn handle_ws_socket(socket: WebSocket, state: AppState, user: AuthUser) {
    let (conn_id, direct_tx, mut rx) = state.ws_hub.register(&user.user_id, &user.device_id).await;
    let (mut ws_tx, mut ws_rx) = socket.split();

    let send_task = tokio::spawn(async move {
        while let Some(text) = rx.recv().await {
            if ws_tx.send(Message::Text(text.into())).await.is_err() {
                break;
            }
        }
    });

    while let Some(Ok(msg)) = ws_rx.next().await {
        match msg {
            Message::Text(text) => {
                if let Ok(WsClientMessage::Ping) = serde_json::from_str::<WsClientMessage>(&text) {
                    if let Ok(pong) = serde_json::to_string(&WsServerMessage::Pong) {
                        let _ = direct_tx.send(pong);
                    }
                }
            }
            Message::Close(_) => break,
            _ => {}
        }
    }

    send_task.abort();
    state.ws_hub.unregister(&user.user_id, &conn_id).await;
}
