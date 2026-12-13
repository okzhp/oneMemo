<script lang="ts">
  import type { SlashCommandItem, TableDimensions } from '../editor/slashCommands';
  import TableSizeGrid from './TableSizeGrid.svelte';

  interface Props {
    open: boolean;
    mode: 'list' | 'table-size';
    query: string;
    items: SlashCommandItem[];
    activeIndex: number;
    parsedTableDims: TableDimensions | null;
    tableRows: number;
    tableCols: number;
    anchorPos: { x: number; y: number; top: number };
    onHoverIndex: (idx: number) => void;
    onSelectCommand: (item: SlashCommandItem) => void;
    onHoverTableSize: (rows: number, cols: number) => void;
    onSelectTableSize: (rows: number, cols: number) => void;
    onBackToList: () => void;
    onClose: () => void;
  }

  let {
    open,
    mode,
    query,
    items,
    activeIndex,
    parsedTableDims,
    tableRows,
    tableCols,
    anchorPos,
    onHoverIndex,
    onSelectCommand,
    onHoverTableSize,
    onSelectTableSize,
    onBackToList,
    onClose,
  }: Props = $props();

  let popoverEl = $state<HTMLDivElement | null>(null);
  let itemEls: Record<string, HTMLButtonElement | undefined> = {};
  let fbLeft = $state(16);
  let fbTop = $state(16);

  const supportsPopover =
    typeof HTMLElement !== 'undefined' && 'showPopover' in HTMLElement.prototype;

  function computeFallbackPosition(): void {
    if (typeof window === 'undefined') return;
    const panelWidth = mode === 'table-size' ? 252 : 292;
    const panelHeight = mode === 'table-size' ? 250 : Math.min(320, Math.max(88, items.length * 46 + 44));
    const margin = 10;

    let left = anchorPos.x;
    if (left + panelWidth > window.innerWidth - margin) {
      left = Math.max(margin, window.innerWidth - panelWidth - margin);
    }
    left = Math.max(margin, left);

    let top = anchorPos.y + 6;
    if (top + panelHeight > window.innerHeight - margin) {
      const above = anchorPos.top - panelHeight - 6;
      top = above >= margin ? above : Math.max(margin, window.innerHeight - panelHeight - margin);
    }

    fbLeft = Math.round(left);
    fbTop = Math.round(top);
  }

  $effect(() => {
    // Depend on open, mode, items.length, and anchor coordinates
    const isOpen = open;
    void mode;
    void items.length;
    void anchorPos.x;
    void anchorPos.y;

    computeFallbackPosition();

    if (!popoverEl || !supportsPopover) return;
    if (isOpen) {
      try {
        if (!popoverEl.matches(':popover-open')) {
          popoverEl.showPopover();
        }
      } catch {
        // Ignore if already open or detached
      }
    } else {
      try {
        if (popoverEl.matches(':popover-open')) {
          popoverEl.hidePopover();
        }
      } catch {
        // Ignore if already closed
      }
    }
  });

  $effect(() => {
    if (!open || mode !== 'list') return;
    const activeItem = items[activeIndex];
    if (!activeItem) return;
    itemEls[activeItem.id]?.scrollIntoView({ block: 'nearest' });
  });

  $effect(() => {
    if (!open) return;
    const handlePointerDown = (e: PointerEvent) => {
      if (popoverEl && !popoverEl.contains(e.target as Node)) {
        onClose();
      }
    };
    document.addEventListener('pointerdown', handlePointerDown);
    return () => {
      document.removeEventListener('pointerdown', handlePointerDown);
    };
  });
</script>

<!-- Zero-size caret anchor placeholder for CSS Anchor Positioning -->
<div
  class="slash-anchor-point"
  style="left: {anchorPos.x}px; top: {anchorPos.y}px;"
  aria-hidden="true"
></div>

<div
  bind:this={popoverEl}
  data-keep-draft="true"
  popover="manual"
  role={mode === 'list' ? 'listbox' : 'dialog'}
  tabindex="-1"
  aria-label={mode === 'list' ? '快捷插入与格式菜单' : '选择表格行列数'}
  class="slash-popover rounded-2xl border shadow-xl overflow-hidden"
  class:slash-popover-open={open}
  style="
    --slash-fb-left: {fbLeft}px;
    --slash-fb-top: {fbTop}px;
    background: var(--m-card);
    border-color: var(--m-border);
    color: var(--m-fg);
  "
  onmousedown={(e) => e.preventDefault()}
