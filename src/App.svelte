<script lang="ts">
  import { listen, type UnlistenFn } from '@tauri-apps/api/event';
  import { onMount, tick } from 'svelte';
  import { memoApi } from './lib/api';
  import AboutDialog from './lib/components/AboutDialog.svelte';
  import CommandPalette from './lib/components/CommandPalette.svelte';
  import MobileFolderManagerDialog from './lib/components/MobileFolderManagerDialog.svelte';
  import NoteEditor from './lib/components/NoteEditor.svelte';
  import NoteList from './lib/components/NoteList.svelte';
  import Sidebar from './lib/components/Sidebar.svelte';
  import SyncDialog from './lib/components/SyncDialog.svelte';
  import { extractNoteMeta, isNoteContentEmpty } from './lib/editor/markdown';
  import { downloadBackupBundle, parseBackupFile } from './lib/export';
  import { isMacPlatform } from './lib/platform';
  import {
    applyThemePreference,
    getSavedTheme,
    listenThemeStorageSync,
    resolveEffectiveTheme,
  } from './lib/theme';
  import type {
    Folder,
    NavView,
    Note,
    SyncStatus,
    SyncUpdatedPayload,
    ThemePreference,
    UiState,
  } from './lib/types';

  const UI_STATE_KEY = 'onememo_ui_state_v1';
  const LEGACY_PANE_WIDTHS_KEY = 'onememo_pane_widths_v1';
  const LEGACY_PINNED_OPEN_KEY = 'onememo_pinned_open_v1';
  const MIN_SIDEBAR_WIDTH = 170;
  const DEFAULT_SIDEBAR_WIDTH = 224;
  const MIN_LIST_WIDTH = 176;
  const DEFAULT_LIST_WIDTH = 296;
  const MIN_EDITOR_WIDTH = 404;
  const SIDEBAR_INLINE_MIN_WIDTH = MIN_SIDEBAR_WIDTH + MIN_LIST_WIDTH + MIN_EDITOR_WIDTH;

  type PendingDeleteAction =
    | { kind: 'soft'; noteId: string; title: string }
    | { kind: 'purge'; noteId: string; title: string }
    | { kind: 'batch-soft'; noteIds: string[] }
    | { kind: 'batch-purge'; noteIds: string[] }
    | { kind: 'empty-trash'; count: number };

  function normalizeThemePref(raw: unknown): ThemePreference {
    if (raw === 'light' || raw === 'dark' || raw === 'system') return raw;
    return 'system';
  }

  function sanitizeUiState(raw: Partial<Record<keyof UiState, unknown>>, fallback: UiState): UiState {
    const sidebar_open = typeof raw.sidebar_open === 'boolean' ? raw.sidebar_open : fallback.sidebar_open;
    const sidebar_width =
      typeof raw.sidebar_width === 'number' && Number.isFinite(raw.sidebar_width)
        ? Math.max(MIN_SIDEBAR_WIDTH, Math.round(raw.sidebar_width))
        : fallback.sidebar_width;
    const list_width =
      typeof raw.list_width === 'number' && Number.isFinite(raw.list_width)
        ? Math.max(MIN_LIST_WIDTH, Math.round(raw.list_width))
        : fallback.list_width;
    const pinned_open = typeof raw.pinned_open === 'boolean' ? raw.pinned_open : fallback.pinned_open;
    const active_nav =
      typeof raw.active_nav === 'string' && raw.active_nav.trim().length > 0
        ? (raw.active_nav.trim() as NavView)
        : fallback.active_nav;
    const active_note_id =
      typeof raw.active_note_id === 'string' &&
      raw.active_note_id.length > 0 &&
      !raw.active_note_id.startsWith('draft_')
        ? raw.active_note_id
        : null;
    const theme = raw.theme !== undefined ? normalizeThemePref(raw.theme) : fallback.theme;

    return {
      sidebar_open,
      sidebar_width,
      list_width,
      pinned_open,
      active_nav,
      active_note_id,
      theme,
    };
  }

  function loadInitialUiState(): UiState {
    const defaults: UiState = {
      sidebar_open: true,
      sidebar_width: DEFAULT_SIDEBAR_WIDTH,
      list_width: DEFAULT_LIST_WIDTH,
      pinned_open: true,
      active_nav: 'all',
      active_note_id: null,
      theme: getSavedTheme(),
    };

    try {
      const raw = localStorage.getItem(UI_STATE_KEY);
      if (raw) {
        const parsed = JSON.parse(raw) as Partial<Record<keyof UiState, unknown>>;
        return sanitizeUiState(parsed, defaults);
      }

      // 兼容旧版分散的 localStorage 键，平滑迁移
      const legacyWidthsRaw = localStorage.getItem(LEGACY_PANE_WIDTHS_KEY);
      if (legacyWidthsRaw) {
        const parsedWidths = JSON.parse(legacyWidthsRaw) as { sidebar?: unknown; list?: unknown };
        if (typeof parsedWidths.sidebar === 'number' && Number.isFinite(parsedWidths.sidebar)) {
          defaults.sidebar_width = Math.max(MIN_SIDEBAR_WIDTH, Math.round(parsedWidths.sidebar));
        }
        if (typeof parsedWidths.list === 'number' && Number.isFinite(parsedWidths.list)) {
          defaults.list_width = Math.max(MIN_LIST_WIDTH, Math.round(parsedWidths.list));
        }
      }
      const legacyPinned = localStorage.getItem(LEGACY_PINNED_OPEN_KEY);
      if (legacyPinned !== null) {
        defaults.pinned_open = legacyPinned === '1';
      }
    } catch {
      // ignore storage errors
    }
    return defaults;
  }

  function writeUiStateToLocalStorage(state: UiState): void {
    try {
      localStorage.setItem(UI_STATE_KEY, JSON.stringify(state));
    } catch {
      // ignore storage errors
    }
  }

  const initialUiState = loadInitialUiState();

  let folders = $state<Folder[]>([]);
  let allNotes = $state<Note[]>([]);
  let visibleNotes = $state<Note[]>([]);
  let activeNav = $state<NavView>(initialUiState.active_nav);
  let activeNoteId = $state<string | null>(initialUiState.active_note_id);
  let searchQuery = $state('');
  let appliedSearchQuery = $state('');

  // 未输入内容的“新建备忘录”仅存在内存草稿态，不落盘；点击别处自动移除
  let draftNote = $state<Note | null>(null);
  let prevNoteIdBeforeDraft: string | null = null;
  let draftSaveTimer: ReturnType<typeof setTimeout> | null = null;
  let draftMaterializing: Promise<Note | null> | null = null;

  // 记录备忘录被删空前的最后一次非空内容，用于自动删除后的「撤销」恢复原内容
  const lastNonEmptyContent = new Map<string, string>();
  const autoDeletingEmptyIds = new Set<string>();
  let skipNextWindowClickEmptyCheck = false;

  function markSkipWindowClickEmptyCheck(): void {
    skipNextWindowClickEmptyCheck = true;
    queueMicrotask(() => {
      skipNextWindowClickEmptyCheck = false;
    });
  }

  // 桌面端三栏可拖拽宽度与折叠状态（含最小宽度约束，跨重启持久化）
  let sidebarWidth = $state(initialUiState.sidebar_width);
  let listWidth = $state(initialUiState.list_width);
  let viewportWidth = $state(typeof window !== 'undefined' ? window.innerWidth : 1080);
  let resizingPane = $state<'sidebar' | 'list' | null>(null);
  let resizeStartX = 0;
  let resizeStartWidth = 0;
  let resizeContainerWidth = 1080;

  let sidebarDesktopOpen = $state(initialUiState.sidebar_open);
  let pinnedGroupOpen = $state(initialUiState.pinned_open);
  let mobileSidebarOpen = $state(false);
  let mobileStage = $state<'list' | 'editor'>('list');
  let mobileEditorEntry = $state<'none' | 'slide' | 'radial'>('none');
  let mobileCreateReveal = $state<{
    x: number;
    y: number;
    startR: number;
    endR: number;
  } | null>(null);
  let mobileCreateRevealTimer: ReturnType<typeof setTimeout> | null = null;
  let pendingFocusTitleAfterReveal = false;
  let theme = $state<ThemePreference>(initialUiState.theme);

  function cancelMobileCreateReveal(): void {
    if (mobileCreateRevealTimer) {
      clearTimeout(mobileCreateRevealTimer);
      mobileCreateRevealTimer = null;
    }
    pendingFocusTitleAfterReveal = false;
    mobileCreateReveal = null;
    if (mobileEditorEntry === 'radial') {
      mobileEditorEntry = 'none';
    }
  }

  function finishMobileCreateReveal(): void {
    if (mobileCreateRevealTimer) {
      clearTimeout(mobileCreateRevealTimer);
      mobileCreateRevealTimer = null;
    }
    const shouldFocus = pendingFocusTitleAfterReveal;
    pendingFocusTitleAfterReveal = false;
    mobileCreateReveal = null;
    mobileEditorEntry = 'none';
    if (shouldFocus && mobileStage === 'editor') {
      void tick().then(() => {
        noteEditorRef?.focusTitle();
      });
    }
  }

  function startMobileCreateReveal(origin?: { x: number; y: number; radius?: number }): boolean {
    cancelMobileCreateReveal();
    if (!origin || viewportWidth >= MOBILE_BREAKPOINT || mobileStage !== 'list') return false;
    if (window.matchMedia?.('(prefers-reduced-motion: reduce)').matches) return false;

    const shellRect = shellEl?.getBoundingClientRect();
    const x = Math.round(origin.x - (shellRect?.left ?? 0));
    const y = Math.round(origin.y - (shellRect?.top ?? 0));
    const w = shellRect?.width ?? window.innerWidth;
    const h = shellRect?.height ?? window.innerHeight;
    const startR = Math.max(18, Math.round(origin.radius ?? 28));
    const endR = Math.ceil(Math.hypot(Math.max(x, w - x), Math.max(y, h - y))) + 12;

    mobileEditorEntry = 'radial';
    pendingFocusTitleAfterReveal = true;
    mobileCreateReveal = { x, y, startR, endR };
    mobileCreateRevealTimer = setTimeout(() => {
      finishMobileCreateReveal();
    }, 430);
    return true;
  }

  let uiStateHydrated = $state(false);
  let uiStateSaveTimer: ReturnType<typeof setTimeout> | null = null;
  let lastSavedUiStateJson = '';
  let lastSavedTheme: ThemePreference = initialUiState.theme;

  let toastMsg = $state('');
  let toastActionLabel = $state('');
  let toastActionFn = $state<(() => void) | null>(null);
  let toastTimer: ReturnType<typeof setTimeout> | null = null;
  let searchTimer: ReturnType<typeof setTimeout> | null = null;

  // 备忘录删除二次确认弹窗（原生 <dialog>）
  let pendingDelete = $state<PendingDeleteAction | null>(null);
  let deleteNoteDialogEl = $state<HTMLDialogElement | null>(null);
  let deleteDialogPressedOutside = false;

  // 按 noteId 维护防抖保存队列，防止快速切换笔记/刷新/关闭窗口时丢失最近编辑
  const pendingSaves = new Map<string, { content: string; timer: ReturnType<typeof setTimeout> }>();
  const inflightSaves = new Map<string, Promise<void>>();

  const MOBILE_BREAKPOINT = 560;
  const ROOT_BACK_EXIT_WINDOW_MS = 2000;

  let shellEl = $state<HTMLDivElement | null>(null);
  let editorWrapEl = $state<HTMLDivElement | null>(null);
  let sidebarRef = $state<{ dismissOverlays: () => boolean } | undefined>(undefined);
  let noteListRef = $state<
    {
      focusSearch: () => void;
      dismissOverlays: () => boolean;
      closeSearchIfOpen: () => boolean;
      exitBatchMode: () => void;
    } | undefined
  >(undefined);
  let noteEditorRef = $state<
    {
      adoptNoteId: (oldId: string, newId: string) => void;
      syncExternalContent: (noteId: string, content: string) => void;
      focusTitle: () => void;
      openFind: () => void;
      dismissOverlays: () => boolean;
    } | undefined
  >(undefined);
  let cmdPaletteRef = $state<{ open: () => void } | undefined>(undefined);
  let syncDialogRef = $state<{ open: () => void; close: () => void } | undefined>(undefined);
  let mobileFolderMgrRef = $state<{ open: () => void; close: () => void } | undefined>(undefined);
  let aboutDialogRef = $state<{ open: () => void; close: () => void } | undefined>(undefined);
  let lastRootBackAt = 0;

  let syncStatus = $state<SyncStatus>({
    configured: false,
    state: 'disconnected',
    server_url: null,
    email: null,
    user_id: null,
    device_id: '',
    pending_count: 0,
    last_synced_at: null,
    last_server_seq: 0,
    ws_connected: false,
    last_error: null,
  });

  // 窗口宽度不足三栏最小总宽 (750px) 时自动收起内联文件夹栏，保持「备忘录列表 + 编辑区」并排（对齐 Apple Notes）
  const canShowInlineSidebar = $derived(viewportWidth >= SIDEBAR_INLINE_MIN_WIDTH);
  const sidebarInlineVisible = $derived(canShowInlineSidebar && sidebarDesktopOpen);

  const clampedPaneWidths = $derived.by(() => {
    const total = Math.max(viewportWidth, MIN_LIST_WIDTH + MIN_EDITOR_WIDTH);
    if (sidebarInlineVisible) {
      const maxSidebar = Math.max(MIN_SIDEBAR_WIDTH, total - MIN_LIST_WIDTH - MIN_EDITOR_WIDTH);
      const s = Math.min(Math.max(sidebarWidth, MIN_SIDEBAR_WIDTH), maxSidebar);
      const maxList = Math.max(MIN_LIST_WIDTH, total - s - MIN_EDITOR_WIDTH);
      const l = Math.min(Math.max(listWidth, MIN_LIST_WIDTH), maxList);
      return { sidebar: s, list: l, maxSidebar, maxList };
    }
    const maxList = Math.max(MIN_LIST_WIDTH, total - MIN_EDITOR_WIDTH);
    const l = Math.min(Math.max(listWidth, MIN_LIST_WIDTH), maxList);
    return { sidebar: sidebarWidth, list: l, maxSidebar: sidebarWidth, maxList };
  });

  const displayedNotes = $derived.by(() => {
    if (!draftNote || activeNav === 'trash') return visibleNotes;
    return [draftNote, ...visibleNotes];
  });

  const activeNote = $derived.by(() => {
    if (draftNote && activeNoteId === draftNote.id) {
      return draftNote;
    }
    return (
      visibleNotes.find((n) => n.id === activeNoteId) ??
      allNotes.find((n) => n.id === activeNoteId) ??
      null
    );
  });

  const allCount = $derived(allNotes.filter((n) => n.deleted_at === null).length);
  const trashCount = $derived(allNotes.filter((n) => n.deleted_at !== null).length);

  const folderCounts = $derived.by(() => {
    const map: Record<string, number> = {};
    for (const n of allNotes) {
      if (n.deleted_at === null && n.folder_id) {
        map[n.folder_id] = (map[n.folder_id] ?? 0) + 1;
      }
    }
    return map;
  });

  function showToast(
    msg: string,
    actionLabel = '',
    actionCb: (() => void) | null = null,
    durationMs = 3400
  ): void {
    toastMsg = msg;
    toastActionLabel = actionLabel;
    toastActionFn = actionCb;
    if (toastTimer) clearTimeout(toastTimer);
    toastTimer = setTimeout(() => {
      toastMsg = '';
      toastActionLabel = '';
      toastActionFn = null;
    }, durationMs);
  }

  function buildCurrentUiState(): UiState {
    const persistedNoteId =
      draftNote && activeNoteId === draftNote.id
        ? prevNoteIdBeforeDraft && !prevNoteIdBeforeDraft.startsWith('draft_')
          ? prevNoteIdBeforeDraft
          : null
        : activeNoteId && !activeNoteId.startsWith('draft_')
          ? activeNoteId
          : null;

    return {
      sidebar_open: sidebarDesktopOpen,
      sidebar_width: Math.max(MIN_SIDEBAR_WIDTH, Math.round(sidebarWidth)),
      list_width: Math.max(MIN_LIST_WIDTH, Math.round(listWidth)),
      pinned_open: pinnedGroupOpen,
      active_nav: activeNav,
      active_note_id: persistedNoteId,
      theme,
    };
  }

  function flushUiStateNow(): void {
    if (!uiStateHydrated) return;
    if (uiStateSaveTimer) {
      clearTimeout(uiStateSaveTimer);
      uiStateSaveTimer = null;
    }
    const snapshot = buildCurrentUiState();
    const serialized = JSON.stringify(snapshot);
    writeUiStateToLocalStorage(snapshot);
    if (serialized === lastSavedUiStateJson) return;
    lastSavedUiStateJson = serialized;
    lastSavedTheme = snapshot.theme;
    void memoApi.saveUiState(snapshot).catch(() => {
      // ignore local persistence errors
    });
  }

  function scheduleUiStatePersist(immediate = false): void {
    if (!uiStateHydrated) return;
    const snapshot = buildCurrentUiState();
    const serialized = JSON.stringify(snapshot);
    writeUiStateToLocalStorage(snapshot);
    if (serialized === lastSavedUiStateJson) return;

    if (immediate || snapshot.theme !== lastSavedTheme) {
      flushUiStateNow();
      return;
    }

    if (uiStateSaveTimer) clearTimeout(uiStateSaveTimer);
    uiStateSaveTimer = setTimeout(() => {
      uiStateSaveTimer = null;
      flushUiStateNow();
    }, 160);
  }

  $effect(() => {
    // 追踪所有需要跨重启记住的界面状态
    void sidebarDesktopOpen;
    void sidebarWidth;
    void listWidth;
    void pinnedGroupOpen;
    void activeNav;
    void activeNoteId;
    void theme;
    if (!uiStateHydrated) return;
    scheduleUiStatePersist(false);
  });

  // ---------- Desktop Three-Pane Drag Resizing ----------

  function startPaneResize(pane: 'sidebar' | 'list', e: PointerEvent): void {
    if (e.button !== 0) return;
    e.preventDefault();
    void cleanupEmptyActiveNote(true);
    const target = e.currentTarget as HTMLElement;
    target.setPointerCapture(e.pointerId);
    resizingPane = pane;
    resizeStartX = e.clientX;
    resizeStartWidth = pane === 'sidebar' ? clampedPaneWidths.sidebar : clampedPaneWidths.list;
    resizeContainerWidth = shellEl?.clientWidth || window.innerWidth;
    document.body.style.userSelect = 'none';
    document.body.style.cursor = 'col-resize';
  }

  function movePaneResize(pane: 'sidebar' | 'list', e: PointerEvent): void {
    if (resizingPane !== pane) return;
    const dx = e.clientX - resizeStartX;
    if (pane === 'sidebar') {
      const maxSidebar = Math.max(
        MIN_SIDEBAR_WIDTH,
        resizeContainerWidth - clampedPaneWidths.list - MIN_EDITOR_WIDTH
      );
      sidebarWidth = Math.round(
        Math.min(Math.max(resizeStartWidth + dx, MIN_SIDEBAR_WIDTH), maxSidebar)
      );
    } else {
      const activeSidebar = sidebarInlineVisible ? clampedPaneWidths.sidebar : 0;
      const maxList = Math.max(MIN_LIST_WIDTH, resizeContainerWidth - activeSidebar - MIN_EDITOR_WIDTH);
      listWidth = Math.round(Math.min(Math.max(resizeStartWidth + dx, MIN_LIST_WIDTH), maxList));
    }
  }

  function endPaneResize(e: PointerEvent): void {
    if (!resizingPane) return;
    const target = e.currentTarget as HTMLElement;
    if (target.hasPointerCapture(e.pointerId)) {
      target.releasePointerCapture(e.pointerId);
    }
    resizingPane = null;
    document.body.style.userSelect = '';
    document.body.style.cursor = '';
    flushUiStateNow();
  }

  function handleResizerKeyDown(pane: 'sidebar' | 'list', e: KeyboardEvent): void {
    const step = e.shiftKey ? 32 : 16;
    if (pane === 'sidebar') {
      const maxSidebar = Math.max(
        MIN_SIDEBAR_WIDTH,
        (shellEl?.clientWidth || window.innerWidth) - clampedPaneWidths.list - MIN_EDITOR_WIDTH
      );
      if (e.key === 'ArrowLeft') {
        e.preventDefault();
        sidebarWidth = Math.max(MIN_SIDEBAR_WIDTH, clampedPaneWidths.sidebar - step);
        flushUiStateNow();
      } else if (e.key === 'ArrowRight') {
        e.preventDefault();
        sidebarWidth = Math.min(maxSidebar, clampedPaneWidths.sidebar + step);
        flushUiStateNow();
      } else if (e.key === 'Home') {
        e.preventDefault();
        sidebarWidth = MIN_SIDEBAR_WIDTH;
        flushUiStateNow();
      } else if (e.key === 'End') {
        e.preventDefault();
        sidebarWidth = maxSidebar;
        flushUiStateNow();
      }
    } else {
      const activeSidebar = sidebarInlineVisible ? clampedPaneWidths.sidebar : 0;
      const maxList = Math.max(
        MIN_LIST_WIDTH,
        (shellEl?.clientWidth || window.innerWidth) - activeSidebar - MIN_EDITOR_WIDTH
      );
      if (e.key === 'ArrowLeft') {
        e.preventDefault();
        listWidth = Math.max(MIN_LIST_WIDTH, clampedPaneWidths.list - step);
        flushUiStateNow();
      } else if (e.key === 'ArrowRight') {
        e.preventDefault();
        listWidth = Math.min(maxList, clampedPaneWidths.list + step);
        flushUiStateNow();
      } else if (e.key === 'Home') {
        e.preventDefault();
        listWidth = MIN_LIST_WIDTH;
        flushUiStateNow();
      } else if (e.key === 'End') {
        e.preventDefault();
        listWidth = maxList;
        flushUiStateNow();
      }
    }
  }

  // ---------- Empty Draft & Pending Save Management ----------

  function discardEmptyDraft(restoreSelection = true): void {
    if (!draftNote || draftMaterializing) return;
    if (!isNoteContentEmpty(draftNote.content)) return;
    if (draftSaveTimer) {
      clearTimeout(draftSaveTimer);
      draftSaveTimer = null;
    }
    const removedId = draftNote.id;
    draftNote = null;
    if (restoreSelection && activeNoteId === removedId) {
      activeNoteId =
        prevNoteIdBeforeDraft && visibleNotes.some((n) => n.id === prevNoteIdBeforeDraft)
          ? prevNoteIdBeforeDraft
          : (visibleNotes[0]?.id ?? null);
    }
  }

  async function autoSoftDeleteEmptyNote(
    noteId: string,
    opts: { skipRefresh?: boolean } = {}
  ): Promise<boolean> {
    if (autoDeletingEmptyIds.has(noteId)) return false;
    const target =
      visibleNotes.find((n) => n.id === noteId) ?? allNotes.find((n) => n.id === noteId);
    if (!target || target.deleted_at !== null || !isNoteContentEmpty(target.content)) {
      return false;
    }

    autoDeletingEmptyIds.add(noteId);
    const pending = pendingSaves.get(noteId);
    if (pending) {
      clearTimeout(pending.timer);
      pendingSaves.delete(noteId);
    }

    const savedNonEmpty = lastNonEmptyContent.get(noteId);

    try {
      const inflight = inflightSaves.get(noteId);
      if (inflight) await inflight;
      await memoApi.softDeleteNote(noteId);
      if (activeNoteId === noteId) {
        mobileStage = 'list';
      }
      if (!opts.skipRefresh) {
        await refreshAll(activeNoteId !== noteId);
      }
      showToast('空备忘录已移至「最近删除」', '撤销', () => {
        void (async () => {
          discardEmptyDraft(false);
          const restored = await memoApi.restoreNote(noteId);
          if (savedNonEmpty && !isNoteContentEmpty(savedNonEmpty)) {
            await memoApi.updateNote(noteId, savedNonEmpty);
          }
          lastNonEmptyContent.delete(noteId);
          activeNoteId = restored.id;
          await refreshAll(true);
        })();
      });
      return true;
    } catch {
      showToast('删除空备忘录失败，请重试');
      return false;
    } finally {
      autoDeletingEmptyIds.delete(noteId);
    }
  }

  async function cleanupEmptyActiveNote(
    restoreSelection = true,
    skipRefresh = false
  ): Promise<boolean> {
    if (draftNote && !draftMaterializing && isNoteContentEmpty(draftNote.content)) {
      discardEmptyDraft(restoreSelection);
      return true;
    }
    const current = activeNote;
    if (
      current &&
      (!draftNote || current.id !== draftNote.id) &&
      current.deleted_at === null &&
      isNoteContentEmpty(current.content)
    ) {
      return autoSoftDeleteEmptyNote(current.id, { skipRefresh });
    }
    return false;
  }

  async function materializeDraftNow(allowEmpty = false): Promise<string | null> {
    if (!draftNote) return activeNoteId;
    if (draftMaterializing) {
      const existing = await draftMaterializing;
      return existing?.id ?? null;
    }
    if (!allowEmpty && isNoteContentEmpty(draftNote.content)) {
      discardEmptyDraft(true);
      return null;
    }
    if (draftSaveTimer) {
      clearTimeout(draftSaveTimer);
      draftSaveTimer = null;
    }

    const snapshot = draftNote;
    let task: Promise<Note | null> | null = null;
    task = (async (): Promise<Note | null> => {
      try {
        const created = await memoApi.createNote({
          folder_id: snapshot.folder_id,
          content: snapshot.content,
          is_pinned: snapshot.is_pinned,
        });

        const latestDraft = draftNote?.id === snapshot.id ? draftNote : null;
        const latestContent = latestDraft ? latestDraft.content : snapshot.content;
        const mergedNote: Note =
          latestContent !== snapshot.content
            ? { ...created, content: latestContent, updated_at: Date.now() }
            : created;

        noteEditorRef?.adoptNoteId(snapshot.id, created.id);
        draftNote = null;

        allNotes = [mergedNote, ...allNotes.filter((n) => n.id !== created.id)];
        visibleNotes = [mergedNote, ...visibleNotes.filter((n) => n.id !== created.id)];

        if (activeNoteId === snapshot.id) {
          activeNoteId = created.id;
        }

        if (latestContent !== snapshot.content) {
          schedulePersistedSave(created.id, latestContent);
        }
        return mergedNote;
      } catch {
        showToast('创建备忘录失败，请重试');
        return null;
      } finally {
        if (draftMaterializing === task) {
          draftMaterializing = null;
        }
      }
    })();

    draftMaterializing = task;
    const saved = await task;
    return saved?.id ?? null;
  }

  function schedulePersistedSave(noteId: string, content: string): void {
    const prev = pendingSaves.get(noteId);
    if (prev) clearTimeout(prev.timer);

    const timer = setTimeout(() => {
      void flushNoteSave(noteId);
    }, 240);
    pendingSaves.set(noteId, { content, timer });
  }

  function flushNoteSave(noteId: string): Promise<void> {
    if (draftNote && draftNote.id === noteId) {
      if (isNoteContentEmpty(draftNote.content)) {
        discardEmptyDraft(false);
        return Promise.resolve();
      }
      return materializeDraftNow().then(() => undefined);
    }

    const entry = pendingSaves.get(noteId);
    if (!entry) {
      return inflightSaves.get(noteId) ?? Promise.resolve();
    }
    clearTimeout(entry.timer);
    pendingSaves.delete(noteId);
    const contentToSave = entry.content;

    const run = memoApi
      .updateNote(noteId, contentToSave)
      .then((saved) => {
        // 若落盘期间用户又产生了更新的待保存内容，不以旧响应覆盖乐观态
        if (!pendingSaves.has(saved.id)) {
          allNotes = allNotes.map((n) => (n.id === saved.id ? saved : n));
          visibleNotes = visibleNotes.map((n) => (n.id === saved.id ? saved : n));
        }
      })
      .catch(() => {
        showToast('本地保存失败，请重试');
      })
      .finally(() => {
        if (inflightSaves.get(noteId) === run) {
          inflightSaves.delete(noteId);
        }
      });

    inflightSaves.set(noteId, run);
    return run;
  }

  async function flushAllPendingSaves(): Promise<void> {
    if (draftNote) {
      if (isNoteContentEmpty(draftNote.content) && !draftMaterializing) {
        discardEmptyDraft(true);
      } else {
        await materializeDraftNow();
      }
    }
    const ids = new Set<string>([...pendingSaves.keys(), ...inflightSaves.keys()]);
    if (ids.size === 0) return;
    await Promise.all(Array.from(ids, (id) => flushNoteSave(id)));
  }

  async function refreshAll(preserveSelection = true): Promise<void> {
    await flushAllPendingSaves();
    const [nextFolders, activeList, trashedList] = await Promise.all([
      memoApi.listFolders(),
      memoApi.listNotes({ trashed: false }),
      memoApi.listNotes({ trashed: true }),
    ]);

    folders = nextFolders;
    allNotes = [...activeList, ...trashedList];
    if (
      activeNav !== 'all' &&
      activeNav !== 'uncategorized' &&
      activeNav !== 'pinned' &&
      activeNav !== 'trash' &&
      !nextFolders.some((f) => f.id === activeNav)
    ) {
      activeNav = 'all';
    }
    await refreshVisible(preserveSelection);
  }

  async function refreshVisible(preserveSelection = true): Promise<void> {
    await flushAllPendingSaves();
    const searchSnap = searchQuery;
    const query =
      activeNav === 'trash'
        ? { trashed: true, search: searchSnap || undefined }
        : activeNav === 'pinned'
          ? { trashed: false, pinned_only: true, search: searchSnap || undefined }
          : activeNav === 'all' || activeNav === 'uncategorized'
            ? { trashed: false, search: searchSnap || undefined }
            : { trashed: false, folder_id: activeNav, search: searchSnap || undefined };

    const fetched = await memoApi.listNotes(query);
    visibleNotes =
      activeNav === 'uncategorized' ? fetched.filter((n) => n.folder_id === null) : fetched;
    appliedSearchQuery = searchSnap;
    if (!preserveSelection || !visibleNotes.some((n) => n.id === activeNoteId)) {
      activeNoteId = visibleNotes[0]?.id ?? null;
    }
  }

  function handleSelectNav(nav: NavView): void {
    markSkipWindowClickEmptyCheck();
    cancelMobileCreateReveal();
    mobileEditorEntry = 'none';
    activeNav = nav;
    mobileSidebarOpen = false;
    mobileStage = 'list';
    void (async () => {
      const deleted = await cleanupEmptyActiveNote(false, true);
      if (deleted) {
        await refreshAll(false);
      } else {
        await refreshVisible(false);
      }
    })();
  }

  function handleSearchChange(q: string): void {
    void cleanupEmptyActiveNote(true);
    searchQuery = q;
    if (searchTimer) clearTimeout(searchTimer);
    searchTimer = setTimeout(() => {
      void refreshVisible(true);
    }, 90);
  }

  async function handleCreateNote(origin?: {
    x: number;
    y: number;
    radius?: number;
  }): Promise<void> {
    // 若当前已有空新建草稿，直接聚焦标题，避免重复生成空草稿
    if (draftNote) {
      if (isNoteContentEmpty(draftNote.content)) {
        const revealed = startMobileCreateReveal(origin);
        if (!revealed) mobileEditorEntry = 'slide';
        mobileStage = 'editor';
        await tick();
        if (!revealed) {
          noteEditorRef?.focusTitle();
        }
        return;
      }
      await materializeDraftNow();
    } else {
      await cleanupEmptyActiveNote(true);
    }

    await flushAllPendingSaves();
    if (activeNav === 'trash') {
      activeNav = 'all';
      await refreshVisible(false);
    }
    if (searchQuery) {
      searchQuery = '';
      await refreshVisible(false);
    }

    prevNoteIdBeforeDraft = activeNoteId;
    const folderId =
      activeNav !== 'all' &&
      activeNav !== 'uncategorized' &&
      activeNav !== 'pinned' &&
      activeNav !== 'trash'
        ? activeNav
        : null;

    const draft: Note = {
      id: `draft_${Date.now()}_${Math.random().toString(36).slice(2, 7)}`,
      folder_id: folderId,
      content: '# \n',
      is_pinned: activeNav === 'pinned',
      version: 0,
      updated_at: Date.now(),
      deleted_at: null,
    };

    const revealed = startMobileCreateReveal(origin);
    if (!revealed) mobileEditorEntry = 'slide';
    draftNote = draft;
    activeNoteId = draft.id;
    mobileStage = 'editor';
    await tick();
    if (!revealed) {
      noteEditorRef?.focusTitle();
    }
  }

  function handleChangeContent(noteId: string, content: string): void {
    if (draftNote && draftNote.id === noteId) {
      draftNote = { ...draftNote, content, updated_at: Date.now() };
      if (draftSaveTimer) {
        clearTimeout(draftSaveTimer);
        draftSaveTimer = null;
      }
      // 空内容绝不落盘，仅在真正输入内容后防抖创建
      if (!isNoteContentEmpty(content) && !draftMaterializing) {
        draftSaveTimer = setTimeout(() => {
          draftSaveTimer = null;
          void materializeDraftNow();
        }, 240);
      }
      return;
    }

    // Local-First 乐观更新内存态，按 noteId 防抖落盘 SQLite，切换/关闭前强制 flush
    const existing =
      visibleNotes.find((n) => n.id === noteId) ?? allNotes.find((n) => n.id === noteId);
    if (isNoteContentEmpty(content)) {
      if (existing && !isNoteContentEmpty(existing.content)) {
        lastNonEmptyContent.set(noteId, existing.content);
      }
    } else {
      lastNonEmptyContent.delete(noteId);
    }

    const now = Date.now();
    allNotes = allNotes.map((n) => (n.id === noteId ? { ...n, content, updated_at: now } : n));
    visibleNotes = visibleNotes.map((n) => (n.id === noteId ? { ...n, content, updated_at: now } : n));
    schedulePersistedSave(noteId, content);
  }

  async function handleTogglePin(noteId: string): Promise<void> {
    if (draftNote && draftNote.id === noteId) {
      draftNote = { ...draftNote, is_pinned: !draftNote.is_pinned };
      showToast(draftNote.is_pinned ? '已设为置顶' : '已取消置顶');
      return;
    }
    const updated = await memoApi.togglePinNote(noteId);
    await refreshAll(true);
    showToast(updated.is_pinned ? '已置顶备忘录' : '已取消置顶');
  }

  async function handleMoveFolder(noteId: string, folderId: string | null): Promise<void> {
    if (draftNote && draftNote.id === noteId) {
      draftNote = { ...draftNote, folder_id: folderId };
      showToast('已更新所属文件夹');
      return;
    }
    await memoApi.moveNoteFolder(noteId, folderId);
    await refreshAll(true);
    showToast('已更新所属文件夹');
  }

  // ---------- Delete Confirmation Modal (<dialog>) ----------

  async function requestSoftDelete(noteId: string): Promise<void> {
    if (draftNote && draftNote.id === noteId) {
      if (draftSaveTimer) {
        clearTimeout(draftSaveTimer);
        draftSaveTimer = null;
      }
      draftNote = null;
      activeNoteId =
        prevNoteIdBeforeDraft && visibleNotes.some((n) => n.id === prevNoteIdBeforeDraft)
          ? prevNoteIdBeforeDraft
          : (visibleNotes[0]?.id ?? null);
      mobileStage = 'list';
      return;
    }

    const target =
      visibleNotes.find((n) => n.id === noteId) ?? allNotes.find((n) => n.id === noteId);
    const title = target ? extractNoteMeta(target.content).title : '该备忘录';
    pendingDelete = { kind: 'soft', noteId, title };
    await tick();
    deleteNoteDialogEl?.showModal();
  }

  async function requestPurge(noteId: string): Promise<void> {
    const target =
      visibleNotes.find((n) => n.id === noteId) ?? allNotes.find((n) => n.id === noteId);
    const title = target ? extractNoteMeta(target.content).title : '该备忘录';
    pendingDelete = { kind: 'purge', noteId, title };
    await tick();
    deleteNoteDialogEl?.showModal();
  }

  async function requestEmptyTrash(): Promise<void> {
    if (trashCount === 0) return;
    pendingDelete = { kind: 'empty-trash', count: trashCount };
    await tick();
    deleteNoteDialogEl?.showModal();
  }

  async function requestBatchSoftDelete(ids: string[]): Promise<void> {
    if (ids.length === 0) return;
    pendingDelete = { kind: 'batch-soft', noteIds: ids };
    await tick();
    deleteNoteDialogEl?.showModal();
  }

  async function requestBatchPurge(ids: string[]): Promise<void> {
    if (ids.length === 0) return;
    pendingDelete = { kind: 'batch-purge', noteIds: ids };
    await tick();
    deleteNoteDialogEl?.showModal();
  }

  function isPointerOutsideDeleteDialog(e: PointerEvent): boolean {
    if (!deleteNoteDialogEl) return false;
    const r = deleteNoteDialogEl.getBoundingClientRect();
    return e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom;
  }

  function handleDeleteNoteDialogClose(): void {
    if (!deleteNoteDialogEl) return;
    const choice = deleteNoteDialogEl.returnValue;
    deleteNoteDialogEl.returnValue = '';
    const action = pendingDelete;
    pendingDelete = null;
    if (choice !== 'confirm' || !action) return;

    if (action.kind === 'soft') {
      void executeSoftDelete(action.noteId);
    } else if (action.kind === 'purge') {
      void executePurge(action.noteId);
    } else if (action.kind === 'batch-soft') {
      void executeBatchSoftDelete(action.noteIds);
    } else if (action.kind === 'batch-purge') {
      void executeBatchPurge(action.noteIds);
    } else if (action.kind === 'empty-trash') {
      void executeEmptyTrash();
    }
  }

  async function executeSoftDelete(noteId: string): Promise<void> {
    await flushNoteSave(noteId);
    await memoApi.softDeleteNote(noteId);
    if (activeNoteId === noteId) {
      mobileStage = 'list';
    }
    await refreshAll(false);
    showToast('已移至「最近删除」', '撤销', () => {
      void memoApi.restoreNote(noteId).then(async (restored) => {
        activeNoteId = restored.id;
        await refreshAll(true);
      });
    });
  }

  async function handleRestore(noteId: string): Promise<void> {
    await memoApi.restoreNote(noteId);
    await refreshAll(false);
    showToast('已恢复备忘录');
  }

  async function executePurge(noteId: string): Promise<void> {
    await memoApi.purgeNote(noteId);
    mobileStage = 'list';
    await refreshAll(false);
    showToast('已彻底删除');
  }

  async function executeEmptyTrash(): Promise<void> {
    await memoApi.emptyTrash();
    noteListRef?.exitBatchMode();
    await refreshAll(false);
    showToast('已清空最近删除');
  }

  async function executeBatchSoftDelete(ids: string[]): Promise<void> {
    const hasDraft = Boolean(draftNote && ids.includes(draftNote.id));
    if (hasDraft) {
      if (draftSaveTimer) {
        clearTimeout(draftSaveTimer);
        draftSaveTimer = null;
      }
      draftNote = null;
    }

    const persistedIds = ids.filter((id) => !id.startsWith('draft_'));
    for (const id of persistedIds) {
      await flushNoteSave(id);
    }

    const deletedCount =
      persistedIds.length > 0 ? await memoApi.batchSoftDeleteNotes(persistedIds) : 0;
    const totalRemoved = deletedCount + (hasDraft ? 1 : 0);

    if (activeNoteId && ids.includes(activeNoteId)) {
      mobileStage = 'list';
    }
    noteListRef?.exitBatchMode();
    await refreshAll(false);

    if (persistedIds.length > 0 && deletedCount > 0) {
      showToast(`已将 ${totalRemoved} 条备忘录移至「最近删除」`, '撤销', () => {
        void memoApi.batchRestoreNotes(persistedIds).then(async () => {
          await refreshAll(true);
          showToast(`已恢复 ${persistedIds.length} 条备忘录`);
        });
      });
    } else if (totalRemoved > 0) {
      showToast('已移除草稿');
    }
  }

  async function handleBatchRestore(ids: string[]): Promise<void> {
    if (ids.length === 0) return;
    const restoredCount = await memoApi.batchRestoreNotes(ids);
    noteListRef?.exitBatchMode();
    await refreshAll(false);
    showToast(`已恢复 ${restoredCount} 条备忘录`);
  }

  async function executeBatchPurge(ids: string[]): Promise<void> {
    if (ids.length === 0) return;
    const purgedCount = await memoApi.batchPurgeNotes(ids);
    if (activeNoteId && ids.includes(activeNoteId)) {
      mobileStage = 'list';
    }
    noteListRef?.exitBatchMode();
    await refreshAll(false);
    showToast(`已彻底删除 ${purgedCount} 条备忘录`);
  }

  async function handleBatchSetPin(ids: string[], pinned: boolean): Promise<void> {
    if (ids.length === 0) return;
    let updatedCount = 0;

    if (draftNote && ids.includes(draftNote.id) && draftNote.is_pinned !== pinned) {
      draftNote = { ...draftNote, is_pinned: pinned };
      updatedCount += 1;
    }

    const noteMap = new Map(allNotes.map((n) => [n.id, n]));
    const toToggle = ids.filter((id) => {
      if (id.startsWith('draft_')) return false;
      const target = noteMap.get(id);
      return target && target.deleted_at === null && target.is_pinned !== pinned;
    });

    for (const id of toToggle) {
      await flushNoteSave(id);
      await memoApi.togglePinNote(id);
      updatedCount += 1;
    }

    noteListRef?.exitBatchMode();
    await refreshAll(true);
    if (updatedCount > 0) {
      showToast(pinned ? `已置顶 ${updatedCount} 条备忘录` : `已取消置顶 ${updatedCount} 条备忘录`);
    }
  }

  async function handleCreateFolder(
    name: string,
    color: string | null,
    switchToCreated = true
  ): Promise<void> {
    try {
      const created = await memoApi.createFolder(name, color);
      if (switchToCreated) {
        activeNav = created.id;
      }
      mobileSidebarOpen = false;
      await refreshAll(!switchToCreated);
      showToast(`已创建文件夹「${created.name}」`);
    } catch (err) {
      showToast(err instanceof Error ? err.message : String(err || '创建文件夹失败'));
    }
  }

  async function handleUpdateFolderColor(id: string, color: string | null): Promise<void> {
    try {
      await memoApi.updateFolderColor(id, color);
      await refreshAll(true);
    } catch (err) {
      showToast(err instanceof Error ? err.message : String(err || '更新文件夹颜色失败'));
    }
  }

  async function handleRenameFolder(id: string, name: string): Promise<void> {
    try {
      const updated = await memoApi.renameFolder(id, name);
      await refreshAll(true);
      showToast(`已重命名为「${updated.name}」`);
    } catch (err) {
      showToast(err instanceof Error ? err.message : String(err || '重命名文件夹失败'));
    }
  }

  async function handleDeleteFolder(id: string): Promise<void> {
    await memoApi.deleteFolder(id);
    if (activeNav === id) activeNav = 'all';
    await refreshAll(true);
    showToast('已删除文件夹（备忘录已保留）');
  }

  async function handleExportBackup(): Promise<void> {
    try {
      await flushAllPendingSaves();
      const bundle = await memoApi.exportBackupJson();
      const savedPath = await downloadBackupBundle(bundle);
      showToast(
        `已导出 ${bundle.notes.length} 条备忘录与 ${bundle.folders.length} 个文件夹至 ${savedPath}`,
        '',
        null,
        5200
      );
    } catch {
      showToast('导出备份失败，请重试');
    }
  }

  async function handleImportBackupFile(file: File): Promise<void> {
    try {
      await flushAllPendingSaves();
      const bundle = await parseBackupFile(file);
      const summary = await memoApi.importBackupJson(bundle);
      await refreshAll(true);
      showToast(
        `已导入 ${summary.notes_imported} 条备忘录、${summary.folders_imported} 个文件夹`
      );
    } catch {
      showToast('导入失败：请选择有效的 oneMemo JSON 备份文件');
    }
  }

  function cycleTheme(origin?: { x: number; y: number }): void {
    const order: ThemePreference[] = ['system', 'light', 'dark'];
    const next = order[(order.indexOf(theme) + 1) % order.length];
    const prevEffective = resolveEffectiveTheme(theme);
    const nextEffective = resolveEffectiveTheme(next);

    type ViewTransitionLike = { ready: Promise<void>; finished: Promise<void> };
    type DocWithViewTransition = Document & {
      startViewTransition?: (updateCallback: () => void | Promise<void>) => ViewTransitionLike;
    };

    const startVT = (document as DocWithViewTransition).startViewTransition;
    const reduceMotion = window.matchMedia?.('(prefers-reduced-motion: reduce)').matches;

    if (prevEffective === nextEffective || reduceMotion || typeof startVT !== 'function') {
      theme = next;
      applyThemePreference(next);
      return;
    }

    const x = origin?.x ?? window.innerWidth / 2;
    const y = origin?.y ?? window.innerHeight / 2;
    const endRadius = Math.hypot(
      Math.max(x, window.innerWidth - x),
      Math.max(y, window.innerHeight - y)
    );

    const transition = startVT.call(document, async () => {
      theme = next;
      applyThemePreference(next);
      await tick();
    });

    transition.ready
      .then(() => {
        document.documentElement.animate(
          {
            clipPath: [
              `circle(0px at ${x}px ${y}px)`,
              `circle(${endRadius}px at ${x}px ${y}px)`,
            ],
          },
          {
            duration: 460,
            easing: 'cubic-bezier(0.22, 1, 0.36, 1)',
            pseudoElement: '::view-transition-new(root)',
          }
        );
      })
      .catch(() => {
        // Ignore if superseded by a rapid subsequent toggle
      });
  }

  function handleToggleSidebar(): void {
    if (canShowInlineSidebar) {
      sidebarDesktopOpen = !sidebarDesktopOpen;
      mobileSidebarOpen = false;
    } else {
      mobileSidebarOpen = !mobileSidebarOpen;
    }
  }

  function leaveMobileEditor(): void {
    cancelMobileCreateReveal();
    mobileEditorEntry = 'none';
    if (document.activeElement instanceof HTMLElement) {
      document.activeElement.blur();
    }
    if (draftNote && isNoteContentEmpty(draftNote.content)) {
      discardEmptyDraft(true);
    } else if (
      activeNote &&
      activeNote.deleted_at === null &&
      isNoteContentEmpty(activeNote.content)
    ) {
      void autoSoftDeleteEmptyNote(activeNote.id);
    } else if (activeNoteId) {
      void flushNoteSave(activeNoteId);
    }
    mobileStage = 'list';
  }

  // Android 边缘滑动 / 返回键与移动端返回手势统一调度，返回 true 表示已消费不退出应用
  function handleBackNavigation(): boolean {
    const openDialogs = document.querySelectorAll<HTMLDialogElement>('dialog[open]');
    const topDialog = openDialogs.item(openDialogs.length - 1);
    if (topDialog) {
      topDialog.close();
      lastRootBackAt = 0;
      return true;
    }

    if (noteEditorRef?.dismissOverlays()) {
      lastRootBackAt = 0;
      return true;
    }

    if (noteListRef?.dismissOverlays()) {
      lastRootBackAt = 0;
      return true;
    }

    if (sidebarRef?.dismissOverlays()) {
      lastRootBackAt = 0;
      return true;
    }

    if (mobileSidebarOpen) {
      mobileSidebarOpen = false;
      lastRootBackAt = 0;
      return true;
    }

    const isMobileViewport = viewportWidth < MOBILE_BREAKPOINT;
    if (isMobileViewport && mobileStage === 'editor') {
      leaveMobileEditor();
      lastRootBackAt = 0;
      return true;
    }

    if (noteListRef?.closeSearchIfOpen()) {
      lastRootBackAt = 0;
      return true;
    }

    if (isMobileViewport && activeNav !== 'all') {
      handleSelectNav('all');
      lastRootBackAt = 0;
      return true;
    }

    // 根列表页二次返回确认保护，避免边缘误触直接退出应用
    const now = Date.now();
    if (now - lastRootBackAt < ROOT_BACK_EXIT_WINDOW_MS) {
      lastRootBackAt = 0;
      void flushAllPendingSaves();
      return false;
    }

    lastRootBackAt = now;
    showToast('再返回一次退出应用');
    return true;
  }

  let syncRefreshing = false;
  let syncRefreshQueued = false;

  // 收到远端云同步变更时无感刷新列表与当前打开的备忘录（原子化单帧提交，不覆盖本地乐观态）
  async function refreshAfterSync(): Promise<void> {
    if (syncRefreshing) {
      syncRefreshQueued = true;
      return;
    }
    syncRefreshing = true;
    try {
      const navSnapshot = activeNav;
      const searchSnapshot = searchQuery;
      const initialQuery =
        navSnapshot === 'trash'
          ? { trashed: true, search: searchSnapshot || undefined }
          : navSnapshot === 'pinned'
            ? { trashed: false, pinned_only: true, search: searchSnapshot || undefined }
            : navSnapshot === 'all' || navSnapshot === 'uncategorized'
              ? { trashed: false, search: searchSnapshot || undefined }
              : { trashed: false, folder_id: navSnapshot, search: searchSnapshot || undefined };

      const [nextFolders, activeList, trashedList, queriedVisible] = await Promise.all([
        memoApi.listFolders(),
        memoApi.listNotes({ trashed: false }),
        memoApi.listNotes({ trashed: true }),
        memoApi.listNotes(initialQuery),
      ]);

      const mergePending = (list: Note[]) =>
        list.map((n) => {
          const pending = pendingSaves.get(n.id);
          return pending ? { ...n, content: pending.content } : n;
        });

      let nextNav = activeNav;
      let nextVisibleRaw =
        navSnapshot === 'uncategorized'
          ? queriedVisible.filter((n) => n.folder_id === null)
          : queriedVisible;

      // 若当前选中的文件夹已在其他端删除，平滑回退到全部备忘录
      if (
        nextNav !== 'all' &&
        nextNav !== 'uncategorized' &&
        nextNav !== 'pinned' &&
        nextNav !== 'trash' &&
        !nextFolders.some((f) => f.id === nextNav)
      ) {
        nextNav = 'all';
        nextVisibleRaw = searchQuery
          ? await memoApi.listNotes({ trashed: false, search: searchQuery })
          : activeList;
      } else if (nextNav !== navSnapshot || searchQuery !== searchSnapshot) {
        const latestQuery =
          nextNav === 'trash'
            ? { trashed: true, search: searchQuery || undefined }
            : nextNav === 'pinned'
              ? { trashed: false, pinned_only: true, search: searchQuery || undefined }
              : nextNav === 'all' || nextNav === 'uncategorized'
                ? { trashed: false, search: searchQuery || undefined }
                : { trashed: false, folder_id: nextNav, search: searchQuery || undefined };
        const latestFetched = await memoApi.listNotes(latestQuery);
        nextVisibleRaw =
          nextNav === 'uncategorized'
            ? latestFetched.filter((n) => n.folder_id === null)
            : latestFetched;
      }

      const mergedAll = [...mergePending(activeList), ...mergePending(trashedList)];
      const mergedVisible = mergePending(nextVisibleRaw);

      // 所有状态在同一微任务内原子更新，避免列表与编辑区出现两帧异步闪烁
      folders = nextFolders;
      allNotes = mergedAll;
      if (activeNav !== nextNav) {
        activeNav = nextNav;
      }
      visibleNotes = mergedVisible;

      if (activeNoteId && (!draftNote || draftNote.id !== activeNoteId)) {
        const updatedActive =
          mergedVisible.find((n) => n.id === activeNoteId) ??
          mergedAll.find((n) => n.id === activeNoteId) ??
          null;
        if (updatedActive) {
          if (!pendingSaves.has(updatedActive.id) && !inflightSaves.has(updatedActive.id)) {
            noteEditorRef?.syncExternalContent(updatedActive.id, updatedActive.content);
          }
        } else {
          activeNoteId = mergedVisible[0]?.id ?? null;
        }
      }
    } finally {
      syncRefreshing = false;
      if (syncRefreshQueued) {
        syncRefreshQueued = false;
        void refreshAfterSync();
      }
    }
  }

  onMount(() => {
    applyThemePreference(theme);
    viewportWidth = window.innerWidth;

    void (async () => {
      try {
        const persisted = await memoApi.getUiState();
        if (persisted) {
          const restored = sanitizeUiState(persisted, buildCurrentUiState());
          sidebarDesktopOpen = restored.sidebar_open;
          sidebarWidth = restored.sidebar_width;
          listWidth = restored.list_width;
          pinnedGroupOpen = restored.pinned_open;
          activeNav = restored.active_nav;
          activeNoteId = restored.active_note_id;
          theme = restored.theme;
          applyThemePreference(theme);
          writeUiStateToLocalStorage(restored);
          lastSavedUiStateJson = JSON.stringify(restored);
          lastSavedTheme = restored.theme;
        }
      } catch {
        // ignore initial UI state read errors and fall back to localStorage values
      }
      await refreshAll(true);
      uiStateHydrated = true;
      // 若启动校验修正了失效的文件夹/备忘录或首次从旧版迁移，立即落盘最新有效状态
      flushUiStateNow();
    })();
    void memoApi
      .getSyncStatus()
      .then((status) => {
        syncStatus = status;
      })
      .catch(() => {
        // ignore initial sync status read errors
      });

    const hostWindow = window as Window & { __onememoHandleBack?: () => boolean };
    hostWindow.__onememoHandleBack = handleBackNavigation;

    let unlistenSyncUpdated: UnlistenFn | null = null;
    let unlistenSyncStatus: UnlistenFn | null = null;
    let disposed = false;

    if (memoApi.isNative()) {
      void listen<SyncUpdatedPayload>('sync-updated', (event) => {
        if (disposed) return;
        const payload = event.payload;
        void refreshAfterSync();
        if (payload.conflicts > 0) {
          showToast(
            `检测到离线冲突，已自动保留 ${payload.conflicts} 份冲突副本`,
            '',
            null,
            5200
          );
        }
      }).then((fn) => {
        if (disposed) fn();
        else unlistenSyncUpdated = fn;
      });

      void listen<SyncStatus>('sync-status-changed', (event) => {
        if (disposed) return;
        syncStatus = event.payload;
      }).then((fn) => {
        if (disposed) fn();
        else unlistenSyncStatus = fn;
      });
    }

    const onOnline = () => {
      if (syncStatus.configured) {
        void memoApi.syncNow().catch(() => {
          // status updated via sync-status-changed event
        });
      }
    };

    const stopStorageSync = listenThemeStorageSync((nextPref) => {
      theme = nextPref;
    });

    const onWindowResize = () => {
      viewportWidth = window.innerWidth;
      if (viewportWidth >= MOBILE_BREAKPOINT && mobileCreateReveal) {
        cancelMobileCreateReveal();
      }
      if (viewportWidth >= SIDEBAR_INLINE_MIN_WIDTH && mobileSidebarOpen) {
        mobileSidebarOpen = false;
      }
    };

    // 点击编辑区外任意位置时，自动移除空草稿或软删除已清空内容的备忘录（使用 click 避免 pointerdown 阶段列表位移导致误点）
    const onWindowClick = (e: MouseEvent) => {
      if (skipNextWindowClickEmptyCheck) {
        skipNextWindowClickEmptyCheck = false;
        return;
      }
      const target = e.target as HTMLElement | null;
      if (!target) return;
      if (editorWrapEl?.contains(target)) return;
      if (target.closest('[data-keep-draft], dialog')) return;
      void cleanupEmptyActiveNote(true);
    };

    // 非系统全面屏手势环境（如 iOS WKWebView / 3键导航）下的左边缘右滑返回列表手势
    let edgeSwipeStartX: number | null = null;
    let edgeSwipeStartY = 0;
    const onTouchStart = (e: TouchEvent) => {
      if (viewportWidth >= MOBILE_BREAKPOINT || mobileStage !== 'editor' || e.touches.length !== 1) {
        edgeSwipeStartX = null;
        return;
      }
      const touch = e.touches[0];
      if (touch.clientX <= 28) {
        edgeSwipeStartX = touch.clientX;
        edgeSwipeStartY = touch.clientY;
      } else {
        edgeSwipeStartX = null;
      }
    };
    const onTouchEnd = (e: TouchEvent) => {
      if (edgeSwipeStartX === null || e.changedTouches.length !== 1) return;
      const touch = e.changedTouches[0];
      const dx = touch.clientX - edgeSwipeStartX;
      const dy = Math.abs(touch.clientY - edgeSwipeStartY);
      edgeSwipeStartX = null;
      if (dx > 64 && dx > dy * 1.6) {
        handleBackNavigation();
      }
    };

    // iOS / Android WKWebView 软键盘弹起视口补偿，避免底部快捷格式栏被遮挡
    const vv = window.visualViewport;
    const syncKeyboardOffset = () => {
      if (!vv) return;
      const offset = Math.max(0, Math.round(window.innerHeight - vv.height - vv.offsetTop));
      document.documentElement.style.setProperty('--kb-offset', `${offset}px`);
    };
    if (vv) {
      vv.addEventListener('resize', syncKeyboardOffset);
      vv.addEventListener('scroll', syncKeyboardOffset);
    }

    const isMac = isMacPlatform();
    const onKeyDown = (e: KeyboardEvent) => {
      const mod = isMac
        ? e.metaKey && !e.ctrlKey && !e.altKey
        : e.ctrlKey && !e.metaKey && !e.altKey;
      if (mod && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        cmdPaletteRef?.open();
      } else if (mod && !e.shiftKey && e.key.toLowerCase() === 'n') {
        e.preventDefault();
        void handleCreateNote();
      } else if (mod && e.key.toLowerCase() === 'f') {
        e.preventDefault();
        if (activeNote) {
          mobileStage = 'editor';
          noteEditorRef?.openFind();
        } else {
          noteListRef?.focusSearch();
        }
      } else if (mod && e.key.toLowerCase() === 'p') {
        e.preventDefault();
        if (activeNote && !activeNote.deleted_at) {
          void handleTogglePin(activeNote.id);
        }
      }
    };

    const onBeforeUnload = () => {
      flushUiStateNow();
      void flushAllPendingSaves();
    };
    const onVisibilityChange = () => {
      if (document.visibilityState === 'hidden') {
        flushUiStateNow();
        void flushAllPendingSaves();
      }
    };
    // 全局禁用 WebView / 浏览器默认系统右键菜单，仅保留应用自定义右键菜单
    const onContextMenu = (e: MouseEvent) => {
      e.preventDefault();
    };

    window.addEventListener('resize', onWindowResize);
    window.addEventListener('click', onWindowClick);
    window.addEventListener('keydown', onKeyDown);
    window.addEventListener('beforeunload', onBeforeUnload);
    window.addEventListener('touchstart', onTouchStart, { passive: true });
    window.addEventListener('touchend', onTouchEnd, { passive: true });
    window.addEventListener('contextmenu', onContextMenu);
    window.addEventListener('online', onOnline);
    document.addEventListener('visibilitychange', onVisibilityChange);
    return () => {
      disposed = true;
      unlistenSyncUpdated?.();
      unlistenSyncStatus?.();
      if (hostWindow.__onememoHandleBack === handleBackNavigation) {
        delete hostWindow.__onememoHandleBack;
      }
      stopStorageSync();
      window.removeEventListener('resize', onWindowResize);
      window.removeEventListener('click', onWindowClick);
      window.removeEventListener('keydown', onKeyDown);
      window.removeEventListener('beforeunload', onBeforeUnload);
      window.removeEventListener('touchstart', onTouchStart);
      window.removeEventListener('touchend', onTouchEnd);
      window.removeEventListener('contextmenu', onContextMenu);
      window.removeEventListener('online', onOnline);
      document.removeEventListener('visibilitychange', onVisibilityChange);
      if (vv) {
        vv.removeEventListener('resize', syncKeyboardOffset);
        vv.removeEventListener('scroll', syncKeyboardOffset);
      }
      flushUiStateNow();
      void flushAllPendingSaves();
    };
  });
