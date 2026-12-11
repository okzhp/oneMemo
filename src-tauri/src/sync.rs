use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine as _;
use futures_util::{SinkExt, StreamExt};
use reqwest::{Client, StatusCode};
use sync_protocol::{
    ApiErrorBody, AuthResponse, HealthResponse, LoginRequest, LogoutRequest, RefreshRequest,
    RegisterRequest, SyncPullResponse, SyncPushResponse, WsClientMessage, WsServerMessage,
};
use tauri::{AppHandle, Emitter};
use tokio::sync::{watch, Mutex as AsyncMutex, Notify};
use tokio_tungstenite::tungstenite::Message as WsMessage;

use crate::db::{now_ms, Database};
use crate::models::{Attachment, SyncConfigState, SyncStatus, SyncUpdatedPayload};
use crate::sync_db::SyncApplyStats;

const PUSH_BATCH_LIMIT: usize = 100;
const PULL_PAGE_LIMIT: usize = 200;
const DEBOUNCE_MS: u64 = 450;

#[derive(Debug, Default)]
struct SyncRuntime {
    state: String,
    ws_connected: bool,
    last_error: Option<String>,
}

#[derive(Debug)]
struct DownloadedAttachment {
    bytes: Vec<u8>,
    mime_type: Option<String>,
    note_id: Option<String>,
    width: Option<i64>,
    height: Option<i64>,
}

/// 客户端后台云端同步引擎（Local-First：所有写操作先落本地 SQLite，后台异步 Push/Pull + WS 实时推送）
#[derive(Clone)]
pub struct SyncEngine {
    db: Arc<Mutex<Database>>,
    app: AppHandle,
    http: Client,
    runtime: Arc<Mutex<SyncRuntime>>,
    sync_lock: Arc<AsyncMutex<()>>,
    refresh_lock: Arc<AsyncMutex<()>>,
    trigger: Arc<Notify>,
    debounce_flag: Arc<Mutex<bool>>,
    auth_tx: watch::Sender<u64>,
}

impl SyncEngine {
    pub fn new(db: Arc<Mutex<Database>>, app: AppHandle) -> Self {
        let http = Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            .build()
            .unwrap_or_else(|_| Client::new());

        let configured = db
            .lock()
            .ok()
            .and_then(|g| g.get_sync_config().ok())
            .is_some_and(|c| c.is_logged_in());

        let (auth_tx, _auth_rx) = watch::channel(0u64);

        let engine = Self {
            db,
            app,
            http,
            runtime: Arc::new(Mutex::new(SyncRuntime {
                state: if configured {
                    "idle".to_string()
                } else {
                    "disconnected".to_string()
                },
                ws_connected: false,
                last_error: None,
            })),
            sync_lock: Arc::new(AsyncMutex::new(())),
            refresh_lock: Arc::new(AsyncMutex::new(())),
            trigger: Arc::new(Notify::new()),
            debounce_flag: Arc::new(Mutex::new(false)),
            auth_tx,
        };

        engine.spawn_background_loops();
        engine
    }

    fn spawn_background_loops(&self) {
        // 1. 后台同步任务循环（防抖触发 + 周期兜底同步）
        let worker = self.clone();
        tauri::async_runtime::spawn(async move {
            // 窗口初始化后延迟 600ms 启动首次同步，不阻塞应用冷启动
            tokio::time::sleep(Duration::from_millis(600)).await;
            if worker.is_logged_in() {
                let _ = worker.run_sync_cycle(false).await;
            }

            let mut fallback_tick = tokio::time::interval(Duration::from_secs(300));
            fallback_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            fallback_tick.tick().await;

            loop {
                tokio::select! {
                    _ = worker.trigger.notified() => {
                        let should_debounce = {
                            let mut guard = worker.debounce_flag.lock().unwrap_or_else(|e| e.into_inner());
                            let val = *guard;
                            *guard = false;
                            val
                        };
                        if should_debounce {
                            tokio::time::sleep(Duration::from_millis(DEBOUNCE_MS)).await;
                        }
                        if worker.is_logged_in() {
                            let _ = worker.run_sync_cycle(false).await;
                        }
                    }
                    _ = fallback_tick.tick() => {
                        if worker.is_logged_in() {
                            let _ = worker.run_sync_cycle(false).await;
                        }
                    }
                }
            }
        });

        // 2. WebSocket 实时推送长连接与指数退避重连循环
        let ws_engine = self.clone();
        let mut auth_rx = self.auth_tx.subscribe();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_millis(900)).await;
            let mut backoff_secs = 1u64;
            let mut has_connected_once = false;

