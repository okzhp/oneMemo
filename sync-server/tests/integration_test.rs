use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use onememo_sync_server::config::ServerConfig;
use onememo_sync_server::create_app;
use reqwest::StatusCode;
use sync_protocol::{
    AttachmentUploadResponse, AuthResponse, FolderPushItem, HealthResponse, LoginRequest,
    LogoutRequest, NotePushItem, RefreshRequest, RegisterRequest, SyncPullResponse,
    SyncPushRequest, SyncPushResponse, WsClientMessage, WsServerMessage,
};
use tempfile::TempDir;
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message as WsMsg;

async fn spawn_test_server(
    allow_register: bool,
    invite_code: Option<String>,
) -> (String, TempDir) {
    let dir = TempDir::new().expect("create temp dir");
    let config = ServerConfig {
        bind_addr: "127.0.0.1:0".to_string(),
        data_dir: dir.path().to_path_buf(),
        jwt_secret: "test-jwt-secret-key-at-least-32-bytes-long!".to_string(),
        allow_register,
        invite_code,
        max_attachment_bytes: 5 * 1024 * 1024,
        access_token_ttl_secs: 900,
        refresh_token_ttl_secs: 3600,
    };
    let app = create_app(config).expect("create app");
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("local addr");
    tokio::spawn(async move {
        axum::serve(listener, app).await.expect("serve");
    });
    (format!("http://{addr}"), dir)
}

