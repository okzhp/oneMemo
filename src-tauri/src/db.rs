use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OptionalExtension};
use uuid::Uuid;

use crate::models::{
    Attachment, BackupBundle, CreateNoteInput, Folder, ImportSummary, Note, NoteQuery,
    SaveAttachmentInput, UiState,
};
#[cfg(any(desktop, test))]
use crate::models::WindowState;

/// 废纸篓自动清理周期：30 天（毫秒）
const TRASH_RETENTION_MS: i64 = 30 * 24 * 60 * 60 * 1000;

/// 获取当前 UTC 毫秒时间戳
pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// 本地 SQLite 存储引擎（WAL 模式 + FTS5 全文索引）
pub struct Database {
    pub(crate) conn: Connection,
}

impl Database {
    /// 打开或创建磁盘 SQLite 数据库并执行迁移
    pub fn open(path: &Path) -> Result<Self, String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create db directory: {e}"))?;
        }
        let conn =
            Connection::open(path).map_err(|e| format!("failed to open sqlite database: {e}"))?;
        let db = Self { conn };
        db.init()?;
        Ok(db)
    }

    /// 内存数据库（供单元测试使用）
    #[cfg(test)]
    pub fn open_in_memory() -> Result<Self, String> {
        let conn = Connection::open_in_memory()
            .map_err(|e| format!("failed to open in-memory sqlite: {e}"))?;
        let db = Self { conn };
        db.init()?;
        Ok(db)
    }

    fn init(&self) -> Result<(), String> {
        // 开启 WAL 模式与外键约束，提升并发读写与断电可靠性
        self.conn
            .execute_batch(
                "
                PRAGMA journal_mode = WAL;
                PRAGMA synchronous = NORMAL;
                PRAGMA foreign_keys = ON;
                ",
            )
            .map_err(|e| format!("failed to configure sqlite pragmas: {e}"))?;

        self.run_migrations()?;
        self.purge_expired_trash()?;
        self.seed_if_empty()?;
        Ok(())
    }

    fn run_migrations(&self) -> Result<(), String> {
        self.conn
            .execute_batch(
                "
                CREATE TABLE IF NOT EXISTS app_meta (
                    key TEXT PRIMARY KEY,
                    value TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS folders (
                    id TEXT PRIMARY KEY,
                    name TEXT NOT NULL,
                    color TEXT,
                    sort_order INTEGER NOT NULL DEFAULT 0,
                    version INTEGER NOT NULL DEFAULT 1,
                    updated_at INTEGER NOT NULL,
                    deleted_at INTEGER,
                    encryption_version INTEGER NOT NULL DEFAULT 0
                );

                CREATE TABLE IF NOT EXISTS notes (
                    id TEXT PRIMARY KEY,
                    folder_id TEXT,
                    content TEXT NOT NULL DEFAULT '',
                    is_pinned INTEGER NOT NULL DEFAULT 0,
                    pinned_at INTEGER,
                    version INTEGER NOT NULL DEFAULT 1,
                    updated_at INTEGER NOT NULL,
                    deleted_at INTEGER,
                    encryption_version INTEGER NOT NULL DEFAULT 0,
                    FOREIGN KEY(folder_id) REFERENCES folders(id) ON DELETE SET NULL
                );

                CREATE TABLE IF NOT EXISTS attachments (
                    id TEXT PRIMARY KEY,
                    note_id TEXT NOT NULL,
                    mime_type TEXT NOT NULL,
                    data_base64 TEXT NOT NULL,
                    width INTEGER,
                    height INTEGER,
                    created_at INTEGER NOT NULL,
                    encryption_version INTEGER NOT NULL DEFAULT 0,
                    FOREIGN KEY(note_id) REFERENCES notes(id) ON DELETE CASCADE
                );

                -- 云端同步配置、认证凭证与游标持久化表
                CREATE TABLE IF NOT EXISTS sync_state (
                    key TEXT PRIMARY KEY,
                    value TEXT NOT NULL
                );

                -- 本地变更 Outbox 队列（按 entity_type + entity_id 合并去重，保留首次改动前 base_version）
                CREATE TABLE IF NOT EXISTS sync_outbox (
                    entity_type TEXT NOT NULL,
                    entity_id TEXT NOT NULL,
                    op TEXT NOT NULL,
                    base_version INTEGER NOT NULL DEFAULT 0,
                    updated_at INTEGER NOT NULL,
                    retry_count INTEGER NOT NULL DEFAULT 0,
                    PRIMARY KEY (entity_type, entity_id)
                );

                -- 已拉取元信息、待按需懒下载的云端图片附件索引
                CREATE TABLE IF NOT EXISTS remote_attachments (
                    id TEXT PRIMARY KEY,
                    note_id TEXT NOT NULL,
                    mime_type TEXT NOT NULL,
                    width INTEGER,
                    height INTEGER,
                    created_at INTEGER NOT NULL,
                    deleted_at INTEGER
                );

                CREATE INDEX IF NOT EXISTS idx_notes_updated ON notes(updated_at DESC);
                CREATE INDEX IF NOT EXISTS idx_notes_folder ON notes(folder_id);
                CREATE INDEX IF NOT EXISTS idx_notes_deleted ON notes(deleted_at);
                CREATE INDEX IF NOT EXISTS idx_attachments_note ON attachments(note_id);
                CREATE INDEX IF NOT EXISTS idx_sync_outbox_updated ON sync_outbox(updated_at ASC);

                -- FTS5 索引表，用于英文词元及快速全文检索
                CREATE VIRTUAL TABLE IF NOT EXISTS notes_fts USING fts5(
                    note_id UNINDEXED,
                    body,
                    tokenize = 'unicode61'
                );
                ",
            )
            .map_err(|e| format!("failed to run database migrations: {e}"))?;

        // 兼容旧版数据库：自动平滑补充新增列，不丢失现有本地备忘录
        self.ensure_column("folders", "color", "TEXT")?;
        self.ensure_column("folders", "version", "INTEGER NOT NULL DEFAULT 1")?;
        self.ensure_column("folders", "encryption_version", "INTEGER NOT NULL DEFAULT 0")?;
        self.ensure_column("notes", "pinned_at", "INTEGER")?;
        self.ensure_column("notes", "encryption_version", "INTEGER NOT NULL DEFAULT 0")?;
        self.ensure_column("attachments", "encryption_version", "INTEGER NOT NULL DEFAULT 0")?;
        self.ensure_device_id()?;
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

    fn ensure_device_id(&self) -> Result<(), String> {
        let existing: Option<String> = self
            .conn
            .query_row(
                "SELECT value FROM sync_state WHERE key = 'device_id'",
                [],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| format!("failed to read device_id: {e}"))?;
        if existing.as_deref().is_none_or(str::is_empty) {
            let new_id = Uuid::new_v4().to_string();
            self.conn
                .execute(
                    "INSERT OR REPLACE INTO sync_state (key, value) VALUES ('device_id', ?1)",
                    params![new_id],
                )
                .map_err(|e| format!("failed to persist device_id: {e}"))?;
        }
        Ok(())
    }

    pub(crate) fn mark_user_mutated(&self) -> Result<(), String> {
        self.conn
            .execute(
                "INSERT OR REPLACE INTO app_meta (key, value) VALUES ('user_mutated', '1')",
                [],
            )
            .map_err(|e| format!("failed to persist user_mutated flag: {e}"))?;
        Ok(())
    }

    fn get_app_meta(&self, key: &str) -> Result<Option<String>, String> {
        self.conn
            .query_row(
                "SELECT value FROM app_meta WHERE key = ?1",
                params![key],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| format!("failed to read app_meta '{key}': {e}"))
    }

    fn set_app_meta(&self, key: &str, value: &str) -> Result<(), String> {
        self.conn
            .execute(
                "INSERT OR REPLACE INTO app_meta (key, value) VALUES (?1, ?2)",
                params![key, value],
            )
            .map_err(|e| format!("failed to persist app_meta '{key}': {e}"))?;
        Ok(())
    }

    /// 读取持久化的前端面板与主题偏好状态
    pub fn get_ui_state(&self) -> Result<Option<UiState>, String> {
        let Some(raw) = self.get_app_meta("ui_state")? else {
            return Ok(None);
        };
        Ok(serde_json::from_str::<UiState>(&raw).ok())
    }

    /// 保存前端面板与主题偏好状态至本地 SQLite app_meta
    pub fn save_ui_state(&self, state: &UiState) -> Result<(), String> {
        let json = serde_json::to_string(state)
            .map_err(|e| format!("failed to serialize ui_state: {e}"))?;
        self.set_app_meta("ui_state", &json)
    }

    /// 读取桌面端窗口尺寸与位置状态
    #[cfg(any(desktop, test))]
    pub fn get_window_state(&self) -> Result<Option<WindowState>, String> {
        let Some(raw) = self.get_app_meta("window_state")? else {
            return Ok(None);
        };
        Ok(serde_json::from_str::<WindowState>(&raw).ok())
    }

    /// 保存桌面端窗口尺寸与位置状态
    #[cfg(any(desktop, test))]
    pub fn save_window_state(&self, state: &WindowState) -> Result<(), String> {
        let json = serde_json::to_string(state)
            .map_err(|e| format!("failed to serialize window_state: {e}"))?;
        self.set_app_meta("window_state", &json)
    }

    /// 将本地实体变更写入 sync_outbox（合并去重：保留首次修改前的 base_version 用于准确冲突检测）
    pub(crate) fn enqueue_outbox(
        &self,
        entity_type: &str,
        entity_id: &str,
        op: &str,
        base_version: i64,
    ) -> Result<(), String> {
        let existing: Option<(String, i64)> = self
            .conn
            .query_row(
                "SELECT op, base_version FROM sync_outbox WHERE entity_type = ?1 AND entity_id = ?2",
                params![entity_type, entity_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .map_err(|e| format!("failed to query sync_outbox: {e}"))?;

        let ts = now_ms();
        match existing {
            // 尚未上传云端的离线新建实体被彻底删除时，直接移出队列即可，避免发送无效墓碑
            Some((prev_op, 0)) if prev_op == "upsert" && op == "purge" => {
                self.conn
                    .execute(
                        "DELETE FROM sync_outbox WHERE entity_type = ?1 AND entity_id = ?2",
                        params![entity_type, entity_id],
                    )
                    .map_err(|e| format!("failed to remove cancelled outbox item: {e}"))?;
            }
            Some((_, prev_base)) => {
                self.conn
                    .execute(
                        "UPDATE sync_outbox
                         SET op = ?1, base_version = ?2, updated_at = ?3, retry_count = 0
                         WHERE entity_type = ?4 AND entity_id = ?5",
                        params![op, prev_base, ts, entity_type, entity_id],
                    )
                    .map_err(|e| format!("failed to coalesce sync_outbox item: {e}"))?;
            }
            None => {
                self.conn
                    .execute(
                        "INSERT INTO sync_outbox (entity_type, entity_id, op, base_version, updated_at, retry_count)
                         VALUES (?1, ?2, ?3, ?4, ?5, 0)",
                        params![entity_type, entity_id, op, base_version, ts],
                    )
                    .map_err(|e| format!("failed to insert sync_outbox item: {e}"))?;
            }
        }
        Ok(())
    }

    /// 首次启动时注入精简示例数据，并通过 app_meta 记录初始化标记避免清空数据后重复注入
    fn seed_if_empty(&self) -> Result<(), String> {
        let already_seeded: Option<String> = self
            .conn
            .query_row(
                "SELECT value FROM app_meta WHERE key = 'seeded'",
                [],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| format!("failed to query app_meta: {e}"))?;

        if already_seeded.is_some() {
            return Ok(());
        }

        let folder_count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM folders", [], |row| row.get(0))
            .map_err(|e| format!("failed to count folders: {e}"))?;
        let note_count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM notes", [], |row| row.get(0))
            .map_err(|e| format!("failed to count notes: {e}"))?;

        if folder_count > 0 || note_count > 0 {
            self.conn
                .execute(
                    "INSERT OR REPLACE INTO app_meta (key, value) VALUES ('seeded', '1')",
                    [],
                )
                .map_err(|e| format!("failed to persist seeded flag: {e}"))?;
            return Ok(());
        }

        let ts = now_ms();
        let f_personal = Uuid::new_v4().to_string();
        let f_work = Uuid::new_v4().to_string();
        let f_todo = Uuid::new_v4().to_string();

        for (idx, (id, name, color)) in [
            (&f_personal, "个人随记", "#f59e0b"),
            (&f_work, "工作灵感", "#3b82f6"),
            (&f_todo, "日常清单", "#10b981"),
        ]
        .iter()
        .enumerate()
        {
            self.conn
                .execute(
                    "INSERT INTO folders (id, name, color, sort_order, updated_at, deleted_at) VALUES (?1, ?2, ?3, ?4, ?5, NULL)",
                    params![id, name, color, (idx as i64) + 1, ts],
                )
                .map_err(|e| format!("failed to seed folder: {e}"))?;
        }

        let welcome_content = "\
# 欢迎使用 oneMemo
**oneMemo** 是一款极度轻量、响应迅速的现代备忘录，保留*苹果备忘录*零负担的操作体验，并完整支持多级标题、待办清单、代码块、表格、图片与常用文本格式。

## 支持的核心格式
- [x] 多级标题：大标题（H1）、副标题（H2）、小标题（H3）
- [x] 行内样式：**加粗**、*斜体*、<u>下划线</u>、~~删除线~~与`等宽代码`
- [x] 极简待办清单：点击圆圈勾选，回车自动续写下一项
- [x] 代码块：支持语言标注、Tab 缩进与一键复制
- [ ] 交互式表格：支持随时增删行与列，单元格内直接编辑
- [ ] 本地图片插入：支持工具栏选图、剪贴板粘贴或直接拖拽

## 全部快捷键一览
| 操作 | 快捷键 | 说明 |
| --- | --- | --- |
| 新建备忘录 | ⌘/Ctrl + N | 立即新建并聚焦标题（空内容点击别处自动移除） |
| 全局搜索 | ⌘/Ctrl + K | 打开全局搜索面板，快速检索并跳转任意备忘录 |
| 当前备忘录内查找 | ⌘/Ctrl + F | 在当前备忘录中高亮查找并上下切换匹配项 |
| 置顶切换 | ⌘/Ctrl + P | 将重要备忘录固定在列表顶部 |
| 全选整篇备忘录 | ⌘/Ctrl + A | 跨段落全选全文，支持复制、剪切、删除与粘贴替换 |
| 撤销 / 重做 | ⌘/Ctrl + Z / ⌘⇧Z（Ctrl + Y） | 文档级 60 步撤销与重做 |
| 加粗 / 斜体 / 下划线 | ⌘/Ctrl + B / I / U | 选中文字后实时切换行内样式 |
| 删除线 / 行内代码 | ⌘/Ctrl + Shift + X / ⌘/Ctrl + E | 选中文字切换删除线或等宽代码 |
| 快捷斜杠菜单 | / | 唤起格式菜单（如 /table 3x4、/code、/todo、/img） |
| 块级 Markdown 快捷输入 | # / ## / ### / [] / - / 1. / > | 行首输入加空格快速转换块格式 |
| 代码块快捷操作 | ``` + 空格或回车 / Tab / ⌘+Enter | 插入代码块、缩进/反缩进、退出代码块 |
| 表格单元格切换 | Tab / Shift + Tab | 顺/逆序切换单元格，末格自动新增一行 |
| 关闭浮层 | Esc | 关闭命令面板、斜杠菜单或确认弹窗 |

技术栈（方案 A）：Tauri v2 + Svelte 5 + Rust + SQLite WAL/FTS5，参考：https://v2.tauri.app";

        let shopping_content = "\
# 周末轻简采购清单
下午顺路去超市补齐家里常备品

- [x] 浅烘手冲咖啡豆（埃塞俄比亚）
- [x] 燕麦奶两盒
- [ ] 新鲜蓝莓与牛油果
- [ ] 气泡水一箱";

        let spec_content = "\
# 四端实时同步要点
所有编辑**优先写入本地 SQLite**，后台异步通过单调递增版本号完成增量同步。

## 同步设计原则
- 客户端生成 UUID，完全支持离线创建
- 删除操作统一走 `deleted_at` 软删除标记，防止多端复活
- 离线编辑冲突自动保留*冲突副本*，确保零数据丢失";

        for (offset, (folder_id, content, pinned)) in [
            (&f_work, welcome_content, true),
            (&f_todo, shopping_content, true),
            (&f_personal, spec_content, false),
        ]
        .iter()
        .enumerate()
        {
            let id = Uuid::new_v4().to_string();
            let updated_at = ts - (offset as i64) * 180_000;
            let pinned_at = if *pinned { Some(updated_at) } else { None };
            self.conn
                .execute(
                    "INSERT INTO notes (id, folder_id, content, is_pinned, pinned_at, version, updated_at, deleted_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, 1, ?6, NULL)",
                    params![
                        id,
                        folder_id,
                        content,
                        i64::from(*pinned),
                        pinned_at,
                        updated_at
                    ],
                )
                .map_err(|e| format!("failed to seed note: {e}"))?;
            self.upsert_fts(&id, content)?;
        }

        self.conn
            .execute(
                "INSERT OR REPLACE INTO app_meta (key, value) VALUES ('seeded', '1')",
                [],
            )
            .map_err(|e| format!("failed to persist seeded flag: {e}"))?;

        Ok(())
    }

    /// 清理超过 30 天的软删除记录
    pub fn purge_expired_trash(&self) -> Result<usize, String> {
        let cutoff = now_ms() - TRASH_RETENTION_MS;
        let mut stmt = self
            .conn
            .prepare("SELECT id FROM notes WHERE deleted_at IS NOT NULL AND deleted_at < ?1")
            .map_err(|e| format!("failed to query expired trash: {e}"))?;

        let expired_ids: Vec<String> = stmt
            .query_map(params![cutoff], |row| row.get(0))
            .map_err(|e| format!("failed to map expired trash: {e}"))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("failed to collect expired trash: {e}"))?;

        for id in &expired_ids {
            self.delete_fts(id)?;
        }

        let affected = self
            .conn
            .execute(
                "DELETE FROM notes WHERE deleted_at IS NOT NULL AND deleted_at < ?1",
                params![cutoff],
            )
            .map_err(|e| format!("failed to purge expired trash: {e}"))?;

        Ok(affected)
    }

    pub(crate) fn upsert_fts(&self, note_id: &str, content: &str) -> Result<(), String> {
        self.delete_fts(note_id)?;
        self.conn
            .execute(
                "INSERT INTO notes_fts (note_id, body) VALUES (?1, ?2)",
                params![note_id, content],
            )
            .map_err(|e| format!("failed to update fts index: {e}"))?;
        Ok(())
    }

    pub(crate) fn delete_fts(&self, note_id: &str) -> Result<(), String> {
        self.conn
            .execute("DELETE FROM notes_fts WHERE note_id = ?1", params![note_id])
            .map_err(|e| format!("failed to delete fts index: {e}"))?;
        Ok(())
    }

    fn folder_version(&self, id: &str) -> Result<Option<i64>, String> {
        self.conn
            .query_row("SELECT version FROM folders WHERE id = ?1", params![id], |row| row.get(0))
            .optional()
            .map_err(|e| format!("failed to query folder version: {e}"))
    }

    fn note_version(&self, id: &str) -> Result<Option<i64>, String> {
        self.conn
            .query_row("SELECT version FROM notes WHERE id = ?1", params![id], |row| row.get(0))
            .optional()
            .map_err(|e| format!("failed to query note version: {e}"))
    }

    // ---------------- Folders ----------------

    pub fn list_folders(&self) -> Result<Vec<Folder>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, name, color, sort_order, updated_at, deleted_at
                 FROM folders
                 WHERE deleted_at IS NULL
                 ORDER BY sort_order ASC, updated_at ASC",
            )
            .map_err(|e| format!("failed to prepare list_folders: {e}"))?;

        let rows = stmt
            .query_map([], map_folder_row)
            .map_err(|e| format!("failed to query folders: {e}"))?;

        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("failed to collect folders: {e}"))
    }

    pub fn create_folder(&self, name: &str, color: Option<&str>) -> Result<Folder, String> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err("文件夹名称不能为空".to_string());
        }

        let exists: bool = self
            .conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM folders WHERE deleted_at IS NULL AND LOWER(TRIM(name)) = LOWER(?1))",
                params![trimmed],
                |row| row.get(0),
            )
            .map_err(|e| format!("failed to check duplicate folder: {e}"))?;
        if exists {
            return Err("已存在同名文件夹".to_string());
        }

        let max_order: i64 = self
            .conn
            .query_row(
                "SELECT COALESCE(MAX(sort_order), 0) FROM folders WHERE deleted_at IS NULL",
                [],
                |row| row.get(0),
            )
            .map_err(|e| format!("failed to query folder sort order: {e}"))?;

        let normalized_color = normalize_folder_color(color);

        let folder = Folder {
            id: Uuid::new_v4().to_string(),
            name: trimmed.to_string(),
            color: normalized_color,
            sort_order: max_order + 1,
            updated_at: now_ms(),
            deleted_at: None,
        };

        self.conn
            .execute(
                "INSERT INTO folders (id, name, color, sort_order, version, updated_at, deleted_at)
                 VALUES (?1, ?2, ?3, ?4, 1, ?5, NULL)",
                params![
                    folder.id,
                    folder.name,
                    folder.color,
                    folder.sort_order,
                    folder.updated_at
                ],
            )
            .map_err(|e| format!("failed to insert folder: {e}"))?;

        self.mark_user_mutated()?;
        self.enqueue_outbox("folder", &folder.id, "upsert", 0)?;
        Ok(folder)
    }

    pub fn rename_folder(&self, id: &str, name: &str) -> Result<Folder, String> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err("文件夹名称不能为空".to_string());
        }

        let exists: bool = self
            .conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM folders WHERE deleted_at IS NULL AND id != ?1 AND LOWER(TRIM(name)) = LOWER(?2))",
                params![id, trimmed],
                |row| row.get(0),
            )
            .map_err(|e| format!("failed to check duplicate folder: {e}"))?;
        if exists {
            return Err("已存在同名文件夹".to_string());
        }

        let base_ver = self.folder_version(id)?.unwrap_or(1);
        let ts = now_ms();
        let affected = self
            .conn
            .execute(
                "UPDATE folders SET name = ?1, version = version + 1, updated_at = ?2 WHERE id = ?3 AND deleted_at IS NULL",
                params![trimmed, ts, id],
            )
            .map_err(|e| format!("failed to rename folder: {e}"))?;
        if affected == 0 {
            return Err("未找到指定文件夹".to_string());
        }

        self.mark_user_mutated()?;
        self.enqueue_outbox("folder", id, "upsert", base_ver)?;

        self.conn
            .query_row(
                "SELECT id, name, color, sort_order, updated_at, deleted_at FROM folders WHERE id = ?1",
                params![id],
                map_folder_row,
            )
            .map_err(|e| format!("failed to load renamed folder: {e}"))
    }

    pub fn update_folder_color(&self, id: &str, color: Option<&str>) -> Result<Folder, String> {
        let normalized_color = normalize_folder_color(color);
        let base_ver = self.folder_version(id)?.unwrap_or(1);
        let ts = now_ms();
        let affected = self
            .conn
            .execute(
                "UPDATE folders SET color = ?1, version = version + 1, updated_at = ?2 WHERE id = ?3 AND deleted_at IS NULL",
                params![normalized_color, ts, id],
            )
            .map_err(|e| format!("failed to update folder color: {e}"))?;
        if affected == 0 {
            return Err("未找到指定文件夹".to_string());
        }

        self.mark_user_mutated()?;
        self.enqueue_outbox("folder", id, "upsert", base_ver)?;

        self.conn
            .query_row(
                "SELECT id, name, color, sort_order, updated_at, deleted_at FROM folders WHERE id = ?1",
                params![id],
                map_folder_row,
            )
            .map_err(|e| format!("failed to load updated folder: {e}"))
    }

    pub fn delete_folder(&self, id: &str) -> Result<(), String> {
        let ts = now_ms();
        let detached_notes: Vec<(String, i64)> = {
            let mut stmt = self
                .conn
                .prepare("SELECT id, version FROM notes WHERE folder_id = ?1")
                .map_err(|e| format!("failed to query folder notes: {e}"))?;
            let rows = stmt
                .query_map(params![id], |row| Ok((row.get(0)?, row.get(1)?)))
                .map_err(|e| format!("failed to map folder notes: {e}"))?;
            rows.collect::<Result<Vec<_>, _>>()
                .map_err(|e| format!("failed to collect folder notes: {e}"))?
        };

        // 文件夹内备忘录解除归属（保留在全部备忘录中，且不修改备忘录最近更新时间）
        self.conn
            .execute(
                "UPDATE notes SET folder_id = NULL, version = version + 1 WHERE folder_id = ?1",
                params![id],
            )
            .map_err(|e| format!("failed to detach notes from folder: {e}"))?;

        for (note_id, old_ver) in detached_notes {
            self.enqueue_outbox("note", &note_id, "upsert", old_ver)?;
        }

        let base_ver = self.folder_version(id)?.unwrap_or(1);
        // 走软删除标记，保证后续多端同步一致
        let affected = self
            .conn
            .execute(
                "UPDATE folders SET deleted_at = ?1, version = version + 1, updated_at = ?1 WHERE id = ?2",
                params![ts, id],
            )
            .map_err(|e| format!("failed to soft-delete folder: {e}"))?;
        if affected > 0 {
            self.mark_user_mutated()?;
            self.enqueue_outbox("folder", id, "upsert", base_ver)?;
        }
        Ok(())
    }

    // ---------------- Notes ----------------

    pub fn list_notes(&self, query: &NoteQuery) -> Result<Vec<Note>, String> {
        let trashed = query.trashed.unwrap_or(false);
        let pinned_only = query.pinned_only.unwrap_or(false);
        let search = query
            .search
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());

        let mut sql = String::from(
            "SELECT id, folder_id, content, is_pinned, pinned_at, version, updated_at, deleted_at
             FROM notes
             WHERE ",
        );
        let mut bind_values: Vec<rusqlite::types::Value> = Vec::new();

        if trashed {
            sql.push_str("deleted_at IS NOT NULL");
        } else {
            sql.push_str("deleted_at IS NULL");
            if pinned_only {
                sql.push_str(" AND is_pinned = 1");
            }
            if let Some(folder_id) = &query.folder_id {
                sql.push_str(" AND folder_id = ?");
                bind_values.push(rusqlite::types::Value::Text(folder_id.clone()));
            }
        }

        // 同时支持 FTS5 前缀匹配与中文子串检索（LIKE），兼顾中英文即时搜索
        if let Some(term) = search {
            let escaped_like = format!(
                "%{}%",
                term.replace('\\', "\\\\")
                    .replace('%', "\\%")
                    .replace('_', "\\_")
            );
            let fts_query = build_fts_query(term);
            if let Some(fq) = fts_query {
                sql.push_str(
                    " AND (id IN (SELECT note_id FROM notes_fts WHERE notes_fts MATCH ?) OR content LIKE ? ESCAPE '\\')",
                );
                bind_values.push(rusqlite::types::Value::Text(fq));
                bind_values.push(rusqlite::types::Value::Text(escaped_like));
            } else {
                sql.push_str(" AND content LIKE ? ESCAPE '\\'");
                bind_values.push(rusqlite::types::Value::Text(escaped_like));
            }
        }

        if trashed {
            sql.push_str(" ORDER BY deleted_at DESC");
        } else {
            sql.push_str(" ORDER BY is_pinned DESC, COALESCE(pinned_at, updated_at) DESC, updated_at DESC");
        }

        let mut stmt = self
            .conn
            .prepare(&sql)
            .map_err(|e| format!("failed to prepare list_notes: {e}"))?;

        let rows = stmt
            .query_map(rusqlite::params_from_iter(bind_values.iter()), map_note_row)
            .map_err(|e| format!("failed to query notes: {e}"))?;

        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("failed to collect notes: {e}"))
    }

    pub fn get_note(&self, id: &str) -> Result<Option<Note>, String> {
        self.conn
            .query_row(
                "SELECT id, folder_id, content, is_pinned, pinned_at, version, updated_at, deleted_at
                 FROM notes WHERE id = ?1",
                params![id],
                map_note_row,
            )
            .optional()
            .map_err(|e| format!("failed to get note: {e}"))
    }

    fn next_pinned_at(&self) -> Result<i64, String> {
        let max_existing: Option<i64> = self
            .conn
            .query_row(
                "SELECT MAX(pinned_at) FROM notes WHERE is_pinned = 1 AND deleted_at IS NULL",
                [],
                |row| row.get(0),
            )
            .map_err(|e| format!("failed to query max pinned_at: {e}"))?;
        let now = now_ms();
        Ok(match max_existing {
            Some(prev) if prev >= now => prev + 1,
            _ => now,
        })
    }

    pub fn create_note(&self, input: &CreateNoteInput) -> Result<Note, String> {
        let is_pinned = input.is_pinned.unwrap_or(false);
        let updated_at = now_ms();
        let pinned_at = if is_pinned {
            Some(self.next_pinned_at()?)
        } else {
            None
        };
        let note = Note {
            id: Uuid::new_v4().to_string(),
            folder_id: input.folder_id.clone(),
            content: input.content.clone().unwrap_or_else(|| "# \n".to_string()),
            is_pinned,
            pinned_at,
            version: 1,
            updated_at,
            deleted_at: None,
        };

        self.conn
            .execute(
                "INSERT INTO notes (id, folder_id, content, is_pinned, pinned_at, version, updated_at, deleted_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, NULL)",
                params![
                    note.id,
                    note.folder_id,
                    note.content,
                    i64::from(note.is_pinned),
                    note.pinned_at,
                    note.version,
                    note.updated_at
                ],
            )
            .map_err(|e| format!("failed to insert note: {e}"))?;

        self.upsert_fts(&note.id, &note.content)?;
        self.mark_user_mutated()?;
        self.enqueue_outbox("note", &note.id, "upsert", 0)?;
        Ok(note)
    }

    pub fn update_note(&self, id: &str, content: &str) -> Result<Note, String> {
        let base_ver = self.note_version(id)?.unwrap_or(1);
        let ts = now_ms();
        let affected = self
            .conn
            .execute(
                "UPDATE notes
                 SET content = ?1, version = version + 1, updated_at = ?2
                 WHERE id = ?3 AND deleted_at IS NULL",
                params![content, ts, id],
            )
            .map_err(|e| format!("failed to update note: {e}"))?;

        if affected == 0 {
            return Err("未找到可编辑的备忘录".to_string());
        }

        self.upsert_fts(id, content)?;
        self.mark_user_mutated()?;
        self.enqueue_outbox("note", id, "upsert", base_ver)?;
        self.get_note(id)?
            .ok_or_else(|| "更新后未能读取备忘录".to_string())
    }

    pub fn toggle_pin_note(&self, id: &str) -> Result<Note, String> {
        let base_ver = self.note_version(id)?.unwrap_or(1);
        let pin_ts = self.next_pinned_at()?;
        // 置顶时记录单调递增的 pinned_at（最后置顶排最上），取消置顶清空 pinned_at；均不修改 updated_at
        let affected = self
            .conn
            .execute(
                "UPDATE notes
                 SET is_pinned = CASE WHEN is_pinned = 1 THEN 0 ELSE 1 END,
                     pinned_at = CASE WHEN is_pinned = 1 THEN NULL ELSE ?1 END,
                     version = version + 1
                 WHERE id = ?2 AND deleted_at IS NULL",
                params![pin_ts, id],
            )
            .map_err(|e| format!("failed to toggle pin: {e}"))?;

        if affected == 0 {
            return Err("未找到指定备忘录".to_string());
        }

        self.mark_user_mutated()?;
        self.enqueue_outbox("note", id, "upsert", base_ver)?;
        self.get_note(id)?
            .ok_or_else(|| "置顶切换后未能读取备忘录".to_string())
    }

    pub fn move_note_folder(&self, id: &str, folder_id: Option<&str>) -> Result<Note, String> {
        let base_ver = self.note_version(id)?.unwrap_or(1);
        // 调整所属分类不修改备忘录的最近更新时间（与置顶切换保持一致）
        let affected = self
            .conn
            .execute(
                "UPDATE notes
                 SET folder_id = ?1, version = version + 1
                 WHERE id = ?2 AND deleted_at IS NULL",
                params![folder_id, id],
            )
            .map_err(|e| format!("failed to move note folder: {e}"))?;

        if affected == 0 {
            return Err("未找到指定备忘录".to_string());
        }

        self.mark_user_mutated()?;
        self.enqueue_outbox("note", id, "upsert", base_ver)?;
        self.get_note(id)?
            .ok_or_else(|| "移动文件夹后未能读取备忘录".to_string())
    }

    /// 软删除（移入最近删除废纸篓，确保多端同步不会出现数据复活）
    pub fn soft_delete_note(&self, id: &str) -> Result<(), String> {
        let base_ver = self.note_version(id)?.unwrap_or(1);
        let ts = now_ms();
        let affected = self
            .conn
            .execute(
                "UPDATE notes
                 SET deleted_at = ?1, is_pinned = 0, pinned_at = NULL, version = version + 1, updated_at = ?1
                 WHERE id = ?2 AND deleted_at IS NULL",
                params![ts, id],
            )
            .map_err(|e| format!("failed to soft-delete note: {e}"))?;
        if affected > 0 {
            self.mark_user_mutated()?;
            self.enqueue_outbox("note", id, "upsert", base_ver)?;
        }
        Ok(())
    }

    pub fn restore_note(&self, id: &str) -> Result<Note, String> {
        let base_ver = self.note_version(id)?.unwrap_or(1);
        let ts = now_ms();
        let affected = self
            .conn
            .execute(
                "UPDATE notes
                 SET deleted_at = NULL, version = version + 1, updated_at = ?1
                 WHERE id = ?2 AND deleted_at IS NOT NULL",
                params![ts, id],
            )
            .map_err(|e| format!("failed to restore note: {e}"))?;

        if affected == 0 {
            return Err("未找到废纸篓中的指定备忘录".to_string());
        }

        self.mark_user_mutated()?;
        self.enqueue_outbox("note", id, "upsert", base_ver)?;
        self.get_note(id)?
            .ok_or_else(|| "恢复后未能读取备忘录".to_string())
    }

    pub fn purge_note(&self, id: &str) -> Result<(), String> {
        let base_ver = self.note_version(id)?.unwrap_or(1);
        self.delete_fts(id)?;
        let affected = self
            .conn
            .execute("DELETE FROM notes WHERE id = ?1", params![id])
            .map_err(|e| format!("failed to purge note: {e}"))?;
        if affected > 0 {
            self.mark_user_mutated()?;
            self.enqueue_outbox("note", id, "purge", base_ver)?;
        }
        Ok(())
    }

    pub fn empty_trash(&self) -> Result<usize, String> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, version FROM notes WHERE deleted_at IS NOT NULL")
            .map_err(|e| format!("failed to query trash ids: {e}"))?;
        let items: Vec<(String, i64)> = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .map_err(|e| format!("failed to map trash ids: {e}"))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("failed to collect trash ids: {e}"))?;

        for (id, _) in &items {
            self.delete_fts(id)?;
        }

        let affected = self
            .conn
            .execute("DELETE FROM notes WHERE deleted_at IS NOT NULL", [])
            .map_err(|e| format!("failed to empty trash: {e}"))?;

        if affected > 0 {
            self.mark_user_mutated()?;
            for (id, ver) in items {
                self.enqueue_outbox("note", &id, "purge", ver)?;
            }
        }
        Ok(affected)
    }

    /// 批量软删除（移入最近删除废纸篓）
    pub fn batch_soft_delete_notes(&self, ids: &[String]) -> Result<usize, String> {
        let ts = now_ms();
        let mut total = 0usize;
        for id in ids {
            let base_ver = self.note_version(id)?.unwrap_or(1);
            let affected = self
                .conn
                .execute(
                    "UPDATE notes
                     SET deleted_at = ?1, is_pinned = 0, pinned_at = NULL, version = version + 1, updated_at = ?1
                     WHERE id = ?2 AND deleted_at IS NULL",
                    params![ts, id],
                )
                .map_err(|e| format!("failed to batch soft-delete note: {e}"))?;
            if affected > 0 {
                self.enqueue_outbox("note", id, "upsert", base_ver)?;
            }
            total += affected;
        }
        if total > 0 {
            self.mark_user_mutated()?;
        }
        Ok(total)
    }

    /// 批量恢复废纸篓备忘录
    pub fn batch_restore_notes(&self, ids: &[String]) -> Result<usize, String> {
        let ts = now_ms();
        let mut total = 0usize;
        for id in ids {
            let base_ver = self.note_version(id)?.unwrap_or(1);
            let affected = self
                .conn
                .execute(
                    "UPDATE notes
                     SET deleted_at = NULL, version = version + 1, updated_at = ?1
                     WHERE id = ?2 AND deleted_at IS NOT NULL",
                    params![ts, id],
                )
                .map_err(|e| format!("failed to batch restore note: {e}"))?;
            if affected > 0 {
                self.enqueue_outbox("note", id, "upsert", base_ver)?;
            }
            total += affected;
        }
        if total > 0 {
            self.mark_user_mutated()?;
        }
        Ok(total)
    }

    /// 批量彻底删除备忘录（同步清理 FTS5 索引及级联删除附件）
    pub fn batch_purge_notes(&self, ids: &[String]) -> Result<usize, String> {
        let mut total = 0usize;
        for id in ids {
            let base_ver = self.note_version(id)?.unwrap_or(1);
            self.delete_fts(id)?;
            let affected = self
                .conn
                .execute("DELETE FROM notes WHERE id = ?1", params![id])
                .map_err(|e| format!("failed to batch purge note: {e}"))?;
            if affected > 0 {
                self.enqueue_outbox("note", id, "purge", base_ver)?;
            }
            total += affected;
        }
        if total > 0 {
            self.mark_user_mutated()?;
        }
        Ok(total)
    }

    // ---------------- Attachments (Local Images) ----------------

    pub fn save_attachment(&self, input: &SaveAttachmentInput) -> Result<Attachment, String> {
        let att = Attachment {
            id: Uuid::new_v4().to_string(),
            note_id: input.note_id.clone(),
            mime_type: input.mime_type.clone(),
            data_base64: input.data_base64.clone(),
            width: input.width,
            height: input.height,
            created_at: now_ms(),
        };

        self.conn
            .execute(
                "INSERT INTO attachments (id, note_id, mime_type, data_base64, width, height, created_at)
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
            .map_err(|e| format!("failed to save attachment: {e}"))?;

        self.mark_user_mutated()?;
        self.enqueue_outbox("attachment", &att.id, "upsert", 0)?;
        Ok(att)
    }

    pub fn get_attachment(&self, id: &str) -> Result<Option<Attachment>, String> {
        self.conn
            .query_row(
                "SELECT id, note_id, mime_type, data_base64, width, height, created_at
                 FROM attachments WHERE id = ?1",
                params![id],
                |row| {
                    Ok(Attachment {
                        id: row.get(0)?,
                        note_id: row.get(1)?,
                        mime_type: row.get(2)?,
                        data_base64: row.get(3)?,
                        width: row.get(4)?,
                        height: row.get(5)?,
                        created_at: row.get(6)?,
                    })
                },
            )
            .optional()
            .map_err(|e| format!("failed to get attachment: {e}"))
    }

    pub fn delete_attachment(&self, id: &str) -> Result<(), String> {
        let affected = self
            .conn
            .execute("DELETE FROM attachments WHERE id = ?1", params![id])
            .map_err(|e| format!("failed to delete attachment: {e}"))?;
        let _ = self
            .conn
            .execute("DELETE FROM remote_attachments WHERE id = ?1", params![id]);
        if affected > 0 {
            self.enqueue_outbox("attachment", id, "purge", 1)?;
        }
        Ok(())
    }

    // ---------------- Local Backup Export / Import ----------------

    /// 导出全部有效文件夹、备忘录及对应图片附件，用于本地备份或迁移
    pub fn export_backup(&self) -> Result<BackupBundle, String> {
        let folders = self.list_folders()?;
        let notes = self.list_notes(&NoteQuery::default())?;

        let mut stmt = self
            .conn
            .prepare(
                "SELECT a.id, a.note_id, a.mime_type, a.data_base64, a.width, a.height, a.created_at
                 FROM attachments a
                 INNER JOIN notes n ON a.note_id = n.id
                 WHERE n.deleted_at IS NULL",
            )
            .map_err(|e| format!("failed to prepare export attachments: {e}"))?;

        let attachments = stmt
            .query_map([], |row| {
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
            .map_err(|e| format!("failed to query export attachments: {e}"))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("failed to collect export attachments: {e}"))?;

        Ok(BackupBundle {
            schema_version: 1,
            exported_at: now_ms(),
            folders,
            notes,
            attachments,
        })
    }

    /// 幂等导入备份数据包：已存在记录仅在导入版本更新时覆盖，并自动重建 FTS5 索引
    pub fn import_backup(&self, bundle: &BackupBundle) -> Result<ImportSummary, String> {
        let mut folders_imported = 0usize;
        let mut notes_imported = 0usize;
        let mut attachments_imported = 0usize;

        for folder in &bundle.folders {
            let prev_ver = self.folder_version(&folder.id)?.unwrap_or(0);
            let normalized_color = normalize_folder_color(folder.color.as_deref());
            let affected = self
                .conn
                .execute(
                    "INSERT INTO folders (id, name, color, sort_order, version, updated_at, deleted_at)
                     VALUES (?1, ?2, ?3, ?4, 1, ?5, ?6)
                     ON CONFLICT(id) DO UPDATE SET
                       name = excluded.name,
                       color = COALESCE(excluded.color, folders.color),
                       sort_order = excluded.sort_order,
                       version = folders.version + 1,
                       updated_at = excluded.updated_at,
                       deleted_at = excluded.deleted_at
                     WHERE excluded.updated_at >= folders.updated_at",
                    params![
                        folder.id,
                        folder.name,
                        normalized_color,
                        folder.sort_order,
                        folder.updated_at,
                        folder.deleted_at
                    ],
                )
                .map_err(|e| format!("failed to import folder: {e}"))?;
            if affected > 0 {
                folders_imported += 1;
                self.enqueue_outbox("folder", &folder.id, "upsert", prev_ver)?;
            }
        }

        for note in &bundle.notes {
            let prev_ver = self.note_version(&note.id)?.unwrap_or(0);
            let pinned_at = if note.is_pinned {
                note.pinned_at.or(Some(note.updated_at))
            } else {
                None
            };
            let affected = self
                .conn
                .execute(
                    "INSERT INTO notes (id, folder_id, content, is_pinned, pinned_at, version, updated_at, deleted_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                     ON CONFLICT(id) DO UPDATE SET
                       folder_id = excluded.folder_id,
                       content = excluded.content,
                       is_pinned = excluded.is_pinned,
                       pinned_at = excluded.pinned_at,
                       version = excluded.version,
                       updated_at = excluded.updated_at,
                       deleted_at = excluded.deleted_at
                     WHERE excluded.updated_at >= notes.updated_at",
                    params![
                        note.id,
                        note.folder_id,
                        note.content,
                        i64::from(note.is_pinned),
                        pinned_at,
                        note.version,
                        note.updated_at,
                        note.deleted_at
                    ],
                )
                .map_err(|e| format!("failed to import note: {e}"))?;
            if affected > 0 {
                self.upsert_fts(&note.id, &note.content)?;
                notes_imported += 1;
                self.enqueue_outbox("note", &note.id, "upsert", prev_ver)?;
            }
        }

        for att in &bundle.attachments {
            let affected = self
                .conn
                .execute(
                    "INSERT OR IGNORE INTO attachments (id, note_id, mime_type, data_base64, width, height, created_at)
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
                .map_err(|e| format!("failed to import attachment: {e}"))?;
            if affected > 0 {
                attachments_imported += 1;
                self.enqueue_outbox("attachment", &att.id, "upsert", 0)?;
            }
        }

        if folders_imported > 0 || notes_imported > 0 || attachments_imported > 0 {
            self.mark_user_mutated()?;
        }

        Ok(ImportSummary {
            folders_imported,
            notes_imported,
            attachments_imported,
        })
    }
}

fn map_folder_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Folder> {
    Ok(Folder {
        id: row.get(0)?,
        name: row.get(1)?,
        color: row.get(2)?,
        sort_order: row.get(3)?,
        updated_at: row.get(4)?,
        deleted_at: row.get(5)?,
    })
}

fn normalize_folder_color(raw: Option<&str>) -> Option<String> {
    let trimmed = raw?.trim();
    if trimmed.len() == 7
        && trimmed.starts_with('#')
        && trimmed.bytes().skip(1).all(|b| b.is_ascii_hexdigit())
    {
        Some(trimmed.to_ascii_lowercase())
    } else {
        None
    }
}

fn map_note_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Note> {
    Ok(Note {
        id: row.get(0)?,
        folder_id: row.get(1)?,
        content: row.get(2)?,
        is_pinned: row.get::<_, i64>(3)? != 0,
        pinned_at: row.get(4)?,
        version: row.get(5)?,
        updated_at: row.get(6)?,
        deleted_at: row.get(7)?,
    })
}

/// 将用户输入安全地转换为 FTS5 前缀查询语句，避免特殊字符引发语法错误
fn build_fts_query(raw: &str) -> Option<String> {
    let tokens: Vec<String> = raw
        .split_whitespace()
        .filter_map(|part| {
            let cleaned: String = part
                .chars()
                .filter(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            if cleaned.is_empty() {
                None
            } else {
                Some(format!("\"{cleaned}\"*"))
            }
        })
        .collect();

    if tokens.is_empty() {
        None
    } else {
        Some(tokens.join(" AND "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_seed_and_crud_lifecycle() {
        let db = Database::open_in_memory().expect("open in-memory db");
        let folders = db.list_folders().expect("list folders");
        assert_eq!(folders.len(), 3);

        let initial_notes = db.list_notes(&NoteQuery::default()).expect("list notes");
        assert_eq!(initial_notes.len(), 3);

        let created = db
            .create_note(&CreateNoteInput {
                folder_id: Some(folders[0].id.clone()),
                content: Some("# 测试标题\n包含**加粗**和表格".to_string()),
                is_pinned: Some(false),
            })
            .expect("create note");
        assert_eq!(created.version, 1);

        let updated = db
            .update_note(&created.id, "# 更新后的标题\n- [x] 已完成待办")
            .expect("update note");
        assert_eq!(updated.version, 2);

        let pinned = db.toggle_pin_note(&created.id).expect("pin note");
        assert!(pinned.is_pinned);
        assert_eq!(pinned.version, 3);
        assert_eq!(pinned.updated_at, updated.updated_at);

        let moved = db
            .move_note_folder(&created.id, Some(&folders[1].id))
            .expect("move note folder");
        assert_eq!(moved.folder_id.as_deref(), Some(folders[1].id.as_str()));
        assert_eq!(moved.version, 4);
        assert_eq!(moved.updated_at, updated.updated_at);

        let search_res = db
            .list_notes(&NoteQuery {
                search: Some("已完成待办".to_string()),
                ..Default::default()
            })
            .expect("search notes");
        assert_eq!(search_res.len(), 1);
        assert_eq!(search_res[0].id, created.id);

        db.soft_delete_note(&created.id).expect("soft delete");
        let trash = db
            .list_notes(&NoteQuery {
                trashed: Some(true),
                ..Default::default()
            })
            .expect("list trash");
        assert_eq!(trash.len(), 1);
        assert!(!trash[0].is_pinned);

        let restored = db.restore_note(&created.id).expect("restore");
        assert!(restored.deleted_at.is_none());

        db.purge_note(&created.id).expect("purge");
        assert!(db.get_note(&created.id).expect("get purged").is_none());
    }

    #[test]
    fn test_attachment_roundtrip() {
        let db = Database::open_in_memory().expect("open db");
        let note = db
            .create_note(&CreateNoteInput {
                folder_id: None,
                content: Some("# 带图片的笔记".to_string()),
                is_pinned: None,
            })
            .expect("create note");

        let saved = db
            .save_attachment(&SaveAttachmentInput {
                note_id: note.id.clone(),
                mime_type: "image/png".to_string(),
                data_base64: "iVBORw0KGgo=".to_string(),
                width: Some(320),
                height: Some(200),
            })
            .expect("save attachment");

        let fetched = db
            .get_attachment(&saved.id)
            .expect("get attachment")
            .expect("attachment exists");
        assert_eq!(fetched.data_base64, "iVBORw0KGgo=");
        assert_eq!(fetched.width, Some(320));

        db.delete_attachment(&saved.id).expect("delete attachment");
        assert!(db.get_attachment(&saved.id).expect("after delete").is_none());
    }

    #[test]
    fn test_folder_unique_and_no_reseed() {
        let db = Database::open_in_memory().expect("open db");
        let f1 = db.create_folder("灵感库", Some("#3b82f6")).expect("create folder");
        assert_eq!(f1.color.as_deref(), Some("#3b82f6"));
        assert!(db.create_folder(" 灵感库 ", None).is_err());

        let f2 = db.create_folder("项目", None).expect("create second folder");
        assert_eq!(f2.color, None);
        let recolored = db
            .update_folder_color(&f2.id, Some("#10B981"))
            .expect("update folder color");
        assert_eq!(recolored.color.as_deref(), Some("#10b981"));

        assert!(db.rename_folder(&f2.id, "灵感库").is_err());
        let renamed = db.rename_folder(&f2.id, "项目归档").expect("rename folder");
        assert_eq!(renamed.name, "项目归档");
        assert_eq!(renamed.color.as_deref(), Some("#10b981"));

        // 删除后可重新创建同名文件夹
        db.delete_folder(&f1.id).expect("delete folder");
        assert!(db.create_folder("灵感库", Some("#f59e0b")).is_ok());

        // 清空全部数据后再次触发 seed_if_empty 不应重新注入示例数据
        db.conn.execute("DELETE FROM notes", []).expect("clear notes");
        db.conn.execute("DELETE FROM folders", []).expect("clear folders");
        db.seed_if_empty().expect("re-run seed");
        assert!(db.list_folders().expect("folders").is_empty());
        assert!(db.list_notes(&NoteQuery::default()).expect("notes").is_empty());
    }

    #[test]
    fn test_batch_delete_restore_and_purge() {
        let db = Database::open_in_memory().expect("open db");
        let n1 = db
            .create_note(&CreateNoteInput {
                folder_id: None,
                content: Some("# 批量测试 1".to_string()),
                is_pinned: Some(true),
            })
            .expect("create n1");
        let n2 = db
            .create_note(&CreateNoteInput {
                folder_id: None,
                content: Some("# 批量测试 2".to_string()),
                is_pinned: Some(false),
            })
            .expect("create n2");

        let ids = vec![n1.id.clone(), n2.id.clone()];
        assert_eq!(db.batch_soft_delete_notes(&ids).expect("batch soft delete"), 2);
        let trash = db
            .list_notes(&NoteQuery {
                trashed: Some(true),
                ..Default::default()
            })
            .expect("trash");
        assert_eq!(trash.len(), 2);

        assert_eq!(db.batch_restore_notes(&ids).expect("batch restore"), 2);
        let trash_after_restore = db
            .list_notes(&NoteQuery {
                trashed: Some(true),
                ..Default::default()
            })
            .expect("trash after restore");
        assert!(trash_after_restore.is_empty());

        assert_eq!(db.batch_purge_notes(&ids).expect("batch purge"), 2);
        assert!(db.get_note(&n1.id).expect("get n1").is_none());
        assert!(db.get_note(&n2.id).expect("get n2").is_none());
    }

    #[test]
    fn test_backup_export_and_import() {
        let src_db = Database::open_in_memory().expect("open src db");
        let custom_folder = src_db
            .create_folder("旅行计划", Some("#8b5cf6"))
            .expect("create folder");
        let custom_note = src_db
            .create_note(&CreateNoteInput {
                folder_id: Some(custom_folder.id.clone()),
                content: Some("# 京都行程\n- [ ] 清水寺\n- [x] 机票预订".to_string()),
                is_pinned: Some(true),
            })
            .expect("create note");

        src_db
            .save_attachment(&SaveAttachmentInput {
                note_id: custom_note.id.clone(),
                mime_type: "image/jpeg".to_string(),
                data_base64: "/9j/4AAQ".to_string(),
                width: Some(640),
                height: Some(480),
            })
            .expect("save att");

        let bundle = src_db.export_backup().expect("export backup");
        assert!(bundle.folders.iter().any(|f| f.name == "旅行计划"));
        assert!(bundle.notes.iter().any(|n| n.id == custom_note.id));
        assert_eq!(bundle.attachments.len(), 1);

        let dst_db = Database::open_in_memory().expect("open dst db");
        let summary = dst_db.import_backup(&bundle).expect("import backup");
        assert!(summary.folders_imported >= 1);
        assert!(summary.notes_imported >= 1);
        assert_eq!(summary.attachments_imported, 1);

        let search_imported = dst_db
            .list_notes(&NoteQuery {
                search: Some("清水寺".to_string()),
                ..Default::default()
            })
            .expect("search imported");
        assert_eq!(search_imported.len(), 1);
        assert_eq!(search_imported[0].id, custom_note.id);
    }

    #[test]
    fn test_ui_and_window_state_persistence() {
        let db = Database::open_in_memory().expect("open db");
        assert!(db.get_ui_state().expect("empty ui state").is_none());
        assert!(db.get_window_state().expect("empty window state").is_none());

        let ui = UiState {
            sidebar_open: false,
            sidebar_width: 210,
            list_width: 312,
            pinned_open: false,
            active_nav: "trash".to_string(),
            active_note_id: Some("note-123".to_string()),
            theme: "dark".to_string(),
        };
        db.save_ui_state(&ui).expect("save ui state");
        assert_eq!(db.get_ui_state().expect("load ui state"), Some(ui));

        let win = WindowState {
            width: 1280.0,
            height: 820.0,
            x: Some(120),
            y: Some(80),
            maximized: false,
        };
        db.save_window_state(&win).expect("save window state");
        assert_eq!(db.get_window_state().expect("load window state"), Some(win));
    }

    #[test]
    fn test_pinned_notes_sorted_by_most_recently_pinned() {
        let db = Database::open_in_memory().expect("open db");
        let n1 = db
            .create_note(&CreateNoteInput {
                folder_id: None,
                content: Some("# 较早置顶".to_string()),
                is_pinned: Some(false),
            })
            .expect("create n1");
        let n2 = db
            .create_note(&CreateNoteInput {
                folder_id: None,
                content: Some("# 最后置顶".to_string()),
                is_pinned: Some(false),
            })
            .expect("create n2");

        let p1 = db.toggle_pin_note(&n1.id).expect("pin n1");
        let p2 = db.toggle_pin_note(&n2.id).expect("pin n2");
        assert_eq!(p1.updated_at, n1.updated_at);
        assert_eq!(p2.updated_at, n2.updated_at);
        assert!(p2.pinned_at.unwrap() > p1.pinned_at.unwrap());

        let pinned_list = db
            .list_notes(&NoteQuery {
                pinned_only: Some(true),
                ..Default::default()
            })
            .expect("list pinned");
        assert_eq!(pinned_list[0].id, n2.id);
        assert_eq!(pinned_list[1].id, n1.id);

        // 取消置顶再重新置顶 n1 -> n1 跃升至最顶部
        let unpinned = db.toggle_pin_note(&n1.id).expect("unpin n1");
        assert!(!unpinned.is_pinned);
        assert!(unpinned.pinned_at.is_none());
        let repinned = db.toggle_pin_note(&n1.id).expect("repin n1");
        assert!(repinned.pinned_at.unwrap() > p2.pinned_at.unwrap());

        let pinned_after = db
            .list_notes(&NoteQuery {
                pinned_only: Some(true),
                ..Default::default()
            })
            .expect("list pinned after");
        assert_eq!(pinned_after[0].id, n1.id);
        assert_eq!(pinned_after[1].id, n2.id);
    }
}
