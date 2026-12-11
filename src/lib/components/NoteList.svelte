<script lang="ts">
  import { escapeHtml, extractNoteMeta } from '../editor/markdown';
  import type { Folder, NavView, Note, SyncStatus, ThemePreference } from '../types';

  interface Props {
    notes: Note[];
    folders: Folder[];
    activeNav: NavView;
    isMobile: boolean;
    trashCount: number;
    theme: ThemePreference;
    syncStatus: SyncStatus;
    activeNoteId: string | null;
    searchQuery: string;
    appliedSearchQuery: string;
    pinnedOpen: boolean;
    onTogglePinnedOpen: () => void;
    onSelectNav: (nav: NavView) => void;
    onSearchChange: (q: string) => void;
    onSelectNote: (id: string) => void;
    onCreateNote: () => void;
    onTogglePin: (id: string) => void;
    onSoftDelete: (id: string) => void;
    onRestore: (id: string) => void;
    onPurge: (id: string) => void;
    onBatchSetPin: (ids: string[], pinned: boolean) => void;
    onBatchSoftDelete: (ids: string[]) => void;
    onBatchRestore: (ids: string[]) => void;
    onBatchPurge: (ids: string[]) => void;
    onEmptyTrash: () => void;
    onToggleSidebar: () => void;
    onExportBackup: () => void;
    onImportBackupFile: (file: File) => void;
    onCycleTheme: (origin?: { x: number; y: number }) => void;
    onOpenSyncDialog: () => void;
    onOpenFolderManager: () => void;
    onOpenAbout: () => void;
  }

  let {
    notes,
    folders,
    activeNav,
    isMobile,
    trashCount,
    theme,
    syncStatus,
    activeNoteId,
    searchQuery,
    appliedSearchQuery,
    pinnedOpen,
    onTogglePinnedOpen,
    onSelectNav,
    onSearchChange,
    onSelectNote,
    onCreateNote,
    onTogglePin,
    onSoftDelete,
    onRestore,
    onPurge,
    onBatchSetPin,
    onBatchSoftDelete,
    onBatchRestore,
    onBatchPurge,
    onEmptyTrash,
    onToggleSidebar,
    onExportBackup,
    onImportBackupFile,
    onCycleTheme,
    onOpenSyncDialog,
    onOpenFolderManager,
    onOpenAbout,
  }: Props = $props();

  let searchInputEl = $state<HTMLInputElement | null>(null);
  let backupFileInput = $state<HTMLInputElement | null>(null);
  let searchExpanded = $state(false);
  let mobileNavMenuOpen = $state(false);
  let mobileMoreMenuOpen = $state(false);

  const mobileIsSynced = $derived(
    syncStatus.configured && syncStatus.state === 'idle' && syncStatus.pending_count === 0
  );

  // Batch multi-select state
  let batchMode = $state(false);
  let selectedIds = $state<string[]>([]);
  let lastBatchClickedId: string | null = null;
  let prevNavForBatch: NavView | null = null;

  // Note card right-click context menu popover state
  let contextNote = $state<Note | null>(null);
  let contextPopoverEl = $state<HTMLDivElement | null>(null);
  let contextLeft = $state(16);
  let contextTop = $state(16);

  const supportsPopover =
    typeof HTMLElement !== 'undefined' && 'showPopover' in HTMLElement.prototype;

  function openNoteContextMenu(note: Note, e: MouseEvent): void {
    e.preventDefault();
    e.stopPropagation();
    // 移动端长按用于直接触发多选模式，不弹出桌面端右键菜单
    if (typeof window !== 'undefined' && window.innerWidth < 560) return;
    if (batchMode) return;
    window.getSelection()?.removeAllRanges();

    const menuWidth = 164;
    const menuHeight = 132;
    const margin = 8;

    let left = e.clientX;
    if (left + menuWidth > window.innerWidth - margin) {
      left = Math.max(margin, window.innerWidth - menuWidth - margin);
    }
    left = Math.max(margin, left);

    let top = e.clientY;
    if (top + menuHeight > window.innerHeight - margin) {
      top = Math.max(margin, window.innerHeight - menuHeight - margin);
    }
    top = Math.max(margin, top);

    contextLeft = Math.round(left);
    contextTop = Math.round(top);
    contextNote = note;

    if (contextPopoverEl && supportsPopover) {
      try {
        if (!contextPopoverEl.matches(':popover-open')) {
          contextPopoverEl.showPopover();
        }
      } catch {
        // Ignore if already open
      }
    }
  }

  function closeNoteContextMenu(): void {
    contextNote = null;
    if (contextPopoverEl && supportsPopover) {
      try {
        if (contextPopoverEl.matches(':popover-open')) {
          contextPopoverEl.hidePopover();
        }
      } catch {
        // Ignore if already closed
      }
    }
  }

  $effect(() => {
    if (!contextNote) return;
    const onDocPointerDown = (e: PointerEvent) => {
      if (contextPopoverEl && !contextPopoverEl.contains(e.target as Node)) {
        closeNoteContextMenu();
      }
    };
    const onWinKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        closeNoteContextMenu();
      }
    };
    document.addEventListener('pointerdown', onDocPointerDown);
    window.addEventListener('keydown', onWinKeyDown);
    return () => {
      document.removeEventListener('pointerdown', onDocPointerDown);
      window.removeEventListener('keydown', onWinKeyDown);
    };
  });

  $effect(() => {
    if (!mobileNavMenuOpen && !mobileMoreMenuOpen) return;
    const onWinKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        mobileNavMenuOpen = false;
        mobileMoreMenuOpen = false;
      }
    };
    window.addEventListener('keydown', onWinKeyDown);
    return () => {
      window.removeEventListener('keydown', onWinKeyDown);
    };
  });

  export function focusSearch(): void {
    mobileNavMenuOpen = false;
    mobileMoreMenuOpen = false;
    if (batchMode) exitBatchMode();
    searchExpanded = true;
    requestAnimationFrame(() => {
      searchInputEl?.focus();
      searchInputEl?.select();
    });
  }

  export function exitBatchMode(): void {
    batchMode = false;
    selectedIds = [];
    lastBatchClickedId = null;
  }

  export function dismissOverlays(): boolean {
    if (mobileMoreMenuOpen) {
      mobileMoreMenuOpen = false;
      return true;
    }
    if (mobileNavMenuOpen) {
      mobileNavMenuOpen = false;
      return true;
    }
    if (contextNote) {
      closeNoteContextMenu();
      return true;
    }
    if (batchMode) {
      exitBatchMode();
      return true;
    }
    return false;
  }

  function enterBatchMode(initialId?: string): void {
    mobileNavMenuOpen = false;
    mobileMoreMenuOpen = false;
    closeNoteContextMenu();
    closeSearch(false);
    batchMode = true;
    selectedIds = initialId ? [initialId] : [];
    lastBatchClickedId = initialId ?? null;
  }

  function toggleSelectNote(id: string, shiftKey = false): void {
    const orderedIds = [...pinnedNotes, ...regularNotes].map((n) => n.id);
    if (shiftKey && lastBatchClickedId && lastBatchClickedId !== id) {
      const fromIdx = orderedIds.indexOf(lastBatchClickedId);
      const toIdx = orderedIds.indexOf(id);
      if (fromIdx !== -1 && toIdx !== -1) {
        const [start, end] = fromIdx < toIdx ? [fromIdx, toIdx] : [toIdx, fromIdx];
        const nextSet = new Set(selectedIds);
        for (let i = start; i <= end; i += 1) {
          nextSet.add(orderedIds[i]);
        }
        selectedIds = Array.from(nextSet);
        lastBatchClickedId = id;
        return;
      }
    }

    if (selectedIdSet.has(id)) {
      selectedIds = selectedIds.filter((x) => x !== id);
    } else {
      selectedIds = [...selectedIds, id];
    }
    lastBatchClickedId = id;
  }

  function toggleSelectAll(): void {
    if (allSelected) {
      selectedIds = [];
    } else {
      selectedIds = [...pinnedNotes, ...regularNotes].map((n) => n.id);
    }
  }

  export function closeSearchIfOpen(): boolean {
    if (searchExpanded || searchQuery.length > 0) {
      closeSearch(true);
      return true;
    }
    return false;
  }

  function closeSearch(clear = false): void {
    if (clear && searchQuery) {
      onSearchChange('');
    }
    searchExpanded = false;
  }

  const isTrash = $derived(activeNav === 'trash');
  const isSearchOpen = $derived(searchExpanded || searchQuery.length > 0);

  // 常规列表按时间倒序（废纸篓按删除时间倒序）；置顶列表按置顶顺序倒序（最后置顶排最上）
  function comparePinnedOrder(a: Note, b: Note): number {
    const pinDiff = (b.pinned_at ?? b.updated_at) - (a.pinned_at ?? a.updated_at);
    return pinDiff !== 0 ? pinDiff : b.updated_at - a.updated_at;
  }

  const sortedNotes = $derived.by(() => {
    return [...notes].sort((a, b) => {
      if (isTrash) {
        return (b.deleted_at ?? b.updated_at) - (a.deleted_at ?? a.updated_at);
      }
      if (activeNav === 'pinned') {
        return comparePinnedOrder(a, b);
      }
      return b.updated_at - a.updated_at;
    });
  });

  const pinnedNotes = $derived(
    isTrash || activeNav === 'pinned'
      ? []
      : notes.filter((n) => n.is_pinned).sort(comparePinnedOrder)
  );
  const regularNotes = $derived(
    isTrash || activeNav === 'pinned' ? sortedNotes : sortedNotes.filter((n) => !n.is_pinned)
  );

  const selectedIdSet = $derived(new Set(selectedIds));
  const selectedCount = $derived(selectedIds.length);
  const totalDisplayedCount = $derived(pinnedNotes.length + regularNotes.length);
  const allSelected = $derived(totalDisplayedCount > 0 && selectedCount === totalDisplayedCount);

  $effect(() => {
    const nav = activeNav;
    if (prevNavForBatch !== null && prevNavForBatch !== nav && batchMode) {
      exitBatchMode();
    }
    prevNavForBatch = nav;
  });

  $effect(() => {
    if (!batchMode) return;
    const validIds = new Set(notes.map((n) => n.id));
    if (validIds.size === 0) {
      exitBatchMode();
      return;
    }
    const pruned = selectedIds.filter((id) => validIds.has(id));
    if (pruned.length !== selectedIds.length) {
      selectedIds = pruned;
    }
  });

  $effect(() => {
    if (!batchMode) return;
    const onWinKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && !document.querySelector('dialog[open]')) {
        e.preventDefault();
        exitBatchMode();
      }
    };
    window.addEventListener('keydown', onWinKeyDown);
    return () => {
      window.removeEventListener('keydown', onWinKeyDown);
    };
  });

  function togglePinnedOpen(): void {
    onTogglePinnedOpen();
  }

  function formatRelativeTime(ts: number): string {
    const diff = Date.now() - ts;
    const min = 60_000;
    const hour = 60 * min;
    const day = 24 * hour;
    if (diff < min) return '刚刚';
    if (diff < hour) return `${Math.floor(diff / min)} 分钟前`;
    const d = new Date(ts);
    const today = new Date();
    if (d.toDateString() === today.toDateString()) {
      return d.toTimeString().slice(0, 5);
    }
    const yesterday = new Date(Date.now() - day);
    if (d.toDateString() === yesterday.toDateString()) return '昨天';
    return `${d.getMonth() + 1}月${d.getDate()}日`;
  }

  function highlightMatch(text: string, q: string): string {
    const safe = escapeHtml(text);
    const term = q.trim();
    if (!term) return safe;
    const escaped = term.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
    return safe.replace(new RegExp(`(${escaped})`, 'gi'), '<mark class="search-hl">$1</mark>');
  }

  function getFolder(folderId: string | null): Folder | null {
    if (!folderId) return null;
    return folders.find((f) => f.id === folderId) ?? null;
  }

  const activeFolder = $derived(
    activeNav !== 'all' &&
      activeNav !== 'uncategorized' &&
      activeNav !== 'pinned' &&
      activeNav !== 'trash'
      ? (folders.find((f) => f.id === activeNav) ?? null)
      : null
  );

  const mobileNavTitle = $derived(
    activeNav === 'trash'
      ? '最近删除'
      : activeNav === 'pinned'
        ? '置顶备忘录'
        : activeNav === 'uncategorized'
          ? '未分类'
          : activeFolder
            ? activeFolder.name
            : '全部备忘录'
  );

  const selectedNotes = $derived(notes.filter((n) => selectedIdSet.has(n.id)));

  // 选中备忘录全置顶 -> 取消置顶；全未置顶 -> 置顶；混合选择 -> 不展示（取消）置顶
  const batchPinAction = $derived.by((): 'pin' | 'unpin' | null => {
    if (isTrash || selectedNotes.length === 0) return null;
    if (selectedNotes.every((n) => n.is_pinned)) return 'unpin';
    if (selectedNotes.every((n) => !n.is_pinned)) return 'pin';
    return null;
  });

  // 移动端左滑 + 长按多选交互状态（严格仅 <560px 生效）
  const SWIPE_OPEN_THRESHOLD = 52;
  const LONG_PRESS_MS = 420;
  let openSwipeNoteId = $state<string | null>(null);
  let dragSwipeNoteId = $state<string | null>(null);
  let dragSwipeOffset = $state(0);
  let swipeTouchStartX = 0;
  let swipeTouchStartY = 0;
  let swipeTouchBaseOffset = 0;
  let swipeTouchLastX = 0;
  let swipeTouchLastTime = 0;
  let swipeVelocityX = 0;
  let swipeDirectionLocked: 'horizontal' | 'vertical' | null = null;
  let swipeThresholdHapticFired = false;
  let swipeOverscrollHapticFired = false;
  let suppressClickAfterSwipeUntil = 0;
  let longPressTimer: ReturnType<typeof setTimeout> | null = null;

  function clearLongPressTimer(): void {
    if (longPressTimer) {
      clearTimeout(longPressTimer);
      longPressTimer = null;
    }
  }

  function triggerMobileHaptic(): void {
    if (typeof window === 'undefined') return;
    const bridge = (window as Window & { OneMemoNative?: { hapticTick?: () => void } }).OneMemoNative;
    if (bridge?.hapticTick) {
      try {
        bridge.hapticTick();
        return;
      } catch {
        // fall through to Web Vibration API
      }
    }
    try {
      navigator.vibrate?.(10);
    } catch {
      // ignore unsupported browsers
    }
  }

  function swipeActionWidth(note: Note): number {
    // 2 个圆角操作块 + 6px 间距 + 左侧 8px 呼吸留白
    return note.deleted_at ? 162 : 158;
  }

  function getSwipeOffset(note: Note): number {
    if (batchMode) return 0;
    if (dragSwipeNoteId === note.id) return dragSwipeOffset;
    if (openSwipeNoteId === note.id) return swipeActionWidth(note);
    return 0;
  }

  function handleSwipeTouchStart(note: Note, e: TouchEvent): void {
    clearLongPressTimer();
    if (batchMode || typeof window === 'undefined' || window.innerWidth >= 560) return;
    if (e.touches.length !== 1) return;
    const touch = e.touches[0];
    // 避让系统左边缘返回手势区域
    if (touch.clientX < 28 && openSwipeNoteId !== note.id) return;

    const hadOtherOpen = Boolean(openSwipeNoteId && openSwipeNoteId !== note.id);
    if (hadOtherOpen) {
      openSwipeNoteId = null;
    }

    swipeTouchStartX = touch.clientX;
    swipeTouchStartY = touch.clientY;
    swipeTouchLastX = touch.clientX;
    swipeTouchLastTime = e.timeStamp || performance.now();
    swipeVelocityX = 0;
    swipeTouchBaseOffset = openSwipeNoteId === note.id ? swipeActionWidth(note) : 0;
    swipeDirectionLocked = null;
    swipeThresholdHapticFired = swipeTouchBaseOffset >= SWIPE_OPEN_THRESHOLD;
    swipeOverscrollHapticFired = false;

    // 移动端长按备忘录卡片直接触发多选模式（已左滑展开时不触发）
    if (swipeTouchBaseOffset === 0 && !hadOtherOpen) {
      const targetId = note.id;
      longPressTimer = setTimeout(() => {
        longPressTimer = null;
        if (batchMode || swipeDirectionLocked !== null) return;
        swipeTouchLastTime = 0;
        openSwipeNoteId = null;
        dragSwipeNoteId = null;
        dragSwipeOffset = 0;
        suppressClickAfterSwipeUntil = performance.now() + 500;
        triggerMobileHaptic();
        enterBatchMode(targetId);
      }, LONG_PRESS_MS);
    }
  }

  function handleSwipeTouchMove(note: Note, e: TouchEvent): void {
    if (batchMode || typeof window === 'undefined' || window.innerWidth >= 560) return;
    if (e.touches.length !== 1 || swipeTouchLastTime === 0) return;
    const touch = e.touches[0];
    const dx = touch.clientX - swipeTouchStartX;
    const dy = touch.clientY - swipeTouchStartY;

    if (Math.abs(dx) > 8 || Math.abs(dy) > 8) {
      clearLongPressTimer();
    }

    if (swipeDirectionLocked === null) {
      if (Math.abs(dx) < 7 && Math.abs(dy) < 7) return;
      if (Math.abs(dx) > Math.abs(dy) * 1.15) {
        // 卡片未展开且向右滑动时不劫持，避免干扰系统边缘返回
        if (swipeTouchBaseOffset === 0 && dx > 0) {
          swipeDirectionLocked = 'vertical';
          return;
        }
        swipeDirectionLocked = 'horizontal';
        dragSwipeNoteId = note.id;
      } else {
        swipeDirectionLocked = 'vertical';
        if (openSwipeNoteId) openSwipeNoteId = null;
        return;
      }
    }

    if (swipeDirectionLocked !== 'horizontal') return;

    const now = e.timeStamp || performance.now();
    const dt = Math.max(1, now - swipeTouchLastTime);
    swipeVelocityX = (touch.clientX - swipeTouchLastX) / dt;
    swipeTouchLastX = touch.clientX;
    swipeTouchLastTime = now;

    const maxW = swipeActionWidth(note);
    const raw = swipeTouchBaseOffset - dx;
    let nextOffset = 0;
    if (raw <= 0) {
      nextOffset = 0;
    } else if (raw <= maxW) {
      nextOffset = raw;
    } else {
      // 超过操作区宽度时增加自然橡皮筋阻尼（回弹手感）
      nextOffset = maxW + Math.min(34, (raw - maxW) * 0.28);
    }

    dragSwipeOffset = nextOffset;

    if (!swipeThresholdHapticFired && nextOffset >= SWIPE_OPEN_THRESHOLD) {
      swipeThresholdHapticFired = true;
      triggerMobileHaptic();
    } else if (swipeThresholdHapticFired && nextOffset < SWIPE_OPEN_THRESHOLD - 18) {
      swipeThresholdHapticFired = false;
    }

    if (!swipeOverscrollHapticFired && nextOffset >= maxW + 18) {
      swipeOverscrollHapticFired = true;
      triggerMobileHaptic();
    }
  }

  function handleSwipeTouchEnd(note: Note): void {
    clearLongPressTimer();
    swipeTouchLastTime = 0;
    if (swipeDirectionLocked !== 'horizontal' || dragSwipeNoteId !== note.id) {
      swipeDirectionLocked = null;
      return;
    }

    const offset = dragSwipeOffset;
    const shouldOpen =
      swipeVelocityX < -0.35
        ? true
        : swipeVelocityX > 0.35
          ? false
          : offset >= SWIPE_OPEN_THRESHOLD;

    if (shouldOpen && !swipeThresholdHapticFired) {
      triggerMobileHaptic();
    }

    openSwipeNoteId = shouldOpen ? note.id : null;
    dragSwipeNoteId = null;
    dragSwipeOffset = 0;
    swipeDirectionLocked = null;
    suppressClickAfterSwipeUntil = performance.now() + 260;
  }

  function closeSwipeContainer(target: EventTarget | null): void {
    openSwipeNoteId = null;
    dragSwipeNoteId = null;
    dragSwipeOffset = 0;
    if (!(target instanceof HTMLElement)) return;
    const scroller = target.closest<HTMLElement>('.swipe-reveal');
    scroller?.scrollTo({ left: 0, behavior: 'smooth' });
  }
