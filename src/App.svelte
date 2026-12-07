<script lang="ts">
  import { onMount } from 'svelte';
  import { memoApi } from './lib/api';
  import CommandPalette from './lib/components/CommandPalette.svelte';
  import NoteEditor from './lib/components/NoteEditor.svelte';
  import NoteList from './lib/components/NoteList.svelte';
  import Sidebar from './lib/components/Sidebar.svelte';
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
  let saveTimer: ReturnType<typeof setTimeout> | null = null;
  let searchTimer: ReturnType<typeof setTimeout> | null = null;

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

  async function refreshAll(preserveSelection = true): Promise<void> {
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
    // Local-First 乐观更新内存态，防抖落盘 SQLite，保证输入零卡顿
    const now = Date.now();
    allNotes = allNotes.map((n) => (n.id === noteId ? { ...n, content, updated_at: now } : n));
    visibleNotes = visibleNotes.map((n) => (n.id === noteId ? { ...n, content, updated_at: now } : n));
    saveState = 'saving';

    if (saveTimer) clearTimeout(saveTimer);
    saveTimer = setTimeout(() => {
      void memoApi
        .updateNote(noteId, content)
        .then((saved) => {
          allNotes = allNotes.map((n) => (n.id === saved.id ? saved : n));
          visibleNotes = visibleNotes.map((n) => (n.id === saved.id ? saved : n));
          saveState = 'saved';
        })
        .catch(() => {
          saveState = 'saved';
          showToast('本地保存失败，请重试');
        });
    }, 240);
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
    const created = await memoApi.createFolder(name);
    activeNav = created.id;
    mobileSidebarOpen = false;
    await refreshAll(false);
    showToast(`已创建文件夹「${created.name}」`);
  }

  async function handleDeleteFolder(id: string): Promise<void> {
    await memoApi.deleteFolder(id);
    if (activeNav === id) activeNav = 'all';
    await refreshAll(true);
    showToast('已删除文件夹（备忘录已保留）');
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

    const onKeyDown = (e: KeyboardEvent) => {
      const mod = e.metaKey || e.ctrlKey;
      if (mod && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        cmdPaletteRef?.open();
      } else if (e.altKey && e.key.toLowerCase() === 'n') {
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

    window.addEventListener('keydown', onKeyDown);
    return () => {
      stopStorageSync();
      window.removeEventListener('keydown', onKeyDown);
    };
  });
</script>

<div class="h-screen w-screen flex overflow-hidden relative" style="background: var(--m-bg); color: var(--m-fg);">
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
      onDeleteFolder={(id) => void handleDeleteFolder(id)}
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
        activeNoteId = id;
        mobileStage = 'editor';
      }}
      onCreateNote={() => void handleCreateNote()}
      onTogglePin={(id) => void handleTogglePin(id)}
      onSoftDelete={(id) => void handleSoftDelete(id)}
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
      class="fixed bottom-4 left-1/2 -translate-x-1/2 z-50 px-3.5 py-2 rounded-xl border text-xs flex items-center gap-3 shadow-lg max-w-[92vw]"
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
    onSelectNote={(id) => {
      activeNav = 'all';
      activeNoteId = id;
      mobileStage = 'editor';
      void refreshVisible(true);
    }}
    onCreateNote={() => void handleCreateNote()}
    onCycleTheme={cycleTheme}
  />
</div>
