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

  function getFolder(folderId: string | null): Folder | null {
    if (!folderId) return null;
    return folders.find((f) => f.id === folderId) ?? null;
  }

  function getFolderName(folderId: string | null): string {
    return getFolder(folderId)?.name ?? '';
  }

  function highlightMatch(text: string, q: string): string {
    const safe = escapeHtml(text);
    const term = q.trim();
    if (!term) return safe;
    const escaped = term.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
    return safe.replace(new RegExp(`(${escaped})`, 'gi'), '<mark class="search-hl">$1</mark>');
  }

  const hasQuery = $derived(query.trim().length > 0);

  const matchedNotes = $derived.by(() => {
    const term = query.trim().toLowerCase();
    if (!term) return [];
    return notes
      .filter((n) => {
        if (n.deleted_at !== null) return false;
        const folderName = getFolderName(n.folder_id).toLowerCase();
        return n.content.toLowerCase().includes(term) || folderName.includes(term);
      })
      .sort((a, b) => b.updated_at - a.updated_at)
      .slice(0, 20)
      .map((n) => {
        const meta = extractNoteMeta(n.content);
        const folder = getFolder(n.folder_id);
        return {
          id: n.id,
          title: meta.title,
          summary: meta.summary,
          folderName: folder?.name ?? '',
          folderColor: folder?.color ?? null,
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
  aria-label="全局搜索"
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
    <div
      class="flex items-center gap-2.5 px-4 py-3 {hasQuery ? 'border-b' : ''}"
      style="border-color: var(--m-border);"
    >
      <svg aria-hidden="true" width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" style="color: var(--m-muted);">
        <circle cx="11" cy="11" r="8" />
        <line x1="21" y1="21" x2="16.65" y2="16.65" />
      </svg>
      <input
        bind:this={inputEl}
        bind:value={query}
        type="text"
        aria-label="全局搜索"
        placeholder="全局搜索"
        class="flex-1 bg-transparent text-sm outline-none"
        style="color: var(--m-fg);"
        oncompositionend={(e) => {
          lastCompEndAt = e.timeStamp;
        }}
        onkeydown={handleInputKeyDown}
      />
      <form method="dialog">
        <button
          type="submit"
          class="btn-hover-surface text-xs px-2 py-0.5 rounded"
          style="background: var(--m-hover); color: var(--m-muted);"
        >
          ESC
        </button>
      </form>
    </div>

    {#if hasQuery}
      <div class="max-h-[340px] overflow-y-auto thin-scroll p-1.5 space-y-0.5">
        {#if matchedNotes.length === 0}
          <div class="py-8 text-center text-sm" style="color: var(--m-muted);">
            未找到匹配的备忘录
          </div>
        {:else}
          {#each matchedNotes as item, idx (item.id)}
            {@const active = idx === activeIndex}
            <button
              bind:this={itemEls[item.id]}
              type="button"
              class="touch-btn w-full px-3 py-2 rounded-lg flex items-center justify-between gap-3 text-sm text-left transition-colors"
              style="background: {active ? 'var(--m-active)' : 'transparent'}; color: var(--m-fg);"
              onpointermove={() => {
                if (activeIndex !== idx) activeIndex = idx;
              }}
              onclick={() => selectAndClose(item.id)}
            >
              <span class="min-w-0 flex-1">
                <span class="flex items-center gap-1.5 min-w-0">
                  {#if item.isPinned}
                    <svg aria-hidden="true" width="13" height="13" viewBox="0 0 24 24" fill="currentColor" class="shrink-0" style="color: var(--m-accent);">
                      <path d="M12 17v5M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1z" />
                    </svg>
                  {/if}
                  <span class="truncate font-medium">{@html highlightMatch(item.title, query)}</span>
                </span>
                {#if item.summary}
                  <span class="block truncate text-xs mt-0.5 opacity-65" style="color: var(--m-muted);">
                    {@html highlightMatch(item.summary, query)}
                  </span>
                {/if}
              </span>
              {#if item.folderName}
                <span class="shrink-0 inline-flex items-center gap-1 text-xs px-2 py-0.5 rounded" style="background: var(--m-hover); color: var(--m-muted);">
                  <svg
                    aria-hidden="true"
                    width="12"
                    height="12"
                    viewBox="0 0 24 24"
                    fill={item.folderColor ? 'currentColor' : 'none'}
                    fill-opacity={item.folderColor ? '0.2' : '0'}
                    stroke="currentColor"
                    stroke-width="2"
                    class="shrink-0"
                    style="color: {item.folderColor ?? 'currentColor'};"
                  >
                    <path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z" />
                  </svg>
                  <span>{item.folderName}</span>
                </span>
              {/if}
            </button>
          {/each}
        {/if}
      </div>
    {/if}
  </div>
</dialog>
