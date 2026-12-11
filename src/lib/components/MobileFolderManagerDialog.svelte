<script lang="ts">
  import { tick } from 'svelte';
  import { isImeConfirmEvent } from '../editor/ime';
  import { DEFAULT_FOLDER_COLOR, FOLDER_COLOR_PRESETS } from '../folderColors';
  import type { Folder } from '../types';

  interface Props {
    folders: Folder[];
    folderCounts: Record<string, number>;
    onCreateFolder: (name: string, color: string | null) => void;
    onRenameFolder: (id: string, name: string) => void;
    onUpdateFolderColor: (id: string, color: string | null) => void;
    onDeleteFolder: (id: string) => void;
  }

  let {
    folders,
    folderCounts,
    onCreateFolder,
    onRenameFolder,
    onUpdateFolderColor,
    onDeleteFolder,
  }: Props = $props();

  let dialogEl = $state<HTMLDialogElement | null>(null);
  let pressedOutside = false;

  // Add folder state
  let adding = $state(false);
  let newName = $state('');
  let newColor = $state<string>(DEFAULT_FOLDER_COLOR);
  let addError = $state('');
  let addInputEl = $state<HTMLInputElement | null>(null);
  let addCompEndAt: number | null = null;

  // Rename / Color edit state
  let editingId = $state<string | null>(null);
  let editName = $state('');
  let editError = $state('');
  let editInputEl = $state<HTMLInputElement | null>(null);
  let editCompEndAt: number | null = null;
  let colorPickerFolderId = $state<string | null>(null);

  // Delete confirmation dialog state
  let pendingDelete = $state<Folder | null>(null);
  let deleteDialogEl = $state<HTMLDialogElement | null>(null);
  let deletePressedOutside = false;

  export function open(): void {
    resetSubStates();
    if (dialogEl && !dialogEl.open) {
      dialogEl.showModal();
    }
  }

  export function close(): void {
    if (deleteDialogEl?.open) {
      deleteDialogEl.close();
    }
    dialogEl?.close();
  }

  function resetSubStates(): void {
    adding = false;
    newName = '';
    newColor = DEFAULT_FOLDER_COLOR;
    addError = '';
    editingId = null;
    editName = '';
    editError = '';
    colorPickerFolderId = null;
  }

  function isPointerOutside(el: HTMLDialogElement | null, e: PointerEvent): boolean {
    if (!el) return false;
    const r = el.getBoundingClientRect();
    return e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom;
  }

  function isDuplicateName(rawName: string, excludeId?: string): boolean {
    const normalized = rawName.trim().toLowerCase();
    if (!normalized) return false;
    return folders.some(
      (f) => f.id !== excludeId && f.name.trim().toLowerCase() === normalized
    );
  }

  async function startAdd(): Promise<void> {
    editingId = null;
    editError = '';
    colorPickerFolderId = null;
    adding = true;
    newName = '';
    newColor = DEFAULT_FOLDER_COLOR;
    addError = '';
    await tick();
    addInputEl?.focus();
    addInputEl?.scrollIntoView({ block: 'nearest' });
  }

  function cancelAdd(): void {
    adding = false;
    newName = '';
    addError = '';
  }

  function submitAdd(): void {
    const trimmed = newName.trim();
    if (!trimmed) {
      addError = '请输入文件夹名称';
      addInputEl?.focus();
      return;
    }
    if (isDuplicateName(trimmed)) {
      addError = '已存在同名文件夹';
      addInputEl?.focus();
      return;
    }
    onCreateFolder(trimmed, newColor);
    cancelAdd();
  }

  async function startRename(folder: Folder): Promise<void> {
    adding = false;
    addError = '';
    colorPickerFolderId = null;
    editingId = folder.id;
    editName = folder.name;
    editError = '';
    await tick();
    editInputEl?.focus();
    editInputEl?.select();
    editInputEl?.scrollIntoView({ block: 'nearest' });
  }

  function cancelRename(): void {
    editingId = null;
    editName = '';
    editError = '';
  }

  function submitRename(folder: Folder): void {
    const trimmed = editName.trim();
    if (!trimmed) {
      editError = '文件夹名称不能为空';
      editInputEl?.focus();
      return;
    }
    if (trimmed === folder.name) {
      cancelRename();
      return;
    }
    if (isDuplicateName(trimmed, folder.id)) {
      editError = '已存在同名文件夹';
      editInputEl?.focus();
      return;
    }
    onRenameFolder(folder.id, trimmed);
    cancelRename();
  }

  async function requestDelete(folder: Folder): Promise<void> {
    pendingDelete = folder;
    await tick();
    if (deleteDialogEl && !deleteDialogEl.open) {
      deleteDialogEl.showModal();
    }
  }

  function handleDeleteDialogClose(): void {
    if (!deleteDialogEl) return;
    const choice = deleteDialogEl.returnValue;
    deleteDialogEl.returnValue = '';
    const target = pendingDelete;
    pendingDelete = null;
    if (choice === 'confirm' && target) {
      if (editingId === target.id) cancelRename();
      if (colorPickerFolderId === target.id) colorPickerFolderId = null;
      onDeleteFolder(target.id);
    }
  }
