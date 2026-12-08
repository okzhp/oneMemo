# oneMemo Phase 3：云端同步系统架构与实施计划

> **已定案决策（2026-12-09）**：
> - **服务端技术栈**：Rust（`axum` + `tokio` + `rusqlite` WAL + WebSocket）+ Docker 单容器一键部署
> - **服务端存储**：SQLite（WAL 模式）存储元数据与同步日志 + 本地附件目录（`data/blobs/`）存储图片二进制
> - **账号与注册控制**：标准多用户隔离架构（`user_id`），通过环境变量 `ALLOW_REGISTER` 开关与可选 `INVITE_CODE` 邀请码控制注册（初期个人/小范围自用，未来零重构开放）
> - **加密与隐私**：HTTPS 传输加密（反向代理自动 TLS），数据表与同步协议预留 `encryption_version` 字段，未来可平滑升级为全量或单篇端到端加密（E2EE）

---

## 一、整体架构与目录规划

每台设备（macOS / Windows / iOS / Android）始终保存完整的本地 SQLite 数据库，平时读写、搜索、离线使用均 100% 在本地完成；云端服务端作为数据中转与云端副本，通过**按条增量同步（Push / Pull）+ WebSocket 实时推送**实现多端无感同步。

为保证 **Tauri v2 桌面端与 Android/iOS 构建零干扰**，同时实现客户端与服务端同步协议**编译期强类型一致**，采用“独立共享协议 crate + 独立服务端目录”的轻量结构：

```text
oneMemo/
├── src/                  # 前端 Svelte 5（仅新增极简账号登录与同步状态 UI）
├── src-tauri/            # 客户端 Rust 核心（新增 sync 同步引擎模块）
├── sync-protocol/        # 纯数据协议 crate（仅依赖 serde，客户端与服务端共同引用）
└── sync-server/          # 自建 Rust (axum) 同步服务端 + Dockerfile + docker-compose.yml
```

```mermaid
flowchart LR
    subgraph Client["客户端（macOS / Windows / iOS / Android）"]
        UI["Svelte 5 UI"] --> CMD["Tauri Commands"]
        CMD --> DB["本地 SQLite (WAL + FTS5)"]
        DB --> OUTBOX["sync_outbox 变更队列"]
        SYNC["Rust 后台同步引擎"] --> OUTBOX
        SYNC --> DB
        SYNC -. "事件通知 sync-updated" .-> UI
    end

    subgraph Server["自建同步服务端（Rust axum + Docker）"]
        API["HTTP API (/auth, /sync, /attachments)"]
        WS["WebSocket Hub (/ws)"]
        SDB["服务端 SQLite (WAL)"]
        BLOB["附件文件目录 (data/blobs/)"]
        API --> SDB
        API --> BLOB
        API --> WS
    end

    SYNC -- "HTTPS: Push / Pull / 附件上传下载" --> API
    WS -- "WSS: sync_hint 实时推送" --> SYNC
```

### 包体积与轻量性评估
- **客户端新增依赖**：`reqwest`（`rustls-tls`，免系统 OpenSSL 依赖，四端统一）、`tokio-tungstenite`（轻量 WebSocket）、`sync-protocol`（本地零成本）。
- **预计安装包增量**：Windows NSIS 安装包从 `1.72 MB` 增至约 `2.5~3.0 MB`（远低于 `10 MB` 目标），冷启动时间几乎无变化（同步引擎在窗口渲染后异步拉起）。
- **服务端运行占用**：单二进制 Release 约 `6~8 MB`，Docker 镜像约 `20 MB`，常驻内存约 `10~20 MB`，1C1G 轻量云 / NAS 即可流畅运行。

---

## 二、核心数据模型与表结构设计

### 1. 服务端 SQLite 表结构（`sync-server`）

所有业务数据严格按 `user_id` 隔离，并由服务端维护**每个用户单调递增的 `server_seq` 同步游标**（彻底避免多设备本地时钟不准导致漏同步）：