</script>

<div
  bind:this={shellEl}
  class="safe-area-shell h-full w-full flex overflow-hidden relative"
  style="
    height: 100dvh;
    --sidebar-w: {clampedPaneWidths.sidebar}px;
    --list-w: {clampedPaneWidths.list}px;
    --editor-min-w: {MIN_EDITOR_WIDTH}px;
    padding: env(safe-area-inset-top, 0px) env(safe-area-inset-right, 0px) env(safe-area-inset-bottom, 0px) env(safe-area-inset-left, 0px);
    background: var(--m-bg);
    color: var(--m-fg);
  "
>
  <Sidebar
    bind:this={sidebarRef}
    {folders}
    {activeNav}
    {allCount}
    {trashCount}
    {folderCounts}
    {theme}
    {syncStatus}
    canInline={canShowInlineSidebar}
    inlineOpen={sidebarDesktopOpen}
    drawerOpen={mobileSidebarOpen}
    resizing={resizingPane === 'sidebar' || !uiStateHydrated}
    onSelectNav={handleSelectNav}
    onCreateFolder={(name, color) => void handleCreateFolder(name, color)}
    onRenameFolder={(id, name) => void handleRenameFolder(id, name)}
    onUpdateFolderColor={(id, color) => void handleUpdateFolderColor(id, color)}
    onDeleteFolder={(id) => void handleDeleteFolder(id)}
    onExportBackup={() => void handleExportBackup()}
    onImportBackupFile={(file) => void handleImportBackupFile(file)}
    onOpenSyncDialog={() => {
      mobileSidebarOpen = false;
      syncDialogRef?.open();
    }}
    onOpenAbout={() => {
      mobileSidebarOpen = false;
      aboutDialogRef?.open();
    }}
    onCycleTheme={cycleTheme}
    onCloseMobile={() => (mobileSidebarOpen = false)}
  />

  {#if sidebarInlineVisible}
    <!-- Resizer: Sidebar <-> NoteList (Desktop) -->
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <div
      role="separator"
      tabindex="0"
      aria-orientation="vertical"
      aria-label="调整侧边栏宽度"
      aria-valuemin={MIN_SIDEBAR_WIDTH}
      aria-valuemax={clampedPaneWidths.maxSidebar}
      aria-valuenow={clampedPaneWidths.sidebar}
      class="pane-resizer"
      class:resizing={resizingPane === 'sidebar'}
      onpointerdown={(e) => startPaneResize('sidebar', e)}
      onpointermove={(e) => movePaneResize('sidebar', e)}
      onpointerup={endPaneResize}
      onpointercancel={endPaneResize}
      ondblclick={() => {
        sidebarWidth = DEFAULT_SIDEBAR_WIDTH;
        flushUiStateNow();
      }}
      onkeydown={(e) => handleResizerKeyDown('sidebar', e)}
    ></div>
  {/if}

  <div
    class="{mobileStage === 'list'
      ? 'flex mobile-stage-list'
      : mobileCreateReveal
        ? 'flex pointer-events-none min-[560px]:pointer-events-auto'
        : 'hidden min-[560px]:flex'} h-full w-full min-[560px]:w-auto shrink-0"
  >
    <NoteList
      bind:this={noteListRef}
      notes={displayedNotes}
      {folders}
      {activeNav}
      isMobile={viewportWidth < MOBILE_BREAKPOINT}
      {trashCount}
      {theme}
      {syncStatus}
      {activeNoteId}
      {searchQuery}
      {appliedSearchQuery}
      pinnedOpen={pinnedGroupOpen}
      onTogglePinnedOpen={() => {
        pinnedGroupOpen = !pinnedGroupOpen;
      }}
      onSelectNav={handleSelectNav}
      onSearchChange={handleSearchChange}
      onSelectNote={(id) => {
        markSkipWindowClickEmptyCheck();
        const prevNote = activeNote;
        if (draftNote && draftNote.id !== id) {
          if (isNoteContentEmpty(draftNote.content)) {
            discardEmptyDraft(false);
          } else {
            void materializeDraftNow();
          }
        } else if (prevNote && prevNote.id !== id) {
          if (prevNote.deleted_at === null && isNoteContentEmpty(prevNote.content)) {
            void autoSoftDeleteEmptyNote(prevNote.id);
          } else {
            void flushNoteSave(prevNote.id);
          }
        }
        activeNoteId = id;
        mobileEditorEntry = 'slide';
        mobileStage = 'editor';
      }}
      onCreateNote={(origin) => void handleCreateNote(origin)}
      onTogglePin={(id) => void handleTogglePin(id)}
      onSoftDelete={(id) => void requestSoftDelete(id)}
      onRestore={(id) => void handleRestore(id)}
      onPurge={(id) => void requestPurge(id)}
      onBatchSetPin={(ids, pinned) => void handleBatchSetPin(ids, pinned)}
      onBatchSoftDelete={(ids) => void requestBatchSoftDelete(ids)}
      onBatchRestore={(ids) => void handleBatchRestore(ids)}
      onBatchPurge={(ids) => void requestBatchPurge(ids)}
      onEmptyTrash={() => void requestEmptyTrash()}
      onToggleSidebar={handleToggleSidebar}
      onExportBackup={() => void handleExportBackup()}
      onImportBackupFile={(file) => void handleImportBackupFile(file)}
      onCycleTheme={cycleTheme}
      onOpenSyncDialog={() => syncDialogRef?.open()}
      onOpenFolderManager={() => mobileFolderMgrRef?.open()}
      onOpenAbout={() => aboutDialogRef?.open()}
    />
  </div>

  <!-- Resizer: NoteList <-> NoteEditor (Desktop) -->
  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <div
    role="separator"
    tabindex="0"
    aria-orientation="vertical"
    aria-label="调整备忘录列表宽度"
    aria-valuemin={MIN_LIST_WIDTH}
    aria-valuemax={clampedPaneWidths.maxList}
    aria-valuenow={clampedPaneWidths.list}
    class="hidden min-[560px]:block pane-resizer"
    class:resizing={resizingPane === 'list'}
    onpointerdown={(e) => startPaneResize('list', e)}
    onpointermove={(e) => movePaneResize('list', e)}
    onpointerup={endPaneResize}
    onpointercancel={endPaneResize}
    ondblclick={() => {
      listWidth = DEFAULT_LIST_WIDTH;
      flushUiStateNow();
    }}
    onkeydown={(e) => handleResizerKeyDown('list', e)}
  ></div>

  <div
    bind:this={editorWrapEl}
    class="{mobileCreateReveal
      ? 'flex mobile-create-radial-overlay'
      : mobileStage === 'editor'
        ? mobileEditorEntry === 'slide'
          ? 'flex mobile-stage-editor'
          : 'flex'
        : 'hidden min-[560px]:flex'} flex-1 min-w-0 pane-editor h-full"
    style={mobileCreateReveal
      ? `--reveal-x: ${mobileCreateReveal.x}px; --reveal-y: ${mobileCreateReveal.y}px; --reveal-start-r: ${mobileCreateReveal.startR}px; --reveal-end-r: ${mobileCreateReveal.endR}px;`
      : undefined}
    onanimationend={(e) => {
      if (e.target === e.currentTarget && e.animationName === 'mobile-create-radial-reveal') {
        finishMobileCreateReveal();
      } else if (e.target === e.currentTarget && e.animationName === 'mobile-enter-editor') {
        mobileEditorEntry = 'none';
      }
    }}
  >
    <NoteEditor
      bind:this={noteEditorRef}
      note={activeNote}
      {folders}
      isTrashView={activeNav === 'trash'}
      hasSearchQuery={Boolean(searchQuery.trim())}
      onChangeContent={handleChangeContent}
      onEnsureNotePersisted={() => materializeDraftNow(true)}
      onMoveFolder={(id, fId) => void handleMoveFolder(id, fId)}
      onTogglePin={(id) => void handleTogglePin(id)}
      onSoftDelete={(id) => void requestSoftDelete(id)}
      onRestore={(id) => void handleRestore(id)}
      onPurge={(id) => void requestPurge(id)}
      onCreateNote={() => void handleCreateNote()}
      onBackMobile={leaveMobileEditor}
      onNotify={(msg) => showToast(msg, '', null, msg.includes('至 ') ? 5200 : 3400)}
    />
  </div>

  <!-- Undo / Feedback Toast -->
  {#if toastMsg}
    <div
      role="status"
      aria-live="polite"
      data-keep-draft="true"
      class="fixed bottom-[5.5rem] min-[560px]:bottom-4 left-1/2 -translate-x-1/2 z-50 px-4 py-2.5 rounded-xl border text-sm flex items-center gap-3 shadow-lg max-w-[min(640px,92vw)]"
      style="background: var(--m-card); border-color: var(--m-border); color: var(--m-fg);"
    >
      <span class="break-all leading-snug">{toastMsg}</span>
      {#if toastActionLabel && toastActionFn}
        <button
          type="button"
          class="font-medium shrink-0"
          style="color: var(--m-accent);"
          onclick={() => {
            toastActionFn?.();
            toastMsg = '';
          }}
        >
          {toastActionLabel}
        </button>
      {/if}
    </div>
  {/if}

  <!-- Native Delete Note Confirmation <dialog> (Modern Web Guidance) -->
  <dialog
    bind:this={deleteNoteDialogEl}
    closedby="any"
    aria-labelledby="delete-note-dialog-title"
    class="m-auto w-[min(360px,calc(100vw-32px))] rounded-2xl shadow-2xl"
    onclose={handleDeleteNoteDialogClose}
    onpointerdown={(e) => {
      if (!('closedBy' in HTMLDialogElement.prototype)) {
        deleteDialogPressedOutside = isPointerOutsideDeleteDialog(e);
      }
    }}
    onpointerup={(e) => {
      if (
        !('closedBy' in HTMLDialogElement.prototype) &&
        deleteDialogPressedOutside &&
        isPointerOutsideDeleteDialog(e)
      ) {
        deleteNoteDialogEl?.close();
      }
      deleteDialogPressedOutside = false;
    }}
  >
    {#if pendingDelete}
      <div
        class="rounded-2xl border p-5"
        style="background: var(--m-card); border-color: var(--m-border); color: var(--m-fg);"
      >
        <h1 id="delete-note-dialog-title" class="text-base font-semibold mb-2">
          {#if pendingDelete.kind === 'soft'}
            删除备忘录「{pendingDelete.title}」？
          {:else if pendingDelete.kind === 'purge'}
            彻底删除备忘录「{pendingDelete.title}」？
          {:else if pendingDelete.kind === 'batch-soft'}
            删除选中的 {pendingDelete.noteIds.length} 条备忘录？
          {:else if pendingDelete.kind === 'batch-purge'}
            彻底删除选中的 {pendingDelete.noteIds.length} 条备忘录？
          {:else}
            清空「最近删除」？
          {/if}
        </h1>
        <p class="text-sm leading-relaxed mb-5" style="color: var(--m-muted);">
          {#if pendingDelete.kind === 'soft' || pendingDelete.kind === 'batch-soft'}
            删除后将移至「最近删除」，30 天内仍可随时恢复。
          {:else if pendingDelete.kind === 'purge' || pendingDelete.kind === 'batch-purge'}
            此操作不可撤销，所选备忘录及其本地图片附件将被永久删除。
          {:else}
            将永久删除废纸篓中的 <strong style="color: var(--m-fg);">{pendingDelete.count}</strong> 条备忘录，此操作不可撤销。
          {/if}
        </p>
        <form method="dialog" class="flex items-center justify-end gap-2">
          <!-- svelte-ignore a11y_autofocus -->
          <button
            type="submit"
            value="cancel"
            autofocus
            class="px-4 py-2.5 min-[560px]:px-3.5 min-[560px]:py-1.5 rounded-xl min-[560px]:rounded-lg border text-sm font-medium transition-opacity hover:opacity-85"
            style="background: var(--m-hover); border-color: var(--m-border); color: var(--m-fg);"
          >
            取消
          </button>
          <button
            type="submit"
            value="confirm"
            class="px-4 py-2.5 min-[560px]:px-3.5 min-[560px]:py-1.5 rounded-xl min-[560px]:rounded-lg text-sm font-medium transition-opacity hover:opacity-90"
            style="background: var(--m-danger); color: #ffffff;"
          >
            {pendingDelete.kind === 'soft' || pendingDelete.kind === 'batch-soft'
              ? '删除'
              : pendingDelete.kind === 'purge' || pendingDelete.kind === 'batch-purge'
                ? '彻底删除'
                : '确认清空'}
          </button>
        </form>
      </div>
    {/if}
  </dialog>

  <CommandPalette
    bind:this={cmdPaletteRef}
    notes={allNotes}
    {folders}
    onSelectNote={(id) => {
      markSkipWindowClickEmptyCheck();
      const prevNote = activeNote;
      let deletingPrev = false;
      if (draftNote && draftNote.id !== id) {
        if (isNoteContentEmpty(draftNote.content)) {
          discardEmptyDraft(false);
        } else {
          void materializeDraftNow();
        }
      } else if (prevNote && prevNote.id !== id) {
        if (prevNote.deleted_at === null && isNoteContentEmpty(prevNote.content)) {
          deletingPrev = true;
        } else {
          void flushNoteSave(prevNote.id);
        }
      }
      activeNav = 'all';
      activeNoteId = id;
      mobileStage = 'editor';
      if (deletingPrev && prevNote) {
        void (async () => {
          await autoSoftDeleteEmptyNote(prevNote.id, { skipRefresh: true });
          await refreshAll(true);
        })();
      } else {
        void refreshVisible(true);
      }
    }}
  />

  <SyncDialog
    bind:this={syncDialogRef}
    status={syncStatus}
    onStatusChange={(next) => (syncStatus = next)}
    onSyncedRefresh={refreshAfterSync}
    onNotify={(msg) => showToast(msg)}
  />

  <MobileFolderManagerDialog
    bind:this={mobileFolderMgrRef}
    {folders}
    {folderCounts}
    onCreateFolder={(name, color) => void handleCreateFolder(name, color, false)}
    onRenameFolder={(id, name) => void handleRenameFolder(id, name)}
    onUpdateFolderColor={(id, color) => void handleUpdateFolderColor(id, color)}
    onDeleteFolder={(id) => void handleDeleteFolder(id)}
  />

  <AboutDialog
    bind:this={aboutDialogRef}
    noteCount={allCount}
    folderCount={folders.length}
  />
</div>