</script>

<dialog
  bind:this={dialogEl}
  closedby="any"
  aria-labelledby="mobile-folder-mgr-title"
  class="{adding || editingId
    ? 'mx-auto mt-[max(5dvh,16px)] mb-auto'
    : 'm-auto'} w-[min(400px,calc(100vw-24px))] rounded-2xl shadow-2xl"
  onclose={resetSubStates}
  onpointerdown={(e) => {
    if (!('closedBy' in HTMLDialogElement.prototype)) {
      pressedOutside = isPointerOutside(dialogEl, e);
    }
  }}
  onpointerup={(e) => {
    if (
      !('closedBy' in HTMLDialogElement.prototype) &&
      pressedOutside &&
      isPointerOutside(dialogEl, e)
    ) {
      dialogEl?.close();
    }
    pressedOutside = false;
  }}
>
  <div
    class="rounded-2xl border flex flex-col overflow-hidden"
    style="
      background: var(--m-card);
      border-color: var(--m-border);
      color: var(--m-fg);
      max-height: min(78dvh, calc(100dvh - var(--kb-offset, 0px) - 36px));
    "
  >
    <!-- Header -->
    <div
      class="px-4 py-3 border-b flex items-center justify-between gap-2 shrink-0"
      style="border-color: var(--m-border);"
    >
      <h1 id="mobile-folder-mgr-title" class="text-[17px] font-semibold tracking-tight">
        管理文件夹
      </h1>
      <div class="flex items-center gap-1">
        {#if !adding}
          <button
            type="button"
            class="min-h-[38px] px-3 py-1.5 rounded-xl text-sm font-medium inline-flex items-center gap-1 transition-opacity active:opacity-75"
            style="background: var(--m-accent-soft); color: var(--m-accent);"
            onclick={() => void startAdd()}
          >
            <svg aria-hidden="true" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.3" stroke-linecap="round">
              <line x1="12" y1="5" x2="12" y2="19" />
              <line x1="5" y1="12" x2="19" y2="12" />
            </svg>
            <span>新建</span>
          </button>
        {/if}
        <button
          type="button"
          class="touch-btn flex items-center justify-center rounded-xl transition-opacity active:opacity-70"
          style="color: var(--m-muted);"
          aria-label="关闭管理文件夹"
          onclick={() => dialogEl?.close()}
        >
          <svg aria-hidden="true" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
            <line x1="18" y1="6" x2="6" y2="18" />
            <line x1="6" y1="6" x2="18" y2="18" />
          </svg>
        </button>
      </div>
    </div>

    <!-- Body -->
    <div class="p-3.5 overflow-y-auto thin-scroll space-y-2.5 flex-1">
      {#if adding}
        <div class="space-y-2.5 pb-1">
          <!-- 独立文本框容器：按钮放在文本框外层 -->
          <div
            class="rounded-xl border px-3 py-2.5 flex items-center gap-2.5"
            style="background: var(--m-bg); border-color: {addError ? 'var(--m-danger)' : 'var(--m-accent)'};"
          >
            <svg
              aria-hidden="true"
              width="19"
              height="19"
              viewBox="0 0 24 24"
              fill="currentColor"
              fill-opacity="0.2"
              stroke="currentColor"
              stroke-width="1.9"
              class="shrink-0"
              style="color: {newColor};"
            >
              <path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z" />
            </svg>
            <input
              bind:this={addInputEl}
              bind:value={newName}
              type="text"
              enterkeyhint="done"
              placeholder="输入新文件夹名称"
              aria-label="新文件夹名称"
              aria-invalid={Boolean(addError)}
              class="flex-1 min-w-0 bg-transparent text-base outline-none"
              style="color: var(--m-fg);"
              oninput={() => {
                addError = isDuplicateName(newName) ? '已存在同名文件夹' : '';
              }}
              oncompositionend={(e) => {
                addCompEndAt = e.timeStamp;
              }}
              onkeydown={(e) => {
                if (e.key === 'Enter') {
                  if (isImeConfirmEvent(e, addCompEndAt)) return;
                  e.preventDefault();
                  submitAdd();
                } else if (e.key === 'Escape') {
                  e.preventDefault();
                  e.stopPropagation();
                  cancelAdd();
                }
              }}
            />
          </div>

          {#if addError}
            <p class="text-xs px-1" style="color: var(--m-danger);" role="alert">{addError}</p>
          {/if}

          <div
            class="flex items-center justify-between gap-1.5 px-0.5"
            role="radiogroup"
            aria-label="选择新文件夹颜色"
          >
            {#each FOLDER_COLOR_PRESETS as preset (preset.id)}
              {@const picked = newColor === preset.value}
              <button
                type="button"
                role="radio"
                aria-checked={picked}
                aria-label={preset.label}
                class="w-7 h-7 rounded-full flex items-center justify-center transition-transform active:scale-95"
                onclick={() => (newColor = preset.value)}
              >
                <span
                  class="w-5 h-5 rounded-full"
                  style="
                    background: {preset.value};
                    box-shadow: {picked ? `0 0 0 2px var(--m-card), 0 0 0 4px ${preset.value}` : 'none'};
                  "
                ></span>
              </button>
            {/each}
          </div>

          <div class="flex items-center justify-end gap-2 pt-0.5">
            <button
              type="button"
              class="min-h-[38px] px-3.5 py-1.5 rounded-xl border text-sm font-medium"
              style="background: var(--m-hover); border-color: var(--m-border); color: var(--m-muted);"
              onclick={cancelAdd}
            >
              取消
            </button>
            <button
              type="button"
              class="min-h-[38px] px-4 py-1.5 rounded-xl text-sm font-medium text-white"
              style="background: var(--m-accent);"
              onclick={submitAdd}
            >
              添加
            </button>
          </div>
        </div>
      {/if}

      {#if folders.length === 0}
        <div class="py-10 px-4 text-center space-y-1.5">
          <p class="text-[15px] font-medium" style="color: var(--m-fg);">还没有自定义文件夹</p>
          <p class="text-xs leading-relaxed" style="color: var(--m-muted);">
            点击右上角「新建」创建分类，轻松整理备忘录
          </p>
        </div>
      {:else}
        <div class="space-y-1.5">
          {#each folders as folder (folder.id)}
            {#if editingId === folder.id}
              <!-- 编辑态：独立文本框与外层操作按钮分离 -->
              <div class="py-1 space-y-2.5">
                <input
                  bind:this={editInputEl}
                  bind:value={editName}
                  type="text"
                  enterkeyhint="done"
                  aria-label="重命名文件夹"
                  aria-invalid={Boolean(editError)}
                  class="w-full px-3 py-2.5 rounded-xl text-base border outline-none"
                  style="background: var(--m-bg); border-color: {editError ? 'var(--m-danger)' : 'var(--m-accent)'}; color: var(--m-fg);"
                  oninput={() => {
                    editError = isDuplicateName(editName, folder.id) ? '已存在同名文件夹' : '';
                  }}
                  oncompositionend={(e) => {
                    editCompEndAt = e.timeStamp;
                  }}
                  onkeydown={(e) => {
                    if (e.key === 'Enter') {
                      if (isImeConfirmEvent(e, editCompEndAt)) return;
                      e.preventDefault();
                      submitRename(folder);
                    } else if (e.key === 'Escape') {
                      e.preventDefault();
                      e.stopPropagation();
                      cancelRename();
                    }
                  }}
                />
                {#if editError}
                  <p class="text-xs px-1" style="color: var(--m-danger);" role="alert">{editError}</p>
                {/if}
                <div class="flex items-center justify-end gap-2">
                  <button
                    type="button"
                    class="min-h-[38px] px-3.5 py-1.5 rounded-xl border text-sm font-medium"
                    style="background: var(--m-hover); border-color: var(--m-border); color: var(--m-muted);"
                    onclick={cancelRename}
                  >
                    取消
                  </button>
                  <button
                    type="button"
                    class="min-h-[38px] px-4 py-1.5 rounded-xl text-sm font-medium text-white"
                    style="background: var(--m-accent);"
                    onclick={() => submitRename(folder)}
                  >
                    保存
                  </button>
                </div>
              </div>
            {:else}
              <div
                class="rounded-xl border transition-colors"
                style="background: var(--m-bg); border-color: var(--m-border);"
              >
                <div class="min-h-[50px] pl-2.5 pr-1.5 py-1 flex items-center justify-between gap-1.5">
                  <button
                    type="button"
                    class="flex items-center gap-2.5 min-w-0 flex-1 py-1.5 text-left"
                    aria-label="修改 {folder.name} 颜色"
                    aria-expanded={colorPickerFolderId === folder.id}
                    onclick={() => {
                      colorPickerFolderId = colorPickerFolderId === folder.id ? null : folder.id;
                    }}
                  >
                    <span
                      class="w-8 h-8 rounded-lg flex items-center justify-center shrink-0"
                      style="background: color-mix(in srgb, {folder.color ?? 'var(--m-muted)'} 14%, transparent);"
                    >
                      <svg
                        aria-hidden="true"
                        width="17"
                        height="17"
                        viewBox="0 0 24 24"
                        fill={folder.color ? 'currentColor' : 'none'}
                        fill-opacity={folder.color ? '0.24' : '0'}
                        stroke="currentColor"
                        stroke-width="1.9"
                        style="color: {folder.color ?? 'var(--m-muted)'};"
                      >
                        <path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z" />
                      </svg>
                    </span>
                    <span class="min-w-0 flex-1">
                      <span class="block text-[15px] font-medium truncate" style="color: var(--m-fg);">
                        {folder.name}
                      </span>
                      <span class="block text-[11px] tabular-nums" style="color: var(--m-muted);">
                        {folderCounts[folder.id] ?? 0} 条备忘录
                      </span>
                    </span>
                  </button>

                  <div class="flex items-center shrink-0">
                    <button
                      type="button"
                      class="touch-btn flex items-center justify-center rounded-xl transition-opacity active:opacity-65"
                      style="color: var(--m-muted);"
                      aria-label="重命名 {folder.name}"
                      onclick={() => void startRename(folder)}
                    >
                      <svg aria-hidden="true" width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">
                        <path d="M12 20h9" />
                        <path d="M16.5 3.5a2.121 2.121 0 0 1 3 3L7 19l-4 1 1-4L16.5 3.5z" />
                      </svg>
                    </button>
                    <button
                      type="button"
                      class="touch-btn flex items-center justify-center rounded-xl transition-opacity active:opacity-65"
                      style="color: var(--m-danger);"
                      aria-label="删除 {folder.name}"
                      onclick={() => void requestDelete(folder)}
                    >
                      <svg aria-hidden="true" width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">
                        <polyline points="3 6 5 6 21 6" />
                        <path d="M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6" />
                        <path d="M10 11v6M14 11v6" />
                      </svg>
                    </button>
                  </div>
                </div>

                {#if colorPickerFolderId === folder.id}
                  <div
                    class="px-3 pb-2.5 pt-2 border-t flex items-center justify-between gap-1"
                    style="border-color: var(--m-border);"
                    role="radiogroup"
                    aria-label="修改 {folder.name} 颜色"
                  >
                    {#each FOLDER_COLOR_PRESETS as preset (preset.id)}
                      {@const picked = folder.color === preset.value}
                      <button
                        type="button"
                        role="radio"
                        aria-checked={picked}
                        aria-label={preset.label}
                        class="w-7 h-7 rounded-full flex items-center justify-center transition-transform active:scale-95"
                        onclick={() => {
                          onUpdateFolderColor(folder.id, preset.value);
                          colorPickerFolderId = null;
                        }}
                      >
                        <span
                          class="w-5 h-5 rounded-full"
                          style="
                            background: {preset.value};
                            box-shadow: {picked ? `0 0 0 2px var(--m-bg), 0 0 0 4px ${preset.value}` : 'none'};
                          "
                        ></span>
                      </button>
                    {/each}
                  </div>
                {/if}
              </div>
            {/if}
          {/each}
        </div>
      {/if}
    </div>
  </div>
</dialog>

<!-- Delete Folder Confirmation <dialog> -->
<dialog
  bind:this={deleteDialogEl}
  closedby="any"
  aria-labelledby="mobile-delete-folder-title"
  class="m-auto w-[min(360px,calc(100vw-32px))] rounded-2xl shadow-2xl"
  onclose={handleDeleteDialogClose}
  onpointerdown={(e) => {
    if (!('closedBy' in HTMLDialogElement.prototype)) {
      deletePressedOutside = isPointerOutside(deleteDialogEl, e);
    }
  }}
  onpointerup={(e) => {
    if (
      !('closedBy' in HTMLDialogElement.prototype) &&
      deletePressedOutside &&
      isPointerOutside(deleteDialogEl, e)
    ) {
      deleteDialogEl?.close();
    }
    deletePressedOutside = false;
  }}
>
  {#if pendingDelete}
    {@const affectedCount = folderCounts[pendingDelete.id] ?? 0}
    <div
      class="rounded-2xl border p-5"
      style="background: var(--m-card); border-color: var(--m-border); color: var(--m-fg);"
    >
      <h1 id="mobile-delete-folder-title" class="text-base font-semibold mb-2">
        删除文件夹「{pendingDelete.name}」？
      </h1>
      <p class="text-sm leading-relaxed mb-5" style="color: var(--m-muted);">
        {#if affectedCount > 0}
          该文件夹中的 <strong style="color: var(--m-fg);">{affectedCount}</strong> 条备忘录将移至未分类保留，不会被删除。
        {:else}
          删除后将无法在分类中查看该文件夹，不会影响你的其他备忘录。
        {/if}
      </p>
      <form method="dialog" class="flex items-center justify-end gap-2">
        <!-- svelte-ignore a11y_autofocus -->
        <button
          type="submit"
          value="cancel"
          autofocus
          class="px-4 py-2.5 rounded-xl border text-sm font-medium transition-opacity hover:opacity-85"
          style="background: var(--m-hover); border-color: var(--m-border); color: var(--m-fg);"
        >
          取消
        </button>
        <button
          type="submit"
          value="confirm"
          class="px-4 py-2.5 rounded-xl text-sm font-medium transition-opacity hover:opacity-90"
          style="background: var(--m-danger); color: #ffffff;"
        >
          删除
        </button>
      </form>
    </div>
  {/if}
</dialog>
