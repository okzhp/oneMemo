<script lang="ts">
  import { escapeHtml, extractNoteMeta } from '../editor/markdown';
  import { MOD_LABEL } from '../platform';
  import type { Folder, NavView, Note } from '../types';

  interface Props {
    notes: Note[];
    folders: Folder[];
    activeNav: NavView;
    activeNoteId: string | null;
    searchQuery: string;
    onSearchChange: (q: string) => void;
    onSelectNote: (id: string) => void;
    onCreateNote: () => void;
    onTogglePin: (id: string) => void;
    onSoftDelete: (id: string) => void;
    onRestore: (id: string) => void;
    onPurge: (id: string) => void;
    onEmptyTrash: () => void;
    onToggleSidebar: () => void;
  }

  let {
    notes,
    folders,
    activeNav,
    activeNoteId,
    searchQuery,
    onSearchChange,
    onSelectNote,
    onCreateNote,
    onTogglePin,
    onSoftDelete,
    onRestore,
    onPurge,
    onEmptyTrash,
    onToggleSidebar,
  }: Props = $props();

  const PINNED_OPEN_KEY = 'onememo_pinned_open_v1';
  const REGULAR_OPEN_KEY = 'onememo_regular_open_v1';

  function loadGroupOpen(key: string): boolean {
    try {
      const saved = localStorage.getItem(key);
      return saved === null ? true : saved === '1';
    } catch {
      return true;
    }
  }

  let searchInputEl = $state<HTMLInputElement | null>(null);
  let searchExpanded = $state(false);
  let pinnedOpen = $state(loadGroupOpen(PINNED_OPEN_KEY));
  let regularOpen = $state(loadGroupOpen(REGULAR_OPEN_KEY));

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
    window.getSelection()?.removeAllRanges();

    const menuWidth = 148;
    const menuHeight = 88;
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

  export function focusSearch(): void {
    searchExpanded = true;
    requestAnimationFrame(() => {
      searchInputEl?.focus();
      searchInputEl?.select();
    });
  }

  export function dismissOverlays(): boolean {
    if (contextNote) {
      closeNoteContextMenu();
      return true;
    }
    return false;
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

  // 备忘录列表默认严格按时间倒序排序（废纸篓按删除时间倒序，常规按更新时间倒序）
  const sortedNotes = $derived.by(() => {
    return [...notes].sort((a, b) => {
      if (isTrash) {
        return (b.deleted_at ?? b.updated_at) - (a.deleted_at ?? a.updated_at);
      }
      return b.updated_at - a.updated_at;
    });
  });

  const pinnedNotes = $derived(
    isTrash || activeNav === 'pinned' ? [] : sortedNotes.filter((n) => n.is_pinned)
  );
  const regularNotes = $derived(
    isTrash || activeNav === 'pinned' ? sortedNotes : sortedNotes.filter((n) => !n.is_pinned)
  );

  function togglePinnedOpen(): void {
    pinnedOpen = !pinnedOpen;
    try {
      localStorage.setItem(PINNED_OPEN_KEY, pinnedOpen ? '1' : '0');
    } catch {
      // ignore storage errors
    }
  }

  function toggleRegularOpen(): void {
    regularOpen = !regularOpen;
    try {
      localStorage.setItem(REGULAR_OPEN_KEY, regularOpen ? '1' : '0');
    } catch {
      // ignore storage errors
    }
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

  function getFolderName(folderId: string | null): string {
    if (!folderId) return '';
    return folders.find((f) => f.id === folderId)?.name ?? '';
  }

  function closeSwipeContainer(target: EventTarget | null): void {
    if (!(target instanceof HTMLElement)) return;
    const scroller = target.closest<HTMLElement>('.swipe-reveal');
    scroller?.scrollTo({ left: 0, behavior: 'smooth' });
  }
</script>

<section
  class="w-full pane-list shrink-0 flex flex-col border-r h-full relative"
  style="background: var(--m-list); border-color: var(--m-border);"
>
  <!-- Top Bar (Apple Notes Minimalist Header: Collapse Toggle + Expandable Search) -->
  <div class="min-h-12 px-2.5 flex items-center justify-between gap-1.5 shrink-0">
    {#if isSearchOpen}
      <div class="relative flex-1 flex items-center min-w-0">
        <svg
          aria-hidden="true"
          class="absolute left-2.5 pointer-events-none"
          width="14"
          height="14"
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          stroke-width="2"
          style="color: var(--m-muted);"
        >
          <circle cx="11" cy="11" r="8" />
          <line x1="21" y1="21" x2="16.65" y2="16.65" />
        </svg>
        <input
          bind:this={searchInputEl}
          value={searchQuery}
          type="search"
          aria-label="搜索备忘录"
          placeholder="搜索备忘录..."
          class="w-full pl-8 pr-7 py-1.5 rounded-lg text-xs border outline-none transition-colors"
          style="background: var(--m-card); border-color: var(--m-accent); color: var(--m-fg);"
          oninput={(e) => onSearchChange((e.currentTarget as HTMLInputElement).value)}
          onkeydown={(e) => {
            if (e.key === 'Escape') {
              e.preventDefault();
              closeSearch(true);
            }
          }}
          onblur={() => {
            if (!searchQuery.trim()) {
              searchExpanded = false;
            }
          }}
        />
        <button
          type="button"
          class="absolute right-1.5 p-1 rounded hover:opacity-80"
          style="color: var(--m-muted);"
          title="关闭搜索"
          aria-label="关闭搜索"
          onmousedown={(e) => e.preventDefault()}
          onclick={() => closeSearch(true)}
        >
          <svg aria-hidden="true" width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
            <line x1="18" y1="6" x2="6" y2="18" />
            <line x1="6" y1="6" x2="18" y2="18" />
          </svg>
        </button>
      </div>
    {:else}
      <div class="flex items-center gap-1 min-w-0">
        <button
          type="button"
          class="touch-btn flex items-center justify-center rounded-lg transition-colors"
          style="color: var(--m-muted);"
          title="展开/收起文件夹栏"
          aria-label="展开或收起文件夹栏"
          onclick={onToggleSidebar}
        >
          <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8">
            <rect x="3" y="3" width="18" height="18" rx="2" />
            <line x1="9" y1="3" x2="9" y2="21" />
          </svg>
        </button>
      </div>

      <div class="flex items-center gap-1.5 shrink-0">
        <button
          type="button"
          class="touch-btn flex items-center justify-center rounded-lg transition-colors"
          style="color: var(--m-muted);"
          title="搜索当前列表"
          aria-label="搜索备忘录"
          onclick={focusSearch}
        >
          <svg aria-hidden="true" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
            <circle cx="11" cy="11" r="8" />
            <line x1="21" y1="21" x2="16.65" y2="16.65" />
          </svg>
        </button>

        {#if isTrash && notes.length > 0}
          <button
            type="button"
            class="touch-btn px-2.5 py-1 rounded-lg text-xs font-medium"
            style="background: color-mix(in srgb, var(--m-danger) 12%, transparent); color: var(--m-danger);"
            onclick={onEmptyTrash}
          >
            清空
          </button>
        {/if}
      </div>
    {/if}
  </div>

  {#if isTrash}
    <div class="mx-3 mb-2 px-2.5 py-2 rounded-lg text-xs" style="background: var(--m-hover); color: var(--m-muted);">
      已删除的备忘录将在 30 天后自动永久清理。左滑卡片可快速恢复或彻底删除。
    </div>
  {:else}
    <div class="min-[560px]:hidden px-3.5 pb-1 text-xs opacity-65" style="color: var(--m-muted);">
      左滑卡片可快捷置顶或删除
    </div>
  {/if}

  <!-- Notes Scroll List (Pure CSS Scroll-Snap Swipe-to-Reveal on Mobile + Right-Click Context Menu on Desktop) -->
  <div
    class="flex-1 overflow-y-auto thin-scroll px-2 pb-24 space-y-1"
    onscroll={() => {
      if (contextNote) closeNoteContextMenu();
    }}
  >
    {#if notes.length === 0}
      <div class="py-14 px-4 text-center text-xs" style="color: var(--m-muted);">
        {searchQuery ? '未找到匹配的备忘录' : isTrash ? '废纸篓是空的' : '还没有备忘录，点击下方 + 开始记录'}
      </div>
    {:else}
      {#snippet noteCard(note: Note)}
        {@const meta = extractNoteMeta(note.content)}
        {@const selected = note.id === activeNoteId}
        {@const folderName = activeNav === 'all' || activeNav === 'pinned' ? getFolderName(note.folder_id) : ''}

        <div class="swipe-reveal">
          <!-- svelte-ignore a11y_click_events_have_key_events -->
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div
            class="swipe-reveal-content rounded-xl px-3 py-2.5 transition-colors select-none"
            style="background: {selected ? 'var(--m-active)' : contextNote?.id === note.id ? 'var(--m-hover)' : 'var(--m-list)'};"
            onmousedown={(e) => {
              if (e.button === 2) e.preventDefault();
            }}
            onclick={() => onSelectNote(note.id)}
            oncontextmenu={(e) => openNoteContextMenu(note, e)}
          >
            <div class="flex items-center gap-1.5 min-w-0 mb-0.5">
              {#if note.is_pinned && !note.deleted_at}
                <svg aria-hidden="true" width="11" height="11" viewBox="0 0 24 24" fill="currentColor" class="shrink-0" style="color: var(--m-accent);">
                  <path d="M12 17v5M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1z" />
                </svg>
              {/if}
              <span class="text-xs font-semibold truncate" style="color: var(--m-fg);">
                {@html highlightMatch(meta.title, searchQuery)}
              </span>
            </div>

            <div class="text-xs truncate mb-1.5" style="color: var(--m-muted);">
              {@html highlightMatch(meta.summary, searchQuery)}
            </div>

            <div class="flex items-center justify-between gap-2 text-xs" style="color: var(--m-muted);">
              <div class="flex items-center gap-1.5 min-w-0 opacity-80">
                <span class="tabular-nums shrink-0">{formatRelativeTime(note.updated_at)}</span>
                {#if folderName}
                  <span class="opacity-45">·</span>
                  <span class="truncate">{folderName}</span>
                {/if}
              </div>

              {#if note.deleted_at}
                <span class="opacity-75 shrink-0">30 天内可恢复</span>
              {/if}
            </div>
          </div>

          <!-- Swipe-to-Reveal Action Strip -->
          <div class="swipe-reveal-panel" role="group" aria-label="{meta.title} 快捷操作">
            {#if !note.deleted_at}
              <button
                type="button"
                tabindex="-1"
                class="px-3.5 text-xs font-medium text-white flex items-center justify-center"
                style="background: var(--m-accent);"
                aria-label="{note.is_pinned ? '取消置顶' : '置顶'} {meta.title}"
                onclick={(e) => {
                  e.stopPropagation();
                  closeSwipeContainer(e.currentTarget);
                  onTogglePin(note.id);
                }}
              >
                {note.is_pinned ? '取消置顶' : '置顶'}
              </button>
              <button
                type="button"
                tabindex="-1"
                class="px-3.5 text-xs font-medium text-white flex items-center justify-center"
                style="background: var(--m-danger);"
                aria-label="删除 {meta.title}"
                onclick={(e) => {
                  e.stopPropagation();
                  closeSwipeContainer(e.currentTarget);
                  onSoftDelete(note.id);
                }}
              >
                删除
              </button>
            {:else}
              <button
                type="button"
                tabindex="-1"
                class="px-3.5 text-xs font-medium text-white flex items-center justify-center"
                style="background: var(--m-accent);"
                aria-label="恢复 {meta.title}"
                onclick={(e) => {
                  e.stopPropagation();
                  closeSwipeContainer(e.currentTarget);
                  onRestore(note.id);
                }}
              >
                恢复
              </button>
              <button
                type="button"
                tabindex="-1"
                class="px-3.5 text-xs font-medium text-white flex items-center justify-center"
                style="background: var(--m-danger);"
                aria-label="彻底删除 {meta.title}"
                onclick={(e) => {
                  e.stopPropagation();
                  closeSwipeContainer(e.currentTarget);
                  onPurge(note.id);
                }}
              >
                彻底删除
              </button>
            {/if}
          </div>
        </div>
      {/snippet}

      {#if pinnedNotes.length > 0}
        <div>
          <button
            type="button"
            aria-expanded={pinnedOpen}
            class="w-full px-2 py-1 rounded-lg flex items-center gap-1.5 text-xs font-medium select-none transition-colors"
            style="color: var(--m-muted);"
            onclick={togglePinnedOpen}
          >
            <svg
              aria-hidden="true"
              class="collapsible-chevron shrink-0"
              class:open={pinnedOpen}
              width="12"
              height="12"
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
              <div class="pt-1 space-y-1">
                {#each pinnedNotes as note (note.id)}
                  {@render noteCard(note)}
                {/each}
              </div>
            </div>
          </div>
        </div>
        {#if regularNotes.length > 0}
          <div class="pt-2">
            <button
              type="button"
              aria-expanded={regularOpen}
              class="w-full px-2 py-1 rounded-lg flex items-center gap-1.5 text-xs font-medium select-none transition-colors"
              style="color: var(--m-muted);"
              onclick={toggleRegularOpen}
            >
              <svg
                aria-hidden="true"
                class="collapsible-chevron shrink-0"
                class:open={regularOpen}
                width="12"
                height="12"
                viewBox="0 0 24 24"
                fill="none"
                stroke="currentColor"
                stroke-width="2.2"
              >
                <polyline points="6 9 12 15 18 9" />
              </svg>
              <span>备忘录</span>
              <span class="tabular-nums opacity-70">{regularNotes.length}</span>
            </button>
            <div class="collapsible-body" class:open={regularOpen} inert={!regularOpen}>
              <div class="overflow-hidden">
                <div class="pt-1 space-y-1">
                  {#each regularNotes as note (note.id)}
                    {@render noteCard(note)}
                  {/each}
                </div>
              </div>
            </div>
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
      <div class="w-36 p-1 space-y-0.5 text-xs">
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
            <svg aria-hidden="true" width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
              <path d="M12 17v5" />
              <path d="M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1z" />
            </svg>
            <span>{contextNote.is_pinned ? '取消置顶' : '置顶备忘录'}</span>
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
            <svg aria-hidden="true" width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
              <polyline points="3 6 5 6 21 6" />
              <path d="M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6" />
              <path d="M10 11v6M14 11v6" />
            </svg>
            <span>删除备忘录</span>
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
            <svg aria-hidden="true" width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
              <polyline points="1 4 1 10 7 10" />
              <path d="M3.51 15a9 9 0 1 0 2.13-9.36L1 10" />
            </svg>
            <span>恢复备忘录</span>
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
            <svg aria-hidden="true" width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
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
  {#if !isTrash}
    <div class="pointer-events-none absolute inset-x-0 bottom-5 z-20 flex justify-center">
      <button
        type="button"
        data-keep-draft="true"
        class="pointer-events-auto create-note-fab w-13 h-13 min-[560px]:w-11 min-[560px]:h-11 rounded-full flex items-center justify-center"
        title="新建备忘录 ({MOD_LABEL}N)"
        aria-label="新建备忘录"
        onclick={onCreateNote}
      >
        <svg
          aria-hidden="true"
          class="w-[22px] h-[22px] min-[560px]:w-[19px] min-[560px]:h-[19px]"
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
