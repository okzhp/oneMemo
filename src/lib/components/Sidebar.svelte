<script lang="ts">
  import type { Folder, NavView, ThemePreference } from '../types';

  interface Props {
    folders: Folder[];
    activeNav: NavView;
    allCount: number;
    pinnedCount: number;
    trashCount: number;
    folderCounts: Record<string, number>;
    theme: ThemePreference;
    isNative: boolean;
    mobileOpen: boolean;
    onSelectNav: (nav: NavView) => void;
    onCreateFolder: (name: string) => void;
    onDeleteFolder: (id: string) => void;
    onCycleTheme: () => void;
    onCloseMobile: () => void;
  }

  let {
    folders,
    activeNav,
    allCount,
    pinnedCount,
    trashCount,
    folderCounts,
    theme,
    isNative,
    mobileOpen,
    onSelectNav,
    onCreateFolder,
    onDeleteFolder,
    onCycleTheme,
    onCloseMobile,
  }: Props = $props();

  let addingFolder = $state(false);
  let newFolderName = $state('');
  let folderInputEl = $state<HTMLInputElement | null>(null);

  function openAddFolder(): void {
    addingFolder = !addingFolder;
    if (addingFolder) {
      newFolderName = '';
      requestAnimationFrame(() => folderInputEl?.focus());
    }
  }

  function submitFolder(): void {
    const trimmed = newFolderName.trim();
    if (!trimmed) {
      addingFolder = false;
      return;
    }
    onCreateFolder(trimmed);
    newFolderName = '';
    addingFolder = false;
  }

  const themeLabel = $derived(
    theme === 'system' ? '跟随系统' : theme === 'light' ? '浅色模式' : '深色模式'
  );
</script>

{#if mobileOpen}
  <button
    type="button"
    aria-label="关闭侧栏"
    class="fixed inset-0 z-30 md:hidden cursor-default"
    style="background: rgba(0, 0, 0, 0.36);"
    onclick={onCloseMobile}
  ></button>
{/if}

<aside
  class="fixed md:relative inset-y-0 left-0 z-40 w-[224px] shrink-0 flex flex-col border-r transition-transform duration-200 {mobileOpen
    ? 'translate-x-0'
    : '-translate-x-full md:translate-x-0'}"
  style="background: var(--m-sidebar); border-color: var(--m-border);"
