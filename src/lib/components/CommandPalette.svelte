<script lang="ts">
  import { extractNoteMeta } from '../editor/markdown';
  import { MOD_LABEL } from '../platform';
  import type { Note } from '../types';

  interface Props {
    notes: Note[];
    hasActiveNote: boolean;
    onSelectNote: (id: string) => void;
    onCreateNote: () => void;
    onExportActiveMarkdown: () => void;
    onExportBackup: () => void;
    onCycleTheme: () => void;
  }

  let {
    notes,
    hasActiveNote,
    onSelectNote,
    onCreateNote,
    onExportActiveMarkdown,
    onExportBackup,
    onCycleTheme,
  }: Props = $props();

  let dialogEl = $state<HTMLDialogElement | null>(null);
  let inputEl = $state<HTMLInputElement | null>(null);
  let query = $state('');
  let pressedOutside = false;

  export function open(): void {
    query = '';
    dialogEl?.showModal();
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

  const filteredItems = $derived.by(() => {
    const term = query.trim().toLowerCase();
    const commands = [
      { id: 'cmd-new', kind: 'cmd' as const, label: '新建备忘录', hint: `${MOD_LABEL}N`, run: onCreateNote },
      ...(hasActiveNote
        ? [
            {
              id: 'cmd-export-md',
              kind: 'cmd' as const,
              label: '导出当前备忘录为 Markdown (.md)',
              hint: '导出',
              run: onExportActiveMarkdown,
            },
          ]
        : []),
      {
        id: 'cmd-export-backup',
        kind: 'cmd' as const,
        label: '导出全库本地备份 (.json)',
        hint: '备份',
        run: onExportBackup,
      },
      { id: 'cmd-theme', kind: 'cmd' as const, label: '切换外观主题（系统 / 浅色 / 深色）', hint: '外观', run: onCycleTheme },
    ].filter((c) => !term || c.label.toLowerCase().includes(term));

    const matchedNotes = notes
      .filter((n) => !n.deleted_at && (!term || n.content.toLowerCase().includes(term)))
      .slice(0, 8)
      .map((n) => {
        const meta = extractNoteMeta(n.content);
        return {
          id: n.id,
          kind: 'note' as const,
          label: meta.title,
          hint: meta.summary,
          run: () => onSelectNote(n.id),
        };
      });

    return [...commands, ...matchedNotes];
  });
</script>

<!-- Native modal dialog with light-dismiss (closedby="any") + Safari pointer fallback per Modern Web Guidance -->
<dialog
  bind:this={dialogEl}
  closedby="any"
  aria-label="快速命令与搜索面板"
  class="mx-auto mt-[12vh] w-full rounded-2xl shadow-2xl"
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
        aria-label="命令或备忘录关键词"
        placeholder="搜索备忘录或执行命令..."
        class="flex-1 bg-transparent text-xs outline-none"
        style="color: var(--m-fg);"
      />
      <form method="dialog">
        <button
          type="submit"
          class="text-xs px-2 py-0.5 rounded cursor-pointer"
          style="background: var(--m-hover); color: var(--m-muted);"
        >
          ESC
        </button>
      </form>
    </div>

    <div class="max-h-[320px] overflow-y-auto thin-scroll p-1.5 space-y-0.5">
      {#if filteredItems.length === 0}
        <div class="py-8 text-center text-xs" style="color: var(--m-muted);">未找到匹配结果</div>
      {:else}
        {#each filteredItems as item (item.id)}
          <button
            type="button"
            class="touch-btn w-full px-3 py-2 rounded-lg flex items-center justify-between gap-3 text-xs text-left transition-colors cursor-pointer hover:opacity-90"
            style="color: var(--m-fg);"
            onclick={() => {
              close();
              item.run();
            }}
          >
            <span class="flex items-center gap-2 min-w-0">
              <span
                class="px-1.5 py-0.5 rounded shrink-0"
                style="background: {item.kind === 'cmd' ? 'var(--m-accent-soft)' : 'var(--m-hover)'}; color: {item.kind === 'cmd' ? 'var(--m-accent)' : 'var(--m-muted)'};"
              >
                {item.kind === 'cmd' ? '命令' : '笔记'}
              </span>
              <span class="truncate font-medium">{item.label}</span>
            </span>
            <span class="truncate max-w-[160px] opacity-65">{item.hint}</span>
          </button>
        {/each}
      {/if}
    </div>
  </div>
</dialog>
