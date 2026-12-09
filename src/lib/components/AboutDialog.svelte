<script lang="ts">
  import BrandLogo from './BrandLogo.svelte';

  interface Props {
    noteCount: number;
    folderCount: number;
  }

  let { noteCount, folderCount }: Props = $props();

  let dialogEl = $state<HTMLDialogElement | null>(null);
  let pressedOutside = false;

  const APP_VERSION = '0.1.2';

  export function open(): void {
    if (dialogEl && !dialogEl.open) {
      dialogEl.showModal();
    }
  }

  export function close(): void {
    dialogEl?.close();
  }

  function isPointerOutside(e: PointerEvent): boolean {
    if (!dialogEl) return false;
    const r = dialogEl.getBoundingClientRect();
    return e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom;
  }
</script>

<dialog
  bind:this={dialogEl}
  closedby="any"
  aria-labelledby="about-dialog-title"
  class="m-auto w-[min(340px,calc(100vw-32px))] rounded-2xl shadow-2xl"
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
    class="rounded-2xl border p-5 text-center space-y-4"
    style="background: var(--m-card); border-color: var(--m-border); color: var(--m-fg);"
  >
    <div class="pt-1 flex flex-col items-center gap-2">
      <BrandLogo class="h-9 w-auto" />
      <h1 id="about-dialog-title" class="sr-only">关于 oneMemo</h1>
      <span
        class="inline-flex items-center px-2.5 py-0.5 rounded-full text-xs font-medium tabular-nums"
        style="background: var(--m-accent-soft); color: var(--m-accent);"
      >
        v{APP_VERSION}
      </span>
      <p class="text-sm leading-relaxed" style="color: var(--m-muted);">
        极致轻量、离线优先的现代极简备忘录
      </p>
    </div>

    <div
      class="rounded-xl border px-3.5 py-2.5 text-left space-y-2 text-xs"
      style="background: var(--m-bg); border-color: var(--m-border); color: var(--m-muted);"
    >
      <div class="flex items-center justify-between gap-2">
        <span>本地数据</span>
        <span class="font-medium tabular-nums" style="color: var(--m-fg);">
          {noteCount} 条备忘录 · {folderCount} 个文件夹
        </span>
      </div>
      <div class="h-px" style="background: var(--m-border);"></div>
      <div class="flex items-center justify-between gap-2">
        <span>存储引擎</span>
        <span class="font-medium" style="color: var(--m-fg);">Local-First · SQLite FTS5</span>
      </div>
    </div>

    <form method="dialog">
      <!-- svelte-ignore a11y_autofocus -->
      <button
        type="submit"
        value="close"
        autofocus
        class="w-full min-h-[44px] py-2.5 rounded-xl border text-sm font-medium transition-opacity active:opacity-80"
        style="background: var(--m-hover); border-color: var(--m-border); color: var(--m-fg);"
      >
        关闭
      </button>
    </form>
  </div>
</dialog>
