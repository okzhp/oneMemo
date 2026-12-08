<script lang="ts">
  import { onMount } from 'svelte';
  import { memoApi } from './lib/api';
  import CommandPalette from './lib/components/CommandPalette.svelte';
  import NoteEditor from './lib/components/NoteEditor.svelte';
  import NoteList from './lib/components/NoteList.svelte';
  import Sidebar from './lib/components/Sidebar.svelte';
  import { downloadBackupBundle, downloadNoteAsMarkdown, parseBackupFile } from './lib/export';
  import { applyThemePreference, getSavedTheme, listenThemeStorageSync } from './lib/theme';
  import type { Folder, NavView, Note, ThemePreference } from './lib/types';

  let folders = $state<Folder[]>([]);
  let allNotes = $state<Note[]>([]);
  let visibleNotes = $state<Note[]>([]);
  let activeNav = $state<NavView>('all');
  let activeNoteId = $state<string | null>(null);
  let searchQuery = $state('');
  let saveState = $state<'saved' | 'saving'>('saved');

  let sidebarDesktopOpen = $state(true);
  let mobileSidebarOpen = $state(false);
  let mobileStage = $state<'list' | 'editor'>('list');
  let theme = $state<ThemePreference>(getSavedTheme());

  let toastMsg = $state('');
  let toastActionLabel = $state('');
  let toastActionFn = $state<(() => void) | null>(null);
  let toastTimer: ReturnType<typeof setTimeout> | null = null;
  let searchTimer: ReturnType<typeof setTimeout> | null = null;

  // 按 noteId 维护防抖保存队列，防止快速切换笔记/刷新/关闭窗口时丢失最近编辑
  const pendingSaves = new Map<string, { content: string; timer: ReturnType<typeof setTimeout> }>();
  const inflightSaves = new Map<string, Promise<void>>();

  let noteListRef = $state<{ focusSearch: () => void } | undefined>(undefined);
  let cmdPaletteRef = $state<{ open: () => void } | undefined>(undefined);

  const isNative = memoApi.isNative();

  const activeNote = $derived(
    visibleNotes.find((n) => n.id === activeNoteId) ??
      allNotes.find((n) => n.id === activeNoteId) ??
      null
  );

  const allCount = $derived(allNotes.filter((n) => n.deleted_at === null).length);
  const pinnedCount = $derived(allNotes.filter((n) => n.deleted_at === null && n.is_pinned).length);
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

  function showToast(msg: string, actionLabel = '', actionCb: (() => void) | null = null): void {
    toastMsg = msg;
    toastActionLabel = actionLabel;
    toastActionFn = actionCb;
    if (toastTimer) clearTimeout(toastTimer);
    toastTimer = setTimeout(() => {
      toastMsg = '';
      toastActionLabel = '';
      toastActionFn = null;
    }, 3400);
  }

  function updateSaveState(): void {
    saveState = pendingSaves.size > 0 || inflightSaves.size > 0 ? 'saving' : 'saved';
  }

  function flushNoteSave(noteId: string): Promise<void> {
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
        updateSaveState();
      });

    inflightSaves.set(noteId, run);
    updateSaveState();
    return run;
  }

  async function flushAllPendingSaves(): Promise<void> {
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
    await refreshVisible(preserveSelection);
  }

  async function refreshVisible(preserveSelection = true): Promise<void> {
    await flushAllPendingSaves();
    const query =
      activeNav === 'trash'
        ? { trashed: true, search: searchQuery || undefined }
        : activeNav === 'pinned'
          ? { trashed: false, pinned_only: true, search: searchQuery || undefined }
          : activeNav === 'all'
            ? { trashed: false, search: searchQuery || undefined }
            : { trashed: false, folder_id: activeNav, search: searchQuery || undefined };

    visibleNotes = await memoApi.listNotes(query);
    if (!preserveSelection || !visibleNotes.some((n) => n.id === activeNoteId)) {
      activeNoteId = visibleNotes[0]?.id ?? null;
    }
  }

  function handleSelectNav(nav: NavView): void {
    activeNav = nav;
    mobileSidebarOpen = false;
    mobileStage = 'list';
    void refreshVisible(false);
  }

  function handleSearchChange(q: string): void {
    searchQuery = q;
    if (searchTimer) clearTimeout(searchTimer);
    searchTimer = setTimeout(() => {
      void refreshVisible(true);
    }, 90);
  }

  async function handleCreateNote(): Promise<void> {
    await flushAllPendingSaves();
    if (activeNav === 'trash') activeNav = 'all';
    const folderId =
      activeNav !== 'all' && activeNav !== 'pinned' ? activeNav : (folders[0]?.id ?? null);
    const created = await memoApi.createNote({
      folder_id: folderId,
      content: '# \n',
      is_pinned: activeNav === 'pinned',
    });
    searchQuery = '';
    activeNoteId = created.id;
    mobileStage = 'editor';
    await refreshAll(true);
  }

  function handleChangeContent(noteId: string, content: string): void {
    // Local-First 乐观更新内存态，按 noteId 防抖落盘 SQLite，切换/关闭前强制 flush
    const now = Date.now();
    allNotes = allNotes.map((n) => (n.id === noteId ? { ...n, content, updated_at: now } : n));
    visibleNotes = visibleNotes.map((n) => (n.id === noteId ? { ...n, content, updated_at: now } : n));

    const prev = pendingSaves.get(noteId);
    if (prev) clearTimeout(prev.timer);

    const timer = setTimeout(() => {
      void flushNoteSave(noteId);
    }, 240);
    pendingSaves.set(noteId, { content, timer });
    updateSaveState();
  }

  async function handleTogglePin(noteId: string): Promise<void> {
    const updated = await memoApi.togglePinNote(noteId);
    await refreshAll(true);
    showToast(updated.is_pinned ? '已置顶备忘录' : '已取消置顶');
  }

  async function handleMoveFolder(noteId: string, folderId: string | null): Promise<void> {
    await memoApi.moveNoteFolder(noteId, folderId);
    await refreshAll(true);
    showToast('已更新所属文件夹');
  }

  async function handleSoftDelete(noteId: string): Promise<void> {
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

  async function handlePurge(noteId: string): Promise<void> {
    await memoApi.purgeNote(noteId);
    mobileStage = 'list';
    await refreshAll(false);
    showToast('已彻底删除');
  }

  async function handleEmptyTrash(): Promise<void> {
    await memoApi.emptyTrash();
    await refreshAll(false);
    showToast('已清空最近删除');
  }

  async function handleCreateFolder(name: string): Promise<void> {
    try {
      const created = await memoApi.createFolder(name);
      activeNav = created.id;
      mobileSidebarOpen = false;
      await refreshAll(false);
      showToast(`已创建文件夹「${created.name}」`);
    } catch (err) {
      showToast(err instanceof Error ? err.message : String(err || '创建文件夹失败'));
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
      downloadBackupBundle(bundle);
      showToast(`已导出 ${bundle.notes.length} 条备忘录与 ${bundle.folders.length} 个文件夹`);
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

  function handleExportActiveMarkdown(): void {
    if (!activeNote) return;
    downloadNoteAsMarkdown(activeNote);
    showToast('已导出当前备忘录为 Markdown');
  }

  function cycleTheme(): void {
    const order: ThemePreference[] = ['system', 'light', 'dark'];
    const next = order[(order.indexOf(theme) + 1) % order.length];
    theme = next;
    applyThemePreference(next);
  }

  function handleToggleSidebar(): void {
    if (window.innerWidth < 768) {
      mobileSidebarOpen = !mobileSidebarOpen;
    } else {
      sidebarDesktopOpen = !sidebarDesktopOpen;
    }
  }

  onMount(() => {
    applyThemePreference(theme);
    void refreshAll(false);

    const stopStorageSync = listenThemeStorageSync((nextPref) => {
      theme = nextPref;
    });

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

    const onKeyDown = (e: KeyboardEvent) => {
      const mod = e.metaKey || e.ctrlKey;
      if (mod && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        cmdPaletteRef?.open();
      } else if ((e.altKey || mod) && e.key.toLowerCase() === 'n') {
        e.preventDefault();
        void handleCreateNote();
      } else if (mod && e.key.toLowerCase() === 'f') {
        e.preventDefault();
        noteListRef?.focusSearch();
      } else if (mod && e.key.toLowerCase() === 'p') {
        e.preventDefault();
        if (activeNote && !activeNote.deleted_at) {
          void handleTogglePin(activeNote.id);
        }
      }
    };

    const onBeforeUnload = () => {
      void flushAllPendingSaves();
    };
    const onVisibilityChange = () => {
      if (document.visibilityState === 'hidden') {
        void flushAllPendingSaves();
      }
    };

    window.addEventListener('keydown', onKeyDown);
    window.addEventListener('beforeunload', onBeforeUnload);
    document.addEventListener('visibilitychange', onVisibilityChange);
    return () => {
      stopStorageSync();
      window.removeEventListener('keydown', onKeyDown);
      window.removeEventListener('beforeunload', onBeforeUnload);
      document.removeEventListener('visibilitychange', onVisibilityChange);
      if (vv) {
        vv.removeEventListener('resize', syncKeyboardOffset);
        vv.removeEventListener('scroll', syncKeyboardOffset);
      }
      void flushAllPendingSaves();
    };
  });
</script>

<div
  class="safe-area-shell h-full w-full flex overflow-hidden relative"
  style="
    height: 100dvh;
    padding: env(safe-area-inset-top, 0px) env(safe-area-inset-right, 0px) env(safe-area-inset-bottom, 0px) env(safe-area-inset-left, 0px);
    background: var(--m-bg);
    color: var(--m-fg);
  "
>
  {#if sidebarDesktopOpen || mobileSidebarOpen}
    <Sidebar
      {folders}
      {activeNav}
      {allCount}
      {pinnedCount}
      {trashCount}
      {folderCounts}
      {theme}
      {isNative}
      mobileOpen={mobileSidebarOpen}
      onSelectNav={handleSelectNav}
      onCreateFolder={(name) => void handleCreateFolder(name)}
      onRenameFolder={(id, name) => void handleRenameFolder(id, name)}
      onDeleteFolder={(id) => void handleDeleteFolder(id)}
      onExportBackup={() => void handleExportBackup()}
      onImportBackupFile={(file) => void handleImportBackupFile(file)}
      onCycleTheme={cycleTheme}
      onCloseMobile={() => (mobileSidebarOpen = false)}
    />
  {/if}

  <div class="{mobileStage === 'list' ? 'flex' : 'hidden md:flex'} h-full w-full md:w-auto shrink-0">
    <NoteList
      bind:this={noteListRef}
      notes={visibleNotes}
      {folders}
      {activeNav}
      {activeNoteId}
      {searchQuery}
      onSearchChange={handleSearchChange}
      onSelectNote={(id) => {
        if (activeNoteId && activeNoteId !== id) {
          void flushNoteSave(activeNoteId);
        }
        activeNoteId = id;
        mobileStage = 'editor';
      }}
      onCreateNote={() => void handleCreateNote()}
      onTogglePin={(id) => void handleTogglePin(id)}
      onSoftDelete={(id) => void handleSoftDelete(id)}
      onRestore={(id) => void handleRestore(id)}
      onPurge={(id) => void handlePurge(id)}
      onEmptyTrash={() => void handleEmptyTrash()}
      onToggleSidebar={handleToggleSidebar}
      onOpenCommandPalette={() => cmdPaletteRef?.open()}
    />
  </div>

  <div class="{mobileStage === 'editor' ? 'flex' : 'hidden md:flex'} flex-1 min-w-0 h-full">
    <NoteEditor
      note={activeNote}
      {folders}
      {saveState}
      onChangeContent={handleChangeContent}
      onMoveFolder={(id, fId) => void handleMoveFolder(id, fId)}
      onTogglePin={(id) => void handleTogglePin(id)}
      onSoftDelete={(id) => void handleSoftDelete(id)}
      onRestore={(id) => void handleRestore(id)}
      onPurge={(id) => void handlePurge(id)}
      onCreateNote={() => void handleCreateNote()}
      onBackMobile={() => (mobileStage = 'list')}
      onNotify={(msg) => showToast(msg)}
    />
  </div>

  <!-- Undo / Feedback Toast -->
  {#if toastMsg}
    <div
      role="status"
      aria-live="polite"
      class="fixed bottom-16 md:bottom-4 left-1/2 -translate-x-1/2 z-50 px-3.5 py-2 rounded-xl border text-xs flex items-center gap-3 shadow-lg max-w-[92vw]"
      style="background: var(--m-card); border-color: var(--m-border); color: var(--m-fg);"
    >
      <span class="truncate">{toastMsg}</span>
      {#if toastActionLabel && toastActionFn}
        <button
          type="button"
          class="font-medium shrink-0 cursor-pointer"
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

  <CommandPalette
    bind:this={cmdPaletteRef}
    notes={allNotes}
    hasActiveNote={Boolean(activeNote)}
    onSelectNote={(id) => {
      if (activeNoteId && activeNoteId !== id) {
        void flushNoteSave(activeNoteId);
      }
      activeNav = 'all';
      activeNoteId = id;
      mobileStage = 'editor';
      void refreshVisible(true);
    }}
    onCreateNote={() => void handleCreateNote()}
    onExportActiveMarkdown={handleExportActiveMarkdown}
    onExportBackup={() => void handleExportBackup()}
    onCycleTheme={cycleTheme}
  />
</div>