            loop {
                let cfg = match ws_engine.read_config() {
                    Ok(c) if c.is_logged_in() => c,
                    _ => {
                        ws_engine.set_ws_connected(false);
                        backoff_secs = 1;
                        if auth_rx.changed().await.is_err() {
                            break;
                        }
                        continue;
                    }
                };

                let Some(ws_url) = build_ws_url(
                    cfg.server_url.as_deref().unwrap_or_default(),
                    cfg.access_token.as_deref().unwrap_or_default(),
                ) else {
                    tokio::time::sleep(Duration::from_secs(5)).await;
                    continue;
                };

                let connect_res = tokio::select! {
                    res = tokio_tungstenite::connect_async(&ws_url) => Some(res),
                    changed = auth_rx.changed() => {
                        if changed.is_err() {
                            break;
                        }
                        None
                    }
                };

                let Some(connect_res) = connect_res else {
                    backoff_secs = 1;
                    continue;
                };

                match connect_res {
                    Ok((ws_stream, _)) => {
                        let was_reconnecting = has_connected_once || backoff_secs > 1;
                        has_connected_once = true;
                        backoff_secs = 1;
                        ws_engine.set_ws_connected(true);

                        // 重连成功后立即触发一次 Push + Pull 补齐离线期间变更
                        if was_reconnecting {
                            ws_engine.notify_immediate_sync();
                        }

                        let (mut ws_tx, mut ws_rx) = ws_stream.split();
                        let mut ping_interval = tokio::time::interval(Duration::from_secs(30));
                        ping_interval
                            .set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                        ping_interval.tick().await;

                        loop {
                            tokio::select! {
                                changed = auth_rx.changed() => {
                                    let _ = ws_tx.close().await;
                                    if changed.is_err() {
                                        ws_engine.set_ws_connected(false);
                                        return;
                                    }
                                    break;
                                }
                                _ = ping_interval.tick() => {
                                    if let Ok(ping_txt) = serde_json::to_string(&WsClientMessage::Ping) {
                                        if ws_tx.send(WsMessage::Text(ping_txt.into())).await.is_err() {
                                            break;
                                        }
                                    }
                                }
                                frame = ws_rx.next() => {
                                    match frame {
                                        Some(Ok(WsMessage::Text(text))) => {
                                            if let Ok(WsServerMessage::SyncHint { server_seq, .. }) =
                                                serde_json::from_str::<WsServerMessage>(&text)
                                            {
                                                let local_seq = ws_engine
                                                    .read_config()
                                                    .map(|c| c.last_server_seq)
                                                    .unwrap_or(0);
                                                if server_seq > local_seq {
                                                    ws_engine.notify_immediate_sync();
                                                }
                                            }
                                        }
                                        Some(Ok(WsMessage::Ping(payload))) => {
                                            let _ = ws_tx.send(WsMessage::Pong(payload)).await;
                                        }
                                        Some(Ok(WsMessage::Close(_))) | Some(Err(_)) | None => {
                                            break;
                                        }
                                        _ => {}
                                    }
                                }
                            }
                        }

                        ws_engine.set_ws_connected(false);
                    }
                    Err(err) => {
                        ws_engine.set_ws_connected(false);
                        // 若因 Access Token 过期导致 401，尝试静默刷新一次令牌
                        let err_str = err.to_string();
                        if err_str.contains("401") {
                            let _ = ws_engine.refresh_tokens().await;
                        }
                    }
                }

                // 指数退避重连：1s -> 2s -> 4s -> 8s -> 16s -> 最大 30s
                let sleep_secs = backoff_secs;
                backoff_secs = (backoff_secs * 2).min(30);
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(sleep_secs)) => {}
                    changed = auth_rx.changed() => {
                        if changed.is_err() {
                            break;
                        }
                        backoff_secs = 1;
                    }
                }
            }
        });
    }

    /// 本地写操作完成后调用（非阻塞，防抖合并后在后台自动推送）
    pub fn notify_local_change(&self) {
        if !self.is_logged_in() {
            return;
        }
        if let Ok(mut flag) = self.debounce_flag.lock() {
            *flag = true;
        }
        self.trigger.notify_one();
        self.emit_status();
    }

    pub fn notify_immediate_sync(&self) {
        if !self.is_logged_in() {
            return;
        }
        if let Ok(mut flag) = self.debounce_flag.lock() {
            *flag = false;
        }
        self.trigger.notify_one();
    }

    fn is_logged_in(&self) -> bool {
        self.read_config().is_ok_and(|c| c.is_logged_in())
    }

    fn read_config(&self) -> Result<SyncConfigState, String> {
        let db = self
            .db
            .lock()
            .map_err(|_| "数据库锁异常，请重试".to_string())?;
        db.get_sync_config()
    }

    fn set_runtime(&self, state: &str, last_error: Option<String>) {
        if let Ok(mut rt) = self.runtime.lock() {
            rt.state = state.to_string();
            rt.last_error = last_error;
        }
        self.emit_status();
    }

    fn set_ws_connected(&self, connected: bool) {
        let changed = if let Ok(mut rt) = self.runtime.lock() {
            if rt.ws_connected != connected {
                rt.ws_connected = connected;
                true
            } else {
                false
            }
        } else {
            false
        };
        if changed {
            self.emit_status();
        }
    }

    pub fn get_status(&self) -> Result<SyncStatus, String> {
        let (cfg, pending_count) = {
            let db = self
                .db
                .lock()
                .map_err(|_| "数据库锁异常，请重试".to_string())?;
            (db.get_sync_config()?, db.count_outbox()?)
        };

        let (state, ws_connected, last_error) = {
            let rt = self
                .runtime
                .lock()
                .map_err(|_| "同步状态锁异常".to_string())?;
            (
                if !cfg.is_logged_in() {
                    "disconnected".to_string()
                } else if rt.state.is_empty() {
                    "idle".to_string()
                } else {
                    rt.state.clone()
                },
                cfg.is_logged_in() && rt.ws_connected,
                rt.last_error.clone(),
            )
        };

        Ok(SyncStatus {
            configured: cfg.is_logged_in(),
            state,
            server_url: cfg.server_url,
            email: cfg.email,
            user_id: cfg.user_id,
            device_id: cfg.device_id,
            pending_count,
            last_synced_at: cfg.last_synced_at,
            last_server_seq: cfg.last_server_seq,
            ws_connected,
            last_error,
        })
    }

    fn emit_status(&self) {
        if let Ok(status) = self.get_status() {
            let _ = self.app.emit("sync-status-changed", status);
        }
    }

    fn emit_updated(&self, payload: SyncUpdatedPayload, attachments_changed: usize) {
        if payload.pulled_folders > 0
            || payload.pulled_notes > 0
            || payload.conflicts > 0
            || attachments_changed > 0
        {
            let _ = self.app.emit("sync-updated", payload);
        }
    }

    // ---------------- Public Auth & Sync Actions ----------------

    pub async fn check_server(&self, server_url: &str) -> Result<HealthResponse, String> {
        let base = normalize_server_url(server_url)?;
        let resp = self
            .http
            .get(format!("{base}/api/v1/health"))
            .send()
            .await
            .map_err(|e| format!("无法连接同步服务器：{e}"))?;

        if !resp.status().is_success() {
            return Err(extract_error_message(resp, "服务器健康检查失败").await);
        }
        resp.json::<HealthResponse>()
            .await
            .map_err(|e| format!("无法解析服务器健康检查响应：{e}"))
    }

    pub async fn register(
        &self,
        server_url: &str,
        email: &str,
        password: &str,
        invite_code: Option<String>,
    ) -> Result<SyncStatus, String> {
        let base = normalize_server_url(server_url)?;
        let device_id = self.read_config()?.device_id;
        let device_name = current_device_name();

        let resp = self
            .http
            .post(format!("{base}/api/v1/auth/register"))
            .json(&RegisterRequest {
                email: email.trim().to_string(),
                password: password.to_string(),
                invite_code: invite_code.filter(|s| !s.trim().is_empty()),
                device_id,
                device_name,
            })
            .send()
            .await
            .map_err(|e| format!("连接同步服务器失败：{e}"))?;

        if !resp.status().is_success() {
            return Err(extract_error_message(resp, "注册失败").await);
        }
        let auth = resp
            .json::<AuthResponse>()
            .await
            .map_err(|e| format!("解析注册响应失败：{e}"))?;

        self.complete_auth_and_initial_sync(&base, auth).await
    }

    pub async fn login(
        &self,
        server_url: &str,
        email: &str,
        password: &str,
    ) -> Result<SyncStatus, String> {
        let base = normalize_server_url(server_url)?;
        let device_id = self.read_config()?.device_id;
        let device_name = current_device_name();

        let resp = self
            .http
            .post(format!("{base}/api/v1/auth/login"))
            .json(&LoginRequest {
                email: email.trim().to_string(),
                password: password.to_string(),
                device_id,
                device_name,
            })
            .send()
            .await
            .map_err(|e| format!("连接同步服务器失败：{e}"))?;

        if !resp.status().is_success() {
            return Err(extract_error_message(resp, "登录失败").await);
        }
        let auth = resp
            .json::<AuthResponse>()
            .await
            .map_err(|e| format!("解析登录响应失败：{e}"))?;

        self.complete_auth_and_initial_sync(&base, auth).await
    }

    async fn complete_auth_and_initial_sync(
        &self,
        base_url: &str,
        auth: AuthResponse,
    ) -> Result<SyncStatus, String> {
        {
            let db = self
                .db
                .lock()
                .map_err(|_| "数据库锁异常，请重试".to_string())?;
            db.save_sync_auth(
                base_url,
                &auth.user_id,
                &auth.email,
                &auth.access_token,
                &auth.refresh_token,
            )?;
        }

        // 唤醒 WebSocket 通道使用新令牌建立实时连接
        self.auth_tx.send_modify(|gen| *gen = gen.wrapping_add(1));

        // 首次登录流程：先 Pull 云端数据（若本机从未改动则自动替换默认欢迎示例避免重复），再合并 Push 本地离线数据
        self.run_sync_cycle(true).await?;
        self.get_status()
    }

    pub async fn logout(&self) -> Result<SyncStatus, String> {
        let cfg = self.read_config()?;
        if let (Some(base), Some(refresh_token)) = (cfg.server_url, cfg.refresh_token) {
            // 尽力通知服务端吊销 refresh_token；断网也不阻塞本地登出
            let _ = self
                .http
                .post(format!("{base}/api/v1/auth/logout"))
                .json(&LogoutRequest { refresh_token })
                .send()
                .await;
        }

        {
            let db = self
                .db
                .lock()
                .map_err(|_| "数据库锁异常，请重试".to_string())?;
            db.clear_sync_auth()?;
        }

        self.auth_tx.send_modify(|gen| *gen = gen.wrapping_add(1));
        self.set_ws_connected(false);
        self.set_runtime("disconnected", None);
        self.get_status()
    }

    pub async fn sync_now(&self) -> Result<SyncStatus, String> {
        if !self.is_logged_in() {
            return Err("尚未登录云端同步账号".to_string());
        }
        self.run_sync_cycle(false).await?;
        self.get_status()
    }

    /// 按需懒加载远端图片附件：先查本地缓存，缺失时自动从云端下载并落盘本地 SQLite
    pub async fn get_or_fetch_attachment(&self, id: &str) -> Result<Option<Attachment>, String> {
        let (remote_meta, cfg) = {
            let db = self
                .db
                .lock()
                .map_err(|_| "数据库锁异常，请重试".to_string())?;
            if let Some(local) = db.get_attachment(id)? {
                return Ok(Some(local));
            }
            let remote = db.get_remote_attachment_meta(id)?;
            let cfg = db.get_sync_config()?;
            (remote, cfg)
        };

        if !cfg.is_logged_in() {
            return Ok(None);
        }

        // 即使本地 remote_attachments 暂缺元数据，只要已登录也直接按 ID 向云端拉取并通过响应头还原元信息
        let downloaded = self.download_attachment_bytes(id).await?;
        let Some(downloaded) = downloaded else {
            return Ok(None);
        };

        let resolved_note_id = match remote_meta
            .as_ref()
            .map(|m| m.note_id.clone())
            .or(downloaded.note_id)
        {
            Some(nid) if !nid.is_empty() => nid,
            _ => {
                let db = self
                    .db
                    .lock()
                    .map_err(|_| "数据库锁异常，请重试".to_string())?;
                db.find_note_id_referencing_attachment(id)?
                    .unwrap_or_default()
            }
        };

        let att = Attachment {
            id: id.to_string(),
            note_id: resolved_note_id,
            mime_type: remote_meta
                .as_ref()
                .map(|m| m.mime_type.clone())
                .or(downloaded.mime_type)
                .unwrap_or_else(|| "image/jpeg".to_string()),
            data_base64: base64::engine::general_purpose::STANDARD.encode(downloaded.bytes),
            width: remote_meta.as_ref().and_then(|m| m.width).or(downloaded.width),
            height: remote_meta.as_ref().and_then(|m| m.height).or(downloaded.height),
            created_at: remote_meta.as_ref().map(|m| m.created_at).unwrap_or_else(now_ms),
        };

        if !att.note_id.is_empty() {
            let db = self
                .db
                .lock()
                .map_err(|_| "数据库锁异常，请重试".to_string())?;
            let _ = db.cache_downloaded_attachment(&att);
        }

        Ok(Some(att))
    }

    /// 同步周期内主动预取已拉取元信息的远端图片附件至本地 SQLite，避免离线重连后打开备忘录卡在加载中
    async fn prefetch_remote_attachments(&self) -> usize {
        let pending = {
            let Ok(db) = self.db.lock() else {
                return 0;
            };
            db.list_pending_remote_attachments(16).unwrap_or_default()
        };

        let mut downloaded_count = 0usize;
        for meta in pending {
            if let Ok(Some(_)) = self.get_or_fetch_attachment(&meta.id).await {
                downloaded_count += 1;
            }
        }
        downloaded_count
    }

    // ---------------- Core Sync Engine Cycle ----------------

    async fn run_sync_cycle(&self, initial_login: bool) -> Result<(), String> {
        let _guard = self.sync_lock.lock().await;
        if !self.is_logged_in() {
            self.set_runtime("disconnected", None);
            return Ok(());
        }

        self.set_runtime("syncing", None);

        let result = self.execute_sync_steps(initial_login).await;
        match result {
            Ok(total_stats) => {
                self.set_runtime("idle", None);
                self.emit_updated(
                    SyncUpdatedPayload {
                        pulled_folders: total_stats.folders_changed,
                        pulled_notes: total_stats.notes_changed,
                        conflicts: total_stats.conflicts_created,
                    },
                    total_stats.attachments_changed,
                );
                Ok(())
            }
            Err(err) => {
                let state = if err.contains("连接") || err.contains("网络") || err.contains("超时") {
                    "offline"
                } else {
                    "error"
                };
                self.set_runtime(state, Some(err.clone()));
                Err(err)
            }
        }
    }

    async fn execute_sync_steps(&self, initial_login: bool) -> Result<SyncApplyStats, String> {
        let mut total = SyncApplyStats::default();

        if initial_login {
            // 首次登录：先全量拉取云端数据，若本机尚未产生用户改动且云端非空则清理默认欢迎示例避免重复
            let pull_stats = self.pull_all_pages(true).await?;
            merge_stats(&mut total, pull_stats);

            // 再将本地已有（离线记录或空云端时的本地数据）全部入队推送
            {
                let db = self
                    .db
                    .lock()
                    .map_err(|_| "数据库锁异常，请重试".to_string())?;
                db.enqueue_all_local_for_initial_sync()?;
            }
        } else {
            // 常规同步先增量拉取服务端最新变更（文件夹、他端编辑、附件元信息），再推送本地 Outbox；
            // 确保离线期间云端新文件夹与云端修改先完整落地、冲突副本准确生成，绝不跳过任何远端 server_seq
            let pre_pull = self.pull_all_pages(false).await?;
            merge_stats(&mut total, pre_pull);
        }

        // 1. 上传待同步图片附件二进制
        self.upload_pending_attachments().await?;

        // 2. 推送本地 Outbox（最多循环 6 轮，兼顾冲突副本二次推送与分批清空）
        let mut pushed_any = false;
        for _ in 0..6 {
            let push_stats = self.push_one_batch().await?;
            if push_stats.folders_changed > 0
                || push_stats.notes_changed > 0
                || push_stats.conflicts_created > 0
                || push_stats.needs_followup_push
            {
                pushed_any = true;
            }
            merge_stats(&mut total, push_stats);

            let remaining = {
                let db = self
                    .db
                    .lock()
                    .map_err(|_| "数据库锁异常，请重试".to_string())?;
                db.prune_orphan_attachment_outbox()?;
                db.count_outbox()?
            };
            if remaining == 0 && !push_stats.needs_followup_push {
                break;
            }
            if remaining > 0 {
                self.upload_pending_attachments().await?;
            }
        }

        // 3. 推送后补拉一轮增量游标（仅由 pull 推进 last_server_seq，防止跳过推送期间他端并发改动）
        if pushed_any || initial_login {
            let post_pull = self.pull_all_pages(false).await?;
            merge_stats(&mut total, post_pull);
            if post_pull.needs_followup_push {
                let followup = self.push_one_batch().await?;
                merge_stats(&mut total, followup);
            }
        }

        // 4. 主动预取尚未缓存到本地的远端图片附件，保证同步完成即可立即离线渲染
        let prefetched = self.prefetch_remote_attachments().await;
        total.attachments_changed += prefetched;

        Ok(total)
    }

    async fn upload_pending_attachments(&self) -> Result<(), String> {
        loop {
            let batch = {
                let db = self
                    .db
                    .lock()
                    .map_err(|_| "数据库锁异常，请重试".to_string())?;
                db.prune_orphan_attachment_outbox()?;
                db.list_pending_attachment_uploads(20)?
            };
            if batch.is_empty() {
                break;
            }

            for att in batch {
                let raw_bytes = base64::engine::general_purpose::STANDARD
                    .decode(att.data_base64.trim())
                    .map_err(|e| format!("本地图片解码失败：{e}"))?;

                let mut retried = false;
                loop {
                    let cfg = self.read_config()?;
                    let base = cfg
                        .server_url
                        .ok_or_else(|| "未配置同步服务器地址".to_string())?;
                    let token = cfg
                        .access_token
                        .ok_or_else(|| "未登录云端同步账号".to_string())?;

                    let mut req_builder = self
                        .http
                        .put(format!("{base}/api/v1/attachments/{}", att.id))
                        .bearer_auth(&token)
                        .header("content-type", &att.mime_type)
                        .header("x-note-id", &att.note_id)
                        .header("x-encryption-version", "0")
                        .body(raw_bytes.clone());

                    if let Some(w) = att.width {
                        req_builder = req_builder.header("x-width", w.to_string());
                    }
                    if let Some(h) = att.height {
                        req_builder = req_builder.header("x-height", h.to_string());
                    }

                    let resp = req_builder
                        .send()
                        .await
                        .map_err(|e| format!("网络连接异常，附件上传失败：{e}"))?;

                    if resp.status() == StatusCode::UNAUTHORIZED && !retried {
                        retried = true;
                        self.refresh_tokens().await?;
                        continue;
                    }
                    if !resp.status().is_success() {
                        return Err(extract_error_message(resp, "上传图片附件失败").await);
                    }
                    break;
                }

                let db = self
                    .db
                    .lock()
                    .map_err(|_| "数据库锁异常，请重试".to_string())?;
                db.mark_attachment_uploaded(&att.id)?;
            }
        }
        Ok(())
    }

    async fn push_one_batch(&self) -> Result<SyncApplyStats, String> {
        let cfg = self.read_config()?;
        let (req, snap) = {
            let db = self
                .db
                .lock()
                .map_err(|_| "数据库锁异常，请重试".to_string())?;
            db.build_push_batch(&cfg.device_id, PUSH_BATCH_LIMIT)?
        };

        if req.folders.is_empty() && req.notes.is_empty() && req.deleted_attachments.is_empty() {
            return Ok(SyncApplyStats::default());
        }

        let mut retried = false;
        let push_resp: SyncPushResponse = loop {
            let cur = self.read_config()?;
            let base = cur
                .server_url
                .ok_or_else(|| "未配置同步服务器地址".to_string())?;
            let token = cur
                .access_token
                .ok_or_else(|| "未登录云端同步账号".to_string())?;

            let resp = self
                .http
                .post(format!("{base}/api/v1/sync/push"))
                .bearer_auth(&token)
                .json(&req)
                .send()
                .await
                .map_err(|e| format!("网络连接异常，同步推送失败：{e}"))?;

            if resp.status() == StatusCode::UNAUTHORIZED && !retried {
                retried = true;
                self.refresh_tokens().await?;
                continue;
            }
            if !resp.status().is_success() {
                return Err(extract_error_message(resp, "同步推送失败").await);
            }
            break resp
                .json::<SyncPushResponse>()
                .await
                .map_err(|e| format!("解析同步推送响应失败：{e}"))?;
        };

        let db = self
            .db
            .lock()
            .map_err(|_| "数据库锁异常，请重试".to_string())?;
        let stats = db.apply_push_response(&push_resp, &snap)?;
        // 推送仅更新最近同步时间，绝不提前推进 last_server_seq，避免跳过尚未 Pull 的远端变更
        db.touch_last_synced_at(now_ms())?;
        Ok(stats)
    }

    async fn pull_all_pages(&self, clear_unmodified_seeds: bool) -> Result<SyncApplyStats, String> {
        let mut total = SyncApplyStats::default();
        let mut cleared_seed_once = false;

        loop {
            let mut retried = false;
            let pull_resp: SyncPullResponse = loop {
                let cur = self.read_config()?;
                let base = cur
                    .server_url
                    .ok_or_else(|| "未配置同步服务器地址".to_string())?;
                let token = cur
                    .access_token
                    .ok_or_else(|| "未登录云端同步账号".to_string())?;
                let cursor = cur.last_server_seq;

                let resp = self
                    .http
                    .get(format!(
                        "{base}/api/v1/sync/pull?cursor={cursor}&limit={PULL_PAGE_LIMIT}"
                    ))
                    .bearer_auth(&token)
                    .send()
                    .await
                    .map_err(|e| format!("网络连接异常，同步拉取失败：{e}"))?;

                if resp.status() == StatusCode::UNAUTHORIZED && !retried {
                    retried = true;
                    self.refresh_tokens().await?;
                    continue;
                }
                if !resp.status().is_success() {
                    return Err(extract_error_message(resp, "同步拉取失败").await);
                }
                break resp
                    .json::<SyncPullResponse>()
                    .await
                    .map_err(|e| format!("解析同步拉取响应失败：{e}"))?;
            };

            let has_more = pull_resp.has_more;
            let remote_has_data = !pull_resp.folders.is_empty() || !pull_resp.notes.is_empty();

            let page_stats = {
                let db = self
                    .db
                    .lock()
                    .map_err(|_| "数据库锁异常，请重试".to_string())?;
                if clear_unmodified_seeds && !cleared_seed_once && remote_has_data {
                    db.clear_unmodified_seed_data()?;
                    cleared_seed_once = true;
                }
                let stats = db.apply_pull_response(&pull_resp)?;
                db.set_last_synced(pull_resp.server_seq, now_ms())?;
                stats
            };

            merge_stats(&mut total, page_stats);
            if !has_more {
                break;
            }
        }

        Ok(total)
    }

    async fn download_attachment_bytes(
        &self,
        id: &str,
    ) -> Result<Option<DownloadedAttachment>, String> {
        let mut retried = false;
        loop {
            let cfg = self.read_config()?;
            let base = cfg
                .server_url
                .ok_or_else(|| "未配置同步服务器地址".to_string())?;
            let token = cfg
                .access_token
                .ok_or_else(|| "未登录云端同步账号".to_string())?;

            let resp = self
                .http
                .get(format!("{base}/api/v1/attachments/{id}"))
                .bearer_auth(&token)
                .send()
                .await
                .map_err(|e| format!("网络连接异常，拉取图片附件失败：{e}"))?;

            if resp.status() == StatusCode::UNAUTHORIZED && !retried {
                retried = true;
                self.refresh_tokens().await?;
                continue;
            }
            if resp.status() == StatusCode::NOT_FOUND {
                return Ok(None);
            }
            if !resp.status().is_success() {
                return Err(extract_error_message(resp, "下载图片附件失败").await);
            }
            let mime_type = resp
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .map(|s| s.split(';').next().unwrap_or(s).trim().to_string())
                .filter(|s| !s.is_empty());
            let note_id = resp
                .headers()
                .get("x-note-id")
                .and_then(|v| v.to_str().ok())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string);
            let width = resp
                .headers()
                .get("x-width")
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.trim().parse::<i64>().ok());
            let height = resp
                .headers()
                .get("x-height")
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.trim().parse::<i64>().ok());
            let bytes = resp
                .bytes()
                .await
                .map_err(|e| format!("读取图片附件字节流失败：{e}"))?;
            return Ok(Some(DownloadedAttachment {
                bytes: bytes.to_vec(),
                mime_type,
                note_id,
                width,
                height,
            }));
        }
    }

    /// 串行刷新 Access/Refresh Token（避免 HTTP 与 WS 并发刷新导致轮换令牌冲突）
    async fn refresh_tokens(&self) -> Result<(), String> {
        let _lock = self.refresh_lock.lock().await;
        let cfg = self.read_config()?;
        let base = cfg
            .server_url
            .ok_or_else(|| "未配置同步服务器地址".to_string())?;
        let refresh_token = cfg
            .refresh_token
            .ok_or_else(|| "登录状态已过期，请重新登录".to_string())?;

        let resp = self
            .http
            .post(format!("{base}/api/v1/auth/refresh"))
            .json(&RefreshRequest {
                refresh_token,
                device_id: cfg.device_id,
            })
            .send()
            .await
            .map_err(|e| format!("网络连接异常，续期令牌失败：{e}"))?;

        if resp.status() == StatusCode::UNAUTHORIZED {
            return Err("登录状态已过期，请重新登录".to_string());
        }
        if !resp.status().is_success() {
            return Err(extract_error_message(resp, "续期令牌失败").await);
        }

        let auth = resp
            .json::<AuthResponse>()
            .await
            .map_err(|e| format!("解析续期响应失败：{e}"))?;

        {
            let db = self
                .db
                .lock()
                .map_err(|_| "数据库锁异常，请重试".to_string())?;
            db.update_sync_tokens(&auth.access_token, &auth.refresh_token)?;
        }
        Ok(())
    }
}

