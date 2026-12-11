use std::collections::HashMap;

use rusqlite::{params, OptionalExtension};
use sync_protocol::{
    AttachmentDeleteItem, FolderPushItem, NotePushItem, SyncFolder, SyncNote, SyncPullResponse,
    SyncPushRequest, SyncPushResponse,
};
use uuid::Uuid;

use crate::db::{now_ms, Database};
use crate::models::{Attachment, RemoteAttachmentMeta, SyncConfigState};

/// 推送批次快照：记录每条待推送实体当时的 outbox.updated_at，避免推送期间用户继续编辑被误清队列
#[derive(Debug, Default)]
pub struct PushBatchSnapshot {
    pub folder_ts: HashMap<String, i64>,
    pub note_ts: HashMap<String, i64>,
    pub attachment_delete_ts: HashMap<String, i64>,
}

/// 应用服务端 Push/Pull 响应后的变更统计
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct SyncApplyStats {
    pub folders_changed: usize,
    pub notes_changed: usize,
    pub attachments_changed: usize,
    pub conflicts_created: usize,
    pub needs_followup_push: bool,
}

impl Database {
    fn get_sync_meta(&self, key: &str) -> Result<Option<String>, String> {
        self.conn
            .query_row(
                "SELECT value FROM sync_state WHERE key = ?1",
                params![key],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| format!("failed to read sync_state[{key}]: {e}"))
    }

    fn set_sync_meta(&self, key: &str, value: &str) -> Result<(), String> {
        self.conn
            .execute(
                "INSERT OR REPLACE INTO sync_state (key, value) VALUES (?1, ?2)",
                params![key, value],
            )
            .map_err(|e| format!("failed to write sync_state[{key}]: {e}"))?;
        Ok(())
    }

    fn delete_sync_meta(&self, key: &str) -> Result<(), String> {
        self.conn
            .execute("DELETE FROM sync_state WHERE key = ?1", params![key])
            .map_err(|e| format!("failed to delete sync_state[{key}]: {e}"))?;
        Ok(())
    }

    pub fn get_sync_config(&self) -> Result<SyncConfigState, String> {
        let device_id = match self.get_sync_meta("device_id")? {
            Some(id) if !id.is_empty() => id,
            _ => {
                let id = Uuid::new_v4().to_string();
                self.set_sync_meta("device_id", &id)?;
                id
            }
        };

        let last_server_seq = self
            .get_sync_meta("last_server_seq")?
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(0);
        let last_synced_at = self
            .get_sync_meta("last_synced_at")?
            .and_then(|s| s.parse::<i64>().ok());

        Ok(SyncConfigState {
            server_url: self.get_sync_meta("server_url")?,
            user_id: self.get_sync_meta("user_id")?,
            email: self.get_sync_meta("email")?,
            device_id,
            access_token: self.get_sync_meta("access_token")?,
            refresh_token: self.get_sync_meta("refresh_token")?,
            last_server_seq,
            last_synced_at,
        })
    }

    pub fn save_sync_auth(
        &self,
        server_url: &str,
        user_id: &str,
        email: &str,
        access_token: &str,
        refresh_token: &str,
    ) -> Result<(), String> {
        let prev_user = self.get_sync_meta("user_id")?;
        let prev_url = self.get_sync_meta("server_url")?;
        if prev_user.as_deref() != Some(user_id) || prev_url.as_deref() != Some(server_url) {
            self.set_sync_meta("last_server_seq", "0")?;
            self.delete_sync_meta("last_synced_at")?;
        }
        self.set_sync_meta("server_url", server_url)?;
        self.set_sync_meta("user_id", user_id)?;
        self.set_sync_meta("email", email)?;
        self.set_sync_meta("access_token", access_token)?;
        self.set_sync_meta("refresh_token", refresh_token)?;
        Ok(())
    }

    pub fn update_sync_tokens(&self, access_token: &str, refresh_token: &str) -> Result<(), String> {
        self.set_sync_meta("access_token", access_token)?;
        self.set_sync_meta("refresh_token", refresh_token)?;
        Ok(())
    }

    /// 退出云端账号：仅清除认证令牌与同步游标，100% 保留本地全部备忘录与文件夹
    pub fn clear_sync_auth(&self) -> Result<(), String> {
        for key in [
            "user_id",
            "email",
            "access_token",
            "refresh_token",
            "last_server_seq",
            "last_synced_at",
        ] {
            self.delete_sync_meta(key)?;
        }
        self.conn
            .execute("DELETE FROM sync_outbox", [])
            .map_err(|e| format!("failed to clear sync_outbox on logout: {e}"))?;
        self.conn
            .execute("DELETE FROM remote_attachments", [])
            .map_err(|e| format!("failed to clear remote_attachments on logout: {e}"))?;
        Ok(())
    }

    pub fn set_last_synced(&self, server_seq: i64, synced_at: i64) -> Result<(), String> {
        let current = self
            .get_sync_meta("last_server_seq")?
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(0);
        let next_seq = current.max(server_seq);
        self.set_sync_meta("last_server_seq", &next_seq.to_string())?;
        self.set_sync_meta("last_synced_at", &synced_at.to_string())?;
        Ok(())
    }

    pub fn touch_last_synced_at(&self, synced_at: i64) -> Result<(), String> {
        self.set_sync_meta("last_synced_at", &synced_at.to_string())?;
        Ok(())
    }