#[tokio::test]
async fn test_auth_gating_and_token_lifecycle() {
    let (base, _dir) = spawn_test_server(true, Some("SECRET-42".to_string())).await;
    let client = reqwest::Client::new();

    let health: HealthResponse = client
        .get(format!("{base}/api/v1/health"))
        .send()
        .await
        .expect("health")
        .json()
        .await
        .expect("health json");
    assert_eq!(health.status, "ok");
    assert!(health.allow_register);
    assert!(health.invite_code_required);

    // 缺少邀请码拒绝注册
    let res = client
        .post(format!("{base}/api/v1/auth/register"))
        .json(&RegisterRequest {
            email: "alice@example.com".to_string(),
            password: "strongpassword".to_string(),
            invite_code: None,
            device_id: "dev-a".to_string(),
            device_name: "MacBook".to_string(),
        })
        .send()
        .await
        .expect("register fail");
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    // 正确邀请码成功注册
    let auth: AuthResponse = client
        .post(format!("{base}/api/v1/auth/register"))
        .json(&RegisterRequest {
            email: "alice@example.com".to_string(),
            password: "strongpassword".to_string(),
            invite_code: Some("SECRET-42".to_string()),
            device_id: "dev-a".to_string(),
            device_name: "MacBook".to_string(),
        })
        .send()
        .await
        .expect("register ok")
        .error_for_status()
        .expect("200")
        .json()
        .await
        .expect("auth json");
    assert_eq!(auth.email, "alice@example.com");

    // 登录并验证刷新令牌轮换与登出吊销
    let login_auth: AuthResponse = client
        .post(format!("{base}/api/v1/auth/login"))
        .json(&LoginRequest {
            email: "ALICE@example.com".to_string(),
            password: "strongpassword".to_string(),
            device_id: "dev-b".to_string(),
            device_name: "Android".to_string(),
        })
        .send()
        .await
        .expect("login")
        .error_for_status()
        .expect("200")
        .json()
        .await
        .expect("login json");

    let refreshed: AuthResponse = client
        .post(format!("{base}/api/v1/auth/refresh"))
        .json(&RefreshRequest {
            refresh_token: login_auth.refresh_token.clone(),
            device_id: "dev-b".to_string(),
        })
        .send()
        .await
        .expect("refresh")
        .error_for_status()
        .expect("200")
        .json()
        .await
        .expect("refresh json");
    assert_ne!(refreshed.refresh_token, login_auth.refresh_token);

    // 旧 refresh_token 已轮换失效
    let stale_refresh = client
        .post(format!("{base}/api/v1/auth/refresh"))
        .json(&RefreshRequest {
            refresh_token: login_auth.refresh_token,
            device_id: "dev-b".to_string(),
        })
        .send()
        .await
        .expect("stale refresh");
    assert_eq!(stale_refresh.status(), StatusCode::UNAUTHORIZED);

    // 登出后新 refresh_token 同样失效
    let logout_res = client
        .post(format!("{base}/api/v1/auth/logout"))
        .json(&LogoutRequest {
            refresh_token: refreshed.refresh_token.clone(),
        })
        .send()
        .await
        .expect("logout");
    assert_eq!(logout_res.status(), StatusCode::NO_CONTENT);

    let after_logout = client
        .post(format!("{base}/api/v1/auth/refresh"))
        .json(&RefreshRequest {
            refresh_token: refreshed.refresh_token,
            device_id: "dev-b".to_string(),
        })
        .send()
        .await
        .expect("after logout");
    assert_eq!(after_logout.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn test_multi_device_sync_ws_conflict_and_attachments() {
    let (base, _dir) = spawn_test_server(true, None).await;
    let client = reqwest::Client::new();

    // 用户 A 两台设备登录
    let auth_a1: AuthResponse = client
        .post(format!("{base}/api/v1/auth/register"))
        .json(&RegisterRequest {
            email: "sync@example.com".to_string(),
            password: "password123".to_string(),
            invite_code: None,
            device_id: "dev-1".to_string(),
            device_name: "Desktop".to_string(),
        })
        .send()
        .await
        .expect("reg a1")
        .error_for_status()
        .expect("200")
        .json()
        .await
        .expect("json a1");

    let auth_a2: AuthResponse = client
        .post(format!("{base}/api/v1/auth/login"))
        .json(&LoginRequest {
            email: "sync@example.com".to_string(),
            password: "password123".to_string(),
            device_id: "dev-2".to_string(),
            device_name: "Phone".to_string(),
        })
        .send()
        .await
        .expect("login a2")
        .error_for_status()
        .expect("200")
        .json()
        .await
        .expect("json a2");

    // 用户 B 注册，验证严格用户隔离
    let auth_b: AuthResponse = client
        .post(format!("{base}/api/v1/auth/register"))
        .json(&RegisterRequest {
            email: "other@example.com".to_string(),
            password: "password123".to_string(),
            invite_code: None,
            device_id: "dev-other".to_string(),
            device_name: "Other".to_string(),
        })
        .send()
        .await
        .expect("reg b")
        .error_for_status()
        .expect("200")
        .json()
        .await
        .expect("json b");

    // 设备 2 建立 WebSocket 实时监听并测试 Ping/Pong
    let ws_url = format!(
        "{}/api/v1/ws?token={}",
        base.replace("http://", "ws://"),
        auth_a2.access_token
    );
    let (mut ws_stream, _) = tokio_tungstenite::connect_async(&ws_url)
        .await
        .expect("connect ws");

    ws_stream
        .send(WsMsg::Text(
            serde_json::to_string(&WsClientMessage::Ping)
                .expect("ping")
                .into(),
        ))
        .await
        .expect("send ping");
    let pong_msg = tokio::time::timeout(Duration::from_secs(3), ws_stream.next())
        .await
        .expect("pong timeout")
        .expect("ws frame")
        .expect("ws ok");
    let parsed_pong: WsServerMessage =
        serde_json::from_str(pong_msg.to_text().expect("text")).expect("pong json");
    assert_eq!(parsed_pong, WsServerMessage::Pong);

    // 设备 1 推送新文件夹与备忘录
    let push1: SyncPushResponse = client
        .post(format!("{base}/api/v1/sync/push"))
        .bearer_auth(&auth_a1.access_token)
        .json(&SyncPushRequest {
            device_id: "dev-1".to_string(),
            folders: vec![FolderPushItem {
                id: "folder-1".to_string(),
                name: "工作灵感".to_string(),
                color: Some("#3b82f6".to_string()),
                sort_order: 1,
                base_version: 0,
                updated_at: 1000,
                deleted_at: None,
                encryption_version: 0,
            }],
            notes: vec![NotePushItem {
                id: "note-1".to_string(),
                folder_id: Some("folder-1".to_string()),
                content: "# 初始内容\n第一版".to_string(),
                is_pinned: true,
                pinned_at: Some(1000),
                base_version: 0,
                updated_at: 1000,
                deleted_at: None,
                purged_at: None,
                encryption_version: 0,
            }],
            deleted_attachments: vec![],
        })
        .send()
        .await
        .expect("push1")
        .error_for_status()
        .expect("200")
        .json()
        .await
        .expect("push1 json");
    assert_eq!(push1.accepted_folders.len(), 1);
    assert_eq!(push1.accepted_notes.len(), 1);
    assert_eq!(push1.accepted_notes[0].version, 1);

    // 设备 2 立即收到 WebSocket sync_hint
    let hint_frame = tokio::time::timeout(Duration::from_secs(3), ws_stream.next())
        .await
        .expect("hint timeout")
        .expect("hint frame")
        .expect("hint ok");
    let hint: WsServerMessage =
        serde_json::from_str(hint_frame.to_text().expect("hint text")).expect("hint json");
    assert_eq!(
        hint,
        WsServerMessage::SyncHint {
            server_seq: push1.server_seq,
            origin_device_id: Some("dev-1".to_string()),
        }
    );

    // 设备 2 增量拉取拿到文件夹和备忘录
    let pull_a2: SyncPullResponse = client
        .get(format!("{base}/api/v1/sync/pull?cursor=0&limit=50"))
        .bearer_auth(&auth_a2.access_token)
        .send()
        .await
        .expect("pull a2")
        .error_for_status()
        .expect("200")
        .json()
        .await
        .expect("pull a2 json");
    assert_eq!(pull_a2.folders.len(), 1);
    assert_eq!(pull_a2.notes.len(), 1);
    assert_eq!(pull_a2.notes[0].version, 1);

    // 用户 B 拉取为空（用户隔离）
    let pull_b: SyncPullResponse = client
        .get(format!("{base}/api/v1/sync/pull?cursor=0&limit=50"))
        .bearer_auth(&auth_b.access_token)
        .send()
        .await
        .expect("pull b")
        .error_for_status()
        .expect("200")
        .json()
        .await
        .expect("pull b json");
    assert!(pull_b.notes.is_empty());
    assert!(pull_b.folders.is_empty());

    // 设备 2 正常更新到 v2
    let push2: SyncPushResponse = client
        .post(format!("{base}/api/v1/sync/push"))
        .bearer_auth(&auth_a2.access_token)
        .json(&SyncPushRequest {
            device_id: "dev-2".to_string(),
            folders: vec![],
            notes: vec![NotePushItem {
                id: "note-1".to_string(),
                folder_id: Some("folder-1".to_string()),
                content: "# 初始内容\n设备2更新版".to_string(),
                is_pinned: true,
                pinned_at: Some(1000),
                base_version: 1,
                updated_at: 2000,
                deleted_at: None,
                purged_at: None,
                encryption_version: 0,
            }],
            deleted_attachments: vec![],
        })
        .send()
        .await
        .expect("push2")
        .error_for_status()
        .expect("200")
        .json()
        .await
        .expect("push2 json");
    assert_eq!(push2.accepted_notes[0].version, 2);

    // 设备 1 基于旧版本 v1 推送不同内容 -> 触发离线冲突并返回服务端 v2
    let push_conflict: SyncPushResponse = client
        .post(format!("{base}/api/v1/sync/push"))
        .bearer_auth(&auth_a1.access_token)
        .json(&SyncPushRequest {
            device_id: "dev-1".to_string(),
            folders: vec![],
            notes: vec![NotePushItem {
                id: "note-1".to_string(),
                folder_id: Some("folder-1".to_string()),
                content: "# 初始内容\n设备1离线编辑版".to_string(),
                is_pinned: true,
                pinned_at: Some(1000),
                base_version: 1,
                updated_at: 2500,
                deleted_at: None,
                purged_at: None,
                encryption_version: 0,
            }],
            deleted_attachments: vec![],
        })
        .send()
        .await
        .expect("push conflict")
        .error_for_status()
        .expect("200")
        .json()
        .await
        .expect("conflict json");
    assert!(push_conflict.accepted_notes.is_empty());
    assert_eq!(push_conflict.note_conflicts.len(), 1);
    assert_eq!(push_conflict.note_conflicts[0].server_note.version, 2);
    assert_eq!(
        push_conflict.note_conflicts[0].server_note.content,
        "# 初始内容\n设备2更新版"
    );

    // 内容一致即使 base_version 落后也自动对齐，不产生冲突
    let push_same: SyncPushResponse = client
        .post(format!("{base}/api/v1/sync/push"))
        .bearer_auth(&auth_a1.access_token)
        .json(&SyncPushRequest {
            device_id: "dev-1".to_string(),
            folders: vec![],
            notes: vec![NotePushItem {
                id: "note-1".to_string(),
                folder_id: Some("folder-1".to_string()),
                content: "# 初始内容\n设备2更新版".to_string(),
                is_pinned: true,
                pinned_at: Some(1000),
                base_version: 1,
                updated_at: 2600,
                deleted_at: None,
                purged_at: None,
                encryption_version: 0,
            }],
            deleted_attachments: vec![],
        })
        .send()
        .await
        .expect("push same")
        .error_for_status()
        .expect("200")
        .json()
        .await
        .expect("same json");
    assert!(push_same.note_conflicts.is_empty());
    assert_eq!(push_same.accepted_notes[0].version, 2);

    // 图片附件上传、下载与 ETag 缓存 + 跨用户访问隔离
    let png_bytes = vec![137u8, 80, 78, 71, 13, 10, 26, 10, 1, 2, 3, 4];
    let upload_resp: AttachmentUploadResponse = client
        .put(format!("{base}/api/v1/attachments/att-1"))
        .bearer_auth(&auth_a1.access_token)
        .header("content-type", "image/png")
        .header("x-note-id", "note-1")
        .header("x-width", "320")
        .header("x-height", "240")
        .body(png_bytes.clone())
        .send()
        .await
        .expect("upload att")
        .error_for_status()
        .expect("200")
        .json()
        .await
        .expect("att json");
    assert_eq!(upload_resp.attachment.id, "att-1");
    assert_eq!(upload_resp.attachment.size_bytes, png_bytes.len() as i64);

    let dl_resp = client
        .get(format!("{base}/api/v1/attachments/att-1"))
        .bearer_auth(&auth_a2.access_token)
        .send()
        .await
        .expect("download att")
        .error_for_status()
        .expect("200");
    let etag = dl_resp
        .headers()
        .get("etag")
        .expect("etag")
        .to_str()
        .expect("etag str")
        .to_string();
    let dl_bytes = dl_resp.bytes().await.expect("bytes");
    assert_eq!(dl_bytes.as_ref(), png_bytes.as_slice());

    let not_modified = client
        .get(format!("{base}/api/v1/attachments/att-1"))
        .bearer_auth(&auth_a2.access_token)
        .header("if-none-match", etag)
        .send()
        .await
        .expect("304");
    assert_eq!(not_modified.status(), StatusCode::NOT_MODIFIED);

    // 用户 B 无法下载用户 A 的附件
    let forbidden_dl = client
        .get(format!("{base}/api/v1/attachments/att-1"))
        .bearer_auth(&auth_b.access_token)
        .send()
        .await
        .expect("other user dl");
    assert_eq!(forbidden_dl.status(), StatusCode::NOT_FOUND);
}
