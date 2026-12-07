<script lang="ts">
  import { escapeHtml, extractNoteMeta } from '../editor/markdown';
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
    onEmptyTrash: () => void;
    onToggleSidebar: () => void;
    onOpenCommandPalette: () => void;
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
    onEmptyTrash,
    onToggleSidebar,
    onOpenCommandPalette,
  }: Props = $props();

  let searchInputEl = $state<HTMLInputElement | null>(null);

  export function focusSearch(): void {
    searchInputEl?.focus();
    searchInputEl?.select();
  }

  const viewTitle = $derived.by(() => {
    if (activeNav === 'all') return '全部备忘录';
    if (activeNav === 'pinned') return '置顶';
    if (activeNav === 'trash') return '最近删除';
    return folders.find((f) => f.id === activeNav)?.name ?? '全部备忘录';
  });

  const isTrash = $derived(activeNav === 'trash');

  const pinnedNotes = $derived(isTrash || activeNav === 'pinned' ? [] : notes.filter((n) => n.is_pinned));
  const regularNotes = $derived(
    isTrash || activeNav === 'pinned' ? notes : notes.filter((n) => !n.is_pinned)
  );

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
</script>

<section
  class="w-full md:w-[296px] shrink-0 flex flex-col border-r h-full"
  style="background: var(--m-list); border-color: var(--m-border);"