    pub fn count_outbox(&self) -> Result<usize, String> {
        let count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM sync_outbox", [], |row| row.get(0))
            .map_err(|e| format!("failed to count sync_outbox: {e}"))?;
        Ok(count.max(0) as usize)
    }

    pub fn has_user_mutated(&self) -> Result<bool, String> {
        let val: Option<String> = self
            .conn
            .query_row(
                "SELECT value FROM app_meta WHERE key = 'user_mutated'",
                [],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| format!("failed to read user_mutated: {e}"))?;
        Ok(val.as_deref() == Some("1"))
    }

    /// 新设备首次登录已有云端数据时，清理未被用户编辑过的默认欢迎示例，避免多端重复出现欢迎备忘录
    pub fn clear_unmodified_seed_data(&self) -> Result<(), String> {
        if self.has_user_mutated()? {
            return Ok(());
        }
        self.conn
            .execute_batch(
                "
                DELETE FROM notes_fts;
                DELETE FROM attachments;
                DELETE FROM notes;
                DELETE FROM folders;
                DELETE FROM sync_outbox;
                ",
            )
            .map_err(|e| format!("failed to clear unmodified seed data: {e}"))?;
        Ok(())
    }

    /// 首次登录合并离线数据：将本地尚未入队的文件夹、备忘录与附件全部加入 Outbox，确保零覆盖零丢失
    pub fn enqueue_all_local_for_initial_sync(&self) -> Result<(), String> {
        let ts = now_ms();
        self.conn
            .execute(
                "INSERT OR IGNORE INTO sync_outbox (entity_type, entity_id, op, base_version, updated_at, retry_count)
                 SELECT 'folder', id, 'upsert', 0, ?1, 0 FROM folders",
                params![ts],
            )
            .map_err(|e| format!("failed to enqueue local folders: {e}"))?;

        self.conn
            .execute(
                "INSERT OR IGNORE INTO sync_outbox (entity_type, entity_id, op, base_version, updated_at, retry_count)
                 SELECT 'note', id, 'upsert', 0, ?1, 0 FROM notes",
                params![ts],
            )
            .map_err(|e| format!("failed to enqueue local notes: {e}"))?;

        self.conn
            .execute(
                "INSERT OR IGNORE INTO sync_outbox (entity_type, entity_id, op, base_version, updated_at, retry_count)
                 SELECT 'attachment', id, 'upsert', 0, ?1, 0 FROM attachments",
                params![ts],
            )
            .map_err(|e| format!("failed to enqueue local attachments: {e}"))?;

        Ok(())
    }

