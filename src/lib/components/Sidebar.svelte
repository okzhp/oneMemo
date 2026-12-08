<script lang="ts">
  import { tick } from 'svelte';
  import { isImeConfirmEvent } from '../editor/ime';
  import type { Folder, NavView, ThemePreference } from '../types';

  interface Props {
    folders: Folder[];
    activeNav: NavView;
    allCount: number;
    pinnedCount: number;
    trashCount: number;
    folderCounts: Record<string, number>;
    theme: ThemePreference;
    isNative: boolean;
    inlineMode: boolean;
    drawerOpen: boolean;
    onSelectNav: (nav: NavView) => void;
    onCreateFolder: (name: string) => void;
    onRenameFolder: (id: string, name: string) => void;
    onDeleteFolder: (id: string) => void;
    onExportBackup: () => void;
    onImportBackupFile: (file: File) => void;
    onCycleTheme: () => void;
    onCloseMobile: () => void;
  }

  let {
    folders,
    activeNav,
    allCount,
    pinnedCount,
    trashCount,
    folderCounts,
    theme,
    isNative,
    inlineMode,
    drawerOpen,
    onSelectNav,
    onCreateFolder,
    onRenameFolder,
    onDeleteFolder,
    onExportBackup,
    onImportBackupFile,
    onCycleTheme,
    onCloseMobile,
  }: Props = $props();

  let addingFolder = $state(false);
  let newFolderName = $state('');
  let addFolderError = $state('');
  let folderInputEl = $state<HTMLInputElement | null>(null);
  let cancelAddGuard = false;
  let addCompEndAt: number | null = null;

  let editingFolderId = $state<string | null>(null);
  let editFolderName = $state('');
  let editFolderError = $state('');
  let editInputEl = $state<HTMLInputElement | null>(null);
  let cancelEditGuard = false;
  let editCompEndAt: number | null = null;

  let backupFileInput = $state<HTMLInputElement | null>(null);

  // Delete folder confirmation <dialog> state
  let pendingDeleteFolder = $state<Folder | null>(null);
  let deleteDialogEl = $state<HTMLDialogElement | null>(null);
  let deletePressedOutside = false;

  // Folder row more-actions (•••) popover state
  let menuFolder = $state<Folder | null>(null);
  let menuAnchorEl = $state<HTMLButtonElement | null>(null);
  let menuPopoverEl = $state<HTMLDivElement | null>(null);
  let menuLeft = $state(16);
  let menuTop = $state(16);

  const supportsPopover =
    typeof HTMLElement !== 'undefined' && 'showPopover' in HTMLElement.prototype;

  function openFolderMenu(folder: Folder, btn: HTMLButtonElement): void {
    if (menuFolder?.id === folder.id) {
      closeFolderMenu();
      return;
    }
    const rect = btn.getBoundingClientRect();
    const menuWidth = 128;
    const menuHeight = 84;
    const margin = 8;

    // 默认以三个点按钮为起点向右侧展开，不遮挡左侧文件夹名称
    let left = rect.left;
    if (left + menuWidth > window.innerWidth - margin) {
      left = Math.max(margin, window.innerWidth - menuWidth - margin);
    }

    let top = rect.bottom + 4;
    if (top + menuHeight > window.innerHeight - margin) {
      top = Math.max(margin, rect.top - menuHeight - 4);
    }

    menuLeft = Math.round(left);
    menuTop = Math.round(top);
    menuAnchorEl = btn;
    menuFolder = folder;

    if (menuPopoverEl && supportsPopover) {
      try {
        if (!menuPopoverEl.matches(':popover-open')) {
          menuPopoverEl.showPopover();
        }
      } catch {
        // Ignore if already open
      }
    }
  }

  function closeFolderMenu(): void {
    menuFolder = null;
    menuAnchorEl = null;
    if (menuPopoverEl && supportsPopover) {
      try {
        if (menuPopoverEl.matches(':popover-open')) {
          menuPopoverEl.hidePopover();
        }
      } catch {
        // Ignore if already closed
      }
    }
  }

  $effect(() => {
    if (!menuFolder) return;
    const onDocPointerDown = (e: PointerEvent) => {
      const target = e.target as Node;
      if (
        menuPopoverEl &&
        !menuPopoverEl.contains(target) &&
        (!menuAnchorEl || !menuAnchorEl.contains(target))
      ) {
        closeFolderMenu();
      }
    };
    const onWinKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        const anchor = menuAnchorEl;
        closeFolderMenu();
        anchor?.focus();
      }
    };
    document.addEventListener('pointerdown', onDocPointerDown);
    window.addEventListener('keydown', onWinKeyDown);
    return () => {
      document.removeEventListener('pointerdown', onDocPointerDown);
      window.removeEventListener('keydown', onWinKeyDown);
    };
  });

  function isDuplicateName(rawName: string, excludeId?: string): boolean {
    const normalized = rawName.trim().toLowerCase();
    if (!normalized) return false;
    return folders.some(
      (f) => f.id !== excludeId && f.name.trim().toLowerCase() === normalized
    );
  }

  function openAddFolder(): void {
    if (addingFolder) {
      cancelAddFolder();
      return;
    }
    cancelRenameFolder();
    addingFolder = true;
    newFolderName = '';
    addFolderError = '';
    cancelAddGuard = false;
    requestAnimationFrame(() => folderInputEl?.focus());
  }

  function cancelAddFolder(): void {
    cancelAddGuard = true;
    newFolderName = '';
    addFolderError = '';
    addingFolder = false;
  }

  function submitFolder(fromBlur = false): void {
    if (cancelAddGuard) {
      cancelAddGuard = false;
      return;
    }
    const trimmed = newFolderName.trim();
    if (!trimmed) {
      addingFolder = false;
      addFolderError = '';
      return;
    }
    if (isDuplicateName(trimmed)) {
      addFolderError = '已存在同名文件夹';
      if (!fromBlur) {
        requestAnimationFrame(() => folderInputEl?.focus());
      }
      return;
    }
    cancelAddGuard = true;
    onCreateFolder(trimmed);
    newFolderName = '';
    addFolderError = '';
    addingFolder = false;
  }

  function startRenameFolder(folder: Folder): void {
    cancelAddFolder();
    editingFolderId = folder.id;
    editFolderName = folder.name;
    editFolderError = '';
    cancelEditGuard = false;
    requestAnimationFrame(() => {
      editInputEl?.focus();
      editInputEl?.select();
    });
  }

  function cancelRenameFolder(): void {
    cancelEditGuard = true;
    editingFolderId = null;
    editFolderName = '';
    editFolderError = '';
  }

  function submitRenameFolder(folder: Folder, fromBlur = false): void {
    if (cancelEditGuard) {
      cancelEditGuard = false;
      return;
    }
    const trimmed = editFolderName.trim();
    if (!trimmed || trimmed === folder.name) {
      editingFolderId = null;
      editFolderName = '';
      editFolderError = '';
      return;
    }
    if (isDuplicateName(trimmed, folder.id)) {
      editFolderError = '已存在同名文件夹';
      if (!fromBlur) {
        requestAnimationFrame(() => editInputEl?.focus());
      }
      return;
    }
    cancelEditGuard = true;
    onRenameFolder(folder.id, trimmed);
    editingFolderId = null;
    editFolderName = '';
    editFolderError = '';
  }

  async function requestDeleteFolder(folder: Folder): Promise<void> {
    if (!folder) return;
    pendingDeleteFolder = folder;
    await tick();
    if (deleteDialogEl && !deleteDialogEl.open) {
      deleteDialogEl.showModal();
    }
  }

  function isPointerOutsideDialog(e: PointerEvent): boolean {
    if (!deleteDialogEl) return false;
    const r = deleteDialogEl.getBoundingClientRect();
    return e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom;
  }

  function handleDeleteDialogClose(): void {
    if (!deleteDialogEl) return;
    const choice = deleteDialogEl.returnValue;
    deleteDialogEl.returnValue = '';
    const target = pendingDeleteFolder;
    pendingDeleteFolder = null;
    if (choice === 'confirm' && target) {
      onDeleteFolder(target.id);
    }
  }

  const themeLabel = $derived(
    theme === 'system' ? '跟随系统' : theme === 'light' ? '浅色模式' : '深色模式'
  );
