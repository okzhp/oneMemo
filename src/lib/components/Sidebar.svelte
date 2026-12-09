<script lang="ts">
  import { tick } from 'svelte';
  import { isImeConfirmEvent } from '../editor/ime';
  import { DEFAULT_FOLDER_COLOR, FOLDER_COLOR_PRESETS } from '../folderColors';
  import type { Folder, NavView, SyncStatus, ThemePreference } from '../types';
  import BrandLogo from './BrandLogo.svelte';

  interface Props {
    folders: Folder[];
    activeNav: NavView;
    allCount: number;
    trashCount: number;
    folderCounts: Record<string, number>;
    theme: ThemePreference;
    syncStatus: SyncStatus;
    canInline: boolean;
    inlineOpen: boolean;
    drawerOpen: boolean;
    resizing?: boolean;
    onSelectNav: (nav: NavView) => void;
    onCreateFolder: (name: string, color: string | null) => void;
    onRenameFolder: (id: string, name: string) => void;
    onUpdateFolderColor: (id: string, color: string | null) => void;
    onDeleteFolder: (id: string) => void;
    onExportBackup: () => void;
    onImportBackupFile: (file: File) => void;
    onOpenSyncDialog: () => void;
    onOpenAbout: () => void;
    onCycleTheme: (origin?: { x: number; y: number }) => void;
    onCloseMobile: () => void;
  }

  let {
    folders,
    activeNav,
    allCount,
    trashCount,
    folderCounts,
    theme,
    syncStatus,
    canInline,
    inlineOpen,
    drawerOpen,
    resizing = false,
    onSelectNav,
    onCreateFolder,
    onRenameFolder,
    onUpdateFolderColor,
    onDeleteFolder,
    onExportBackup,
    onImportBackupFile,
    onOpenSyncDialog,
    onOpenAbout,
    onCycleTheme,
    onCloseMobile,
  }: Props = $props();

  let addingFolder = $state(false);
  let newFolderName = $state('');
  let newFolderColor = $state<string>(DEFAULT_FOLDER_COLOR);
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
  let backupTooltipDismissed = $state(false);

  // Delete folder confirmation <dialog> state
  let pendingDeleteFolder = $state<Folder | null>(null);
  let deleteDialogEl = $state<HTMLDialogElement | null>(null);
  let deletePressedOutside = false;

  // Folder row hover & more-actions (•••) popover state (scalar hoveredFolderId prevents WKWebView stale multi-hover)
  let hoveredFolderId = $state<string | null>(null);
  let menuFolder = $state<Folder | null>(null);
  let menuAnchorEl = $state<HTMLButtonElement | null>(null);
  let menuPopoverEl = $state<HTMLDivElement | null>(null);
  let menuLeft = $state(16);
  let menuTop = $state(16);

  const supportsPopover =
    typeof HTMLElement !== 'undefined' && 'showPopover' in HTMLElement.prototype;

  function showFolderMenuAt(
    folder: Folder,
    x: number,
    y: number,
    anchor: HTMLButtonElement | null = null,
    flipAboveTop?: number
  ): void {
    const menuWidth = 176;
    const menuHeight = 140;
    const margin = 8;

    let left = x;
    if (left + menuWidth > window.innerWidth - margin) {
      left = Math.max(margin, window.innerWidth - menuWidth - margin);
    }
    left = Math.max(margin, left);

    let top = y;
    if (top + menuHeight > window.innerHeight - margin) {
      top =
        flipAboveTop !== undefined
          ? Math.max(margin, flipAboveTop - menuHeight - 4)
          : Math.max(margin, window.innerHeight - menuHeight - margin);
    }

    menuLeft = Math.round(left);
    menuTop = Math.round(top);
    menuAnchorEl = anchor;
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

  function openFolderMenu(folder: Folder, btn: HTMLButtonElement): void {
    if (menuFolder?.id === folder.id && menuAnchorEl === btn) {
      closeFolderMenu();
      return;
    }
    const rect = btn.getBoundingClientRect();
    showFolderMenuAt(folder, rect.left, rect.bottom + 4, btn, rect.top);
  }

  function openFolderContextMenu(folder: Folder, e: MouseEvent): void {
    e.preventDefault();
    e.stopPropagation();
    window.getSelection()?.removeAllRanges();
    showFolderMenuAt(folder, e.clientX, e.clientY, null);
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
        closeFolderMenu();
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
    newFolderColor = DEFAULT_FOLDER_COLOR;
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
    onCreateFolder(trimmed, newFolderColor);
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

  export function dismissOverlays(): boolean {
    if (deleteDialogEl?.open) {
      deleteDialogEl.close();
      return true;
    }
    if (menuFolder) {
      closeFolderMenu();
      return true;
    }
    if (addingFolder) {
      cancelAddFolder();
      return true;
    }
    if (editingFolderId) {
      cancelRenameFolder();
      return true;
    }
    return false;
  }

  const themeLabel = $derived(
    theme === 'system' ? '跟随系统' : theme === 'light' ? '浅色模式' : '深色模式'
  );

  const syncDotColor = $derived(
    !syncStatus.configured
      ? ''
      : syncStatus.state === 'error'
        ? 'var(--m-danger)'
        : syncStatus.state === 'syncing' ||
            syncStatus.state === 'offline' ||
            syncStatus.pending_count > 0
          ? 'var(--m-accent)'
          : 'var(--m-success)'
  );

  const syncTip = $derived(
    !syncStatus.configured
      ? '云端同步 · 未登录'
      : syncStatus.state === 'syncing'
        ? '云端同步 · 同步中…'
        : syncStatus.state === 'error'
          ? '云端同步 · 同步异常'
          : syncStatus.state === 'offline' || syncStatus.pending_count > 0
            ? `云端同步 · 离线待同步 (${syncStatus.pending_count})`
            : '云端同步 · 已同步'
  );
  // 移动端抽屉左滑关闭手势
  let drawerTouchStartX: number | null = null;
  let drawerTouchStartY = 0;

  function handleDrawerTouchStart(e: TouchEvent): void {
    if (canInline || !drawerOpen || e.touches.length !== 1) {
      drawerTouchStartX = null;
      return;
    }
    drawerTouchStartX = e.touches[0].clientX;
    drawerTouchStartY = e.touches[0].clientY;
  }

  function handleDrawerTouchEnd(e: TouchEvent): void {
    if (drawerTouchStartX === null || e.changedTouches.length !== 1) return;
    const dx = e.changedTouches[0].clientX - drawerTouchStartX;
    const dy = Math.abs(e.changedTouches[0].clientY - drawerTouchStartY);
    drawerTouchStartX = null;
    if (dx < -56 && Math.abs(dx) > dy * 1.4) {
      onCloseMobile();
    }
  }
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

{#if !canInline}
  <button
    type="button"
    aria-label="关闭侧栏"
    tabindex={drawerOpen ? 0 : -1}
    class="sidebar-backdrop fixed inset-0 z-30 cursor-default"
    class:open={drawerOpen}
    style="background: rgba(0, 0, 0, 0.36);"
    onclick={onCloseMobile}
  ></button>
{/if}

{#key canInline}
<div
  class="{canInline
    ? 'relative h-full shrink-0 sidebar-shell-inline'
    : 'fixed inset-y-0 left-0 z-40 h-full w-[min(82vw,304px)] min-[560px]:w-[224px] sidebar-drawer'}"
  class:sidebar-collapsed={canInline && !inlineOpen}
  class:sidebar-resizing={canInline && resizing}
  class:open={!canInline && drawerOpen}
  inert={canInline ? !inlineOpen : !drawerOpen}
>
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <aside
    class="{canInline
      ? 'pane-sidebar-inline'
      : 'w-[min(82vw,304px)] min-[560px]:w-[224px] rounded-r-2xl min-[560px]:rounded-none mobile-drawer-safe shadow-2xl'} h-full flex flex-col border-r"
    style="background: var(--m-sidebar); border-color: var(--m-border);"
    ontouchstart={handleDrawerTouchStart}
    ontouchend={handleDrawerTouchEnd}
  >
  <!-- Brand & Theme Toggle -->
  <div class="h-13 min-[560px]:h-12 px-3.5 min-[560px]:px-3 flex items-center justify-between gap-2 shrink-0">
    <div class="flex items-center min-w-0">
      <BrandLogo class="h-7 w-auto shrink-0" />
    </div>

    <div class="flex items-center gap-0.5 shrink-0">
      <button
        type="button"
        class="hidden min-[560px]:flex touch-btn items-center justify-center rounded-lg transition-colors hover:opacity-80"
        style="color: var(--m-muted);"
        aria-label="切换外观主题（当前：{themeLabel}）"
        onclick={(e) => {
          const rect = (e.currentTarget as HTMLButtonElement).getBoundingClientRect();
          onCycleTheme({
            x: rect.left + rect.width / 2,
            y: rect.top + rect.height / 2,
          });
        }}
      >
        {#if theme === 'light'}
          <svg aria-hidden="true" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">
            <circle cx="12" cy="12" r="4" />
            <line x1="12" y1="2" x2="12" y2="4.5" />
            <line x1="12" y1="19.5" x2="12" y2="22" />
            <line x1="4.93" y1="4.93" x2="6.7" y2="6.7" />
            <line x1="17.3" y1="17.3" x2="19.07" y2="19.07" />
            <line x1="2" y1="12" x2="4.5" y2="12" />
            <line x1="19.5" y1="12" x2="22" y2="12" />
            <line x1="4.93" y1="19.07" x2="6.7" y2="17.3" />
            <line x1="17.3" y1="6.7" x2="19.07" y2="4.93" />
          </svg>
        {:else if theme === 'dark'}
          <svg aria-hidden="true" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">
            <path d="M21 12.79A9 9 0 1 1 11.21 3 7 7 0 0 0 21 12.79z" />
          </svg>
        {:else}
          <svg aria-hidden="true" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">
            <circle cx="12" cy="12" r="9" />
            <path d="M12 3a9 9 0 0 1 0 18z" fill="currentColor" stroke="none" />
          </svg>
        {/if}
      </button>

      {#if !canInline}
        <button
          type="button"
          class="touch-btn flex items-center justify-center rounded-lg"
          style="color: var(--m-muted);"
          aria-label="关闭侧栏"
          onclick={onCloseMobile}
        >
          <svg aria-hidden="true" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
            <line x1="18" y1="6" x2="6" y2="18" />
            <line x1="6" y1="6" x2="18" y2="18" />
          </svg>
        </button>
      {/if}
    </div>
  </div>

  <!-- Smart Views -->
  <nav class="px-3 min-[560px]:px-2.5 space-y-0.5" aria-label="智能分类">
    <button
      type="button"
      class="w-full min-h-[44px] min-[560px]:min-h-0 px-3 min-[560px]:px-2.5 py-2.5 min-[560px]:py-2 rounded-xl min-[560px]:rounded-lg flex items-center justify-between text-[15px] min-[560px]:text-sm transition-colors"
      style="background: {activeNav === 'all' ? 'var(--m-active)' : 'transparent'}; color: {activeNav === 'all' ? 'var(--m-fg)' : 'var(--m-muted)'}; font-weight: {activeNav === 'all' ? '500' : '400'};"
      onclick={() => onSelectNav('all')}
    >
      <span class="flex items-center gap-2.5 min-w-0">
        <svg aria-hidden="true" width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" class="shrink-0" style="color: {activeNav === 'all' ? 'var(--m-accent)' : 'currentColor'};">
          <path d="M4 6h16M4 12h16M4 18h10" />
        </svg>
        <span class="truncate">全部备忘录</span>
      </span>
      <span class="tabular-nums opacity-75 shrink-0">{allCount}</span>
    </button>
  </nav>

  <!-- Folders Header -->
  <div class="mt-5 px-4 flex items-center justify-between">
    <span class="text-[13px] font-medium" style="color: var(--m-muted);">文件夹</span>
    <button
      type="button"
      class="p-2 min-[560px]:p-1 -mr-1 min-[560px]:mr-0 rounded-lg min-[560px]:rounded-md transition-colors hover:opacity-80"
      style="color: var(--m-muted);"
      aria-label="新建文件夹"
      onclick={openAddFolder}
    >
      <svg aria-hidden="true" width="17" height="17" class="min-[560px]:w-4 min-[560px]:h-4" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
        <line x1="12" y1="5" x2="12" y2="19" />
        <line x1="5" y1="12" x2="19" y2="12" />
      </svg>
    </button>
  </div>

  {#if addingFolder}
    <div class="px-2.5 mt-1.5">
      <div
        class="rounded-xl border p-2 space-y-2"
        style="background: var(--m-card); border-color: {addFolderError ? 'var(--m-danger)' : 'var(--m-accent)'};"
      >
        <div class="flex items-center gap-2">
          <svg
            aria-hidden="true"
            width="16"
            height="16"
            viewBox="0 0 24 24"
            fill="currentColor"
            fill-opacity="0.2"
            stroke="currentColor"
            stroke-width="1.9"
            class="shrink-0"
            style="color: {newFolderColor};"
          >
            <path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z" />
          </svg>
          <input
            bind:this={folderInputEl}
            bind:value={newFolderName}
            type="text"
            enterkeyhint="done"
            placeholder={typeof window !== 'undefined' && window.innerWidth < 560 ? '输入文件夹名称' : '输入名称，回车新建'}
            aria-invalid={Boolean(addFolderError)}
            class="flex-1 min-w-0 bg-transparent text-base min-[560px]:text-sm outline-none"
            style="color: var(--m-fg);"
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
          <button
            type="button"
            class="min-[560px]:hidden shrink-0 px-2.5 py-1 rounded-lg text-xs font-medium"
            style="background: var(--m-accent-soft); color: var(--m-accent);"
            aria-label="确认创建文件夹"
            onpointerdown={(e) => e.preventDefault()}
            onmousedown={(e) => e.preventDefault()}
            onclick={() => submitFolder(false)}
          >
            确定
          </button>
        </div>
        <div class="flex items-center justify-between gap-1 pt-0.5" role="radiogroup" aria-label="选择文件夹颜色">
          {#each FOLDER_COLOR_PRESETS as preset (preset.id)}
            {@const picked = newFolderColor === preset.value}
            <button
              type="button"
              role="radio"
              aria-checked={picked}
              aria-label={preset.label}
              class="w-4 h-4 rounded-full transition-transform hover:scale-110"
              style="
                background: {preset.value};
                box-shadow: {picked ? `0 0 0 2px var(--m-card), 0 0 0 3.5px ${preset.value}` : 'none'};
              "
              onmousedown={(e) => e.preventDefault()}
              onclick={() => (newFolderColor = preset.value)}
            ></button>
          {/each}
        </div>
      </div>
      {#if addFolderError}
        <p class="mt-1 px-1 text-xs" style="color: var(--m-danger);" role="alert">{addFolderError}</p>
      {/if}
    </div>
  {/if}

  <!-- Folders List -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="mt-1.5 px-2.5 space-y-0.5 flex-1 overflow-y-auto thin-scroll"
    onpointerleave={() => {
      hoveredFolderId = null;
    }}
    onscroll={() => {
      hoveredFolderId = null;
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
            class="w-full px-2.5 py-1.5 rounded-lg text-sm border outline-none"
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
            <p class="mt-1 px-1 text-xs" style="color: var(--m-danger);" role="alert">{editFolderError}</p>
          {/if}
        </div>
      {:else}
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div
          class="rounded-xl min-[560px]:rounded-lg flex items-center justify-between text-[15px] min-[560px]:text-sm transition-colors select-none"
          style="background: {activeNav === folder.id ? 'var(--m-active)' : hoveredFolderId === folder.id || menuFolder?.id === folder.id ? 'var(--m-hover)' : 'transparent'}; color: {activeNav === folder.id ? 'var(--m-fg)' : 'var(--m-muted)'};"
          onmousedown={(e) => {
            if (e.button === 2) e.preventDefault();
          }}
          onpointerenter={(e) => {
            if (e.pointerType === 'mouse') hoveredFolderId = folder.id;
          }}
          onpointerleave={() => {
            if (hoveredFolderId === folder.id) hoveredFolderId = null;
          }}
          oncontextmenu={(e) => openFolderContextMenu(folder, e)}
        >
          <button
            type="button"
            class="flex-1 min-w-0 min-h-[44px] min-[560px]:min-h-0 px-3 min-[560px]:px-2.5 py-2.5 min-[560px]:py-2 flex items-center gap-2.5 text-left"
            style="font-weight: {activeNav === folder.id ? '500' : '400'};"
            onclick={() => onSelectNav(folder.id)}
            ondblclick={() => startRenameFolder(folder)}
          >
            <svg
              aria-hidden="true"
              width="16"
              height="16"
              viewBox="0 0 24 24"
              fill={folder.color ? 'currentColor' : 'none'}
              fill-opacity={folder.color ? '0.18' : '0'}
              stroke="currentColor"
              stroke-width="1.8"
              class="shrink-0"
              style="color: {folder.color ?? (activeNav === folder.id ? 'var(--m-accent)' : 'currentColor')};"
            >
              <path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z" />
            </svg>
            <span class="truncate">{folder.name}</span>
          </button>

          <div class="flex items-center pr-2 gap-0.5">
            <button
              type="button"
              class="{hoveredFolderId === folder.id || menuFolder?.id === folder.id
                ? 'opacity-100 pointer-events-auto'
                : 'opacity-0 pointer-events-none focus-visible:opacity-100 focus-visible:pointer-events-auto [@media(hover:none)]:opacity-100 [@media(hover:none)]:pointer-events-auto'} p-2 min-[560px]:p-1 rounded-lg min-[560px]:rounded"
              style="background: {menuFolder?.id === folder.id ? 'var(--m-hover)' : 'transparent'}; color: var(--m-muted);"
              aria-label="文件夹 {folder.name} 更多操作"
              aria-expanded={menuFolder?.id === folder.id}
              onmousedown={(e) => e.preventDefault()}
              onclick={(e) => {
                e.stopPropagation();
                openFolderMenu(folder, e.currentTarget as HTMLButtonElement);
              }}
            >
              <svg aria-hidden="true" width="15" height="15" viewBox="0 0 24 24" fill="currentColor">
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

  <!-- Mobile-Only Explicit Cloud Sync Status Row (Touch devices cannot hover tooltips) -->
  <div class="min-[560px]:hidden px-3 pb-2 shrink-0">
    <button
      type="button"
      class="w-full min-h-[44px] px-3 py-2 rounded-xl border flex items-center justify-between gap-2 text-xs transition-colors"
      style="background: var(--m-card); border-color: var(--m-border); color: var(--m-fg);"
      onclick={onOpenSyncDialog}
    >
      <span class="flex items-center gap-2 min-w-0">
        <span
          aria-hidden="true"
          class="w-2 h-2 rounded-full shrink-0"
          style="background: {syncDotColor || 'var(--m-muted)'};"
        ></span>
        <span class="truncate font-medium">
          {syncStatus.configured ? (syncStatus.email ?? '云端同步') : '连接云端同步'}
        </span>
      </span>
      <span class="shrink-0 text-[11px]" style="color: var(--m-muted);">
        {!syncStatus.configured
          ? '未登录'
          : syncStatus.state === 'syncing'
            ? '同步中…'
            : syncStatus.state === 'error'
              ? '异常'
              : syncStatus.state === 'offline' || syncStatus.pending_count > 0
                ? `待同步 ${syncStatus.pending_count}`
                : '已同步'}
      </span>
    </button>
  </div>

  <!-- Bottom Utility Bar: Sync / Export / Import / Trash (Left) & About (Right) -->
  <div
    role="group"
    aria-label="同步、数据备份、最近删除与关于"
    class="sidebar-utility-bar relative z-10 px-2 py-2 border-t flex items-center justify-between gap-1 shrink-0"
    style="border-color: var(--m-border);"
    onpointerleave={() => (backupTooltipDismissed = false)}
  >
    <div class="sidebar-utility-left flex items-center gap-1">
      <!-- Cloud Sync Status Trigger (Desktop; mobile uses explicit sync status card above) -->
      <div
        class="hidden min-[560px]:block relative icon-tooltip-group"
        class:tooltip-dismissed={backupTooltipDismissed}
      >
        <button
          type="button"
          class="touch-btn sidebar-utility-btn relative flex items-center justify-center rounded-lg transition-colors hover:opacity-80"
          style="color: {syncStatus.state === 'syncing' ? 'var(--m-accent)' : 'var(--m-muted)'};"
          aria-label={syncTip}
          onkeydown={(e) => {
            if (e.key === 'Escape') backupTooltipDismissed = true;
          }}
          onclick={onOpenSyncDialog}
        >
          <svg
            aria-hidden="true"
            class:animate-pulse={syncStatus.state === 'syncing'}
            width="18"
            height="18"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            stroke-width="1.9"
            stroke-linecap="round"
            stroke-linejoin="round"
          >
            <path d="M17.5 19H9a7 7 0 1 1 6.71-9h1.79a4.5 4.5 0 1 1 0 9Z" />
          </svg>
          {#if syncDotColor}
            <span
              aria-hidden="true"
              class="absolute top-1.5 right-1.5 w-2 h-2 rounded-full ring-2"
              style="background: {syncDotColor}; --tw-ring-color: var(--m-sidebar);"
            ></span>
          {/if}
        </button>
        <span
          aria-hidden="true"
          class="icon-hover-tooltip absolute bottom-full left-0 mb-1.5 px-2.5 py-1 rounded-lg border text-xs whitespace-nowrap shadow-md z-30"
          style="background: var(--m-card); border-color: var(--m-border); color: var(--m-fg);"
        >
          {syncTip}
        </span>
      </div>

      <div
        class="relative icon-tooltip-group"
        class:tooltip-dismissed={backupTooltipDismissed}
      >
        <button
          type="button"
          class="touch-btn sidebar-utility-btn flex items-center justify-center rounded-lg transition-colors hover:opacity-80"
          style="color: var(--m-muted);"
          aria-label="导出备份"
          onkeydown={(e) => {
            if (e.key === 'Escape') backupTooltipDismissed = true;
          }}
          onclick={onExportBackup}
        >
          <svg aria-hidden="true" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">
            <path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" />
            <polyline points="7 10 12 15 17 10" />
            <line x1="12" y1="15" x2="12" y2="3" />
          </svg>
        </button>
        <span
          aria-hidden="true"
          class="icon-hover-tooltip absolute bottom-full left-0 min-[560px]:left-1/2 min-[560px]:-translate-x-1/2 mb-1.5 px-2.5 py-1 rounded-lg border text-xs whitespace-nowrap shadow-md z-30"
          style="background: var(--m-card); border-color: var(--m-border); color: var(--m-fg);"
        >
          导出备份
        </span>
      </div>

      <div
        class="relative icon-tooltip-group"
        class:tooltip-dismissed={backupTooltipDismissed}
      >
        <button
          type="button"
          class="touch-btn sidebar-utility-btn flex items-center justify-center rounded-lg transition-colors hover:opacity-80"
          style="color: var(--m-muted);"
          aria-label="导入备份"
          onkeydown={(e) => {
            if (e.key === 'Escape') backupTooltipDismissed = true;
          }}
          onclick={() => backupFileInput?.click()}
        >
          <svg aria-hidden="true" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">
            <path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" />
            <polyline points="17 8 12 3 7 8" />
            <line x1="12" y1="3" x2="12" y2="15" />
          </svg>
        </button>
        <span
          aria-hidden="true"
          class="icon-hover-tooltip absolute bottom-full left-1/2 -translate-x-1/2 mb-1.5 px-2.5 py-1 rounded-lg border text-xs whitespace-nowrap shadow-md z-30"
          style="background: var(--m-card); border-color: var(--m-border); color: var(--m-fg);"
        >
          导入备份
        </span>
      </div>

      <div
        class="relative icon-tooltip-group"
        class:tooltip-dismissed={backupTooltipDismissed}
      >
        <button
          type="button"
          class="touch-btn sidebar-utility-btn flex items-center justify-center rounded-lg transition-colors hover:opacity-80"
          style="background: {activeNav === 'trash' ? 'var(--m-active)' : 'transparent'}; color: {activeNav === 'trash' ? 'var(--m-accent)' : 'var(--m-muted)'};"
          aria-label="最近删除{trashCount > 0 ? `（${trashCount}）` : ''}"
          aria-pressed={activeNav === 'trash'}
          onkeydown={(e) => {
            if (e.key === 'Escape') backupTooltipDismissed = true;
          }}
          onclick={() => onSelectNav('trash')}
        >
          <svg aria-hidden="true" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">
            <polyline points="3 6 5 6 21 6" />
            <path d="M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6" />
            <path d="M10 11v6M14 11v6" />
            <path d="M9 6V4a1 1 0 0 1 1-1h4a1 1 0 0 1 1 1v2" />
          </svg>
        </button>
        <span
          aria-hidden="true"
          class="icon-hover-tooltip absolute bottom-full left-1/2 -translate-x-1/2 mb-1.5 px-2.5 py-1 rounded-lg border text-xs whitespace-nowrap shadow-md z-30"
          style="background: var(--m-card); border-color: var(--m-border); color: var(--m-fg);"
        >
          最近删除{trashCount > 0 ? ` (${trashCount})` : ''}
        </span>
      </div>

      <!-- Mobile-Only Theme Toggle in Bottom Utility Bar -->
      <button
        type="button"
        class="min-[560px]:hidden touch-btn flex items-center justify-center rounded-lg transition-colors hover:opacity-80"
        style="color: var(--m-muted);"
        aria-label="切换外观主题（当前：{themeLabel}）"
        onclick={(e) => {
          const rect = (e.currentTarget as HTMLButtonElement).getBoundingClientRect();
          onCycleTheme({
            x: rect.left + rect.width / 2,
            y: rect.top + rect.height / 2,
          });
        }}
      >
        {#if theme === 'light'}
          <svg aria-hidden="true" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">
            <circle cx="12" cy="12" r="4" />
            <line x1="12" y1="2" x2="12" y2="4.5" />
            <line x1="12" y1="19.5" x2="12" y2="22" />
            <line x1="4.93" y1="4.93" x2="6.7" y2="6.7" />
            <line x1="17.3" y1="17.3" x2="19.07" y2="19.07" />
            <line x1="2" y1="12" x2="4.5" y2="12" />
            <line x1="19.5" y1="12" x2="22" y2="12" />
            <line x1="4.93" y1="19.07" x2="6.7" y2="17.3" />
            <line x1="17.3" y1="6.7" x2="19.07" y2="4.93" />
          </svg>
        {:else if theme === 'dark'}
          <svg aria-hidden="true" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">
            <path d="M21 12.79A9 9 0 1 1 11.21 3 7 7 0 0 0 21 12.79z" />
          </svg>
        {:else}
          <svg aria-hidden="true" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">
            <circle cx="12" cy="12" r="9" />
            <path d="M12 3a9 9 0 0 1 0 18z" fill="currentColor" stroke="none" />
          </svg>
        {/if}
      </button>
    </div>

    <div
      class="relative icon-tooltip-group"
      class:tooltip-dismissed={backupTooltipDismissed}
    >
      <button
        type="button"
        class="touch-btn sidebar-utility-btn flex items-center justify-center rounded-lg transition-colors hover:opacity-80"
        style="color: var(--m-muted);"
        aria-label="关于"
        onkeydown={(e) => {
          if (e.key === 'Escape') backupTooltipDismissed = true;
        }}
        onclick={onOpenAbout}
      >
        <svg aria-hidden="true" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">
          <circle cx="12" cy="12" r="9" />
          <line x1="12" y1="16" x2="12" y2="12" />
          <line x1="12" y1="8" x2="12.01" y2="8" />
        </svg>
      </button>
      <span
        aria-hidden="true"
        class="icon-hover-tooltip absolute bottom-full right-0 mb-1.5 px-2.5 py-1 rounded-lg border text-xs whitespace-nowrap shadow-md z-30"
        style="background: var(--m-card); border-color: var(--m-border); color: var(--m-fg);"
      >
        关于
      </span>
    </div>
  </div>
  </aside>
</div>
{/key}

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
    <div class="w-44 p-1.5 space-y-0.5 text-sm">
      <div
        class="px-2 pt-1.5 pb-2 mb-1 border-b flex items-center justify-between gap-1"
        style="border-color: var(--m-border);"
        role="radiogroup"
        aria-label="修改文件夹颜色"
      >
        {#each FOLDER_COLOR_PRESETS as preset (preset.id)}
          {@const picked = menuFolder.color === preset.value}
          <button
            type="button"
            role="radio"
            aria-checked={picked}
            aria-label={preset.label}
            class="w-3.5 h-3.5 rounded-full transition-transform hover:scale-115"
            style="
              background: {preset.value};
              box-shadow: {picked ? `0 0 0 2px var(--m-card), 0 0 0 3.5px ${preset.value}` : 'none'};
            "
            onclick={() => {
              const target = menuFolder;
              closeFolderMenu();
              if (target) onUpdateFolderColor(target.id, preset.value);
            }}
          ></button>
        {/each}
      </div>
      <button
        type="button"
        class="w-full px-2.5 py-1.5 rounded-lg flex items-center gap-2 text-left transition-colors hover:opacity-85"
        style="color: var(--m-fg);"
        onclick={() => {
          const target = menuFolder;
          closeFolderMenu();
          if (target) startRenameFolder(target);
        }}
      >
        <svg aria-hidden="true" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
          <path d="M12 20h9" />
          <path d="M16.5 3.5a2.121 2.121 0 0 1 3 3L7 19l-4 1 1-4L16.5 3.5z" />
        </svg>
        <span>重命名</span>
      </button>
      <button
        type="button"
        class="w-full px-2.5 py-1.5 rounded-lg flex items-center gap-2 text-left transition-colors hover:opacity-85"
        style="color: var(--m-danger);"
        onclick={() => {
          const target = menuFolder;
          closeFolderMenu();
          if (target) void requestDeleteFolder(target);
        }}
      >
        <svg aria-hidden="true" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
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
      <h1 id="delete-folder-title" class="text-base font-semibold mb-2">
        删除文件夹「{pendingDeleteFolder.name}」？
      </h1>
      <p class="text-sm leading-relaxed mb-5" style="color: var(--m-muted);">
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
          class="px-3.5 py-1.5 rounded-lg border text-sm font-medium transition-opacity hover:opacity-85"
          style="background: var(--m-hover); border-color: var(--m-border); color: var(--m-fg);"
        >
          取消
        </button>
        <button
          type="submit"
          value="confirm"
          class="px-3.5 py-1.5 rounded-lg text-sm font-medium transition-opacity hover:opacity-90"
          style="background: var(--m-danger); color: #ffffff;"
        >
          删除
        </button>
      </form>
    </div>
  {/if}
</dialog>
