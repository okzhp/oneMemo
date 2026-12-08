<script lang="ts">
  import { isImeConfirmEvent } from '../editor/ime';
  import { escapeHtml, extractNoteMeta } from '../editor/markdown';
  import type { Folder, Note } from '../types';

  interface Props {
    notes: Note[];
    folders: Folder[];
    onSelectNote: (id: string) => void;
  }

  let { notes, folders, onSelectNote }: Props = $props();

  let dialogEl = $state<HTMLDialogElement | null>(null);
  let inputEl = $state<HTMLInputElement | null>(null);
  let query = $state('');
  let activeIndex = $state(0);
  let pressedOutside = false;
  let lastCompEndAt: number | null = null;
  let itemEls: Record<string, HTMLButtonElement | undefined> = {};

  export function open(): void {
    query = '';
    activeIndex = 0;
    if (dialogEl && !dialogEl.open) {
      dialogEl.showModal();
    }
    requestAnimationFrame(() => inputEl?.focus());
  }

  export function close(): void {
    dialogEl?.close();
  }

  function isPointerOutside(e: PointerEvent): boolean {
    if (!dialogEl) return false;
    const r = dialogEl.getBoundingClientRect();
    return e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom;
  }

  function getFolderName(folderId: string | null): string {
    if (!folderId) return '';
    return folders.find((f) => f.id === folderId)?.name ?? '';
  }

  function highlightMatch(text: string, q: string): string {
    const safe = escapeHtml(text);
    const term = q.trim();
    if (!term) return safe;
    const escaped = term.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
    return safe.replace(new RegExp(`(${escaped})`, 'gi'), '<mark class="search-hl">$1</mark>');
  }

  const matchedNotes = $derived.by(() => {
    const term = query.trim().toLowerCase();
    return notes
      .filter((n) => {
        if (n.deleted_at !== null) return false;
        if (!term) return true;
        const folderName = getFolderName(n.folder_id).toLowerCase();
        return n.content.toLowerCase().includes(term) || folderName.includes(term);
      })
      .sort((a, b) => b.updated_at - a.updated_at)
      .slice(0, 20)
      .map((n) => {
        const meta = extractNoteMeta(n.content);
        return {
          id: n.id,
          title: meta.title,
          summary: meta.summary,
          folderName: getFolderName(n.folder_id),
          isPinned: n.is_pinned,
        };
      });
  });

  $effect(() => {
    void query;
    activeIndex = 0;
  });

  $effect(() => {
    const current = matchedNotes[activeIndex];
    if (current) {
      itemEls[current.id]?.scrollIntoView({ block: 'nearest' });
    }
  });

  function selectAndClose(noteId: string): void {
    close();
    onSelectNote(noteId);
  }

  function handleInputKeyDown(e: KeyboardEvent): void {
    if (e.key === 'Escape') {
      if (e.isComposing) return;
      e.preventDefault();
      close();
      return;
    }
    if (matchedNotes.length === 0) return;
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      activeIndex = (activeIndex + 1) % matchedNotes.length;
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      activeIndex = (activeIndex - 1 + matchedNotes.length) % matchedNotes.length;
    } else if (e.key === 'Enter') {
      if (isImeConfirmEvent(e, lastCompEndAt)) return;
      const chosen = matchedNotes[activeIndex] ?? matchedNotes[0];
      if (chosen) {
        e.preventDefault();
        selectAndClose(chosen.id);
      }
    }
  }
</script>

<!-- Global Note Search Modal <dialog> (Modern Web Guidance) -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<dialog
  bind:this={dialogEl}
  closedby="any"
  aria-label="全局备忘录搜索"
  class="mx-auto mt-[12vh] w-full rounded-2xl shadow-2xl"
  onkeydown={(e) => {
    if (e.key === 'Escape' && !e.isComposing) {
      e.preventDefault();
      close();
    }
  }}
  onpointerdown={(e) => {
    if (!('closedBy' in HTMLDialogElement.prototype)) {
      pressedOutside = isPointerOutside(e);
    }
  }}
  onpointerup={(e) => {
    if (!('closedBy' in HTMLDialogElement.prototype) && pressedOutside && isPointerOutside(e)) {
      dialogEl?.close();
    }
    pressedOutside = false;
  }}
>
  <div
    class="rounded-2xl border overflow-hidden"
    style="background: var(--m-card); border-color: var(--m-border);"
  >
    <div class="flex items-center gap-2 px-3.5 py-2.5 border-b" style="border-color: var(--m-border);">
      <svg aria-hidden="true" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" style="color: var(--m-muted);">
        <circle cx="11" cy="11" r="8" />
        <line x1="21" y1="21" x2="16.65" y2="16.65" />
      </svg>
      <input
        bind:this={inputEl}
        bind:value={query}
        type="text"
        aria-label="全局搜索备忘录"
        placeholder="全局搜索备忘录..."
        class="flex-1 bg-transparent text-xs outline-none"
        style="color: var(--m-fg);"
        oncompositionend={(e) => {
          lastCompEndAt = e.timeStamp;
        }}
        onkeydown={handleInputKeyDown}
      />
      <form method="dialog">
        <button
          type="submit"
          class="text-xs px-2 py-0.5 rounded"
          style="background: var(--m-hover); color: var(--m-muted);"
        >
          ESC
        </button>
      </form>
    </div>

    <div class="max-h-[320px] overflow-y-auto thin-scroll p-1.5 space-y-0.5">
      {#if matchedNotes.length === 0}
        <div class="py-8 text-center text-xs" style="color: var(--m-muted);">
          {query.trim() ? '未找到匹配的备忘录' : '暂无备忘录'}
        </div>
      {:else}
        {#each matchedNotes as item, idx (item.id)}
          {@const active = idx === activeIndex}
          <button
            bind:this={itemEls[item.id]}
            type="button"
            class="touch-btn w-full px-3 py-2 rounded-lg flex items-center justify-between gap-3 text-xs text-left transition-colors"
            style="background: {active ? 'var(--m-active)' : 'transparent'}; color: var(--m-fg);"
            onpointermove={() => {
              if (activeIndex !== idx) activeIndex = idx;
            }}
            onclick={() => selectAndClose(item.id)}
          >
            <span class="min-w-0 flex-1">
              <span class="flex items-center gap-1.5 min-w-0">
                {#if item.isPinned}
                  <svg aria-hidden="true" width="11" height="11" viewBox="0 0 24 24" fill="currentColor" class="shrink-0" style="color: var(--m-accent);">
                    <path d="M12 17v5M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1z" />
                  </svg>
                {/if}
                <span class="truncate font-medium">{@html highlightMatch(item.title, query)}</span>
              </span>
              <span class="block truncate text-[11px] mt-0.5 opacity-65" style="color: var(--m-muted);">
                {@html highlightMatch(item.summary, query)}
              </span>
            </span>
            {#if item.folderName}
              <span class="shrink-0 text-[11px] px-1.5 py-0.5 rounded" style="background: var(--m-hover); color: var(--m-muted);">
                {item.folderName}
              </span>
            {/if}
          </button>
        {/each}
      {/if}
    </div>
  </div>
</dialog>
