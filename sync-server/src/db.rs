use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OptionalExtension, Transaction};
use sync_protocol::{
    FolderPushAck, NotePushAck, NotePushConflict, SyncAttachmentMeta, SyncFolder, SyncNote,
    SyncPullResponse, SyncPushRequest, SyncPushResponse,
};
use uuid::Uuid;

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[derive(Debug, Clone)]
pub struct UserRecord {
    pub id: String,
    pub email: String,
    pub password_hash: String,
}

#[derive(Debug, Clone)]
pub struct RefreshTokenRecord {
    pub id: String,
    pub user_id: String,
    pub email: String,
    pub device_id: String,
    pub expires_at: i64,
    pub revoked_at: Option<i64>,
}

/// 服务端 SQLite 存储层（WAL 模式，所有实体按 user_id 隔离并维护单用户单调递增 server_seq）
pub struct ServerDb {
    conn: Connection,
}

impl ServerDb {
    pub fn open(path: &Path) -> Result<Self, String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create server db dir: {e}"))?;
        }
        let conn =
            Connection::open(path).map_err(|e| format!("failed to open server sqlite: {e}"))?;
        let db = Self { conn };
        db.init()?;
        Ok(db)
    }

    fn init(&self) -> Result<(), String> {
        self.conn
            .execute_batch(
                "
                PRAGMA journal_mode = WAL;
                PRAGMA synchronous = NORMAL;
                PRAGMA foreign_keys = ON;

                CREATE TABLE IF NOT EXISTS users (
                    id TEXT PRIMARY KEY,
                    email TEXT NOT NULL UNIQUE,
                    password_hash TEXT NOT NULL,
                    next_seq INTEGER NOT NULL DEFAULT 0,
                    created_at INTEGER NOT NULL
                );

                CREATE TABLE IF NOT EXISTS refresh_tokens (
                    id TEXT PRIMARY KEY,
                    user_id TEXT NOT NULL,
                    device_id TEXT NOT NULL,
                    device_name TEXT NOT NULL DEFAULT '',
                    token_hash TEXT NOT NULL UNIQUE,
                    expires_at INTEGER NOT NULL,
                    revoked_at INTEGER,
                    FOREIGN KEY(user_id) REFERENCES users(id) ON DELETE CASCADE
                );

                CREATE TABLE IF NOT EXISTS folders (
                    user_id TEXT NOT NULL,
                    id TEXT NOT NULL,
                    name TEXT NOT NULL,
                    color TEXT,
                    sort_order INTEGER NOT NULL DEFAULT 0,
                    version INTEGER NOT NULL DEFAULT 1,
                    updated_at INTEGER NOT NULL,
                    deleted_at INTEGER,
                    server_seq INTEGER NOT NULL,
                    encryption_version INTEGER NOT NULL DEFAULT 0,
                    PRIMARY KEY (user_id, id),
                    FOREIGN KEY(user_id) REFERENCES users(id) ON DELETE CASCADE
                );

                CREATE TABLE IF NOT EXISTS notes (
                    user_id TEXT NOT NULL,
                    id TEXT NOT NULL,
                    folder_id TEXT,
                    content TEXT NOT NULL DEFAULT '',
                    is_pinned INTEGER NOT NULL DEFAULT 0,
                    pinned_at INTEGER,
                    version INTEGER NOT NULL DEFAULT 1,
                    updated_at INTEGER NOT NULL,
                    deleted_at INTEGER,
                    purged_at INTEGER,
                    server_seq INTEGER NOT NULL,
                    encryption_version INTEGER NOT NULL DEFAULT 0,
                    PRIMARY KEY (user_id, id),
                    FOREIGN KEY(user_id) REFERENCES users(id) ON DELETE CASCADE
                );

                CREATE TABLE IF NOT EXISTS attachments (
                    user_id TEXT NOT NULL,
                    id TEXT NOT NULL,
                    note_id TEXT NOT NULL,
                    mime_type TEXT NOT NULL,
                    size_bytes INTEGER NOT NULL,
                    sha256 TEXT NOT NULL,
                    width INTEGER,
                    height INTEGER,
                    created_at INTEGER NOT NULL,
                    deleted_at INTEGER,
                    server_seq INTEGER NOT NULL,
                    encryption_version INTEGER NOT NULL DEFAULT 0,
                    PRIMARY KEY (user_id, id),
                    FOREIGN KEY(user_id) REFERENCES users(id) ON DELETE CASCADE
                );

                CREATE INDEX IF NOT EXISTS idx_folders_user_seq ON folders(user_id, server_seq);
                CREATE INDEX IF NOT EXISTS idx_notes_user_seq ON notes(user_id, server_seq);
                CREATE INDEX IF NOT EXISTS idx_attachments_user_seq ON attachments(user_id, server_seq);
                CREATE INDEX IF NOT EXISTS idx_refresh_tokens_user ON refresh_tokens(user_id);
                ",
            )
            .map_err(|e| format!("failed to initialize server schema: {e}"))?;
        self.ensure_column("notes", "pinned_at", "INTEGER")?;
        Ok(())
    }

    fn ensure_column(&self, table: &str, col_name: &str, col_def: &str) -> Result<(), String> {
        let pragma = format!("PRAGMA table_info({table})");
        let mut stmt = self
            .conn
            .prepare(&pragma)
            .map_err(|e| format!("failed to inspect {table} table: {e}"))?;
        let exists = stmt
            .query_map([], |row| row.get::<_, String>(1))
            .map_err(|e| format!("failed to read {table} columns: {e}"))?
            .filter_map(Result::ok)
            .any(|col| col == col_name);

        if !exists {
            let alter = format!("ALTER TABLE {table} ADD COLUMN {col_name} {col_def}");
            self.conn
                .execute(&alter, [])
                .map_err(|e| format!("failed to add {col_name} column to {table}: {e}"))?;
        }
        Ok(())
    }

    // ---------------- Users & Auth ----------------

    pub fn create_user(&self, email: &str, password_hash: &str) -> Result<UserRecord, String> {
        let normalized = email.trim().to_ascii_lowercase();
        let id = Uuid::new_v4().to_string();
        let ts = now_ms();

        let res = self.conn.execute(
            "INSERT INTO users (id, email, password_hash, next_seq, created_at)
             VALUES (?1, ?2, ?3, 0, ?4)",
            params![id, normalized, password_hash, ts],
        );

        match res {
            Ok(_) => Ok(UserRecord {
                id,
                email: normalized,
                password_hash: password_hash.to_string(),
            }),
            Err(rusqlite::Error::SqliteFailure(err, _))
                if err.extended_code == rusqlite::ffi::SQLITE_CONSTRAINT_UNIQUE =>
            {
                Err("该邮箱已注册".to_string())
            }
            Err(e) => Err(format!("创建用户失败: {e}")),
        }
    }

    pub fn find_user_by_email(&self, email: &str) -> Result<Option<UserRecord>, String> {
        let normalized = email.trim().to_ascii_lowercase();
        self.conn
            .query_row(
                "SELECT id, email, password_hash FROM users WHERE email = ?1",
                params![normalized],
                |row| {
                    Ok(UserRecord {
                        id: row.get(0)?,
                        email: row.get(1)?,
                        password_hash: row.get(2)?,
                    })
                },
            )
            .optional()
            .map_err(|e| format!("查询用户失败: {e}"))
    }

    pub fn insert_refresh_token(
        &self,
        user_id: &str,
        device_id: &str,
        device_name: &str,
        token_hash: &str,
        expires_at: i64,
    ) -> Result<(), String> {
        let id = Uuid::new_v4().to_string();
        self.conn
            .execute(
                "INSERT INTO refresh_tokens (id, user_id, device_id, device_name, token_hash, expires_at, revoked_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL)",
                params![id, user_id, device_id, device_name, token_hash, expires_at],
            )
            .map_err(|e| format!("保存刷新令牌失败: {e}"))?;
        Ok(())
    }

    pub fn find_refresh_token(&self, token_hash: &str) -> Result<Option<RefreshTokenRecord>, String> {
        self.conn
            .query_row(
                "SELECT r.id, r.user_id, u.email, r.device_id, r.expires_at, r.revoked_at
                 FROM refresh_tokens r
                 INNER JOIN users u ON u.id = r.user_id
                 WHERE r.token_hash = ?1",
                params![token_hash],
                |row| {
                    Ok(RefreshTokenRecord {
                        id: row.get(0)?,
                        user_id: row.get(1)?,
                        email: row.get(2)?,
                        device_id: row.get(3)?,
                        expires_at: row.get(4)?,
                        revoked_at: row.get(5)?,
                    })
                },
            )
            .optional()
            .map_err(|e| format!("查询刷新令牌失败: {e}"))
    }

    pub fn revoke_refresh_token(&self, token_hash: &str) -> Result<(), String> {
        let ts = now_ms();
        self.conn
            .execute(
                "UPDATE refresh_tokens SET revoked_at = ?1 WHERE token_hash = ?2 AND revoked_at IS NULL",
                params![ts, token_hash],
            )
            .map_err(|e| format!("吊销刷新令牌失败: {e}"))?;
        Ok(())
    }

    pub fn rotate_refresh_token(
        &mut self,
        old_token_hash: &str,
        user_id: &str,
        device_id: &str,
        new_token_hash: &str,
        new_expires_at: i64,
    ) -> Result<(), String> {
        let ts = now_ms();
        let tx = self
            .conn
            .transaction()
            .map_err(|e| format!("开启刷新令牌事务失败: {e}"))?;
        tx.execute(
            "UPDATE refresh_tokens SET revoked_at = ?1 WHERE token_hash = ?2",
            params![ts, old_token_hash],
        )
        .map_err(|e| format!("吊销旧刷新令牌失败: {e}"))?;
        let new_id = Uuid::new_v4().to_string();
        tx.execute(
            "INSERT INTO refresh_tokens (id, user_id, device_id, device_name, token_hash, expires_at, revoked_at)
             VALUES (?1, ?2, ?3, '', ?4, ?5, NULL)",
            params![new_id, user_id, device_id, new_token_hash, new_expires_at],
        )
        .map_err(|e| format!("写入新刷新令牌失败: {e}"))?;
        tx.commit().map_err(|e| format!("提交刷新令牌事务失败: {e}"))
    }

    // ---------------- Sync Push / Pull ----------------

    pub fn push_changes(
        &mut self,
        user_id: &str,
        req: &SyncPushRequest,
    ) -> Result<(SyncPushResponse, bool), String> {
        let tx = self
            .conn
            .transaction()
            .map_err(|e| format!("开启同步推送事务失败: {e}"))?;

        let mut latest_seq = current_user_seq(&tx, user_id)?;
        let mut mutated = false;
        let mut resp = SyncPushResponse {
            server_seq: latest_seq,
            ..Default::default()
        };

        // 1. 文件夹：按 Last-Write-Wins（updated_at）合并，重名自动追加序号防同步阻塞
        for item in &req.folders {
            let existing = load_folder(&tx, user_id, &item.id)?;
            match existing {
                None => {
                    let seq = alloc_next_seq(&tx, user_id)?;
                    latest_seq = seq;
                    mutated = true;
                    let resolved_name = if item.deleted_at.is_none() {
                        dedupe_folder_name(&tx, user_id, &item.id, &item.name)?
                    } else {
                        item.name.trim().to_string()
                    };
                    let name_changed = resolved_name != item.name;
                    tx.execute(
                        "INSERT INTO folders (user_id, id, name, color, sort_order, version, updated_at, deleted_at, server_seq, encryption_version)
                         VALUES (?1, ?2, ?3, ?4, ?5, 1, ?6, ?7, ?8, ?9)",
                        params![
                            user_id,
                            item.id,
                            resolved_name,
                            item.color,
                            item.sort_order,
                            item.updated_at,
                            item.deleted_at,
                            seq,
                            item.encryption_version
                        ],
                    )
                    .map_err(|e| format!("写入云端文件夹失败: {e}"))?;

                    if name_changed {
                        if let Some(folder) = load_folder(&tx, user_id, &item.id)? {
                            resp.resolved_folders.push(folder);
                        }
                    } else {
                        resp.accepted_folders.push(FolderPushAck {
                            id: item.id.clone(),
                            version: 1,
                            server_seq: seq,
                        });
                    }
                }
                Some(server) => {
                    let same_payload = server.name == item.name
                        && server.color == item.color
                        && server.sort_order == item.sort_order
                        && server.deleted_at == item.deleted_at
                        && server.encryption_version == item.encryption_version;
                    if same_payload {
                        resp.accepted_folders.push(FolderPushAck {
                            id: server.id,
                            version: server.version,
                            server_seq: server.server_seq,
                        });
                        continue;
                    }

                    // 服务端版本更新且时间戳更晚：返回服务端最终态
                    if item.base_version < server.version && server.updated_at > item.updated_at {
                        resp.resolved_folders.push(server);
                        continue;
                    }

                    let seq = alloc_next_seq(&tx, user_id)?;
                    latest_seq = seq;
                    mutated = true;
                    let next_version = server.version + 1;
                    let resolved_name = if item.deleted_at.is_none() {
                        dedupe_folder_name(&tx, user_id, &item.id, &item.name)?
                    } else {
                        item.name.trim().to_string()
                    };
                    let name_changed = resolved_name != item.name;

                    tx.execute(
                        "UPDATE folders
                         SET name = ?1, color = ?2, sort_order = ?3, version = ?4, updated_at = ?5,
                             deleted_at = ?6, server_seq = ?7, encryption_version = ?8
                         WHERE user_id = ?9 AND id = ?10",
                        params![
                            resolved_name,
                            item.color,
                            item.sort_order,
                            next_version,
                            item.updated_at,
                            item.deleted_at,
                            seq,
                            item.encryption_version,
                            user_id,
                            item.id
                        ],
                    )
                    .map_err(|e| format!("更新云端文件夹失败: {e}"))?;

                    if name_changed {
                        if let Some(folder) = load_folder(&tx, user_id, &item.id)? {
                            resp.resolved_folders.push(folder);
                        }
                    } else {
                        resp.accepted_folders.push(FolderPushAck {
                            id: item.id.clone(),
                            version: next_version,
                            server_seq: seq,
                        });
                    }
                }
            }
        }

        // 2. 备忘录：严格基于 base_version 检测离线并发冲突，内容一致自动对齐，彻底删除写入 purged_at 墓碑
        for item in &req.notes {
            let existing = load_note(&tx, user_id, &item.id)?;
            match existing {
                None => {
                    let seq = alloc_next_seq(&tx, user_id)?;
                    latest_seq = seq;
                    mutated = true;
                    let (content, deleted_at, purged_at) = if let Some(p_ts) = item.purged_at {
                        (String::new(), Some(item.deleted_at.unwrap_or(p_ts)), Some(p_ts))
                    } else {
                        (item.content.clone(), item.deleted_at, None)
                    };
                    let pinned_at = if item.is_pinned && purged_at.is_none() {
                        item.pinned_at.or(Some(item.updated_at))
                    } else {
                        None
                    };
                    tx.execute(
                        "INSERT INTO notes (user_id, id, folder_id, content, is_pinned, pinned_at, version, updated_at, deleted_at, purged_at, server_seq, encryption_version)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, ?7, ?8, ?9, ?10, ?11)",
                        params![
                            user_id,
                            item.id,
                            item.folder_id,
                            content,
                            i64::from(item.is_pinned),
                            pinned_at,
                            item.updated_at,
                            deleted_at,
                            purged_at,
                            seq,
                            item.encryption_version
                        ],
                    )
                    .map_err(|e| format!("写入云端备忘录失败: {e}"))?;
                    resp.accepted_notes.push(NotePushAck {
                        id: item.id.clone(),
                        version: 1,
                        server_seq: seq,
                    });
                }
                Some(server) => {
                    // 彻底删除墓碑优先，确保已彻底删除的备忘录全端清除且不再复活
                    if let Some(p_ts) = item.purged_at {
                        if server.purged_at.is_some() {
                            resp.accepted_notes.push(NotePushAck {
                                id: server.id,
                                version: server.version,
                                server_seq: server.server_seq,
                            });
                            continue;
                        }
                        let seq = alloc_next_seq(&tx, user_id)?;
                        latest_seq = seq;
                        mutated = true;
                        let next_version = server.version + 1;
                        let del_ts = item.deleted_at.unwrap_or(p_ts);
                        tx.execute(
                            "UPDATE notes
                             SET content = '', is_pinned = 0, pinned_at = NULL, version = ?1, updated_at = ?2,
                                 deleted_at = ?3, purged_at = ?4, server_seq = ?5
                             WHERE user_id = ?6 AND id = ?7",
                            params![next_version, p_ts, del_ts, p_ts, seq, user_id, item.id],
                        )
                        .map_err(|e| format!("写入云端彻底删除墓碑失败: {e}"))?;
                        resp.accepted_notes.push(NotePushAck {
                            id: item.id.clone(),
                            version: next_version,
                            server_seq: seq,
                        });
                        continue;
                    }

                    // 服务端已被彻底删除，返回冲突让客户端决定保留本地编辑为新副本或同步清理
                    if server.purged_at.is_some() {
                        resp.note_conflicts.push(NotePushConflict {
                            id: item.id.clone(),
                            server_note: server,
                        });
                        continue;
                    }

                    let next_pinned_at = if item.is_pinned {
                        item.pinned_at.or(server.pinned_at).or(Some(item.updated_at))
                    } else {
                        None
                    };
                    let same_payload = server.folder_id == item.folder_id
                        && server.content == item.content
                        && server.is_pinned == item.is_pinned
                        && server.pinned_at == next_pinned_at
                        && server.deleted_at == item.deleted_at
                        && server.encryption_version == item.encryption_version;

                    // 内容完全一致直接对齐版本，避免生成无意义的冲突副本
                    if same_payload {
                        resp.accepted_notes.push(NotePushAck {
                            id: server.id,
                            version: server.version,
                            server_seq: server.server_seq,
                        });
                        continue;
                    }

                    // 基线版本与服务端一致：正常接受更新
                    if item.base_version == server.version {
                        let seq = alloc_next_seq(&tx, user_id)?;
                        latest_seq = seq;
                        mutated = true;
                        let next_version = server.version + 1;
                        tx.execute(
                            "UPDATE notes
                             SET folder_id = ?1, content = ?2, is_pinned = ?3, pinned_at = ?4, version = ?5,
                                 updated_at = ?6, deleted_at = ?7, server_seq = ?8, encryption_version = ?9
                             WHERE user_id = ?10 AND id = ?11",
                            params![
                                item.folder_id,
                                item.content,
                                i64::from(item.is_pinned),
                                next_pinned_at,
                                next_version,
                                item.updated_at,
                                item.deleted_at,
                                seq,
                                item.encryption_version,
                                user_id,
                                item.id
                            ],
                        )
                        .map_err(|e| format!("更新云端备忘录失败: {e}"))?;
                        resp.accepted_notes.push(NotePushAck {
                            id: item.id.clone(),
                            version: next_version,
                            server_seq: seq,
                        });
                    } else {
                        // 基线版本落后且内容不同：返回冲突项由客户端保留冲突副本
                        resp.note_conflicts.push(NotePushConflict {
                            id: item.id.clone(),
                            server_note: server,
                        });
                    }
                }
            }
        }

        // 3. 附件删除墓碑同步
        for del in &req.deleted_attachments {
            let existing: Option<Option<i64>> = tx
                .query_row(
                    "SELECT deleted_at FROM attachments WHERE user_id = ?1 AND id = ?2",
                    params![user_id, del.id],
                    |row| row.get(0),
                )
                .optional()
                .map_err(|e| format!("查询云端附件失败: {e}"))?;

            if let Some(None) = existing {
                let seq = alloc_next_seq(&tx, user_id)?;
                latest_seq = seq;
                mutated = true;
                tx.execute(
                    "UPDATE attachments SET deleted_at = ?1, server_seq = ?2 WHERE user_id = ?3 AND id = ?4",
                    params![del.deleted_at, seq, user_id, del.id],
                )
                .map_err(|e| format!("标记云端附件删除失败: {e}"))?;
            }
        }

        tx.commit().map_err(|e| format!("提交同步推送事务失败: {e}"))?;
        resp.server_seq = latest_seq;
        Ok((resp, mutated))
    }

    pub fn pull_changes(
        &self,
        user_id: &str,
        cursor: i64,
        limit: usize,
    ) -> Result<SyncPullResponse, String> {
        let clamped_limit = limit.clamp(1, 500) as i64;

        // 收集所有实体的 (server_seq) 确定本页最大游标，避免三张表分页割裂漏拉
        let mut seq_stmt = self
            .conn
            .prepare(
                "SELECT server_seq FROM (
                    SELECT server_seq FROM folders WHERE user_id = ?1 AND server_seq > ?2
                    UNION ALL
                    SELECT server_seq FROM notes WHERE user_id = ?1 AND server_seq > ?2
                    UNION ALL
                    SELECT server_seq FROM attachments WHERE user_id = ?1 AND server_seq > ?2
                 )
                 ORDER BY server_seq ASC
                 LIMIT ?3",
            )
            .map_err(|e| format!("查询增量游标失败: {e}"))?;

        let seqs: Vec<i64> = seq_stmt
            .query_map(params![user_id, cursor, clamped_limit + 1], |row| row.get(0))
            .map_err(|e| format!("读取增量游标失败: {e}"))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("收集增量游标失败: {e}"))?;

        if seqs.is_empty() {
            let current = self
                .conn
                .query_row(
                    "SELECT next_seq FROM users WHERE id = ?1",
                    params![user_id],
                    |row| row.get::<_, i64>(0),
                )
                .unwrap_or(cursor);
            return Ok(SyncPullResponse {
                server_seq: current.max(cursor),
                has_more: false,
                folders: Vec::new(),
                notes: Vec::new(),
                attachments: Vec::new(),
            });
        }

        let has_more = seqs.len() as i64 > clamped_limit;
        let max_seq = if has_more {
            seqs[clamped_limit as usize - 1]
        } else {
            *seqs.last().unwrap_or(&cursor)
        };

        let mut f_stmt = self
            .conn
            .prepare(
                "SELECT id, name, color, sort_order, version, updated_at, deleted_at, server_seq, encryption_version
                 FROM folders
                 WHERE user_id = ?1 AND server_seq > ?2 AND server_seq <= ?3
                 ORDER BY server_seq ASC",
            )
            .map_err(|e| format!("拉取云端文件夹失败: {e}"))?;
        let folders = f_stmt
            .query_map(params![user_id, cursor, max_seq], map_sync_folder)
            .map_err(|e| format!("映射云端文件夹失败: {e}"))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("收集云端文件夹失败: {e}"))?;

        let mut n_stmt = self
            .conn
            .prepare(
                "SELECT id, folder_id, content, is_pinned, pinned_at, version, updated_at, deleted_at, purged_at, server_seq, encryption_version
                 FROM notes
                 WHERE user_id = ?1 AND server_seq > ?2 AND server_seq <= ?3
                 ORDER BY server_seq ASC",
            )
            .map_err(|e| format!("拉取云端备忘录失败: {e}"))?;
        let notes = n_stmt
            .query_map(params![user_id, cursor, max_seq], map_sync_note)
            .map_err(|e| format!("映射云端备忘录失败: {e}"))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("收集云端备忘录失败: {e}"))?;

        let mut a_stmt = self
            .conn
            .prepare(
                "SELECT id, note_id, mime_type, size_bytes, sha256, width, height, created_at, deleted_at, server_seq, encryption_version
                 FROM attachments
                 WHERE user_id = ?1 AND server_seq > ?2 AND server_seq <= ?3
                 ORDER BY server_seq ASC",
            )
            .map_err(|e| format!("拉取云端附件元信息失败: {e}"))?;
        let attachments = a_stmt
            .query_map(params![user_id, cursor, max_seq], map_sync_attachment)
            .map_err(|e| format!("映射云端附件元信息失败: {e}"))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("收集云端附件元信息失败: {e}"))?;

        Ok(SyncPullResponse {
            server_seq: max_seq,
            has_more,
            folders,
            notes,
            attachments,
        })
    }

    // ---------------- Attachments Metadata ----------------

    #[allow(clippy::too_many_arguments)]
    pub fn upsert_attachment_meta(
        &mut self,
        user_id: &str,
        id: &str,
        note_id: &str,
        mime_type: &str,
        size_bytes: i64,
        sha256: &str,
        width: Option<i64>,
        height: Option<i64>,
        encryption_version: i64,
    ) -> Result<SyncAttachmentMeta, String> {
        let tx = self
            .conn
            .transaction()
            .map_err(|e| format!("开启附件元数据事务失败: {e}"))?;

        let existing: Option<SyncAttachmentMeta> = tx
            .query_row(
                "SELECT id, note_id, mime_type, size_bytes, sha256, width, height, created_at, deleted_at, server_seq, encryption_version
                 FROM attachments WHERE user_id = ?1 AND id = ?2",
                params![user_id, id],
                map_sync_attachment,
            )
            .optional()
            .map_err(|e| format!("查询已有附件元信息失败: {e}"))?;

        if let Some(prev) = existing {
            if prev.sha256 == sha256 && prev.deleted_at.is_none() {
                tx.commit().map_err(|e| format!("提交附件事务失败: {e}"))?;
                return Ok(prev);
            }
        }

        let seq = alloc_next_seq(&tx, user_id)?;
        let ts = now_ms();

        tx.execute(
            "INSERT INTO attachments (user_id, id, note_id, mime_type, size_bytes, sha256, width, height, created_at, deleted_at, server_seq, encryption_version)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, NULL, ?10, ?11)
             ON CONFLICT(user_id, id) DO UPDATE SET
               note_id = excluded.note_id,
               mime_type = excluded.mime_type,
               size_bytes = excluded.size_bytes,
               sha256 = excluded.sha256,
               width = excluded.width,
               height = excluded.height,
               deleted_at = NULL,
               server_seq = excluded.server_seq,
               encryption_version = excluded.encryption_version",
            params![
                user_id,
                id,
                note_id,
                mime_type,
                size_bytes,
                sha256,
                width,
                height,
                ts,
                seq,
                encryption_version
            ],
        )
        .map_err(|e| format!("保存附件元信息失败: {e}"))?;

        tx.commit().map_err(|e| format!("提交附件元数据事务失败: {e}"))?;

        Ok(SyncAttachmentMeta {
            id: id.to_string(),
            note_id: note_id.to_string(),
            mime_type: mime_type.to_string(),
            size_bytes,
            sha256: sha256.to_string(),
            width,
            height,
            created_at: ts,
            deleted_at: None,
            server_seq: seq,
            encryption_version,
        })
    }

    pub fn get_attachment_meta(
        &self,
        user_id: &str,
        id: &str,
    ) -> Result<Option<SyncAttachmentMeta>, String> {
        self.conn
            .query_row(
                "SELECT id, note_id, mime_type, size_bytes, sha256, width, height, created_at, deleted_at, server_seq, encryption_version
                 FROM attachments WHERE user_id = ?1 AND id = ?2",
                params![user_id, id],
                map_sync_attachment,
            )
            .optional()
            .map_err(|e| format!("读取附件元信息失败: {e}"))
    }
}