>
  <!-- Top Bar -->
  <div class="h-12 px-3 flex items-center justify-between gap-2 shrink-0">
    <div class="flex items-center gap-1.5 min-w-0">
      <button
        type="button"
        class="p-1.5 rounded-lg transition-colors cursor-pointer"
        style="color: var(--m-muted);"
        title="展开/收起文件夹栏"
        aria-label="展开或收起文件夹栏"
        onclick={onToggleSidebar}
      >
        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8">
          <rect x="3" y="3" width="18" height="18" rx="2" />
          <line x1="9" y1="3" x2="9" y2="21" />
        </svg>
      </button>
      <h1 class="text-sm font-semibold truncate">{viewTitle}</h1>
    </div>

    <div class="flex items-center gap-1.5">
      <button
        type="button"
        class="hidden md:inline-flex px-2 py-1 rounded-md border text-xs cursor-pointer"
        style="background: var(--m-card); border-color: var(--m-border); color: var(--m-muted);"
        title="命令面板 (⌘K)"
        onclick={onOpenCommandPalette}
      >
        ⌘K
      </button>

      {#if isTrash && notes.length > 0}
        <button
          type="button"
          class="px-2.5 py-1 rounded-lg text-xs font-medium cursor-pointer"
          style="background: color-mix(in srgb, var(--m-danger) 12%, transparent); color: var(--m-danger);"
          onclick={onEmptyTrash}
        >
          清空
        </button>
      {:else if !isTrash}
        <button
          type="button"
          class="p-1.5 rounded-lg cursor-pointer transition-opacity hover:opacity-90 flex items-center justify-center"
          style="background: var(--m-accent); color: #ffffff;"
          title="新建备忘录 (Alt+N)"
          aria-label="新建备忘录"
          onclick={onCreateNote}
        >
          <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2">
            <line x1="12" y1="5" x2="12" y2="19" />
            <line x1="5" y1="12" x2="19" y2="12" />
          </svg>
        </button>
      {/if}
    </div>
  </div>

  <!-- Search Input -->
  <div class="px-3 pb-2.5 shrink-0">
    <div class="relative flex items-center">
      <svg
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
        placeholder="搜索标题、正文、表格或待办..."
        class="w-full pl-8 pr-7 py-1.5 rounded-lg text-xs border outline-none transition-colors"
        style="background: var(--m-card); border-color: var(--m-border); color: var(--m-fg);"
        oninput={(e) => onSearchChange((e.currentTarget as HTMLInputElement).value)}
      />
      {#if searchQuery}
        <button
          type="button"
          class="absolute right-2 p-0.5 rounded cursor-pointer"
          style="color: var(--m-muted);"
          aria-label="清除搜索"
          onclick={() => onSearchChange('')}
        >
          <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
            <line x1="18" y1="6" x2="6" y2="18" />
            <line x1="6" y1="6" x2="18" y2="18" />
          </svg>
        </button>
      {/if}
    </div>
  </div>

  {#if isTrash}
    <div class="mx-3 mb-2 px-2.5 py-2 rounded-lg text-xs" style="background: var(--m-hover); color: var(--m-muted);">
      已删除的备忘录将在 30 天后自动永久清理。
    </div>
  {/if}

  <!-- Notes Scroll List -->
  <div class="flex-1 overflow-y-auto thin-scroll px-2 pb-6 space-y-1">
    {#if notes.length === 0}
      <div class="py-14 px-4 text-center text-xs" style="color: var(--m-muted);">
        {searchQuery ? '未找到匹配的备忘录' : isTrash ? '废纸篓是空的' : '还没有备忘录，点击右上角 + 开始记录'}
      </div>
    {:else}
      {#snippet noteCard(note: Note)}
        {@const meta = extractNoteMeta(note.content)}
        {@const selected = note.id === activeNoteId}
        {@const folderName = activeNav === 'all' || activeNav === 'pinned' ? getFolderName(note.folder_id) : ''}
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div
          class="group rounded-xl px-3 py-2.5 cursor-pointer transition-colors"
          style="background: {selected ? 'var(--m-active)' : 'transparent'};"
          onclick={() => onSelectNote(note.id)}
        >
          <div class="flex items-center justify-between gap-2 mb-0.5">
            <div class="flex items-center gap-1.5 min-w-0">
              {#if note.is_pinned && !note.deleted_at}
                <svg width="11" height="11" viewBox="0 0 24 24" fill="currentColor" class="shrink-0" style="color: var(--m-accent);">
                  <path d="M12 17v5M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1z" />
                </svg>
              {/if}
              <span class="text-xs font-semibold truncate" style="color: var(--m-fg);">
                {@html highlightMatch(meta.title, searchQuery)}
              </span>
            </div>

            <div class="flex items-center gap-1 shrink-0">
              {#if meta.hasImage}
                <span class="px-1 py-0.5 rounded text-xs" style="background: var(--m-hover); color: var(--m-muted);" title="包含图片">图</span>
              {/if}
              {#if meta.hasTable}
                <span class="px-1 py-0.5 rounded text-xs" style="background: var(--m-hover); color: var(--m-muted);" title="包含表格">表</span>
              {/if}
              {#if meta.totalTodos > 0}
                <span
                  class="px-1.5 py-0.5 rounded text-xs tabular-nums"
                  style="background: {meta.doneTodos === meta.totalTodos ? 'color-mix(in srgb, var(--m-success) 15%, transparent)' : 'var(--m-hover)'}; color: {meta.doneTodos === meta.totalTodos ? 'var(--m-success)' : 'var(--m-muted)'};"
                >
                  {meta.doneTodos}/{meta.totalTodos}
                </span>
              {/if}
            </div>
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

            {#if !note.deleted_at}
              <div class="opacity-0 group-hover:opacity-100 focus-within:opacity-100 [@media(hover:none)]:opacity-100 flex items-center gap-0.5 transition-opacity">
                <button
                  type="button"
                  class="p-1 rounded cursor-pointer"
                  style="color: {note.is_pinned ? 'var(--m-accent)' : 'var(--m-muted)'};"
                  title={note.is_pinned ? '取消置顶' : '置顶'}
                  aria-label={note.is_pinned ? '取消置顶' : '置顶'}
                  onclick={(e) => {
                    e.stopPropagation();
                    onTogglePin(note.id);
                  }}
                >
                  <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                    <path d="M12 17v5" />
                    <path d="M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1z" />
                  </svg>
                </button>
                <button
                  type="button"
                  class="p-1 rounded cursor-pointer"
                  style="color: var(--m-muted);"
                  title="移至最近删除"
                  aria-label="移至最近删除"
                  onclick={(e) => {
                    e.stopPropagation();
                    onSoftDelete(note.id);
                  }}
                >
                  <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                    <polyline points="3 6 5 6 21 6" />
                    <path d="M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6" />
                  </svg>
                </button>
              </div>
            {:else}
              <span class="opacity-75">30 天内可恢复</span>
            {/if}
          </div>
        </div>
      {/snippet}

      {#if pinnedNotes.length > 0}
        <div class="px-2.5 pt-1 pb-0.5 text-xs font-medium" style="color: var(--m-muted);">置顶</div>
        {#each pinnedNotes as note (note.id)}
          {@render noteCard(note)}
        {/each}
        {#if regularNotes.length > 0}
          <div class="px-2.5 pt-3 pb-0.5 text-xs font-medium" style="color: var(--m-muted);">备忘录</div>
        {/if}
      {/if}

      {#each regularNotes as note (note.id)}
        {@render noteCard(note)}
      {/each}
    {/if}
  </div>
</section>