>
  {#if mode === 'table-size'}
    <TableSizeGrid
      rows={tableRows}
      cols={tableCols}
      showBack={true}
      onHoverChange={onHoverTableSize}
      onSelect={onSelectTableSize}
      onBack={onBackToList}
    />
  {:else}
    <div class="w-[288px]">
      <!-- Compact Header -->
      <div
        class="px-3 py-1.5 border-b flex items-center justify-between gap-2 text-xs"
        style="border-color: var(--m-border); color: var(--m-muted);"
      >
        <span class="truncate font-mono">
          /{query || '输入关键字筛选'}
        </span>
        <span class="shrink-0 opacity-80">↑↓ · ↵</span>
      </div>

      <!-- Command List -->
      <div class="max-h-[296px] overflow-y-auto thin-scroll p-1.5 space-y-0.5">
        {#if items.length === 0}
          <div class="py-5 px-3 text-center text-sm" style="color: var(--m-muted);">
            没有匹配「/{query}」的格式
          </div>
        {:else}
          {#each items as item, idx (item.id)}
            {@const active = idx === activeIndex}
            <button
              bind:this={itemEls[item.id]}
              type="button"
              role="option"
              aria-selected={active}
              class="w-full px-2.5 py-2 rounded-xl flex items-center gap-2.5 text-left transition-colors"
              style="background: {active ? 'var(--m-active)' : 'transparent'}; color: var(--m-fg);"
              onpointermove={() => {
                if (activeIndex !== idx) onHoverIndex(idx);
              }}
              onmousedown={(e) => e.preventDefault()}
              onclick={() => onSelectCommand(item)}
            >
              <!-- Leading Icon Slot -->
              <span
                class="w-8 h-8 rounded-lg flex items-center justify-center shrink-0 text-[13px] font-semibold"
                style="background: {active ? 'var(--m-accent-soft)' : 'var(--m-hover)'}; color: {active ? 'var(--m-accent)' : 'var(--m-muted)'};"
                aria-hidden="true"
              >
                {#if item.id === 'table'}
                  <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                    <rect x="3" y="4" width="18" height="16" rx="2" />
                    <line x1="3" y1="10" x2="21" y2="10" />
                    <line x1="3" y1="15" x2="21" y2="15" />
                    <line x1="9" y1="4" x2="9" y2="20" />
                    <line x1="15" y1="4" x2="15" y2="20" />
                  </svg>
                {:else if item.id === 'todo'}
                  <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                    <circle cx="12" cy="12" r="9" />
                    <path d="M8.5 12.5l2.2 2.2 4.8-5.2" />
                  </svg>
                {:else if item.id === 'h1'}
                  H1
                {:else if item.id === 'h2'}
                  H2
                {:else if item.id === 'h3'}
                  H3
                {:else if item.id === 'bullet'}
                  <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.1">
                    <circle cx="5" cy="7" r="1.5" fill="currentColor" />
                    <circle cx="5" cy="12" r="1.5" fill="currentColor" />
                    <circle cx="5" cy="17" r="1.5" fill="currentColor" />
                    <line x1="10" y1="7" x2="20" y2="7" />
                    <line x1="10" y1="12" x2="20" y2="12" />
                    <line x1="10" y1="17" x2="20" y2="17" />
                  </svg>
                {:else if item.id === 'numbered'}
                  <span class="font-mono text-xs">1.</span>
                {:else if item.id === 'quote'}
                  <span class="text-base leading-none">“</span>
                {:else if item.id === 'code'}
                  <span class="font-mono text-xs">&lt;/&gt;</span>
                {:else if item.id === 'divider'}
                  <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round">
                    <line x1="4" y1="12" x2="20" y2="12" />
                  </svg>
                {:else}
                  <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                    <rect x="3" y="3" width="18" height="18" rx="2" />
                    <circle cx="8.5" cy="8.5" r="1.5" />
                    <polyline points="21 15 16 10 5 21" />
                  </svg>
                {/if}
              </span>

              <!-- Label & Description -->
              <span class="flex-1 min-w-0">
                <span class="flex items-center gap-1.5">
                  <span class="text-sm font-medium truncate">{item.label}</span>
                  {#if item.id === 'table' && parsedTableDims}
                    <span
                      class="px-1.5 py-0.5 rounded text-[11px] font-semibold tabular-nums"
                      style="background: var(--m-accent-soft); color: var(--m-accent);"
                    >
                      {parsedTableDims.rows}×{parsedTableDims.cols}
                    </span>
                  {/if}
                </span>
                <span class="block text-xs truncate" style="color: var(--m-muted);">
                  {item.id === 'table' && parsedTableDims
                    ? `直接插入 ${parsedTableDims.rows} 行 × ${parsedTableDims.cols} 列表格`
                    : item.description}
                </span>
              </span>

              <!-- Trailing Command Hint -->
              <span class="flex items-center gap-1 shrink-0 text-xs font-mono" style="color: var(--m-muted);" aria-hidden="true">
                <span>{item.command}</span>
                {#if item.hasSubPicker && !parsedTableDims}
                  <span class="opacity-70">›</span>
                {/if}
              </span>
            </button>
          {/each}
        {/if}
      </div>
    </div>
  {/if}
</div>