</script>

<input
  bind:this={backupFileInput}
  type="file"
  accept="application/json,.json"
  class="hidden"
  onchange={(e) => {
    const input = e.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    if (file) onImportBackupFile(file);
    input.value = '';
  }}
/>

{#if !inlineMode && drawerOpen}
  <button
    type="button"
    aria-label="关闭侧栏"
    class="fixed inset-0 z-30 cursor-default"
    style="background: rgba(0, 0, 0, 0.36);"
    onclick={onCloseMobile}
  ></button>
{/if}

<aside
  class="{inlineMode
    ? 'relative pane-sidebar-inline translate-x-0'
    : 'fixed inset-y-0 left-0 w-[224px] shadow-2xl ' + (drawerOpen ? 'translate-x-0' : '-translate-x-full')} z-40 h-full shrink-0 flex flex-col border-r transition-transform duration-200"
  style="background: var(--m-sidebar); border-color: var(--m-border);"
>
  <!-- Brand & Local Status -->
  <div class="h-12 px-3.5 flex items-center justify-between shrink-0">
    <div class="flex items-center gap-2 min-w-0">
      <span
        class="inline-flex items-center justify-center w-6 h-6 rounded-lg shrink-0"
        style="background: var(--m-accent-soft); color: var(--m-accent);"
      >
        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round">
          <path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z" />
          <polyline points="14 2 14 8 20 8" />
          <line x1="8" y1="13" x2="16" y2="13" />
          <line x1="8" y1="17" x2="13" y2="17" />
        </svg>
      </span>
      <span class="text-sm font-semibold tracking-tight truncate">oneMemo</span>
    </div>

    {#if !inlineMode}
      <button
        type="button"
        class="p-1 rounded-md cursor-pointer"
        style="color: var(--m-muted);"
        aria-label="关闭侧栏"
        onclick={onCloseMobile}
      >
        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
          <line x1="18" y1="6" x2="6" y2="18" />
          <line x1="6" y1="6" x2="18" y2="18" />
        </svg>
      </button>
    {/if}
  </div>

  <!-- Smart Views -->
  <nav class="px-2.5 space-y-0.5" aria-label="智能分类">
    <button
      type="button"
      class="w-full px-2.5 py-2 rounded-lg flex items-center justify-between text-xs transition-colors cursor-pointer"
      style="background: {activeNav === 'all' ? 'var(--m-active)' : 'transparent'}; color: {activeNav === 'all' ? 'var(--m-fg)' : 'var(--m-muted)'}; font-weight: {activeNav === 'all' ? '500' : '400'};"
      onclick={() => onSelectNav('all')}
    >
      <span class="flex items-center gap-2.5">
        <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" style="color: {activeNav === 'all' ? 'var(--m-accent)' : 'currentColor'};">
          <path d="M4 6h16M4 12h16M4 18h10" />
        </svg>
        <span>全部备忘录</span>
      </span>
      <span class="tabular-nums opacity-75">{allCount}</span>
    </button>

    <button
      type="button"
      class="w-full px-2.5 py-2 rounded-lg flex items-center justify-between text-xs transition-colors cursor-pointer"
      style="background: {activeNav === 'pinned' ? 'var(--m-active)' : 'transparent'}; color: {activeNav === 'pinned' ? 'var(--m-fg)' : 'var(--m-muted)'}; font-weight: {activeNav === 'pinned' ? '500' : '400'};"
      onclick={() => onSelectNav('pinned')}
    >
      <span class="flex items-center gap-2.5">
        <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" style="color: {activeNav === 'pinned' ? 'var(--m-accent)' : 'currentColor'};">
          <path d="M12 17v5" />
          <path d="M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1z" />
        </svg>
        <span>置顶</span>
      </span>
      <span class="tabular-nums opacity-75">{pinnedCount}</span>
    </button>

    <button
      type="button"
      class="w-full px-2.5 py-2 rounded-lg flex items-center justify-between text-xs transition-colors cursor-pointer"
      style="background: {activeNav === 'trash' ? 'var(--m-active)' : 'transparent'}; color: {activeNav === 'trash' ? 'var(--m-fg)' : 'var(--m-muted)'}; font-weight: {activeNav === 'trash' ? '500' : '400'};"
      onclick={() => onSelectNav('trash')}
    >
      <span class="flex items-center gap-2.5">
        <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" style="color: {activeNav === 'trash' ? 'var(--m-accent)' : 'currentColor'};">
          <polyline points="3 6 5 6 21 6" />
          <path d="M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6" />
          <path d="M10 11v6M14 11v6" />
          <path d="M9 6V4a1 1 0 0 1 1-1h4a1 1 0 0 1 1 1v2" />
        </svg>
        <span>最近删除</span>
      </span>
      <span class="tabular-nums opacity-75">{trashCount}</span>
    </button>
  </nav>

  <!-- Folders Header -->
  <div class="mt-5 px-4 flex items-center justify-between">
    <span class="text-xs font-medium" style="color: var(--m-muted);">文件夹</span>
    <button
      type="button"
      class="p-1 rounded-md transition-colors cursor-pointer hover:opacity-80"
      style="color: var(--m-muted);"
      title="新建文件夹"
      aria-label="新建文件夹"
      onclick={openAddFolder}
    >
      <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
        <line x1="12" y1="5" x2="12" y2="19" />
        <line x1="5" y1="12" x2="19" y2="12" />
      </svg>
    </button>
  </div>

  {#if addingFolder}
    <div class="px-2.5 mt-1.5">
      <input
        bind:this={folderInputEl}
        bind:value={newFolderName}
        type="text"
        placeholder="输入名称，回车新建"
        aria-invalid={Boolean(addFolderError)}
        class="w-full px-2.5 py-1.5 rounded-lg text-xs border outline-none"
        style="background: var(--m-card); border-color: {addFolderError ? 'var(--m-danger)' : 'var(--m-accent)'}; color: var(--m-fg);"
        oninput={() => {
          addFolderError = isDuplicateName(newFolderName) ? '已存在同名文件夹' : '';
        }}
        oncompositionend={(e) => {
          addCompEndAt = e.timeStamp;
        }}
        onkeydown={(e) => {
          if (e.key === 'Enter') {
            if (isImeConfirmEvent(e, addCompEndAt)) return;
            e.preventDefault();
            submitFolder(false);
          } else if (e.key === 'Escape') {
            e.preventDefault();
            cancelAddFolder();
          }
        }}
        onblur={() => submitFolder(true)}
      />
      {#if addFolderError}
        <p class="mt-1 px-1 text-[11px]" style="color: var(--m-danger);" role="alert">{addFolderError}</p>
      {/if}
    </div>
  {/if}

  <!-- Folders List -->
  <div
    class="mt-1.5 px-2.5 space-y-0.5 flex-1 overflow-y-auto thin-scroll"
    onscroll={() => {
      if (menuFolder) closeFolderMenu();
    }}
  >
    {#each folders as folder (folder.id)}
      {#if editingFolderId === folder.id}
        <div class="px-0.5 py-0.5">
          <input
            bind:this={editInputEl}
            bind:value={editFolderName}
            type="text"
            aria-label="重命名文件夹"
            aria-invalid={Boolean(editFolderError)}
            class="w-full px-2.5 py-1.5 rounded-lg text-xs border outline-none"
            style="background: var(--m-card); border-color: {editFolderError ? 'var(--m-danger)' : 'var(--m-accent)'}; color: var(--m-fg);"
            oninput={() => {
              editFolderError = isDuplicateName(editFolderName, folder.id) ? '已存在同名文件夹' : '';
            }}
            oncompositionend={(e) => {
              editCompEndAt = e.timeStamp;
            }}
            onkeydown={(e) => {
              if (e.key === 'Enter') {
                if (isImeConfirmEvent(e, editCompEndAt)) return;
                e.preventDefault();
                submitRenameFolder(folder, false);
              } else if (e.key === 'Escape') {
                e.preventDefault();
                cancelRenameFolder();
              }
            }}
            onblur={() => submitRenameFolder(folder, true)}
          />
          {#if editFolderError}
            <p class="mt-1 px-1 text-[11px]" style="color: var(--m-danger);" role="alert">{editFolderError}</p>
          {/if}
        </div>
      {:else}
        <div
          class="group rounded-lg flex items-center justify-between text-xs transition-colors"
          style="background: {activeNav === folder.id ? 'var(--m-active)' : 'transparent'}; color: {activeNav === folder.id ? 'var(--m-fg)' : 'var(--m-muted)'};"
        >
          <button
            type="button"
            class="flex-1 min-w-0 px-2.5 py-2 flex items-center gap-2.5 text-left cursor-pointer"
            style="font-weight: {activeNav === folder.id ? '500' : '400'};"
            onclick={() => onSelectNav(folder.id)}
            ondblclick={() => startRenameFolder(folder)}
          >
            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" class="shrink-0" style="color: {activeNav === folder.id ? 'var(--m-accent)' : 'currentColor'};">
              <path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z" />
            </svg>
            <span class="truncate">{folder.name}</span>
          </button>

          <div class="flex items-center pr-2 gap-0.5">
            <button
              type="button"
              class="{menuFolder?.id === folder.id
                ? 'opacity-100'
                : 'opacity-0 group-hover:opacity-100 focus:opacity-100 [@media(hover:none)]:opacity-100'} p-1 rounded transition-opacity cursor-pointer"
              style="background: {menuFolder?.id === folder.id ? 'var(--m-hover)' : 'transparent'}; color: var(--m-muted);"
              title="更多操作"
              aria-label="文件夹 {folder.name} 更多操作"
              aria-expanded={menuFolder?.id === folder.id}
              onclick={(e) => {
                e.stopPropagation();
                openFolderMenu(folder, e.currentTarget as HTMLButtonElement);
              }}
            >
              <svg aria-hidden="true" width="13" height="13" viewBox="0 0 24 24" fill="currentColor">
                <circle cx="5" cy="12" r="2" />
                <circle cx="12" cy="12" r="2" />
                <circle cx="19" cy="12" r="2" />
              </svg>
            </button>
            <span class="tabular-nums opacity-75 pl-0.5">{folderCounts[folder.id] ?? 0}</span>
          </div>
        </div>
      {/if}
    {/each}
  </div>

  <!-- Local Backup Export / Import -->
  <div class="px-2.5 py-2 border-t flex items-center gap-1.5 text-xs shrink-0" style="border-color: var(--m-border);">
    <button
      type="button"
      class="flex-1 py-1.5 px-2 rounded-lg border transition-opacity cursor-pointer text-center hover:opacity-85"
      style="background: var(--m-card); border-color: var(--m-border); color: var(--m-muted);"
      title="导出全部文件夹、备忘录与图片为 JSON 备份"
      onclick={onExportBackup}
    >
      导出备份
    </button>
    <button
      type="button"
      class="flex-1 py-1.5 px-2 rounded-lg border transition-opacity cursor-pointer text-center hover:opacity-85"
      style="background: var(--m-card); border-color: var(--m-border); color: var(--m-muted);"
      title="从 JSON 备份文件合并导入本地数据"
      onclick={() => backupFileInput?.click()}
    >
      导入备份
    </button>
  </div>

  <!-- Footer: Theme Switch & Storage Indicator -->
  <div class="p-3 border-t flex items-center justify-between gap-2 text-xs shrink-0" style="border-color: var(--m-border); color: var(--m-muted);">
    <span class="flex items-center gap-1.5 truncate" title={isNative ? '本地 SQLite (WAL + FTS5)' : '浏览器预览存储'}>
      <span class="w-2 h-2 rounded-full shrink-0" style="background: var(--m-success);"></span>
      <span class="truncate">{isNative ? 'SQLite 本地优先' : '本地预览模式'}</span>
    </span>
    <button
      type="button"
      class="px-2 py-1 rounded-md border text-xs transition-colors cursor-pointer shrink-0"
      style="background: var(--m-card); border-color: var(--m-border); color: var(--m-muted);"
      title="切换外观主题：跟随系统 / 浅色 / 深色"
      onclick={onCycleTheme}
    >
      {themeLabel}
    </button>
  </div>
</aside>

<!-- Folder Row More Actions Popover (Rename / Delete) -->
<div
  bind:this={menuPopoverEl}
  popover="manual"
  class="sidebar-folder-popover rounded-xl border shadow-xl overflow-hidden"
  class:sidebar-folder-popover-open={Boolean(menuFolder)}
  style="
    --sf-left: {menuLeft}px;
    --sf-top: {menuTop}px;
    background: var(--m-card);
    border-color: var(--m-border);
  "
>
  {#if menuFolder}
    <div class="w-32 p-1 space-y-0.5 text-xs">
      <button
        type="button"
        class="w-full px-2.5 py-1.5 rounded-lg flex items-center gap-2 text-left cursor-pointer transition-colors hover:opacity-85"
        style="color: var(--m-fg);"
        onclick={() => {
          const target = menuFolder;
          closeFolderMenu();
          if (target) startRenameFolder(target);
        }}
      >
        <svg aria-hidden="true" width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
          <path d="M12 20h9" />
          <path d="M16.5 3.5a2.121 2.121 0 0 1 3 3L7 19l-4 1 1-4L16.5 3.5z" />
        </svg>
        <span>重命名</span>
      </button>
      <button
        type="button"
        class="w-full px-2.5 py-1.5 rounded-lg flex items-center gap-2 text-left cursor-pointer transition-colors hover:opacity-85"
        style="color: var(--m-danger);"
        onclick={() => {
          const target = menuFolder;
          closeFolderMenu();
          if (target) void requestDeleteFolder(target);
        }}
      >
        <svg aria-hidden="true" width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
          <polyline points="3 6 5 6 21 6" />
          <path d="M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6" />
          <path d="M10 11v6M14 11v6" />
        </svg>
        <span>删除</span>
      </button>
    </div>
  {/if}
</div>

<!-- Native Delete Folder Confirmation <dialog> (Modern Web Guidance) -->
<dialog
  bind:this={deleteDialogEl}
  closedby="any"
  aria-labelledby="delete-folder-title"
  class="m-auto w-[min(360px,calc(100vw-32px))] rounded-2xl shadow-2xl"
  onclose={handleDeleteDialogClose}
  onpointerdown={(e) => {
    if (!('closedBy' in HTMLDialogElement.prototype)) {
      deletePressedOutside = isPointerOutsideDialog(e);
    }
  }}
  onpointerup={(e) => {
    if (!('closedBy' in HTMLDialogElement.prototype) && deletePressedOutside && isPointerOutsideDialog(e)) {
      deleteDialogEl?.close();
    }
    deletePressedOutside = false;
  }}
>
  {#if pendingDeleteFolder}
    {@const affectedCount = folderCounts[pendingDeleteFolder.id] ?? 0}
    <div
      class="rounded-2xl border p-5"
      style="background: var(--m-card); border-color: var(--m-border); color: var(--m-fg);"
    >
      <h1 id="delete-folder-title" class="text-sm font-semibold mb-2">
        删除文件夹「{pendingDeleteFolder.name}」？
      </h1>
      <p class="text-xs leading-relaxed mb-5" style="color: var(--m-muted);">
        {#if affectedCount > 0}
          该文件夹中的 <strong style="color: var(--m-fg);">{affectedCount}</strong> 条备忘录将移至未分类保留，不会被删除。
        {:else}
          删除后将无法在文件夹栏查看该分组，不会影响你的其他备忘录。
        {/if}
      </p>
      <form method="dialog" class="flex items-center justify-end gap-2">
        <!-- svelte-ignore a11y_autofocus -->
        <button
          type="submit"
          value="cancel"
          autofocus
          class="px-3 py-1.5 rounded-lg border text-xs font-medium cursor-pointer transition-opacity hover:opacity-85"
          style="background: var(--m-hover); border-color: var(--m-border); color: var(--m-fg);"
        >
          取消
        </button>
        <button
          type="submit"
          value="confirm"
          class="px-3 py-1.5 rounded-lg text-xs font-medium cursor-pointer transition-opacity hover:opacity-90"
          style="background: var(--m-danger); color: #ffffff;"
        >
          确认删除
        </button>
      </form>
    </div>
  {/if}
</dialog>