>
  <!-- Brand & Local Status -->
  <div class="h-12 px-3.5 flex items-center justify-between shrink-0">
    <div class="flex items-center gap-2 min-w-0">
      <span
        class="inline-flex items-center justify-center w-6 h-6 rounded-lg shrink-0"
        style="background: var(--m-accent-soft); color: var(--m-accent);"
      >
        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round">
          <path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z" />
          <polyline points="14 2 14 8 20 8" />
          <line x1="8" y1="13" x2="16" y2="13" />
          <line x1="8" y1="17" x2="13" y2="17" />
        </svg>
      </span>
      <span class="text-sm font-semibold tracking-tight truncate">oneMemo</span>
    </div>

    <button
      type="button"
      class="md:hidden p-1 rounded-md cursor-pointer"
      style="color: var(--m-muted);"
      aria-label="关闭侧栏"
      onclick={onCloseMobile}
    >
      <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
        <line x1="18" y1="6" x2="6" y2="18" />
        <line x1="6" y1="6" x2="18" y2="18" />
      </svg>
    </button>
  </div>

  <!-- Smart Views -->
  <nav class="px-2.5 space-y-0.5" aria-label="智能分类">
    <button
      type="button"
      class="w-full px-2.5 py-2 rounded-lg flex items-center justify-between text-xs transition-colors cursor-pointer"
      style="background: {activeNav === 'all' ? 'var(--m-active)' : 'transparent'}; color: {activeNav === 'all' ? 'var(--m-fg)' : 'var(--m-muted)'}; font-weight: {activeNav === 'all' ? '500' : '400'};"
      onclick={() => onSelectNav('all')}
    >
      <span class="flex items-center gap-2.5">
        <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" style="color: {activeNav === 'all' ? 'var(--m-accent)' : 'currentColor'};">
          <path d="M4 6h16M4 12h16M4 18h10" />
        </svg>
        <span>全部备忘录</span>
      </span>
      <span class="tabular-nums opacity-75">{allCount}</span>
    </button>

    <button
      type="button"
      class="w-full px-2.5 py-2 rounded-lg flex items-center justify-between text-xs transition-colors cursor-pointer"
      style="background: {activeNav === 'pinned' ? 'var(--m-active)' : 'transparent'}; color: {activeNav === 'pinned' ? 'var(--m-fg)' : 'var(--m-muted)'}; font-weight: {activeNav === 'pinned' ? '500' : '400'};"
      onclick={() => onSelectNav('pinned')}
    >
      <span class="flex items-center gap-2.5">
        <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" style="color: {activeNav === 'pinned' ? 'var(--m-accent)' : 'currentColor'};">
          <path d="M12 17v5" />
          <path d="M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1z" />
        </svg>
        <span>置顶</span>
      </span>
      <span class="tabular-nums opacity-75">{pinnedCount}</span>
    </button>

    <button
      type="button"
      class="w-full px-2.5 py-2 rounded-lg flex items-center justify-between text-xs transition-colors cursor-pointer"
      style="background: {activeNav === 'trash' ? 'var(--m-active)' : 'transparent'}; color: {activeNav === 'trash' ? 'var(--m-fg)' : 'var(--m-muted)'}; font-weight: {activeNav === 'trash' ? '500' : '400'};"
      onclick={() => onSelectNav('trash')}
    >
      <span class="flex items-center gap-2.5">
        <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" style="color: {activeNav === 'trash' ? 'var(--m-accent)' : 'currentColor'};">
          <polyline points="3 6 5 6 21 6" />
          <path d="M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6" />
          <path d="M10 11v6M14 11v6" />
          <path d="M9 6V4a1 1 0 0 1 1-1h4a1 1 0 0 1 1 1v2" />
        </svg>
        <span>最近删除</span>
      </span>
      <span class="tabular-nums opacity-75">{trashCount}</span>
    </button>
  </nav>

  <!-- Folders Header -->
  <div class="mt-5 px-4 flex items-center justify-between">
    <span class="text-xs font-medium" style="color: var(--m-muted);">文件夹</span>
    <button
      type="button"
      class="p-1 rounded-md transition-colors cursor-pointer hover:opacity-80"
      style="color: var(--m-muted);"
      title="新建文件夹"
      aria-label="新建文件夹"
      onclick={openAddFolder}
    >
      <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
        <line x1="12" y1="5" x2="12" y2="19" />
        <line x1="5" y1="12" x2="19" y2="12" />
      </svg>
    </button>
  </div>

  {#if addingFolder}
    <div class="px-2.5 mt-1.5">
      <input
        bind:this={folderInputEl}
        bind:value={newFolderName}
        type="text"
        placeholder="输入名称，回车新建"
        class="w-full px-2.5 py-1.5 rounded-lg text-xs border outline-none"
        style="background: var(--m-card); border-color: var(--m-accent); color: var(--m-fg);"
        onkeydown={(e) => {
          if (e.key === 'Enter') submitFolder();
          if (e.key === 'Escape') addingFolder = false;
        }}
        onblur={submitFolder}
      />
    </div>
  {/if}

  <!-- Folders List -->
  <div class="mt-1.5 px-2.5 space-y-0.5 flex-1 overflow-y-auto thin-scroll">
    {#each folders as folder (folder.id)}
      <div
        class="group rounded-lg flex items-center justify-between text-xs transition-colors"
        style="background: {activeNav === folder.id ? 'var(--m-active)' : 'transparent'}; color: {activeNav === folder.id ? 'var(--m-fg)' : 'var(--m-muted)'};"
      >
        <button
          type="button"
          class="flex-1 min-w-0 px-2.5 py-2 flex items-center gap-2.5 text-left cursor-pointer"
          style="font-weight: {activeNav === folder.id ? '500' : '400'};"
          onclick={() => onSelectNav(folder.id)}
        >
          <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" class="shrink-0" style="color: {activeNav === folder.id ? 'var(--m-accent)' : 'currentColor'};">
            <path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z" />
          </svg>
          <span class="truncate">{folder.name}</span>
        </button>

        <div class="flex items-center pr-2 gap-1">
          <button
            type="button"
            class="opacity-0 group-hover:opacity-100 p-0.5 rounded transition-opacity cursor-pointer"
            style="color: var(--m-muted);"
            title="删除文件夹（保留备忘录）"
            aria-label="删除文件夹"
            onclick={(e) => {
              e.stopPropagation();
              onDeleteFolder(folder.id);
            }}
          >
            <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
              <line x1="18" y1="6" x2="6" y2="18" />
              <line x1="6" y1="6" x2="18" y2="18" />
            </svg>
          </button>
          <span class="tabular-nums opacity-75">{folderCounts[folder.id] ?? 0}</span>
        </div>
      </div>
    {/each}
  </div>

  <!-- Footer: Theme Switch & Storage Indicator -->
  <div class="p-3 border-t flex items-center justify-between gap-2 text-xs shrink-0" style="border-color: var(--m-border); color: var(--m-muted);">
    <span class="flex items-center gap-1.5 truncate" title={isNative ? '本地 SQLite (WAL + FTS5)' : '浏览器预览存储'}>
      <span class="w-2 h-2 rounded-full shrink-0" style="background: var(--m-success);"></span>
      <span class="truncate">{isNative ? 'SQLite 本地优先' : '本地预览模式'}</span>
    </span>
    <button
      type="button"
      class="px-2 py-1 rounded-md border text-xs transition-colors cursor-pointer shrink-0"
      style="background: var(--m-card); border-color: var(--m-border); color: var(--m-muted);"
      title="切换外观主题：跟随系统 / 浅色 / 深色"
      onclick={onCycleTheme}
    >
      {themeLabel}
    </button>
  </div>
</aside>