| 表名 | 核心字段 | 说明 |
| :--- | :--- | :--- |
| `users` | `id`, `email`(UNIQUE), `password_hash`(Argon2id), `next_seq`(INTEGER), `created_at` | 用户表；`next_seq` 保证单用户内事件严格有序 |
| `refresh_tokens` | `id`, `user_id`, `device_id`, `device_name`, `token_hash`, `expires_at`, `revoked_at` | 多设备登录会话管理与无感续期 |
| `folders` | `id`, `user_id`, `name`, `color`, `sort_order`, `version`, `updated_at`, `deleted_at`, `server_seq`, `encryption_version` | 文件夹云端副本（软删除防复活） |
| `notes` | `id`, `user_id`, `folder_id`, `content`, `is_pinned`, `version`, `updated_at`, `deleted_at`, `purged_at`, `server_seq`, `encryption_version` | 备忘录云端副本；`purged_at` 作为彻底删除墓碑，同步后各端同步物理清除 |
| `attachments` | `id`, `user_id`, `note_id`, `mime_type`, `size_bytes`, `sha256`, `width`, `height`, `created_at`, `deleted_at`, `server_seq`, `encryption_version` | 仅存元信息，二进制图片直接落盘 `data/blobs/{user_id}/{id}` |

### 2. 客户端 SQLite 增量迁移（`src-tauri/src/db.rs`）

全部兼容现有本地库，启动时自动平滑迁移（不丢失现有本地备忘录）：

1. `folders` 表自动补列：`version INTEGER NOT NULL DEFAULT 1`、`encryption_version INTEGER NOT NULL DEFAULT 0`。
2. `notes` 表自动补列：`encryption_version INTEGER NOT NULL DEFAULT 0`。
3. 新增 `sync_state` 表（键值表）：保存 `server_url`、`user_id`、`email`、`device_id`、`access_token`、`refresh_token`、`last_server_seq`、`last_synced_at`。
4. 新增 `sync_outbox` 表：`entity_type`（`note` / `folder` / `attachment`）、`entity_id`、`op`（`upsert` / `purge`）、`base_version`、`updated_at`、`retry_count`。
   - **合并去重**：同一条备忘录连续编辑 100 次，Outbox 里只保留 1 条最新待同步记录（保留首次修改前的 `base_version` 用于准确冲突检测）。

---

## 三、同步协议、实时推送与冲突处理机制

### 1. HTTP & WebSocket 接口清单

| 接口 | 方法 | 职责 |
| :--- | :--- | :--- |
| `/api/v1/health` | `GET` | 健康检查与服务端版本/注册开关查询 |
| `/api/v1/auth/register` | `POST` | 注册账号（受 `ALLOW_REGISTER` / `INVITE_CODE` 控制） |
| `/api/v1/auth/login` | `POST` | 邮箱 + 密码登录，返回 `access_token`（15 分钟）+ `refresh_token`（30 天） |
| `/api/v1/auth/refresh` | `POST` | 使用 `refresh_token` 静默换取新令牌 |
| `/api/v1/auth/logout` | `POST` | 登出当前设备并吊销对应 `refresh_token` |
| `/api/v1/sync/push` | `POST` | 批量推送本地 Outbox 中的文件夹/备忘录变更，返回成功版本号与冲突项 |
| `/api/v1/sync/pull?cursor=<seq>&limit=200` | `GET` | 按 `server_seq` 增量拉取服务端新变更（支持分页与 `has_more`） |
| `/api/v1/attachments/:id` | `PUT` / `GET` | 原始二进制流上传/下载图片附件（不可变，支持 `ETag` / 去重） |
| `/api/v1/ws` | `GET` (Upgrade) | WebSocket 实时通道（支持心跳保活、断线指数退避重连） |

### 2. 离线编辑冲突检测与「冲突副本」策略

```mermaid
sequenceDiagram
    participant A as 设备 A（离线编辑 v3→本地改动）
    participant S as 服务端（已被设备 B 更新至 v4）
    participant B as 设备 B

    A->>S: POST /sync/push (id=N1, base_version=3, content=A版)
    S-->>A: 返回 conflict (server_note=v4 B版)
    Note over A: 检测到内容不一致：<br/>1. 将本地 A版 另存为新 UUID 备忘录「原标题（冲突副本）」并入队同步<br/>2. 本地 N1 更新为服务端 v4 B版<br/>3. 刷新 UI，保证两份内容零丢失
    A->>S: POST /sync/push (新冲突副本备忘录)
    S->>B: WS sync_hint (seq=next)
    B->>S: GET /sync/pull
```

