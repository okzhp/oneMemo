<script lang="ts">
  interface Props {
    rows: number;
    cols: number;
    showBack?: boolean;
    onHoverChange?: (rows: number, cols: number) => void;
    onSelect: (rows: number, cols: number) => void;
    onBack?: () => void;
  }

  let {
    rows,
    cols,
    showBack = false,
    onHoverChange,
    onSelect,
    onBack,
  }: Props = $props();

  const GRID_ROWS = 6;
  const GRID_COLS = 6;
  const PRESETS: Array<{ rows: number; cols: number }> = [
    { rows: 2, cols: 2 },
    { rows: 3, cols: 3 },
    { rows: 4, cols: 3 },
    { rows: 5, cols: 4 },
  ];

  const rowIndices = Array.from({ length: GRID_ROWS }, (_, i) => i + 1);
  const colIndices = Array.from({ length: GRID_COLS }, (_, i) => i + 1);
</script>

<div class="p-2.5 w-[228px] select-none">
  <div class="flex items-center justify-between gap-2 mb-2">
    <div class="flex items-center gap-1 min-w-0">
      {#if showBack && onBack}
        <button
          type="button"
          class="p-0.5 rounded-md cursor-pointer transition-colors hover:opacity-80"
          style="color: var(--m-muted);"
          title="返回格式列表 (Esc)"
          aria-label="返回格式列表"
          onmousedown={(e) => e.preventDefault()}
          onclick={onBack}
        >
          <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2">
            <polyline points="15 18 9 12 15 6" />
          </svg>
        </button>
      {/if}
      <span class="text-xs font-medium truncate" style="color: var(--m-fg);">选择表格尺寸</span>
    </div>
    <span
      class="text-xs font-semibold tabular-nums px-1.5 py-0.5 rounded-md shrink-0"
      style="background: var(--m-accent-soft); color: var(--m-accent);"
    >
      {rows} × {cols}
    </span>
  </div>

  <!-- Interactive 6x6 Dimension Grid -->
  <div
    class="grid gap-1 p-1.5 rounded-xl border"
    style="grid-template-columns: repeat(6, minmax(0, 1fr)); background: var(--m-bg); border-color: var(--m-border);"
    role="grid"
    aria-label="表格行列网格"
  >
    {#each rowIndices as r (r)}
      {#each colIndices as c (c)}
        {@const active = r <= rows && c <= cols}
        {@const isHeader = r === 1}
        <button
          type="button"
          class="h-5 rounded-[5px] border transition-colors cursor-pointer"
          style="
            background: {active
              ? isHeader
                ? 'color-mix(in srgb, var(--m-accent) 34%, transparent)'
                : 'var(--m-accent-soft)'
              : 'var(--m-card)'};
            border-color: {active ? 'var(--m-accent)' : 'var(--m-border)'};
          "
          aria-label="插入 {r} 行 {c} 列表格"
          onpointerenter={() => onHoverChange?.(r, c)}
          onmousedown={(e) => e.preventDefault()}
          onclick={() => onSelect(r, c)}
        ></button>
      {/each}
    {/each}
  </div>

  <!-- Quick Presets & Confirm -->
  <div class="mt-2 flex items-center justify-between gap-1">
    <div class="flex items-center gap-1">
      {#each PRESETS as preset (`${preset.rows}x${preset.cols}`)}
        {@const isMatch = rows === preset.rows && cols === preset.cols}
        <button
          type="button"
          class="px-1.5 py-0.5 rounded text-[11px] tabular-nums cursor-pointer transition-colors"
          style="background: {isMatch ? 'var(--m-accent-soft)' : 'var(--m-hover)'}; color: {isMatch ? 'var(--m-accent)' : 'var(--m-muted)'};"
          onmousedown={(e) => e.preventDefault()}
          onpointerenter={() => onHoverChange?.(preset.rows, preset.cols)}
          onclick={() => onSelect(preset.rows, preset.cols)}
        >
          {preset.rows}×{preset.cols}
        </button>
      {/each}
    </div>
  </div>

  <div class="mt-2 pt-2 border-t flex items-center justify-between gap-2" style="border-color: var(--m-border);">
    <span class="text-[11px]" style="color: var(--m-muted);">方向键微调 · ↵ 确认</span>
    <button
      type="button"
      class="px-2 py-0.5 rounded-md text-xs font-medium cursor-pointer transition-opacity hover:opacity-90 shrink-0"
      style="background: var(--m-accent); color: #ffffff;"
      onmousedown={(e) => e.preventDefault()}
      onclick={() => onSelect(rows, cols)}
    >
      插入
    </button>
  </div>
</div>
