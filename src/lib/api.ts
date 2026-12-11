import { invoke } from '@tauri-apps/api/core';
import type {
  Attachment,
  BackupBundle,
  Folder,
  ImportSummary,
  Note,
  NoteQuery,
  SyncServerHealth,
  SyncStatus,
  UiState,
} from './types';

function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

// ---------- Web Preview Fallback Store (localStorage) ----------
const FALLBACK_KEY = 'onememo_web_fallback_v1';

interface FallbackStore {
  folders: Folder[];
  notes: Note[];
  attachments: Record<string, Attachment>;
}

function uuid(): string {
  if (typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function') {
    return crypto.randomUUID();
  }
  return `id-${Date.now()}-${Math.random().toString(36).slice(2, 9)}`;
}

function seedFallbackStore(): FallbackStore {
  const now = Date.now();
  const fPersonal = 'f-personal';
  const fWork = 'f-work';
  const fTodo = 'f-todo';

  return {
    folders: [
      { id: fPersonal, name: '个人随记', color: '#f59e0b', sort_order: 1, updated_at: now - 3600_000, deleted_at: null },
      { id: fWork, name: '工作灵感', color: '#3b82f6', sort_order: 2, updated_at: now - 3500_000, deleted_at: null },
      { id: fTodo, name: '日常清单', color: '#10b981', sort_order: 3, updated_at: now - 3400_000, deleted_at: null },
    ],
    notes: [
      {
        id: 'n-welcome',
        folder_id: fWork,
        is_pinned: true,
        version: 1,
        updated_at: now - 60_000,
        deleted_at: null,
        content: [
          '# 欢迎使用 oneMemo',
          '**oneMemo** 是一款极度轻量、响应迅速的现代备忘录，保留*苹果备忘录*零负担的操作体验，并完整支持多级标题、待办清单、代码块、表格、图片与常用文本格式。',
          '',
          '## 支持的核心格式',
          '- [x] 多级标题：大标题（H1）、副标题（H2）、小标题（H3）',
          '- [x] 行内样式：**加粗**、*斜体*、<u>下划线</u>、~~删除线~~与`等宽代码`',
          '- [x] 极简待办清单：点击圆圈勾选，回车自动续写下一项',
          '- [x] 代码块：支持语言标注、Tab 缩进与一键复制',
          '- [ ] 交互式表格：支持随时增删行与列，单元格内直接编辑',
          '- [ ] 本地图片插入：支持工具栏选图、剪贴板粘贴或直接拖拽',
          '',
          '## 全部快捷键一览',
          '| 操作 | 快捷键 | 说明 |',
          '| --- | --- | --- |',
          '| 新建备忘录 | ⌘/Ctrl + N | 立即新建并聚焦标题（空内容点击别处自动移除） |',
          '| 全局搜索 | ⌘/Ctrl + K | 打开全局搜索面板，快速检索并跳转任意备忘录 |',
          '| 当前备忘录内查找 | ⌘/Ctrl + F | 在当前备忘录中高亮查找并上下切换匹配项 |',
          '| 置顶切换 | ⌘/Ctrl + P | 将重要备忘录固定在列表顶部 |',
          '| 全选整篇备忘录 | ⌘/Ctrl + A | 跨段落全选全文，支持复制、剪切、删除与粘贴替换 |',
          '| 撤销 / 重做 | ⌘/Ctrl + Z / ⌘⇧Z（Ctrl + Y） | 文档级 60 步撤销与重做 |',
          '| 加粗 / 斜体 / 下划线 | ⌘/Ctrl + B / I / U | 选中文字后实时切换行内样式 |',
          '| 删除线 / 行内代码 | ⌘/Ctrl + Shift + X / ⌘/Ctrl + E | 选中文字切换删除线或等宽代码 |',
          '| 快捷斜杠菜单 | / | 唤起格式菜单（如 /table 3x4、/code、/todo、/img） |',
          '| 块级 Markdown 快捷输入 | # / ## / ### / [] / - / 1. / > | 行首输入加空格快速转换块格式 |',
          '| 代码块快捷操作 | ``` + 空格或回车 / Tab / ⌘+Enter | 插入代码块、缩进/反缩进、退出代码块 |',
          '| 表格单元格切换 | Tab / Shift + Tab | 顺/逆序切换单元格，末格自动新增一行 |',
          '| 关闭浮层 | Esc | 关闭命令面板、斜杠菜单或确认弹窗 |',
          '',
          '技术栈（方案 A）：Tauri v2 + Svelte 5 + Rust + SQLite WAL/FTS5，参考：https://v2.tauri.app',
        ].join('\n'),
      },
      {
        id: 'n-shopping',
        folder_id: fTodo,
        is_pinned: true,
        version: 1,
        updated_at: now - 1800_000,
        deleted_at: null,
        content: [
          '# 周末轻简采购清单',
          '下午顺路去超市补齐家里常备品',
          '- [x] 浅烘手冲咖啡豆（埃塞俄比亚）',
          '- [x] 燕麦奶两盒',
          '- [ ] 新鲜蓝莓与牛油果',
          '- [ ] 气泡水一箱',
        ].join('\n'),
      },
      {
        id: 'n-sync',
        folder_id: fPersonal,
        is_pinned: false,
        version: 1,
        updated_at: now - 7200_000,
        deleted_at: null,
        content: [
          '# 四端实时同步要点',
          '所有编辑**优先写入本地 SQLite**，后台异步通过单调递增版本号完成增量同步。',
          '## 同步设计原则',
          '- 客户端生成 UUID，完全支持离线创建',
          '- 删除操作统一走 `deleted_at` 软删除标记，防止多端复活',
          '- 离线编辑冲突自动保留*冲突副本*，确保零数据丢失',
        ].join('\n'),
      },
    ],
    attachments: {},
  };
}