    /// 获取待上传二进制的本地图片附件列表
    pub fn list_pending_attachment_uploads(&self, limit: usize) -> Result<Vec<Attachment>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT a.id, a.note_id, a.mime_type, a.data_base64, a.width, a.height, a.created_at
                 FROM sync_outbox o
                 INNER JOIN attachments a ON a.id = o.entity_id
                 WHERE o.entity_type = 'attachment' AND o.op = 'upsert'
                 ORDER BY o.updated_at ASC
                 LIMIT ?1",
            )
            .map_err(|e| format!("failed to query pending attachment uploads: {e}"))?;

        let rows = stmt
            .query_map(params![limit as i64], |row| {
                Ok(Attachment {
                    id: row.get(0)?,
                    note_id: row.get(1)?,
                    mime_type: row.get(2)?,
                    data_base64: row.get(3)?,
                    width: row.get(4)?,
                    height: row.get(5)?,
                    created_at: row.get(6)?,
                })
            })
            .map_err(|e| format!("failed to map pending attachment uploads: {e}"))?;

        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("failed to collect pending attachment uploads: {e}"))
    }

    pub fn mark_attachment_uploaded(&self, id: &str) -> Result<(), String> {
        self.conn
            .execute(
                "DELETE FROM sync_outbox WHERE entity_type = 'attachment' AND entity_id = ?1 AND op = 'upsert'",
                params![id],
            )
            .map_err(|e| format!("failed to mark attachment uploaded: {e}"))?;
        Ok(())
    }

    /// 清理已被级联删除但仍残留在 sync_outbox 中的无效附件上传项
    pub fn prune_orphan_attachment_outbox(&self) -> Result<(), String> {
        self.conn
            .execute(
                "DELETE FROM sync_outbox
                 WHERE entity_type = 'attachment' AND op = 'upsert'
                   AND entity_id NOT IN (SELECT id FROM attachments)",
                [],
            )
            .map_err(|e| format!("failed to prune orphan attachment outbox: {e}"))?;
        Ok(())
    }

    /// 从 sync_outbox 构建一批 Push 请求（含快照时间戳用于防并发写回竞态）
    pub fn build_push_batch(
        &self,
        device_id: &str,
        limit: usize,
    ) -> Result<(SyncPushRequest, PushBatchSnapshot), String> {
        let mut req = SyncPushRequest {
            device_id: device_id.to_string(),
            ..Default::default()
        };
        let mut snap = PushBatchSnapshot::default();

        // 1. 待同步文件夹
        {
            let mut stmt = self
                .conn
                .prepare(
                    "SELECT o.entity_id, o.base_version, o.updated_at,
                            f.name, f.color, f.sort_order, f.updated_at, f.deleted_at, f.encryption_version
                     FROM sync_outbox o
                     LEFT JOIN folders f ON f.id = o.entity_id
                     WHERE o.entity_type = 'folder'
                     ORDER BY o.updated_at ASC
                     LIMIT ?1",
                )
                .map_err(|e| format!("failed to prepare folder outbox query: {e}"))?;

            let rows = stmt
                .query_map(params![limit as i64], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, i64>(2)?,
                        row.get::<_, Option<String>>(3)?,
                        row.get::<_, Option<String>>(4)?,
                        row.get::<_, Option<i64>>(5)?,
                        row.get::<_, Option<i64>>(6)?,
                        row.get::<_, Option<i64>>(7)?,
                        row.get::<_, Option<i64>>(8)?,
                    ))
                })
                .map_err(|e| format!("failed to query folder outbox: {e}"))?;

            let mut missing_ids = Vec::new();
            for row in rows {
                let (id, base_ver, ob_ts, name, color, sort_order, f_ts, del_at, enc_ver) =
                    row.map_err(|e| format!("failed to read folder outbox row: {e}"))?;
                if let Some(name) = name {
                    snap.folder_ts.insert(id.clone(), ob_ts);
                    req.folders.push(FolderPushItem {
                        id,
                        name,
                        color,
                        sort_order: sort_order.unwrap_or(0),
                        base_version: base_ver,
                        updated_at: f_ts.unwrap_or(ob_ts),
                        deleted_at: del_at,
                        encryption_version: enc_ver.unwrap_or(0),
                    });
                } else {
                    missing_ids.push(id);
                }
            }
            for id in missing_ids {
                let _ = self.conn.execute(
                    "DELETE FROM sync_outbox WHERE entity_type = 'folder' AND entity_id = ?1",
                    params![id],
                );
            }
        }

        // 2. 待同步备忘录（upsert 与 purge 墓碑）
        {
            let mut stmt = self
                .conn
                .prepare(
                    "SELECT o.entity_id, o.op, o.base_version, o.updated_at,
                            n.folder_id, n.content, n.is_pinned, n.pinned_at, n.updated_at, n.deleted_at, n.encryption_version
                     FROM sync_outbox o
                     LEFT JOIN notes n ON n.id = o.entity_id
                     WHERE o.entity_type = 'note'
                     ORDER BY o.updated_at ASC
                     LIMIT ?1",
                )
                .map_err(|e| format!("failed to prepare note outbox query: {e}"))?;

            let rows = stmt
                .query_map(params![limit as i64], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, i64>(2)?,
                        row.get::<_, i64>(3)?,
                        row.get::<_, Option<String>>(4)?,
                        row.get::<_, Option<String>>(5)?,
                        row.get::<_, Option<i64>>(6)?,
                        row.get::<_, Option<i64>>(7)?,
                        row.get::<_, Option<i64>>(8)?,
                        row.get::<_, Option<i64>>(9)?,
                        row.get::<_, Option<i64>>(10)?,
                    ))
                })
                .map_err(|e| format!("failed to query note outbox: {e}"))?;

            let mut missing_upsert_ids = Vec::new();
            for row in rows {
                let (
                    id,
                    op,
                    base_ver,
                    ob_ts,
                    folder_id,
                    content,
                    is_pinned,
                    pinned_at,
                    n_ts,
                    del_at,
                    enc_ver,
                ) = row.map_err(|e| format!("failed to read note outbox row: {e}"))?;
                if op == "purge" {
                    snap.note_ts.insert(id.clone(), ob_ts);
                    req.notes.push(NotePushItem {
                        id,
                        folder_id: None,
                        content: String::new(),
                        is_pinned: false,
                        pinned_at: None,
                        base_version: base_ver,
                        updated_at: ob_ts,
                        deleted_at: Some(ob_ts),
                        purged_at: Some(ob_ts),
                        encryption_version: 0,
                    });
                } else if let Some(content) = content {
                    snap.note_ts.insert(id.clone(), ob_ts);
                    let pinned = is_pinned.unwrap_or(0) != 0;
                    req.notes.push(NotePushItem {
                        id,
                        folder_id,
                        content,
                        is_pinned: pinned,
                        pinned_at: if pinned { pinned_at } else { None },
                        base_version: base_ver,
                        updated_at: n_ts.unwrap_or(ob_ts),
                        deleted_at: del_at,
                        purged_at: None,
                        encryption_version: enc_ver.unwrap_or(0),
                    });
                } else {
                    missing_upsert_ids.push(id);
                }
            }
            for id in missing_upsert_ids {
                let _ = self.conn.execute(
                    "DELETE FROM sync_outbox WHERE entity_type = 'note' AND entity_id = ?1",
                    params![id],
                );
            }
        }

        // 3. 待同步附件删除墓碑
        {
            let mut stmt = self
                .conn
                .prepare(
                    "SELECT entity_id, updated_at
                     FROM sync_outbox
                     WHERE entity_type = 'attachment' AND op = 'purge'
                     ORDER BY updated_at ASC
                     LIMIT ?1",
                )
                .map_err(|e| format!("failed to prepare attachment delete outbox: {e}"))?;

            let rows = stmt
                .query_map(params![limit as i64], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
                })
                .map_err(|e| format!("failed to query attachment delete outbox: {e}"))?;

            for row in rows {
                let (id, ob_ts) =
                    row.map_err(|e| format!("failed to read attachment delete row: {e}"))?;
                snap.attachment_delete_ts.insert(id.clone(), ob_ts);
                req.deleted_attachments.push(AttachmentDeleteItem {
                    id,
                    deleted_at: ob_ts,
                });
            }
        }

        Ok((req, snap))
    }

    /// 应用服务端 Push 响应：对齐版本号、清理已同步 Outbox，并对离线冲突自动生成「冲突副本」
    pub fn apply_push_response(
        &self,
        resp: &SyncPushResponse,
        snap: &PushBatchSnapshot,
    ) -> Result<SyncApplyStats, String> {
        let mut stats = SyncApplyStats::default();

        // 1. 文件夹正常回执
        for ack in &resp.accepted_folders {
            let expected_ts = snap.folder_ts.get(&ack.id).copied();
            let unchanged = self.outbox_matches_ts("folder", &ack.id, expected_ts)?;
            if unchanged {
                self.conn
                    .execute(
                        "UPDATE folders SET version = ?1 WHERE id = ?2",
                        params![ack.version, ack.id],
                    )
                    .map_err(|e| format!("failed to update folder version: {e}"))?;
                self.remove_outbox("folder", &ack.id)?;
            } else {
                // 推送期间用户又修改了该文件夹：保留队列并推进 base_version，下一轮自动推送
                self.update_outbox_base_version("folder", &ack.id, ack.version)?;
                stats.needs_followup_push = true;
            }
        }

        // 2. 文件夹服务端最终裁决（LWW 或重名归一化）
        for folder in &resp.resolved_folders {
            self.apply_remote_folder(folder)?;
            let expected_ts = snap.folder_ts.get(&folder.id).copied();
            if self.outbox_matches_ts("folder", &folder.id, expected_ts)? {
                self.remove_outbox("folder", &folder.id)?;
            } else {
                self.update_outbox_base_version("folder", &folder.id, folder.version)?;
                stats.needs_followup_push = true;
            }
            stats.folders_changed += 1;
        }

        // 3. 备忘录正常回执
        for ack in &resp.accepted_notes {
            let expected_ts = snap.note_ts.get(&ack.id).copied();
            let unchanged = self.outbox_matches_ts("note", &ack.id, expected_ts)?;
            if unchanged {
                self.conn
                    .execute(
                        "UPDATE notes SET version = ?1 WHERE id = ?2",
                        params![ack.version, ack.id],
                    )
                    .map_err(|e| format!("failed to update note version: {e}"))?;
                self.remove_outbox("note", &ack.id)?;
            } else {
                self.update_outbox_base_version("note", &ack.id, ack.version)?;
                stats.needs_followup_push = true;
            }
        }

        // 4. 备忘录离线冲突：本地版另存为「（冲突副本）」并入队同步，原 ID 对齐服务端最新版本，确保零丢失
        for conflict in &resp.note_conflicts {
            let created_copy = self.resolve_note_conflict(&conflict.server_note)?;
            if created_copy {
                stats.conflicts_created += 1;
                stats.needs_followup_push = true;
            }
            self.remove_outbox("note", &conflict.id)?;
            stats.notes_changed += 1;
        }

        // 5. 附件删除墓碑清理
        for (att_id, expected_ts) in &snap.attachment_delete_ts {
            if self.outbox_matches_ts("attachment", att_id, Some(*expected_ts))? {
                self.remove_outbox("attachment", att_id)?;
            }
        }

        Ok(stats)
    }

    /// 应用服务端增量 Pull 响应（不回写 sync_outbox，除非为保护本地未同步改动而生成冲突副本）
    pub fn apply_pull_response(&self, resp: &SyncPullResponse) -> Result<SyncApplyStats, String> {
        let mut stats = SyncApplyStats::default();

        // 1. 先应用文件夹（避免备忘录外键 folder_id 引用不存在的文件夹）
        for folder in &resp.folders {
            let has_local_pending = self.has_outbox("folder", &folder.id)?;
            if has_local_pending {
                // 若本地已有待推送修改，仅在服务端更新更晚时覆盖，否则交由下轮 Push 裁决
                let local_ts: Option<i64> = self
                    .conn
                    .query_row(
                        "SELECT updated_at FROM folders WHERE id = ?1",
                        params![folder.id],
                        |row| row.get(0),
                    )
                    .optional()
                    .map_err(|e| format!("failed to read local folder ts: {e}"))?;
                if local_ts.is_some_and(|t| t > folder.updated_at) {
                    self.update_outbox_base_version("folder", &folder.id, folder.version)?;
                    stats.needs_followup_push = true;
                    continue;
                }
                self.remove_outbox("folder", &folder.id)?;
            }
            if self.apply_remote_folder(folder)? {
                stats.folders_changed += 1;
            }
        }

        // 2. 应用备忘录
        for note in &resp.notes {
            if let Some(local_base_ver) = self.outbox_base_version("note", &note.id)? {
                // 若拉取到的版本不高于本地改动所基于的基线版本（如本机早先推送的回显），跳过以避免误判冲突
                if note.purged_at.is_none() && note.version <= local_base_ver {
                    continue;
                }
                let created_copy = self.resolve_note_conflict(note)?;
                if created_copy {
                    stats.conflicts_created += 1;
                    stats.needs_followup_push = true;
                }
                self.remove_outbox("note", &note.id)?;
                stats.notes_changed += 1;
            } else if self.apply_remote_note(note)? {
                stats.notes_changed += 1;
            }
        }

        // 3. 应用图片附件元信息（本地缺失时记入 remote_attachments 供同步预取或按需懒下载）
        for att in &resp.attachments {
            if att.deleted_at.is_some() {
                let del_local = self
                    .conn
                    .execute("DELETE FROM attachments WHERE id = ?1", params![att.id])
                    .unwrap_or(0);
                let del_remote = self
                    .conn
                    .execute("DELETE FROM remote_attachments WHERE id = ?1", params![att.id])
                    .unwrap_or(0);
                if del_local > 0 || del_remote > 0 {
                    stats.attachments_changed += 1;
                }
            } else {
                let exists_locally: bool = self
                    .conn
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM attachments WHERE id = ?1)",
                        params![att.id],
                        |row| row.get(0),
                    )
                    .map_err(|e| format!("failed to check local attachment: {e}"))?;
                if !exists_locally {
                    self.conn
                        .execute(
                            "INSERT OR REPLACE INTO remote_attachments (id, note_id, mime_type, width, height, created_at, deleted_at)
                             VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL)",
                            params![
                                att.id,
                                att.note_id,
                                att.mime_type,
                                att.width,
                                att.height,
                                att.created_at
                            ],
                        )
                        .map_err(|e| format!("failed to store remote attachment meta: {e}"))?;
                    stats.attachments_changed += 1;
                }
            }
        }

        Ok(stats)
    }

    pub fn get_remote_attachment_meta(
        &self,
        id: &str,
    ) -> Result<Option<RemoteAttachmentMeta>, String> {
        self.conn
            .query_row(
                "SELECT id, note_id, mime_type, width, height, created_at
                 FROM remote_attachments
                 WHERE id = ?1 AND deleted_at IS NULL",
                params![id],
                |row| {
                    Ok(RemoteAttachmentMeta {
                        id: row.get(0)?,
                        note_id: row.get(1)?,
                        mime_type: row.get(2)?,
                        width: row.get(3)?,
                        height: row.get(4)?,
                        created_at: row.get(5)?,
                    })
                },
            )
            .optional()
            .map_err(|e| format!("failed to query remote attachment meta: {e}"))
    }

    /// 列出尚未缓存到本地 SQLite 的远端附件（仅限本地存在对应未彻底删除的备忘录）
    pub fn list_pending_remote_attachments(
        &self,
        limit: usize,
    ) -> Result<Vec<RemoteAttachmentMeta>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT r.id, r.note_id, r.mime_type, r.width, r.height, r.created_at
                 FROM remote_attachments r
                 INNER JOIN notes n ON n.id = r.note_id
                 LEFT JOIN attachments a ON a.id = r.id
                 WHERE r.deleted_at IS NULL AND a.id IS NULL
                 ORDER BY r.created_at DESC
                 LIMIT ?1",
            )
            .map_err(|e| format!("failed to query pending remote attachments: {e}"))?;

        let rows = stmt
            .query_map(params![limit as i64], |row| {
                Ok(RemoteAttachmentMeta {
                    id: row.get(0)?,
                    note_id: row.get(1)?,
                    mime_type: row.get(2)?,
                    width: row.get(3)?,
                    height: row.get(4)?,
                    created_at: row.get(5)?,
                })
            })
            .map_err(|e| format!("failed to map pending remote attachments: {e}"))?;

        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("failed to collect pending remote attachments: {e}"))
    }

    /// 按正文中的 `attachment://<id>` 引用反查所属备忘录 ID（用于直连下载远端附件兜底）
    pub fn find_note_id_referencing_attachment(&self, id: &str) -> Result<Option<String>, String> {
        let pattern = format!("%attachment://{id}%");
        self.conn
            .query_row(
                "SELECT id FROM notes WHERE content LIKE ?1 LIMIT 1",
                params![pattern],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| format!("failed to find note referencing attachment: {e}"))
    }

    /// 缓存从云端懒下载的图片附件到本地 SQLite（不写入 sync_outbox）
    pub fn cache_downloaded_attachment(&self, att: &Attachment) -> Result<(), String> {
        // 确保所属备忘录存在（若已被删除则跳过缓存）
        let note_exists: bool = self
            .conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM notes WHERE id = ?1)",
                params![att.note_id],
                |row| row.get(0),
            )
            .map_err(|e| format!("failed to check attachment note: {e}"))?;
        if !note_exists {
            return Ok(());
        }

        self.conn
            .execute(
                "INSERT OR REPLACE INTO attachments (id, note_id, mime_type, data_base64, width, height, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    att.id,
                    att.note_id,
                    att.mime_type,
                    att.data_base64,
                    att.width,
                    att.height,
                    att.created_at
                ],
            )
            .map_err(|e| format!("failed to cache downloaded attachment: {e}"))?;

        let _ = self
            .conn
            .execute("DELETE FROM remote_attachments WHERE id = ?1", params![att.id]);
        Ok(())
    }

    // ---------------- Internal Helpers ----------------

    fn outbox_base_version(&self, entity_type: &str, entity_id: &str) -> Result<Option<i64>, String> {
        self.conn
            .query_row(
                "SELECT base_version FROM sync_outbox WHERE entity_type = ?1 AND entity_id = ?2",
                params![entity_type, entity_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| format!("failed to query sync_outbox base_version: {e}"))
    }

    fn has_outbox(&self, entity_type: &str, entity_id: &str) -> Result<bool, String> {
        self.conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sync_outbox WHERE entity_type = ?1 AND entity_id = ?2)",
                params![entity_type, entity_id],
                |row| row.get(0),
            )
            .map_err(|e| format!("failed to check sync_outbox: {e}"))
    }

    fn outbox_matches_ts(
        &self,
        entity_type: &str,
        entity_id: &str,
        expected_ts: Option<i64>,
    ) -> Result<bool, String> {
        let current: Option<i64> = self
            .conn
            .query_row(
                "SELECT updated_at FROM sync_outbox WHERE entity_type = ?1 AND entity_id = ?2",
                params![entity_type, entity_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| format!("failed to inspect sync_outbox ts: {e}"))?;
        Ok(match (current, expected_ts) {
            (Some(cur), Some(exp)) => cur == exp,
            (None, _) => true,
            _ => false,
        })
    }

    fn remove_outbox(&self, entity_type: &str, entity_id: &str) -> Result<(), String> {
        self.conn
            .execute(
                "DELETE FROM sync_outbox WHERE entity_type = ?1 AND entity_id = ?2",
                params![entity_type, entity_id],
            )
            .map_err(|e| format!("failed to remove sync_outbox entry: {e}"))?;
        Ok(())
    }

    fn update_outbox_base_version(
        &self,
        entity_type: &str,
        entity_id: &str,
        new_base_version: i64,
    ) -> Result<(), String> {
        self.conn
            .execute(
                "UPDATE sync_outbox SET base_version = ?1 WHERE entity_type = ?2 AND entity_id = ?3",
                params![new_base_version, entity_type, entity_id],
            )
            .map_err(|e| format!("failed to advance outbox base_version: {e}"))?;
        Ok(())
    }

    fn apply_remote_folder(&self, folder: &SyncFolder) -> Result<bool, String> {
        struct LocalFolderSnapshot {
            name: String,
            color: Option<String>,
            sort_order: i64,
            version: i64,
            updated_at: i64,
            deleted_at: Option<i64>,
        }

        let existing: Option<LocalFolderSnapshot> = self
            .conn
            .query_row(
                "SELECT name, color, sort_order, version, updated_at, deleted_at FROM folders WHERE id = ?1",
                params![folder.id],
                |row| {
                    Ok(LocalFolderSnapshot {
                        name: row.get(0)?,
                        color: row.get(1)?,
                        sort_order: row.get(2)?,
                        version: row.get(3)?,
                        updated_at: row.get(4)?,
                        deleted_at: row.get(5)?,
                    })
                },
            )
            .optional()
            .map_err(|e| format!("failed to check local folder: {e}"))?;

        if let Some(local) = existing {
            if local.name == folder.name
                && local.color == folder.color
                && local.sort_order == folder.sort_order
                && local.version == folder.version
                && local.updated_at == folder.updated_at
                && local.deleted_at == folder.deleted_at
            {
                return Ok(false);
            }
        }

        self.conn
            .execute(
                "INSERT INTO folders (id, name, color, sort_order, version, updated_at, deleted_at, encryption_version)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT(id) DO UPDATE SET
                   name = excluded.name,
                   color = excluded.color,
                   sort_order = excluded.sort_order,
                   version = excluded.version,
                   updated_at = excluded.updated_at,
                   deleted_at = excluded.deleted_at,
                   encryption_version = excluded.encryption_version",
                params![
                    folder.id,
                    folder.name,
                    folder.color,
                    folder.sort_order,
                    folder.version,
                    folder.updated_at,
                    folder.deleted_at,
                    folder.encryption_version
                ],
            )
            .map_err(|e| format!("failed to apply remote folder: {e}"))?;
        Ok(true)
    }

    fn apply_remote_note(&self, note: &SyncNote) -> Result<bool, String> {
        if note.purged_at.is_some() {
            self.delete_fts(&note.id)?;
            let affected = self
                .conn
                .execute("DELETE FROM notes WHERE id = ?1", params![note.id])
                .map_err(|e| format!("failed to apply remote note purge: {e}"))?;
            return Ok(affected > 0);
        }

        // 若 folder_id 指向尚不存在的文件夹，则暂时置空避免外键报错
        let safe_folder_id = match &note.folder_id {
            Some(fid) => {
                let exists: bool = self
                    .conn
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM folders WHERE id = ?1)",
                        params![fid],
                        |row| row.get(0),
                    )
                    .unwrap_or(false);
                if exists {
                    Some(fid.clone())
                } else {
                    None
                }
            }
            None => None,
        };

        let existing_local = self.get_note(&note.id)?;
        // 兼容旧版未返回 pinned_at 的服务端：若云端置顶但无 pinned_at，优先保留本地 pinned_at，新置顶则取当前时间
        let effective_pinned_at = if note.is_pinned {
            note.pinned_at.or_else(|| {
                existing_local
                    .as_ref()
                    .filter(|l| l.is_pinned)
                    .and_then(|l| l.pinned_at)
            }).or_else(|| Some(now_ms()))
        } else {
            None
        };

        if let Some(local) = existing_local {
            if local.folder_id == safe_folder_id
                && local.content == note.content
                && local.is_pinned == note.is_pinned
                && local.pinned_at == effective_pinned_at
                && local.version == note.version
                && local.updated_at == note.updated_at
                && local.deleted_at == note.deleted_at
            {
                return Ok(false);
            }
        }

        self.conn
            .execute(
                "INSERT INTO notes (id, folder_id, content, is_pinned, pinned_at, version, updated_at, deleted_at, encryption_version)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT(id) DO UPDATE SET
                   folder_id = excluded.folder_id,
                   content = excluded.content,
                   is_pinned = excluded.is_pinned,
                   pinned_at = excluded.pinned_at,
                   version = excluded.version,
                   updated_at = excluded.updated_at,
                   deleted_at = excluded.deleted_at,
                   encryption_version = excluded.encryption_version",
                params![
                    note.id,
                    safe_folder_id,
                    note.content,
                    i64::from(note.is_pinned),
                    effective_pinned_at,
                    note.version,
                    note.updated_at,
                    note.deleted_at,
                    note.encryption_version
                ],
            )
            .map_err(|e| format!("failed to apply remote note: {e}"))?;

        self.upsert_fts(&note.id, &note.content)?;
        Ok(true)
    }

    /// 离线冲突解决：若本地正文与云端不同，将本地内容另存为「原标题（冲突副本）」并入队同步，再将原 ID 对齐云端
    fn resolve_note_conflict(&self, server_note: &SyncNote) -> Result<bool, String> {
        let local = self.get_note(&server_note.id)?;
        let mut created_copy = false;

        if let Some(local_note) = local {
            let local_has_text = !local_note.content.trim().is_empty();
            let content_differs = server_note.purged_at.is_some()
                || local_note.content.trim() != server_note.content.trim();

            if local_has_text && content_differs && local_note.deleted_at.is_none() {
                let copy_id = Uuid::new_v4().to_string();
                let copy_content = append_conflict_suffix(&local_note.content);
                let ts = now_ms();

                let copy_pinned_at = if local_note.is_pinned {
                    Some(ts)
                } else {
                    None
                };
                self.conn
                    .execute(
                        "INSERT INTO notes (id, folder_id, content, is_pinned, pinned_at, version, updated_at, deleted_at, encryption_version)
                         VALUES (?1, ?2, ?3, ?4, ?5, 1, ?6, NULL, 0)",
                        params![
                            copy_id,
                            local_note.folder_id,
                            copy_content,
                            i64::from(local_note.is_pinned),
                            copy_pinned_at,
                            ts
                        ],
                    )
                    .map_err(|e| format!("failed to create conflict copy note: {e}"))?;
                self.upsert_fts(&copy_id, &copy_content)?;
                self.enqueue_outbox("note", &copy_id, "upsert", 0)?;
                created_copy = true;
            }
        }

        self.apply_remote_note(server_note)?;
        Ok(created_copy)
    }
}

