use std::collections::HashMap;
use std::sync::Arc;

use sync_protocol::WsServerMessage;
use tokio::sync::{mpsc, RwLock};
use uuid::Uuid;

#[derive(Clone)]
struct ClientConn {
    conn_id: String,
    device_id: String,
    tx: mpsc::UnboundedSender<String>,
}

/// 按 user_id 隔离的轻量 WebSocket 实时广播中心
#[derive(Default, Clone)]
pub struct WsHub {
    users: Arc<RwLock<HashMap<String, Vec<ClientConn>>>>,
}

impl WsHub {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn register(
        &self,
        user_id: &str,
        device_id: &str,
    ) -> (
        String,
        mpsc::UnboundedSender<String>,
        mpsc::UnboundedReceiver<String>,
    ) {
        let conn_id = Uuid::new_v4().to_string();
        let (tx, rx) = mpsc::unbounded_channel();
        let mut guard = self.users.write().await;
        guard
            .entry(user_id.to_string())
            .or_default()
            .push(ClientConn {
                conn_id: conn_id.clone(),
                device_id: device_id.to_string(),
                tx: tx.clone(),
            });
        (conn_id, tx, rx)
    }

    pub async fn unregister(&self, user_id: &str, conn_id: &str) {
        let mut guard = self.users.write().await;
        if let Some(list) = guard.get_mut(user_id) {
            list.retain(|c| c.conn_id != conn_id);
            if list.is_empty() {
                guard.remove(user_id);
            }
        }
    }

    /// 向同一账号下其他在线设备广播 sync_hint，驱动无感增量拉取
    pub async fn broadcast_sync_hint(
        &self,
        user_id: &str,
        origin_device_id: Option<&str>,
        server_seq: i64,
    ) {
        let msg = WsServerMessage::SyncHint {
            server_seq,
            origin_device_id: origin_device_id.map(str::to_string),
        };
        let Ok(payload) = serde_json::to_string(&msg) else {
            return;
        };

        let targets = {
            let guard = self.users.read().await;
            guard.get(user_id).cloned().unwrap_or_default()
        };

        for client in targets {
            if let Some(origin) = origin_device_id {
                if !origin.is_empty() && client.device_id == origin {
                    continue;
                }
            }
            let _ = client.tx.send(payload.clone());
        }
    }
}