fn merge_stats(target: &mut SyncApplyStats, delta: SyncApplyStats) {
    target.folders_changed += delta.folders_changed;
    target.notes_changed += delta.notes_changed;
    target.attachments_changed += delta.attachments_changed;
    target.conflicts_created += delta.conflicts_created;
    target.needs_followup_push |= delta.needs_followup_push;
}

pub fn normalize_server_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err("请输入同步服务器地址".to_string());
    }
    let with_scheme = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else if trimmed.starts_with("localhost")
        || trimmed.starts_with("127.0.0.1")
        || trimmed.starts_with("10.")
        || trimmed.starts_with("192.168.")
    {
        format!("http://{trimmed}")
    } else {
        format!("https://{trimmed}")
    };

    let parsed = reqwest::Url::parse(&with_scheme)
        .map_err(|_| "服务器地址格式无效，请输入如 https://memo.example.com".to_string())?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return Err("服务器地址必须为有效的 http 或 https 地址".to_string());
    }
    Ok(with_scheme.trim_end_matches('/').to_string())
}

fn build_ws_url(server_url: &str, access_token: &str) -> Option<String> {
    if server_url.is_empty() || access_token.is_empty() {
        return None;
    }
    let ws_base = if let Some(rest) = server_url.strip_prefix("https://") {
        format!("wss://{rest}")
    } else {
        let rest = server_url.strip_prefix("http://")?;
        format!("ws://{rest}")
    };
    Some(format!("{ws_base}/api/v1/ws?token={access_token}"))
}

fn current_device_name() -> String {
    let os = std::env::consts::OS;
    let arch = std::env::consts::ARCH;
    format!("oneMemo ({os}/{arch})")
}

async fn extract_error_message(resp: reqwest::Response, fallback: &str) -> String {
    let status = resp.status();
    if let Ok(body) = resp.json::<ApiErrorBody>().await {
        if !body.error.trim().is_empty() {
            return body.error;
        }
    }
    format!("{fallback} (HTTP {})", status.as_u16())
}