/// 在 Markdown 首行标题末尾追加「（冲突副本）」，保留原 Markdown 标题层级与正文内容
fn append_conflict_suffix(content: &str) -> String {
    let mut lines = content.splitn(2, '\n');
    let first = lines.next().unwrap_or("");
    let rest = lines.next();
    let trimmed_first = first.trim_end();
    let updated_first = if trimmed_first.contains("（冲突副本）") {
        trimmed_first.to_string()
    } else if trimmed_first.is_empty() || trimmed_first == "#" {
        "# 未命名备忘录（冲突副本）".to_string()
    } else {
        format!("{trimmed_first}（冲突副本）")
    };
    match rest {
        Some(tail) => format!("{updated_first}\n{tail}"),
        None => updated_first,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{CreateNoteInput, NoteQuery};
    use sync_protocol::NotePushConflict;

    #[test]
    fn test_outbox_coalescing_preserves_base_version_and_cancels_unsynced_purge() {
        let db = Database::open_in_memory().expect("open db");

        // 新建并编辑 3 次 -> outbox 仅保留 1 条且 base_version 保持 0
        let n1 = db
            .create_note(&CreateNoteInput {
                folder_id: None,
                content: Some("# 草稿\n第1次".to_string()),
                is_pinned: Some(false),
            })
            .expect("create n1");
        db.update_note(&n1.id, "# 草稿\n第2次").expect("u2");
        db.update_note(&n1.id, "# 草稿\n第3次").expect("u3");

        let (batch, _) = db.build_push_batch("dev-1", 50).expect("batch");
        assert_eq!(batch.notes.len(), 1);
        assert_eq!(batch.notes[0].base_version, 0);
        assert_eq!(batch.notes[0].content, "# 草稿\n第3次");

        // 尚未上传云端的离线新建备忘录被彻底删除 -> 直接从 outbox 消除，不发多余墓碑
        db.purge_note(&n1.id).expect("purge unsynced");
        assert_eq!(db.count_outbox().expect("count"), 0);
    }

    #[test]
    fn test_conflict_resolution_creates_copy_and_aligns_original() {
        let db = Database::open_in_memory().expect("open db");
        let note = db
            .create_note(&CreateNoteInput {
                folder_id: None,
                content: Some("# 会议纪要\n本地离线修改内容".to_string()),
                is_pinned: Some(true),
            })
            .expect("create note");

        let (batch, snap) = db.build_push_batch("dev-1", 50).expect("build batch");
        assert_eq!(batch.notes.len(), 1);

        let resp = SyncPushResponse {
            server_seq: 12,
            accepted_folders: vec![],
            resolved_folders: vec![],
            accepted_notes: vec![],
            note_conflicts: vec![NotePushConflict {
                id: note.id.clone(),
                server_note: SyncNote {
                    id: note.id.clone(),
                    folder_id: None,
                    content: "# 会议纪要\n另一设备已同步版本".to_string(),
                    is_pinned: true,
                    pinned_at: Some(now_ms()),
                    version: 4,
                    updated_at: now_ms(),
                    deleted_at: None,
                    purged_at: None,
                    server_seq: 12,
                    encryption_version: 0,
                },
            }],
        };

        let stats = db
            .apply_push_response(&resp, &snap)
            .expect("apply conflict response");
        assert_eq!(stats.conflicts_created, 1);
        assert!(stats.needs_followup_push);

        // 原 ID 已对齐为云端 v4 版本
        let aligned = db.get_note(&note.id).expect("get aligned").expect("exists");
        assert_eq!(aligned.version, 4);
        assert_eq!(aligned.content, "# 会议纪要\n另一设备已同步版本");

        // 本地离线内容以新 UUID 保留为「冲突副本」并已进入 outbox 等待推送
        let all = db.list_notes(&NoteQuery::default()).expect("list all");
        let conflict_copy = all
            .iter()
            .find(|n| n.id != note.id && n.content.contains("（冲突副本）"))
            .expect("conflict copy exists");
        assert!(conflict_copy.content.contains("本地离线修改内容"));
        assert_eq!(db.count_outbox().expect("outbox has copy"), 1);
    }

    #[test]
    fn test_pull_purge_tombstone_removes_local_note() {
        let db = Database::open_in_memory().expect("open db");
        let pull = SyncPullResponse {
            server_seq: 5,
            has_more: false,
            folders: vec![],
            notes: vec![SyncNote {
                id: "remote-n1".to_string(),
                folder_id: None,
                content: "# 来自云端\n内容".to_string(),
                is_pinned: false,
                pinned_at: None,
                version: 1,
                updated_at: 1000,
                deleted_at: None,
                purged_at: None,
                server_seq: 5,
                encryption_version: 0,
            }],
            attachments: vec![],
        };
        let stats = db.apply_pull_response(&pull).expect("apply pull");
        assert_eq!(stats.notes_changed, 1);
        assert!(db.get_note("remote-n1").expect("exists").is_some());

        // 拉取彻底删除墓碑 -> 物理移除本地备忘录
        let purge_pull = SyncPullResponse {
            server_seq: 6,
            has_more: false,
            folders: vec![],
            notes: vec![SyncNote {
                id: "remote-n1".to_string(),
                folder_id: None,
                content: String::new(),
                is_pinned: false,
                pinned_at: None,
                version: 2,
                updated_at: 2000,
                deleted_at: Some(2000),
                purged_at: Some(2000),
                server_seq: 6,
                encryption_version: 0,
            }],
            attachments: vec![],
        };
        let purge_stats = db.apply_pull_response(&purge_pull).expect("apply purge");
        assert_eq!(purge_stats.notes_changed, 1);
        assert!(db.get_note("remote-n1").expect("gone").is_none());
    }

    #[test]
    fn test_pull_offline_conflict_preserves_cloud_and_local_copy_and_skips_echo() {
        let db = Database::open_in_memory().expect("in-memory db");
        let note = db
            .create_note(&CreateNoteInput {
                folder_id: None,
                content: Some("# 备忘录A\n原始内容".to_string()),
                is_pinned: Some(false),
            })
            .expect("create note");

        // 模拟初始已同步（version = 1，队列已清空）
        db.remove_outbox("note", &note.id).expect("clear outbox");

        // 桌面端离线编辑 A（outbox base_version = 1）
        db.update_note(&note.id, "# 备忘录A\n桌面离线修改")
            .expect("offline edit");

        // 1) 若拉取到本机旧版本回显（version = 1 <= base_version 1），不得误覆盖本地改动或生成冲突副本
        let echo_resp = SyncPullResponse {
            server_seq: 10,
            has_more: false,
            folders: vec![],
            notes: vec![SyncNote {
                id: note.id.clone(),
                folder_id: None,
                content: "# 备忘录A\n原始内容".to_string(),
                is_pinned: false,
                pinned_at: None,
                version: 1,
                updated_at: now_ms() - 5_000,
                deleted_at: None,
                purged_at: None,
                server_seq: 10,
                encryption_version: 0,
            }],
            attachments: vec![],
        };
        let echo_stats = db.apply_pull_response(&echo_resp).expect("apply echo");
        assert_eq!(echo_stats.conflicts_created, 0);
        assert_eq!(
            db.get_note(&note.id).unwrap().unwrap().content,
            "# 备忘录A\n桌面离线修改"
        );

        // 2) 手机端在线修改 A 并同步至云端（version = 2 > base_version 1），桌面端上线 Pull 合并冲突
        let cloud_resp = SyncPullResponse {
            server_seq: 11,
            has_more: false,
            folders: vec![],
            notes: vec![SyncNote {
                id: note.id.clone(),
                folder_id: None,
                content: "# 备忘录A\n手机云端修改".to_string(),
                is_pinned: false,
                pinned_at: None,
                version: 2,
                updated_at: now_ms(),
                deleted_at: None,
                purged_at: None,
                server_seq: 11,
                encryption_version: 0,
            }],
            attachments: vec![],
        };
        let stats = db.apply_pull_response(&cloud_resp).expect("apply cloud");
        assert_eq!(stats.conflicts_created, 1);
        assert!(stats.needs_followup_push);

        // 原备忘录 A 必须完整保留云端（手机端）修改且标题不变
        let aligned = db.get_note(&note.id).unwrap().unwrap();
        assert_eq!(aligned.content, "# 备忘录A\n手机云端修改");
        assert_eq!(aligned.version, 2);

        // 桌面离线改动作为新 UUID 的「冲突副本」保留并进入 outbox 等待推送
        let all = db
            .list_notes(&NoteQuery {
                folder_id: None,
                trashed: Some(false),
                pinned_only: Some(false),
                search: None,
            })
            .expect("list notes");
        let copy = all
            .iter()
            .find(|n| n.id != note.id && n.content.contains("（冲突副本）"))
            .expect("conflict copy");
        assert_eq!(copy.content, "# 备忘录A（冲突副本）\n桌面离线修改");
        assert_eq!(db.count_outbox().expect("outbox count"), 1);
    }
}