fn current_user_seq(tx: &Transaction<'_>, user_id: &str) -> Result<i64, String> {
    tx.query_row(
        "SELECT next_seq FROM users WHERE id = ?1",
        params![user_id],
        |row| row.get(0),
    )
    .map_err(|e| format!("读取用户游标失败: {e}"))
}

fn alloc_next_seq(tx: &Transaction<'_>, user_id: &str) -> Result<i64, String> {
    tx.execute(
        "UPDATE users SET next_seq = next_seq + 1 WHERE id = ?1",
        params![user_id],
    )
    .map_err(|e| format!("递增用户同步游标失败: {e}"))?;
    current_user_seq(tx, user_id)
}

fn dedupe_folder_name(
    tx: &Transaction<'_>,
    user_id: &str,
    folder_id: &str,
    raw_name: &str,
) -> Result<String, String> {
    let base = raw_name.trim();
    let base = if base.is_empty() { "未命名文件夹" } else { base };
    let mut candidate = base.to_string();
    for suffix in 1..=99 {
        let exists: bool = tx
            .query_row(
                "SELECT EXISTS(
                    SELECT 1 FROM folders
                    WHERE user_id = ?1 AND id != ?2 AND deleted_at IS NULL
                      AND LOWER(TRIM(name)) = LOWER(?3)
                 )",
                params![user_id, folder_id, candidate],
                |row| row.get(0),
            )
            .map_err(|e| format!("校验文件夹重名失败: {e}"))?;
        if !exists {
            return Ok(candidate);
        }
        candidate = format!("{base} ({})", suffix + 1);
    }
    Ok(candidate)
}