</script>

<section
  class="w-full pane-list shrink-0 flex flex-col border-r-0 min-[560px]:border-r h-full relative"
  style="background: var(--m-list); border-color: var(--m-border);"
>
  <!-- Hidden Backup File Input for Mobile Overflow Menu Import -->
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

  <!-- Top Bar (Batch Mode Bar OR Apple Notes Minimalist Header) -->
  {#if batchMode}
    <div class="min-h-[52px] min-[560px]:min-h-12 px-3.5 min-[560px]:px-3 flex items-center justify-between gap-2 shrink-0 border-b" style="border-color: var(--m-border);">
      <button
        type="button"
        class="touch-btn inline-flex items-center gap-2 text-[15px] min-[560px]:text-sm font-medium transition-opacity hover:opacity-80"
        style="color: var(--m-fg);"
        onclick={toggleSelectAll}
      >
        <span
          class="w-5 h-5 min-[560px]:w-[18px] min-[560px]:h-[18px] rounded-full border-[1.6px] inline-flex items-center justify-center shrink-0 transition-colors"
          style="
            border-color: {allSelected ? 'var(--m-accent)' : 'color-mix(in srgb, var(--m-muted) 65%, transparent)'};
            background: {allSelected ? 'var(--m-accent)' : 'transparent'};
            color: #ffffff;
          "
        >
          {#if allSelected}
            <svg aria-hidden="true" width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="3" stroke-linecap="round" stroke-linejoin="round">
              <polyline points="20 6 9 17 4 12" />
            </svg>
          {/if}
        </span>
        <span>{allSelected ? '取消全选' : '全选'}</span>
      </button>

      <button
        type="button"
        class="touch-btn px-2.5 min-[560px]:px-2 py-1 rounded-lg text-[15px] min-[560px]:text-sm font-medium transition-opacity hover:opacity-80"
        style="color: var(--m-accent);"
        onclick={exitBatchMode}
      >
        完成
      </button>
    </div>
  {:else}
    <div class="min-h-[56px] min-[560px]:min-h-12 px-3.5 min-[560px]:px-2.5 flex items-center gap-1 shrink-0">
      <div class="relative flex-1 min-w-0 h-11 min-[560px]:h-9 flex items-center">
        <!-- Default Actions Layer (Desktop Sidebar Toggle / Mobile Title + Right Actions) -->
        <div
          class="search-header-actions w-full flex items-center justify-between gap-1.5"
          class:search-open={isSearchOpen}
          inert={isSearchOpen}
        >
          <div class="flex items-center gap-1 min-w-0">
            <!-- Desktop-Only Sidebar Toggle (Left half filled with green/yellow for cloud sync status) -->
            <button
              type="button"
              class="hidden min-[560px]:flex touch-btn items-center justify-center rounded-lg transition-colors shrink-0"
              style="color: var(--m-muted);"
              aria-label={syncStatus.configured
                ? `展开或收起文件夹栏（云端${mobileIsSynced ? '已同步' : '待同步'}）`
                : '展开或收起文件夹栏'}
              onclick={onToggleSidebar}
            >
              <svg aria-hidden="true" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8">
                {#if syncStatus.configured}
                  <path
                    d="M5 3H9V21H5A2 2 0 0 1 3 19V5A2 2 0 0 1 5 3Z"
                    stroke="none"
                    fill={mobileIsSynced ? 'var(--m-success)' : 'var(--m-warn)'}
                    class:animate-pulse={syncStatus.state === 'syncing'}
                  />
                {/if}
                <rect x="3" y="3" width="18" height="18" rx="2" />
                <line x1="9" y1="3" x2="9" y2="21" />
              </svg>
            </button>

            <!-- Mobile-Only Interactive Folder Switcher Title (Enlarged Title + Selected Category Count Only) -->
            <button
              type="button"
              class="min-[560px]:hidden flex items-center gap-1.5 min-w-0 py-1.5 pl-0.5 pr-2 -ml-0.5 rounded-xl transition-colors active:opacity-75"
              style="background: {mobileNavMenuOpen ? 'var(--m-hover)' : 'transparent'};"
              aria-label="切换文件夹分类"
              aria-haspopup="menu"
              aria-expanded={mobileNavMenuOpen}
              onclick={() => {
                openSwipeNoteId = null;
                mobileMoreMenuOpen = false;
                mobileNavMenuOpen = !mobileNavMenuOpen;
              }}
            >
              {#if activeFolder?.color}
                <span
                  aria-hidden="true"
                  class="w-2.5 h-2.5 rounded-full shrink-0"
                  style="background: {activeFolder.color};"
                ></span>
              {/if}
              <h1 class="text-[22px] font-bold tracking-tight leading-tight truncate" style="color: var(--m-fg);">
                {mobileNavTitle}
              </h1>
              <span class="text-[13px] font-medium tabular-nums shrink-0 mt-0.5" style="color: var(--m-muted);">
                {notes.length}
              </span>
              {#if syncStatus.configured}
                <span
                  aria-label={mobileIsSynced ? '云端已同步' : '云端待同步'}
                  class="sync-status-dot ml-0.5 mt-0.5 shrink-0"
                  class:sync-status-dot-pulse={syncStatus.state === 'syncing'}
                  style="--sync-dot-color: {mobileIsSynced ? 'var(--m-success)' : 'var(--m-warn)'};"
                ></span>
              {/if}
              <svg
                aria-hidden="true"
                width="17"
                height="17"
                viewBox="0 0 24 24"
                fill="none"
                stroke="currentColor"
                stroke-width="2.2"
                class="shrink-0 mt-0.5 transition-transform duration-150 {mobileNavMenuOpen ? 'rotate-180' : ''}"
                style="color: var(--m-muted);"
              >
                <polyline points="6 9 12 15 18 9" />
              </svg>
            </button>
          </div>

          <div class="flex items-center gap-0.5 min-[560px]:gap-1 shrink-0">
            {#if isTrash && notes.length > 0}
              <button
                type="button"
                class="order-first min-[560px]:order-last touch-btn px-2.5 py-1 rounded-xl min-[560px]:rounded-lg text-[13px] font-medium mr-0.5 min-[560px]:mr-0"
                style="background: color-mix(in srgb, var(--m-danger) 12%, transparent); color: var(--m-danger);"
                onclick={onEmptyTrash}
              >
                清空
              </button>
            {/if}

            <button
              type="button"
              class="mobile-header-icon-btn touch-btn flex items-center justify-center rounded-xl min-[560px]:rounded-lg transition-colors"
              aria-label="搜索"
              onclick={focusSearch}
            >
              <svg aria-hidden="true" class="w-[22px] h-[22px] min-[560px]:w-[18px] min-[560px]:h-[18px]" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                <circle cx="11" cy="11" r="8" />
                <line x1="21" y1="21" x2="16.65" y2="16.65" />
              </svg>
            </button>

            <!-- Mobile-Only Vertical Overflow Menu Trigger (⋮) -->
            <button
              type="button"
              class="min-[560px]:hidden mobile-header-icon-btn touch-btn flex items-center justify-center rounded-xl transition-colors -mr-1.5"
              style="background: {mobileMoreMenuOpen ? 'var(--m-hover)' : 'transparent'};"
              aria-label="更多功能"
              aria-haspopup="menu"
              aria-expanded={mobileMoreMenuOpen}
              onclick={() => {
                openSwipeNoteId = null;
                mobileNavMenuOpen = false;
                mobileMoreMenuOpen = !mobileMoreMenuOpen;
              }}
            >
              <svg aria-hidden="true" class="w-[22px] h-[22px]" viewBox="0 0 24 24" fill="currentColor">
                <circle cx="12" cy="5.5" r="1.75" />
                <circle cx="12" cy="12" r="1.75" />
                <circle cx="12" cy="18.5" r="1.75" />
              </svg>
            </button>
          </div>
        </div>

        <!-- Animated Expanding Search Input Layer -->
        <div
          class="search-expand-bar absolute inset-0 flex items-center gap-2.5 min-[560px]:gap-0"
          class:open={isSearchOpen}
          inert={!isSearchOpen}
        >
          <div class="relative flex-1 min-w-0 flex items-center">
            <svg
              aria-hidden="true"
              class="absolute left-3.5 min-[560px]:left-2.5 pointer-events-none w-[17px] h-[17px] min-[560px]:w-4 min-[560px]:h-4"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              stroke-width="2"
              stroke-linecap="round"
              stroke-linejoin="round"
              style="color: var(--m-muted);"
            >
              <circle cx="11" cy="11" r="8" />
              <line x1="21" y1="21" x2="16.65" y2="16.65" />
            </svg>
            <input
              bind:this={searchInputEl}
              value={searchQuery}
              type="search"
              enterkeyhint="search"
              aria-label="搜索"
              placeholder="搜索备忘录"
              class="mobile-search-input w-full pl-10 min-[560px]:pl-9 pr-9 min-[560px]:pr-8 py-2 min-[560px]:py-1.5 rounded-full min-[560px]:rounded-lg text-base min-[560px]:text-sm border outline-none transition-colors"
              style="background: var(--m-card); border-color: var(--m-accent); color: var(--m-fg);"
              oninput={(e) => onSearchChange((e.currentTarget as HTMLInputElement).value)}
              onkeydown={(e) => {
                if (e.key === 'Escape') {
                  e.preventDefault();
                  closeSearch(true);
                }
              }}
              onblur={() => {
                if (!isMobile && !searchQuery.trim()) {
                  searchExpanded = false;
                }
              }}
            />
            <!-- Mobile Clear Query Button (shown only when input has text) -->
            {#if searchQuery.length > 0}
              <button
                type="button"
                class="min-[560px]:hidden absolute right-2 w-6 h-6 rounded-full flex items-center justify-center transition-opacity active:opacity-70"
                style="background: color-mix(in srgb, var(--m-muted) 22%, transparent); color: var(--m-muted);"
                aria-label="清空搜索内容"
                onmousedown={(e) => e.preventDefault()}
                onclick={() => {
                  onSearchChange('');
                  searchInputEl?.focus();
                }}
              >
                <svg aria-hidden="true" width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round">
                  <line x1="18" y1="6" x2="6" y2="18" />
                  <line x1="6" y1="6" x2="18" y2="18" />
                </svg>
              </button>
            {/if}
            <!-- Desktop Close Search Button (Unchanged on >= 560px) -->
            <button
              type="button"
              class="hidden min-[560px]:flex absolute right-1.5 p-1 rounded-lg hover:opacity-80"
              style="color: var(--m-muted);"
              aria-label="关闭搜索"
              onmousedown={(e) => e.preventDefault()}
              onclick={() => closeSearch(true)}
            >
              <svg aria-hidden="true" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                <line x1="18" y1="6" x2="6" y2="18" />
                <line x1="6" y1="6" x2="18" y2="18" />
              </svg>
            </button>
          </div>

          <!-- Mobile-Only Cancel Button (Right of Rounded Search Input) -->
          <button
            type="button"
            class="min-[560px]:hidden shrink-0 touch-btn px-1.5 -mr-1 text-[15px] font-medium transition-opacity active:opacity-65"
            style="color: var(--m-accent);"
            onmousedown={(e) => e.preventDefault()}
            onclick={() => closeSearch(true)}
          >
            取消
          </button>
        </div>
      </div>

      {#if !isTrash}
        <button
          type="button"
          data-keep-draft="true"
          class="hidden min-[560px]:flex touch-btn items-center justify-center rounded-lg shrink-0 transition-colors hover:opacity-80"
          style="color: var(--m-accent);"
          aria-label="新建备忘录"
          onclick={() => onCreateNote()}
        >
          <svg aria-hidden="true" width="19" height="19" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round">
            <line x1="12" y1="5" x2="12" y2="19" />
            <line x1="5" y1="12" x2="19" y2="12" />
          </svg>
        </button>
      {/if}
    </div>
  {/if}

  <!-- Mobile-Only Folder Switcher Dropdown (Narrower, No Item Counts) -->
  {#if mobileNavMenuOpen && !batchMode}
    <button
      type="button"
      class="min-[560px]:hidden fixed inset-0 z-30 bg-black/15"
      aria-label="关闭分类选择菜单"
      onclick={() => (mobileNavMenuOpen = false)}
    ></button>
    <div
      role="menu"
      aria-label="选择备忘录分类"
      class="min-[560px]:hidden mobile-dropdown-enter absolute top-[56px] left-3.5 z-40 w-[172px] max-w-[calc(100vw-28px)] max-h-[min(62dvh,380px)] overflow-y-auto thin-scroll rounded-2xl border p-1.5 shadow-2xl space-y-0.5 text-[15px]"
      style="background: var(--m-card); border-color: var(--m-border);"
    >
      <button
        type="button"
        role="menuitemradio"
        aria-checked={activeNav === 'all'}
        class="w-full min-h-[44px] px-3 py-2 rounded-xl flex items-center justify-between gap-2 text-left transition-colors"
        style="background: {activeNav === 'all' ? 'var(--m-active)' : 'transparent'}; color: {activeNav === 'all' ? 'var(--m-fg)' : 'var(--m-muted)'}; font-weight: {activeNav === 'all' ? '500' : '400'};"
        onclick={() => {
          mobileNavMenuOpen = false;
          onSelectNav('all');
        }}
      >
        <span class="flex items-center gap-2.5 min-w-0">
          <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" class="shrink-0">
            <path d="M4 6h16M4 12h16M4 18h10" />
          </svg>
          <span class="truncate">全部备忘录</span>
        </span>
        {#if activeNav === 'all'}
          <svg aria-hidden="true" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" class="shrink-0" style="color: var(--m-accent);">
            <polyline points="20 6 9 17 4 12" />
          </svg>
        {/if}
      </button>

      <button
        type="button"
        role="menuitemradio"
        aria-checked={activeNav === 'uncategorized'}
        class="w-full min-h-[44px] px-3 py-2 rounded-xl flex items-center justify-between gap-2 text-left transition-colors"
        style="background: {activeNav === 'uncategorized' ? 'var(--m-active)' : 'transparent'}; color: {activeNav === 'uncategorized' ? 'var(--m-fg)' : 'var(--m-muted)'}; font-weight: {activeNav === 'uncategorized' ? '500' : '400'};"
        onclick={() => {
          mobileNavMenuOpen = false;
          onSelectNav('uncategorized');
        }}
      >
        <span class="flex items-center gap-2.5 min-w-0">
          <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" class="shrink-0">
            <path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z" />
            <polyline points="14 2 14 8 20 8" />
          </svg>
          <span class="truncate">未分类</span>
        </span>
        {#if activeNav === 'uncategorized'}
          <svg aria-hidden="true" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" class="shrink-0" style="color: var(--m-accent);">
            <polyline points="20 6 9 17 4 12" />
          </svg>
        {/if}
      </button>

      {#if folders.length > 0}
        <hr aria-hidden="true" class="my-1 border-0 border-t" style="border-color: var(--m-border);" />
        {#each folders as f (f.id)}
          <button
            type="button"
            role="menuitemradio"
            aria-checked={activeNav === f.id}
            class="w-full min-h-[44px] px-3 py-2 rounded-xl flex items-center justify-between gap-2 text-left transition-colors"
            style="background: {activeNav === f.id ? 'var(--m-active)' : 'transparent'}; color: {activeNav === f.id ? 'var(--m-fg)' : 'var(--m-muted)'}; font-weight: {activeNav === f.id ? '500' : '400'};"
            onclick={() => {
              mobileNavMenuOpen = false;
              onSelectNav(f.id);
            }}
          >
            <span class="flex items-center gap-2.5 min-w-0">
              <svg
                aria-hidden="true"
                width="16"
                height="16"
                viewBox="0 0 24 24"
                fill={f.color ? 'currentColor' : 'none'}
                fill-opacity={f.color ? '0.2' : '0'}
                stroke="currentColor"
                stroke-width="1.9"
                class="shrink-0"
                style="color: {f.color ?? 'currentColor'};"
              >
                <path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z" />
              </svg>
              <span class="truncate">{f.name}</span>
            </span>
            {#if activeNav === f.id}
              <svg aria-hidden="true" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" class="shrink-0" style="color: var(--m-accent);">
                <polyline points="20 6 9 17 4 12" />
              </svg>
            {/if}
          </button>
        {/each}
      {/if}
    </div>
  {/if}

  <!-- Mobile-Only Vertical Overflow Menu (管理文件夹 / 垃圾篓 / 同步 / 导入 / 导出 / 皮肤 / 关于) -->
  {#if mobileMoreMenuOpen && !batchMode}
    <button
      type="button"
      class="min-[560px]:hidden fixed inset-0 z-30 bg-black/15"
      aria-label="关闭更多功能菜单"
      onclick={() => (mobileMoreMenuOpen = false)}
    ></button>
    <div
      role="menu"
      aria-label="更多功能"
      class="min-[560px]:hidden mobile-dropdown-enter absolute top-[56px] right-3.5 z-40 w-[168px] max-w-[calc(100vw-28px)] rounded-2xl border p-1.5 shadow-2xl space-y-0.5 text-[15px]"
      style="background: var(--m-card); border-color: var(--m-border); color: var(--m-fg);"
    >
      <button
        type="button"
        role="menuitem"
        class="w-full min-h-[44px] px-3 py-2 rounded-xl flex items-center gap-2.5 text-left transition-colors active:opacity-75"
        style="color: var(--m-fg);"
        onclick={() => {
          mobileMoreMenuOpen = false;
          onOpenFolderManager();
        }}
      >
        <svg aria-hidden="true" width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" class="shrink-0" style="color: var(--m-muted);">
          <path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z" />
          <path d="M12 11v6M9 14h6" />
        </svg>
        <span class="truncate">管理文件夹</span>
      </button>

      <button
        type="button"
        role="menuitem"
        class="w-full min-h-[44px] px-3 py-2 rounded-xl flex items-center justify-between gap-2 text-left transition-colors active:opacity-75"
        style="background: {isTrash ? 'var(--m-active)' : 'transparent'}; color: {isTrash ? 'var(--m-accent)' : 'var(--m-fg)'};"
        onclick={() => {
          mobileMoreMenuOpen = false;
          onSelectNav('trash');
        }}
      >
        <span class="flex items-center gap-2.5 min-w-0">
          <svg aria-hidden="true" width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" class="shrink-0" style="color: {isTrash ? 'var(--m-accent)' : 'var(--m-muted)'};">
            <polyline points="3 6 5 6 21 6" />
            <path d="M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6" />
            <path d="M10 11v6M14 11v6" />
            <path d="M9 6V4a1 1 0 0 1 1-1h4a1 1 0 0 1 1 1v2" />
          </svg>
          <span class="truncate">垃圾篓</span>
        </span>
        {#if trashCount > 0}
          <span class="text-xs font-medium tabular-nums shrink-0" style="color: {isTrash ? 'var(--m-accent)' : 'var(--m-muted)'};">
            {trashCount}
          </span>
        {/if}
      </button>

      <hr aria-hidden="true" class="my-1 border-0 border-t" style="border-color: var(--m-border);" />

      <button
        type="button"
        role="menuitem"
        class="w-full min-h-[44px] px-3 py-2 rounded-xl flex items-center gap-2.5 text-left transition-colors active:opacity-75"
        style="color: var(--m-fg);"
        onclick={() => {
          mobileMoreMenuOpen = false;
          onOpenSyncDialog();
        }}
      >
        <svg
          aria-hidden="true"
          class:animate-pulse={syncStatus.state === 'syncing'}
          width="17"
          height="17"
          viewBox="0 0 24 24"
          fill="currentColor"
          stroke="currentColor"
          stroke-width="1.4"
          stroke-linecap="round"
          stroke-linejoin="round"
          class="shrink-0"
          style="color: {mobileIsSynced ? 'var(--m-success)' : 'var(--m-accent)'};"
        >
          <path d="M17.5 19H9a7 7 0 1 1 6.71-9h1.79a4.5 4.5 0 1 1 0 9Z" />
        </svg>
        <span class="truncate">同步</span>
      </button>

      <button
        type="button"
        role="menuitem"
        class="w-full min-h-[44px] px-3 py-2 rounded-xl flex items-center gap-2.5 text-left transition-colors active:opacity-75"
        style="color: var(--m-fg);"
        onclick={() => {
          mobileMoreMenuOpen = false;
          backupFileInput?.click();
        }}
      >
        <svg aria-hidden="true" width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" class="shrink-0" style="color: var(--m-muted);">
          <path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" />
          <polyline points="17 8 12 3 7 8" />
          <line x1="12" y1="3" x2="12" y2="15" />
        </svg>
        <span class="truncate">导入</span>
      </button>

      <button
        type="button"
        role="menuitem"
        class="w-full min-h-[44px] px-3 py-2 rounded-xl flex items-center gap-2.5 text-left transition-colors active:opacity-75"
        style="color: var(--m-fg);"
        onclick={() => {
          mobileMoreMenuOpen = false;
          onExportBackup();
        }}
      >
        <svg aria-hidden="true" width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" class="shrink-0" style="color: var(--m-muted);">
          <path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" />
          <polyline points="7 10 12 15 17 10" />
          <line x1="12" y1="15" x2="12" y2="3" />
        </svg>
        <span class="truncate">导出</span>
      </button>

      <hr aria-hidden="true" class="my-1 border-0 border-t" style="border-color: var(--m-border);" />

      <button
        type="button"
        role="menuitem"
        class="w-full min-h-[44px] px-3 py-2 rounded-xl flex items-center gap-2.5 text-left transition-colors active:opacity-75"
        style="color: var(--m-fg);"
        onclick={(e) => {
          const rect = (e.currentTarget as HTMLButtonElement).getBoundingClientRect();
          onCycleTheme({
            x: rect.left + rect.width / 2,
            y: rect.top + rect.height / 2,
          });
        }}
      >
        {#if theme === 'light'}
          <svg aria-hidden="true" width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" class="shrink-0" style="color: var(--m-muted);">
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
          <svg aria-hidden="true" width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" class="shrink-0" style="color: var(--m-muted);">
            <path d="M21 12.79A9 9 0 1 1 11.21 3 7 7 0 0 0 21 12.79z" />
          </svg>
        {:else}
          <svg aria-hidden="true" width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" class="shrink-0" style="color: var(--m-muted);">
            <circle cx="12" cy="12" r="9" />
            <path d="M12 3a9 9 0 0 1 0 18z" fill="currentColor" stroke="none" />
          </svg>
        {/if}
        <span class="truncate">皮肤</span>
      </button>

      <button
        type="button"
        role="menuitem"
        class="w-full min-h-[44px] px-3 py-2 rounded-xl flex items-center gap-2.5 text-left transition-colors active:opacity-75"
        style="color: var(--m-fg);"
        onclick={() => {
          mobileMoreMenuOpen = false;
          onOpenAbout();
        }}
      >
        <svg aria-hidden="true" width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" class="shrink-0" style="color: var(--m-muted);">
          <circle cx="12" cy="12" r="9" />
          <line x1="12" y1="16" x2="12" y2="12" />
          <line x1="12" y1="8" x2="12.01" y2="8" />
        </svg>
        <span class="truncate">关于</span>
      </button>
    </div>
  {/if}

  {#if isTrash && !(isMobile && isSearchOpen)}
    <div class="mx-3.5 min-[560px]:mx-3 mb-2.5 min-[560px]:mb-2 px-3 py-2 rounded-xl min-[560px]:rounded-lg text-[13px]" style="background: var(--m-hover); color: var(--m-muted);">
      已删除的备忘录将在 30 天后自动永久清理。左滑卡片可快速恢复或彻底删除。
    </div>
  {/if}

  <!-- Notes Scroll List (Touch-Physics Rounded Swipe-to-Reveal on Mobile + Right-Click Context Menu on Desktop) -->
  <div
    class="flex-1 overflow-y-auto thin-scroll px-3 min-[560px]:px-2 pt-1 min-[560px]:pt-0 pb-28 min-[560px]:pb-4 space-y-2 min-[560px]:space-y-1"
    onscroll={() => {
      clearLongPressTimer();
      if (contextNote) closeNoteContextMenu();
      if (openSwipeNoteId && !dragSwipeNoteId) openSwipeNoteId = null;
    }}
  >
    {#if isMobile && isSearchOpen && (!searchQuery.trim() || !appliedSearchQuery.trim())}
      <!-- 移动端点击搜索后默认保持空白，待关键词搜索生效后再展示结果 -->
    {:else if notes.length === 0}
      <div class="py-16 min-[560px]:py-14 px-6 min-[560px]:px-4 text-center text-[15px] min-[560px]:text-sm" style="color: var(--m-muted);">
        {searchQuery ? '未找到匹配的备忘录' : isTrash ? '废纸篓是空的' : '还没有备忘录，点击 + 开始记录'}
      </div>
    {:else}
      {#snippet noteCard(note: Note)}
        {@const meta = extractNoteMeta(note.content)}
        {@const selected = batchMode ? selectedIdSet.has(note.id) : note.id === activeNoteId}
        {@const folder = activeNav === 'all' || activeNav === 'pinned' ? getFolder(note.folder_id) : null}
        {@const swipeOffset = getSwipeOffset(note)}
        {@const isDraggingSwipe = dragSwipeNoteId === note.id}
        {@const isOpenSwipe = openSwipeNoteId === note.id}
        {@const swipeMaxW = swipeActionWidth(note)}
        {@const swipeProgress = Math.min(1, swipeOffset / swipeMaxW)}

        <div class={batchMode ? '' : 'swipe-reveal'}>
          <!-- svelte-ignore a11y_click_events_have_key_events -->
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div
            class="swipe-reveal-content note-card-surface mobile-note-card rounded-2xl min-[560px]:rounded-xl px-4 py-3.5 min-[560px]:px-3 min-[560px]:py-2.5 transition-colors select-none flex items-start gap-3 min-[560px]:gap-2.5"
            class:mobile-note-card-selected={batchMode ? selected : false}
            class:mobile-swipe-dragging={isDraggingSwipe}
            class:mobile-swipe-spring={!isDraggingSwipe}
            class:mobile-swipe-open={isOpenSwipe}
            style="
              --note-bg: {selected ? 'var(--m-active)' : contextNote?.id === note.id ? 'var(--m-hover)' : 'var(--m-list)'};
              {swipeOffset > 0 ? `transform: translate3d(-${swipeOffset}px, 0, 0);` : ''}
            "
            ontouchstart={(e) => handleSwipeTouchStart(note, e)}
            ontouchmove={(e) => handleSwipeTouchMove(note, e)}
            ontouchend={() => handleSwipeTouchEnd(note)}
            ontouchcancel={() => handleSwipeTouchEnd(note)}
            onmousedown={(e) => {
              if (e.button === 2) e.preventDefault();
            }}
            onclick={(e) => {
              if (performance.now() < suppressClickAfterSwipeUntil) return;
              if (openSwipeNoteId) {
                openSwipeNoteId = null;
                return;
              }
              if (batchMode) {
                toggleSelectNote(note.id, e.shiftKey);
              } else {
                onSelectNote(note.id);
              }
            }}
            oncontextmenu={(e) => openNoteContextMenu(note, e)}
          >
            {#if batchMode}
              <span
                aria-hidden="true"
                class="mt-0.5 w-5 h-5 min-[560px]:w-[18px] min-[560px]:h-[18px] rounded-full border-[1.6px] inline-flex items-center justify-center shrink-0 transition-colors"
                style="
                  border-color: {selected ? 'var(--m-accent)' : 'color-mix(in srgb, var(--m-muted) 65%, transparent)'};
                  background: {selected ? 'var(--m-accent)' : 'transparent'};
                  color: #ffffff;
                "
              >
                {#if selected}
                  <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="3" stroke-linecap="round" stroke-linejoin="round">
                    <polyline points="20 6 9 17 4 12" />
                  </svg>
                {/if}
              </span>
            {/if}

            <div class="flex-1 min-w-0">
              <div class="flex items-center gap-1.5 min-w-0 {meta.summary ? 'mb-1 min-[560px]:mb-0.5' : 'mb-2 min-[560px]:mb-1.5'}">
                {#if note.is_pinned && !note.deleted_at}
                  <svg
                    aria-hidden="true"
                    viewBox="0 0 24 24"
                    class="w-[18px] h-[18px] min-[560px]:w-[13px] min-[560px]:h-[13px] shrink-0"
                    style="color: var(--m-accent);"
                  >
                    <path
                      d="M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1z"
                      fill="currentColor"
                    />
                    <path
                      d="M12 17v5"
                      fill="none"
                      stroke="currentColor"
                      stroke-width="2.2"
                      stroke-linecap="round"
                    />
                  </svg>
                {/if}
                <span class="text-[15.5px] min-[560px]:text-sm font-semibold truncate leading-snug" style="color: var(--m-fg);">
                  {@html highlightMatch(meta.title, searchQuery)}
                </span>
              </div>

              {#if meta.summary}
                <div class="text-[13.5px] min-[560px]:text-[13px] line-clamp-2 min-[560px]:line-clamp-1 leading-relaxed min-[560px]:leading-normal mb-2 min-[560px]:mb-1.5" style="color: var(--m-muted);">
                  {@html highlightMatch(meta.summary, searchQuery)}
                </div>
              {/if}

              <div class="flex items-center justify-between gap-2 text-xs" style="color: var(--m-muted);">
                <span class="tabular-nums shrink-0 opacity-80">{formatRelativeTime(note.updated_at)}</span>

                {#if note.deleted_at}
                  <span class="opacity-75 shrink-0">30 天内可恢复</span>
                {:else if folder}
                  <span class="inline-flex items-center gap-1 min-w-0 max-w-[58%] justify-end">
                    <svg
                      aria-hidden="true"
                      width="13"
                      height="13"
                      viewBox="0 0 24 24"
                      fill={folder.color ? 'currentColor' : 'none'}
                      fill-opacity={folder.color ? '0.2' : '0'}
                      stroke="currentColor"
                      stroke-width="2"
                      class="shrink-0"
                      style="color: {folder.color ?? 'var(--m-muted)'};"
                    >
                      <path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z" />
                    </svg>
                    <span class="truncate opacity-85">{folder.name}</span>
                  </span>
                {/if}
              </div>
            </div>
          </div>

          {#if !batchMode}
            <!-- Swipe-to-Reveal Action Strip (Floating Rounded Tiles on Mobile, Compact on Desktop) -->
            <div
              class="swipe-reveal-panel"
              class:mobile-swipe-panel-dragging={isDraggingSwipe}
              class:mobile-swipe-panel-spring={!isDraggingSwipe}
              style="
                --swipe-opacity: {swipeProgress <= 0.02 ? 0 : Math.min(1, swipeProgress * 1.4)};
                --swipe-tx: {(1 - swipeProgress) * 14}px;
                --swipe-scale: {0.92 + 0.08 * swipeProgress};
                --swipe-pe: {isOpenSwipe ? 'auto' : 'none'};
              "
              role="group"
              aria-label="{meta.title} 快捷操作"
            >
              {#if !note.deleted_at}
                <button
                  type="button"
                  tabindex="-1"
                  class="w-[72px] min-[560px]:w-auto px-3 min-[560px]:px-3.5 rounded-2xl min-[560px]:rounded-none text-xs min-[560px]:text-[13px] font-medium text-white flex flex-col min-[560px]:flex-row items-center justify-center gap-1"
                  style="background: var(--m-accent);"
                  aria-label="{note.is_pinned ? '取消置顶' : '置顶'} {meta.title}"
                  onclick={(e) => {
                    e.stopPropagation();
                    triggerMobileHaptic();
                    closeSwipeContainer(e.currentTarget);
                    onTogglePin(note.id);
                  }}
                >
                  <svg aria-hidden="true" class="min-[560px]:hidden" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                    <path d="M12 17v5" />
                    <path d="M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1z" />
                  </svg>
                  <span>{note.is_pinned ? '取消置顶' : '置顶'}</span>
                </button>
                <button
                  type="button"
                  tabindex="-1"
                  class="w-[72px] min-[560px]:w-auto px-3 min-[560px]:px-3.5 rounded-2xl min-[560px]:rounded-none text-xs min-[560px]:text-[13px] font-medium text-white flex flex-col min-[560px]:flex-row items-center justify-center gap-1"
                  style="background: var(--m-danger);"
                  aria-label="删除 {meta.title}"
                  onclick={(e) => {
                    e.stopPropagation();
                    triggerMobileHaptic();
                    closeSwipeContainer(e.currentTarget);
                    onSoftDelete(note.id);
                  }}
                >
                  <svg aria-hidden="true" class="min-[560px]:hidden" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                    <polyline points="3 6 5 6 21 6" />
                    <path d="M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6" />
                    <path d="M10 11v6M14 11v6" />
                  </svg>
                  <span>删除</span>
                </button>
              {:else}
                <button
                  type="button"
                  tabindex="-1"
                  class="w-[72px] min-[560px]:w-auto px-3 min-[560px]:px-3.5 rounded-2xl min-[560px]:rounded-none text-xs min-[560px]:text-[13px] font-medium text-white flex flex-col min-[560px]:flex-row items-center justify-center gap-1"
                  style="background: var(--m-accent);"
                  aria-label="恢复 {meta.title}"
                  onclick={(e) => {
                    e.stopPropagation();
                    triggerMobileHaptic();
                    closeSwipeContainer(e.currentTarget);
                    onRestore(note.id);
                  }}
                >
                  <svg aria-hidden="true" class="min-[560px]:hidden" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                    <polyline points="1 4 1 10 7 10" />
                    <path d="M3.51 15a9 9 0 1 0 2.13-9.36L1 10" />
                  </svg>
                  <span>恢复</span>
                </button>
                <button
                  type="button"
                  tabindex="-1"
                  class="w-[76px] min-[560px]:w-auto px-3 min-[560px]:px-3.5 rounded-2xl min-[560px]:rounded-none text-xs min-[560px]:text-[13px] font-medium text-white flex flex-col min-[560px]:flex-row items-center justify-center gap-1"
                  style="background: var(--m-danger);"
                  aria-label="彻底删除 {meta.title}"
                  onclick={(e) => {
                    e.stopPropagation();
                    triggerMobileHaptic();
                    closeSwipeContainer(e.currentTarget);
                    onPurge(note.id);
                  }}
                >
                  <svg aria-hidden="true" class="min-[560px]:hidden" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                    <polyline points="3 6 5 6 21 6" />
                    <path d="M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6" />
                  </svg>
                  <span>彻底删除</span>
                </button>
              {/if}
            </div>
          {/if}
        </div>
      {/snippet}

      {#if isMobile}
        {#each [...pinnedNotes, ...regularNotes] as note (note.id)}
          {@render noteCard(note)}
        {/each}
      {:else if pinnedNotes.length > 0}
        <div>
          <button
            type="button"
            aria-expanded={pinnedOpen}
            class="w-full px-1.5 min-[560px]:px-2 py-1.5 min-[560px]:py-1 rounded-lg flex items-center gap-1.5 text-[13px] font-medium select-none transition-colors"
            style="color: var(--m-muted);"
            onclick={togglePinnedOpen}
          >
            <svg
              aria-hidden="true"
              class="collapsible-chevron shrink-0"
              class:open={pinnedOpen}
              width="14"
              height="14"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              stroke-width="2.2"
            >
              <polyline points="6 9 12 15 18 9" />
            </svg>
            <span>置顶</span>
            <span class="tabular-nums opacity-70">{pinnedNotes.length}</span>
          </button>
          <div class="collapsible-body" class:open={pinnedOpen} inert={!pinnedOpen}>
            <div class="overflow-hidden">
              <div class="pt-1 space-y-2 min-[560px]:space-y-1">
                {#each pinnedNotes as note (note.id)}
                  {@render noteCard(note)}
                {/each}
              </div>
            </div>
          </div>
        </div>
        {#if regularNotes.length > 0}
          <div
            class="my-3 min-[560px]:my-2.5 mx-2 min-[560px]:mx-2.5 h-px rounded-full"
            style="background: color-mix(in srgb, var(--m-fg) 16%, transparent);"
            role="separator"
          ></div>
          <div class="space-y-2 min-[560px]:space-y-1">
            {#each regularNotes as note (note.id)}
              {@render noteCard(note)}
            {/each}
          </div>
        {/if}
      {:else}
        {#each regularNotes as note (note.id)}
          {@render noteCard(note)}
        {/each}
      {/if}
    {/if}
  </div>
  <!-- Note Card Right-Click Context Menu Popover -->
  <div
    bind:this={contextPopoverEl}
    data-keep-draft="true"
    popover="manual"
    class="note-context-popover rounded-xl border shadow-xl overflow-hidden"
    class:note-context-popover-open={Boolean(contextNote)}
    style="
      --sf-left: {contextLeft}px;
      --sf-top: {contextTop}px;
      background: var(--m-card);
      border-color: var(--m-border);
    "
  >
    {#if contextNote}
      <div class="w-36 p-1.5 space-y-0.5 text-sm">
        {#if !contextNote.deleted_at}
          <button
            type="button"
            class="w-full px-2.5 py-1.5 rounded-lg flex items-center gap-2 text-left transition-colors hover:opacity-85"
            style="color: {contextNote.is_pinned ? 'var(--m-accent)' : 'var(--m-fg)'};"
            onclick={() => {
              const target = contextNote;
              closeNoteContextMenu();
              if (target) onTogglePin(target.id);
            }}
          >
            <svg aria-hidden="true" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
              <path d="M12 17v5" />
              <path d="M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1z" />
            </svg>
            <span>{contextNote.is_pinned ? '取消置顶' : '置顶'}</span>
          </button>
          <button
            type="button"
            class="w-full px-2.5 py-1.5 rounded-lg flex items-center gap-2 text-left transition-colors hover:opacity-85"
            style="color: var(--m-fg);"
            onclick={() => {
              const target = contextNote;
              closeNoteContextMenu();
              if (target) enterBatchMode(target.id);
            }}
          >
            <svg aria-hidden="true" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
              <rect x="3" y="5" width="6" height="6" rx="1.5" />
              <path d="M5 8l1.2 1.2L8.2 7" />
              <line x1="13" y1="8" x2="21" y2="8" />
              <rect x="3" y="14" width="6" height="6" rx="1.5" />
              <line x1="13" y1="17" x2="21" y2="17" />
            </svg>
            <span>批量选择</span>
          </button>
          <button
            type="button"
            class="w-full px-2.5 py-1.5 rounded-lg flex items-center gap-2 text-left transition-colors hover:opacity-85"
            style="color: var(--m-danger);"
            onclick={() => {
              const target = contextNote;
              closeNoteContextMenu();
              if (target) onSoftDelete(target.id);
            }}
          >
            <svg aria-hidden="true" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
              <polyline points="3 6 5 6 21 6" />
              <path d="M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6" />
              <path d="M10 11v6M14 11v6" />
            </svg>
            <span>删除</span>
          </button>
        {:else}
          <button
            type="button"
            class="w-full px-2.5 py-1.5 rounded-lg flex items-center gap-2 text-left transition-colors hover:opacity-85"
            style="color: var(--m-accent);"
            onclick={() => {
              const target = contextNote;
              closeNoteContextMenu();
              if (target) onRestore(target.id);
            }}
          >
            <svg aria-hidden="true" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
              <polyline points="1 4 1 10 7 10" />
              <path d="M3.51 15a9 9 0 1 0 2.13-9.36L1 10" />
            </svg>
            <span>恢复备忘录</span>
          </button>
          <button
            type="button"
            class="w-full px-2.5 py-1.5 rounded-lg flex items-center gap-2 text-left transition-colors hover:opacity-85"
            style="color: var(--m-fg);"
            onclick={() => {
              const target = contextNote;
              closeNoteContextMenu();
              if (target) enterBatchMode(target.id);
            }}
          >
            <svg aria-hidden="true" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
              <rect x="3" y="5" width="6" height="6" rx="1.5" />
              <path d="M5 8l1.2 1.2L8.2 7" />
              <line x1="13" y1="8" x2="21" y2="8" />
              <rect x="3" y="14" width="6" height="6" rx="1.5" />
              <line x1="13" y1="17" x2="21" y2="17" />
            </svg>
            <span>批量选择</span>
          </button>
          <button
            type="button"
            class="w-full px-2.5 py-1.5 rounded-lg flex items-center gap-2 text-left transition-colors hover:opacity-85"
            style="color: var(--m-danger);"
            onclick={() => {
              const target = contextNote;
              closeNoteContextMenu();
              if (target) onPurge(target.id);
            }}
          >
            <svg aria-hidden="true" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
              <polyline points="3 6 5 6 21 6" />
              <path d="M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6" />
              <path d="M10 11v6M14 11v6" />
            </svg>
            <span>彻底删除</span>
          </button>
        {/if}
      </div>
    {/if}
  </div>

  <!-- Batch Action Bar -->
  {#if batchMode}
    <div
      class="mobile-sheet-enter px-4 min-[560px]:px-3 py-3 min-[560px]:py-2.5 border-t flex items-center justify-between gap-2 shrink-0"
      style="background: var(--m-card); border-color: var(--m-border);"
    >
      <span class="text-sm min-[560px]:text-[13px] tabular-nums" style="color: var(--m-muted);">
        已选 {selectedCount} 项
      </span>
      <div class="flex items-center gap-2 min-[560px]:gap-1.5">
        {#if isTrash}
          <button
            type="button"
            disabled={selectedCount === 0}
            class="px-4 min-[560px]:px-3 py-2.5 min-[560px]:py-1.5 rounded-xl min-[560px]:rounded-lg text-sm min-[560px]:text-[13px] font-medium transition-opacity hover:opacity-85 disabled:opacity-40"
            style="background: var(--m-accent-soft); color: var(--m-accent);"
            onclick={() => onBatchRestore([...selectedIds])}
          >
            恢复
          </button>
          <button
            type="button"
            disabled={selectedCount === 0}
            class="px-4 min-[560px]:px-3 py-2.5 min-[560px]:py-1.5 rounded-xl min-[560px]:rounded-lg text-sm min-[560px]:text-[13px] font-medium transition-opacity hover:opacity-90 disabled:opacity-40"
            style="background: var(--m-danger); color: #ffffff;"
            onclick={() => onBatchPurge([...selectedIds])}
          >
            彻底删除
          </button>
        {:else}
          {#if batchPinAction !== null}
            <button
              type="button"
              class="min-[560px]:hidden px-4 py-2.5 rounded-xl text-sm font-medium inline-flex items-center gap-1.5 transition-opacity hover:opacity-85"
              style="background: var(--m-accent-soft); color: var(--m-accent);"
              onclick={() => {
                triggerMobileHaptic();
                onBatchSetPin([...selectedIds], batchPinAction === 'pin');
              }}
            >
              <svg aria-hidden="true" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                <path d="M12 17v5" />
                <path d="M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1z" />
              </svg>
              <span>{batchPinAction === 'unpin' ? '取消置顶' : '置顶'}</span>
            </button>
          {/if}
          <button
            type="button"
            disabled={selectedCount === 0}
            class="px-4 min-[560px]:px-3.5 py-2.5 min-[560px]:py-1.5 rounded-xl min-[560px]:rounded-lg text-sm min-[560px]:text-[13px] font-medium transition-opacity hover:opacity-90 disabled:opacity-40"
            style="background: var(--m-danger); color: #ffffff;"
            onclick={() => onBatchSoftDelete([...selectedIds])}
          >
            删除{selectedCount > 0 ? ` (${selectedCount})` : ''}
          </button>
        {/if}
      </div>
    </div>
  {:else if !isTrash && !(isMobile && isSearchOpen)}
    <div class="min-[560px]:hidden mobile-fab-scrim pointer-events-none absolute inset-x-0 bottom-0 h-24 z-10"></div>
    <div class="min-[560px]:hidden pointer-events-none absolute inset-x-0 bottom-5 z-20 flex justify-end pr-5">
      <button
        type="button"
        data-keep-draft="true"
        class="pointer-events-auto create-note-fab w-14 h-14 rounded-full flex items-center justify-center"
        aria-label="新建备忘录"
        onclick={() => {
          triggerMobileHaptic();
          onCreateNote();
        }}
      >
        <svg
          aria-hidden="true"
          class="w-[24px] h-[24px]"
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          stroke-width="2.4"
          stroke-linecap="round"
        >
          <line x1="12" y1="5" x2="12" y2="19" />
          <line x1="5" y1="12" x2="19" y2="12" />
        </svg>
      </button>
    </div>
  {/if}
</section>