- **内容一致自动合并**：若两端修改后内容完全一致，直接对齐版本号，不产生多余冲突副本。
- **文件夹冲突**：采用 Last-Write-Wins（按 `updated_at` 取最新），若同名冲突自动追加序号后缀，避免同步卡死。
- **首次登录合并本地离线数据**：用户离线记录后再登录云端账号时，客户端自动先 Pull 云端数据，再将本地已有备忘录与文件夹全量入队 Push，**本地数据零覆盖、零丢失**。

### 3. 实时推送（WebSocket）
- 任意设备 `POST /sync/push` 写入成功后，服务端向同一 `user_id` 的**其他在线设备连接**广播极简消息：`{"type": "sync_hint", "server_seq": 42}`。
- 在线端收到提示且 `server_seq > last_server_seq` 时，立刻触发一次静默 `Pull` 并通过 Tauri Event `sync-updated` 通知前端刷新列表与当前打开的备忘录。
- 断网 / 休眠唤醒后：WebSocket 自动重连（1s → 2s → 4s → 最大 30s），连上瞬间自动执行一次 `Push + Pull` 补齐离线期间全部变更。

---

## 四、极简前端交互设计

保持 oneMemo 极简界面，不在主界面堆叠复杂设置：
1. **同步入口**：侧边栏底部工具行新增一个极简**云同步图标按钮**（悬浮气泡提示当前状态：`未登录 / 已同步 / 同步中 / 离线待同步`；有未同步变更或异常时呈现柔和状态点）。
2. **同步弹窗（原生 `<dialog>`）**：
   - **未登录态**：填写「服务器地址（如 `https://memo.example.com`）」、「邮箱」、「密码」（可选邀请码），支持「登录 / 注册」切换。
   - **已登录态**：显示当前账号、服务器地址、上次同步时间、待同步条目数，提供「立即同步」与「退出登录」按钮（退出登录仅断开云端连接，**保留本地数据不清空**）。

---

## 五、分阶段实施步骤

1. **Step 1：共享协议与服务端骨架（`sync-protocol` + `sync-server`）**
   - 创建 `sync-protocol` 定义全部请求/响应、冲突结构体与 WS 消息类型。
   - 实现 `sync-server`：SQLite WAL 迁移、Argon2id 密码哈希 + JWT 双 Token 认证、`ALLOW_REGISTER` / `INVITE_CODE` 控制、`/sync/push`（含冲突返回）、`/sync/pull`、`/attachments/:id` 二进制存取、`/ws` 实时广播 Hub。
   - 补齐服务端集成测试（登录、多设备增量同步、冲突检测、附件收发）与 `Dockerfile` + `docker-compose.yml` + 部署说明。
2. **Step 2：客户端本地 Outbox 与同步数据库升级（`src-tauri`）**
   - 升级本地 SQLite 迁移（`folders.version`、`encryption_version`、`sync_state`、`sync_outbox`）。
   - 在全部本地 CRUD 事务内自动写入 `sync_outbox`，并补齐 Rust 单元测试验证 Outbox 合并与 Tombstone 语义。
3. **Step 3：客户端后台同步引擎与 WebSocket（`src-tauri/src/sync.rs`）**
   - 实现同步状态机（启动自动拉起、本地写入防抖触发 Push、增量 Pull 应用、冲突副本生成、图片附件后台上传与按需懒拉取、WS 长连接保活与断线重连）。
   - 暴露精简 Tauri Commands（`sync_login`、`sync_register`、`sync_logout`、`sync_now`、`get_sync_status`）及 `sync-updated` / `sync-status-changed` 前端事件。
4. **Step 4：极简同步 UI 接入与多端联调验证**
   - 在 [Sidebar.svelte](../src/lib/components/Sidebar.svelte) 和 [App.svelte](../src/App.svelte) 接入云同步状态图标与 `<dialog>` 账号弹窗，监听 `sync-updated` 实现无感刷新。
   - 本地拉起 `sync-server`，双实例/双端实测实时互通、断网离线编辑重连、冲突副本生成、图片跨端同步。