fn load_folder(tx: &Transaction<'_>, user_id: &str, id: &str) -> Result<Option<SyncFolder>, String> {
    tx.query_row(
        "SELECT id, name, color, sort_order, version, updated_at, deleted_at, server_seq, encryption_version
         FROM folders WHERE user_id = ?1 AND id = ?2",
        params![user_id, id],
        map_sync_folder,
    )
    .optional()
    .map_err(|e| format!("查询云端文件夹失败: {e}"))
}

fn load_note(tx: &Transaction<'_>, user_id: &str, id: &str) -> Result<Option<SyncNote>, String> {
    tx.query_row(
        "SELECT id, folder_id, content, is_pinned, pinned_at, version, updated_at, deleted_at, purged_at, server_seq, encryption_version
         FROM notes WHERE user_id = ?1 AND id = ?2",
        params![user_id, id],
        map_sync_note,
    )
    .optional()
    .map_err(|e| format!("查询云端备忘录失败: {e}"))
}

fn map_sync_folder(row: &rusqlite::Row<'_>) -> rusqlite::Result<SyncFolder> {
    Ok(SyncFolder {
        id: row.get(0)?,
        name: row.get(1)?,
        color: row.get(2)?,
        sort_order: row.get(3)?,
        version: row.get(4)?,
        updated_at: row.get(5)?,
        deleted_at: row.get(6)?,
        server_seq: row.get(7)?,
        encryption_version: row.get(8)?,
    })
}

fn map_sync_note(row: &rusqlite::Row<'_>) -> rusqlite::Result<SyncNote> {
    Ok(SyncNote {
        id: row.get(0)?,
        folder_id: row.get(1)?,
        content: row.get(2)?,
        is_pinned: row.get::<_, i64>(3)? != 0,
        pinned_at: row.get(4)?,
        version: row.get(5)?,
        updated_at: row.get(6)?,
        deleted_at: row.get(7)?,
        purged_at: row.get(8)?,
        server_seq: row.get(9)?,
        encryption_version: row.get(10)?,
    })
}

fn map_sync_attachment(row: &rusqlite::Row<'_>) -> rusqlite::Result<SyncAttachmentMeta> {
    Ok(SyncAttachmentMeta {
        id: row.get(0)?,
        note_id: row.get(1)?,
        mime_type: row.get(2)?,
        size_bytes: row.get(3)?,
        sha256: row.get(4)?,
        width: row.get(5)?,
        height: row.get(6)?,
        created_at: row.get(7)?,
        deleted_at: row.get(8)?,
        server_seq: row.get(9)?,
        encryption_version: row.get(10)?,
    })
}