function loadFallback(): FallbackStore {
  try {
    const raw = localStorage.getItem(FALLBACK_KEY);
    if (raw) {
      const parsed = JSON.parse(raw) as FallbackStore;
      if (Array.isArray(parsed.notes) && Array.isArray(parsed.folders)) {
        return { ...parsed, attachments: parsed.attachments ?? {} };
      }
    }
  } catch {
    // ignore
  }
  const seeded = seedFallbackStore();
  saveFallback(seeded);
  return seeded;
}

function saveFallback(store: FallbackStore): void {
  try {
    localStorage.setItem(FALLBACK_KEY, JSON.stringify(store));
  } catch {
    // ignore quota errors
  }
}

// ---------- Unified Local-First API ----------

export const memoApi = {
  isNative(): boolean {
    return isTauriRuntime();
  },

  async listFolders(): Promise<Folder[]> {
    if (isTauriRuntime()) {
      return invoke<Folder[]>('list_folders');
    }
    const store = loadFallback();
    return store.folders
      .filter((f) => f.deleted_at === null)
      .sort((a, b) => a.sort_order - b.sort_order);
  },

  async createFolder(name: string, color?: string | null): Promise<Folder> {
    if (isTauriRuntime()) {
      return invoke<Folder>('create_folder', { name, color: color ?? null });
    }
    const trimmed = name.trim();
    if (!trimmed) throw new Error('文件夹名称不能为空');
    const store = loadFallback();
    const duplicated = store.folders.some(
      (f) => f.deleted_at === null && f.name.trim().toLowerCase() === trimmed.toLowerCase()
    );
    if (duplicated) throw new Error('已存在同名文件夹');
    const maxOrder = store.folders.reduce((m, f) => Math.max(m, f.sort_order), 0);
    const folder: Folder = {
      id: uuid(),
      name: trimmed,
      color: color ?? null,
      sort_order: maxOrder + 1,
      updated_at: Date.now(),
      deleted_at: null,
    };
    store.folders.push(folder);
    saveFallback(store);
    return folder;
  },

  async renameFolder(id: string, name: string): Promise<Folder> {
    if (isTauriRuntime()) {
      return invoke<Folder>('rename_folder', { id, name });
    }
    const trimmed = name.trim();
    if (!trimmed) throw new Error('文件夹名称不能为空');
    const store = loadFallback();
    const target = store.folders.find((f) => f.id === id && f.deleted_at === null);
    if (!target) throw new Error('未找到指定文件夹');
    const duplicated = store.folders.some(
      (f) =>
        f.deleted_at === null &&
        f.id !== id &&
        f.name.trim().toLowerCase() === trimmed.toLowerCase()
    );
    if (duplicated) throw new Error('已存在同名文件夹');
    target.name = trimmed;
    target.updated_at = Date.now();
    saveFallback(store);
    return { ...target };
  },

  async updateFolderColor(id: string, color: string | null): Promise<Folder> {
    if (isTauriRuntime()) {
      return invoke<Folder>('update_folder_color', { id, color });
    }
    const store = loadFallback();
    const target = store.folders.find((f) => f.id === id && f.deleted_at === null);
    if (!target) throw new Error('未找到指定文件夹');
    target.color = color;
    target.updated_at = Date.now();
    saveFallback(store);
    return { ...target };
  },

  async deleteFolder(id: string): Promise<void> {
    if (isTauriRuntime()) {
      return invoke<void>('delete_folder', { id });
    }
    const store = loadFallback();
    const ts = Date.now();
    for (const note of store.notes) {
      if (note.folder_id === id) {
        note.folder_id = null;
        note.version += 1;
      }
    }
    const folder = store.folders.find((f) => f.id === id);
    if (folder) {
      folder.deleted_at = ts;
      folder.updated_at = ts;
    }
    saveFallback(store);
  },

  async listNotes(query: NoteQuery = {}): Promise<Note[]> {
    if (isTauriRuntime()) {
      return invoke<Note[]>('list_notes', { query });
    }
    const store = loadFallback();
    const trashed = Boolean(query.trashed);
    const term = (query.search ?? '').trim().toLowerCase();

    return store.notes
      .filter((n) => {
        if (trashed ? n.deleted_at === null : n.deleted_at !== null) return false;
        if (!trashed && query.pinned_only && !n.is_pinned) return false;
        if (!trashed && query.folder_id && n.folder_id !== query.folder_id) return false;
        if (term && !n.content.toLowerCase().includes(term)) return false;
        return true;
      })
      .sort((a, b) => {
        if (trashed) return (b.deleted_at ?? 0) - (a.deleted_at ?? 0);
        if (a.is_pinned !== b.is_pinned) return a.is_pinned ? -1 : 1;
        if (a.is_pinned && b.is_pinned) {
          const pinDiff = (b.pinned_at ?? b.updated_at) - (a.pinned_at ?? a.updated_at);
          if (pinDiff !== 0) return pinDiff;
        }
        return b.updated_at - a.updated_at;
      });
  },

  async createNote(input: {
    folder_id?: string | null;
    content?: string;
    is_pinned?: boolean;
  }): Promise<Note> {
    if (isTauriRuntime()) {
      return invoke<Note>('create_note', { input });
    }
    const store = loadFallback();
    const now = Date.now();
    const isPinned = Boolean(input.is_pinned);
    const maxPinnedAt = store.notes.reduce(
      (max, n) => (n.is_pinned && n.deleted_at === null ? Math.max(max, n.pinned_at ?? 0) : max),
      0
    );
    const note: Note = {
      id: uuid(),
      folder_id: input.folder_id ?? null,
      content: input.content ?? '# \n',
      is_pinned: isPinned,
      pinned_at: isPinned ? Math.max(now, maxPinnedAt + 1) : null,
      version: 1,
      updated_at: now,
      deleted_at: null,
    };
    store.notes.unshift(note);
    saveFallback(store);
    return note;
  },

  async updateNote(id: string, content: string): Promise<Note> {
    if (isTauriRuntime()) {
      return invoke<Note>('update_note', { input: { id, content } });
    }
    const store = loadFallback();
    const note = store.notes.find((n) => n.id === id && n.deleted_at === null);
    if (!note) throw new Error('未找到可编辑的备忘录');
    note.content = content;
    note.version += 1;
    note.updated_at = Date.now();
    saveFallback(store);
    return { ...note };
  },

  async togglePinNote(id: string): Promise<Note> {
    if (isTauriRuntime()) {
      return invoke<Note>('toggle_pin_note', { id });
    }
    const store = loadFallback();
    const note = store.notes.find((n) => n.id === id && n.deleted_at === null);
    if (!note) throw new Error('未找到指定备忘录');
    const maxPinnedAt = store.notes.reduce(
      (max, n) => (n.is_pinned && n.deleted_at === null ? Math.max(max, n.pinned_at ?? 0) : max),
      0
    );
    note.is_pinned = !note.is_pinned;
    note.pinned_at = note.is_pinned ? Math.max(Date.now(), maxPinnedAt + 1) : null;
    note.version += 1;
    saveFallback(store);
    return { ...note };
  },

  async moveNoteFolder(id: string, folder_id: string | null): Promise<Note> {
    if (isTauriRuntime()) {
      return invoke<Note>('move_note_folder', { id, folderId: folder_id });
    }
    const store = loadFallback();
    const note = store.notes.find((n) => n.id === id && n.deleted_at === null);
    if (!note) throw new Error('未找到指定备忘录');
    note.folder_id = folder_id;
    note.version += 1;
    saveFallback(store);
    return { ...note };
  },

  async softDeleteNote(id: string): Promise<void> {
    if (isTauriRuntime()) {
      return invoke<void>('soft_delete_note', { id });
    }
    const store = loadFallback();
    const note = store.notes.find((n) => n.id === id);
    if (note) {
      note.deleted_at = Date.now();
      note.is_pinned = false;
      note.pinned_at = null;
      note.version += 1;
      note.updated_at = Date.now();
      saveFallback(store);
    }
  },

  async restoreNote(id: string): Promise<Note> {
    if (isTauriRuntime()) {
      return invoke<Note>('restore_note', { id });
    }
    const store = loadFallback();
    const note = store.notes.find((n) => n.id === id && n.deleted_at !== null);
    if (!note) throw new Error('未找到废纸篓中的备忘录');
    note.deleted_at = null;
    note.version += 1;
    note.updated_at = Date.now();
    saveFallback(store);
    return { ...note };
  },

  async purgeNote(id: string): Promise<void> {
    if (isTauriRuntime()) {
      return invoke<void>('purge_note', { id });
    }
    const store = loadFallback();
    store.notes = store.notes.filter((n) => n.id !== id);
    for (const [attId, att] of Object.entries(store.attachments)) {
      if (att.note_id === id) {
        delete store.attachments[attId];
      }
    }
    saveFallback(store);
  },

  async emptyTrash(): Promise<number> {
    if (isTauriRuntime()) {
      return invoke<number>('empty_trash');
    }
    const store = loadFallback();
    const trashedIds = new Set(store.notes.filter((n) => n.deleted_at !== null).map((n) => n.id));
    const before = store.notes.length;
    store.notes = store.notes.filter((n) => n.deleted_at === null);
    for (const [attId, att] of Object.entries(store.attachments)) {
      if (trashedIds.has(att.note_id)) {
        delete store.attachments[attId];
      }
    }
    saveFallback(store);
    return before - store.notes.length;
  },

  async batchSoftDeleteNotes(ids: string[]): Promise<number> {
    if (ids.length === 0) return 0;
    if (isTauriRuntime()) {
      return invoke<number>('batch_soft_delete_notes', { ids });
    }
    const store = loadFallback();
    const idSet = new Set(ids);
    const ts = Date.now();
    let count = 0;
    for (const note of store.notes) {
      if (idSet.has(note.id) && note.deleted_at === null) {
        note.deleted_at = ts;
        note.is_pinned = false;
        note.pinned_at = null;
        note.version += 1;
        note.updated_at = ts;
        count += 1;
      }
    }
    saveFallback(store);
    return count;
  },

  async batchRestoreNotes(ids: string[]): Promise<number> {
    if (ids.length === 0) return 0;
    if (isTauriRuntime()) {
      return invoke<number>('batch_restore_notes', { ids });
    }
    const store = loadFallback();
    const idSet = new Set(ids);
    const ts = Date.now();
    let count = 0;
    for (const note of store.notes) {
      if (idSet.has(note.id) && note.deleted_at !== null) {
        note.deleted_at = null;
        note.version += 1;
        note.updated_at = ts;
        count += 1;
      }
    }
    saveFallback(store);
    return count;
  },

  async batchPurgeNotes(ids: string[]): Promise<number> {
    if (ids.length === 0) return 0;
    if (isTauriRuntime()) {
      return invoke<number>('batch_purge_notes', { ids });
    }
    const store = loadFallback();
    const idSet = new Set(ids);
    const before = store.notes.length;
    store.notes = store.notes.filter((n) => !idSet.has(n.id));
    for (const [attId, att] of Object.entries(store.attachments)) {
      if (idSet.has(att.note_id)) {
        delete store.attachments[attId];
      }
    }
    saveFallback(store);
    return before - store.notes.length;
  },

  async saveAttachment(input: {
    note_id: string;
    mime_type: string;
    data_base64: string;
    width?: number | null;
    height?: number | null;
  }): Promise<Attachment> {
    if (isTauriRuntime()) {
      return invoke<Attachment>('save_attachment', { input });
    }
    const store = loadFallback();
    const att: Attachment = {
      id: uuid(),
      note_id: input.note_id,
      mime_type: input.mime_type,
      data_base64: input.data_base64,
      width: input.width ?? null,
      height: input.height ?? null,
      created_at: Date.now(),
    };
    store.attachments[att.id] = att;
    saveFallback(store);
    return att;
  },

  async getAttachment(id: string): Promise<Attachment | null> {
    if (isTauriRuntime()) {
      return invoke<Attachment | null>('get_attachment', { id });
    }
    const store = loadFallback();
    return store.attachments[id] ?? null;
  },

  async deleteAttachment(id: string): Promise<void> {
    if (isTauriRuntime()) {
      return invoke<void>('delete_attachment', { id });
    }
    const store = loadFallback();
    delete store.attachments[id];
    saveFallback(store);
  },

  async exportBackupJson(): Promise<BackupBundle> {
    if (isTauriRuntime()) {
      return invoke<BackupBundle>('export_backup_json');
    }
    const store = loadFallback();
    const activeNotes = store.notes.filter((n) => n.deleted_at === null);
    const activeNoteIds = new Set(activeNotes.map((n) => n.id));
    return {
      schema_version: 1,
      exported_at: Date.now(),
      folders: store.folders.filter((f) => f.deleted_at === null),
      notes: activeNotes,
      attachments: Object.values(store.attachments).filter((a) => activeNoteIds.has(a.note_id)),
    };
  },

  async importBackupJson(bundle: BackupBundle): Promise<ImportSummary> {
    if (isTauriRuntime()) {
      return invoke<ImportSummary>('import_backup_json', { bundle });
    }
    const store = loadFallback();
    let foldersImported = 0;
    let notesImported = 0;
    let attachmentsImported = 0;

    for (const f of bundle.folders) {
      const idx = store.folders.findIndex((x) => x.id === f.id);
      if (idx === -1) {
        store.folders.push({ ...f });
        foldersImported += 1;
      } else if (f.updated_at >= store.folders[idx].updated_at) {
        store.folders[idx] = { ...f };
        foldersImported += 1;
      }
    }

    for (const n of bundle.notes) {
      const idx = store.notes.findIndex((x) => x.id === n.id);
      if (idx === -1) {
        store.notes.push({ ...n });
        notesImported += 1;
      } else if (n.updated_at >= store.notes[idx].updated_at) {
        store.notes[idx] = { ...n };
        notesImported += 1;
      }
    }

    for (const a of bundle.attachments) {
      if (!store.attachments[a.id]) {
        store.attachments[a.id] = { ...a };
        attachmentsImported += 1;
      }
    }

    saveFallback(store);
    return {
      folders_imported: foldersImported,
      notes_imported: notesImported,
      attachments_imported: attachmentsImported,
    };
  },

  async saveExportFile(filename: string, content: string): Promise<string | null> {
    if (isTauriRuntime()) {
      return invoke<string>('save_export_file', { filename, content });
    }
    return null;
  },

  async copyImageToClipboard(pngBase64: string): Promise<boolean> {
    if (isTauriRuntime()) {
      await invoke<void>('copy_image_to_clipboard', { pngBase64 });
      return true;
    }
    return false;
  },

  // ---------- Cloud Sync Commands ----------

  async getSyncStatus(): Promise<SyncStatus> {
    if (isTauriRuntime()) {
      return invoke<SyncStatus>('get_sync_status');
    }
    return {
      configured: false,
      state: 'disconnected',
      server_url: null,
      email: null,
      user_id: null,
      device_id: 'web-preview',
      pending_count: 0,
      last_synced_at: null,
      last_server_seq: 0,
      ws_connected: false,
      last_error: null,
    };
  },

  async checkSyncServer(serverUrl: string): Promise<SyncServerHealth> {
    if (isTauriRuntime()) {
      return invoke<SyncServerHealth>('sync_check_server', { serverUrl });
    }
    throw new Error('云端同步仅在桌面端或移动端客户端中可用');
  },

  async syncRegister(input: {
    serverUrl: string;
    email: string;
    password: string;
    inviteCode?: string | null;
  }): Promise<SyncStatus> {
    if (isTauriRuntime()) {
      return invoke<SyncStatus>('sync_register', {
        serverUrl: input.serverUrl,
        email: input.email,
        password: input.password,
        inviteCode: input.inviteCode?.trim() || null,
      });
    }
    throw new Error('云端同步仅在桌面端或移动端客户端中可用');
  },

  async syncLogin(input: {
    serverUrl: string;
    email: string;
    password: string;
  }): Promise<SyncStatus> {
    if (isTauriRuntime()) {
      return invoke<SyncStatus>('sync_login', {
        serverUrl: input.serverUrl,
        email: input.email,
        password: input.password,
      });
    }
    throw new Error('云端同步仅在桌面端或移动端客户端中可用');
  },

  async syncLogout(): Promise<SyncStatus> {
    if (isTauriRuntime()) {
      return invoke<SyncStatus>('sync_logout');
    }
    return this.getSyncStatus();
  },

  async syncNow(): Promise<SyncStatus> {
    if (isTauriRuntime()) {
      return invoke<SyncStatus>('sync_now');
    }
    throw new Error('云端同步仅在桌面端或移动端客户端中可用');
  },

  // ---------- Local UI State Persistence (SQLite app_meta) ----------

  async getUiState(): Promise<UiState | null> {
    if (isTauriRuntime()) {
      return invoke<UiState | null>('get_ui_state');
    }
    return null;
  },

  async saveUiState(uiState: UiState): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>('save_ui_state', { uiState });
    }
  },
};
