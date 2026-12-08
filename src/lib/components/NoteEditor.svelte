<script lang="ts">
  import { isImeConfirmEvent } from '../editor/ime';
  import { deleteStoredAttachment, processAndStoreImage, resolveImageSrc } from '../editor/image';
  import {
    blocksToMarkdown,
    escapeHtml,
    extractNoteMeta,
    markdownToBlocks,
    nextBlockId,
    stripHtmlToText,
  } from '../editor/markdown';
  import {
    clampTableDims,
    matchSlashCommands,
    type SlashCommandItem,
    type SlashTriggerPayload,
  } from '../editor/slashCommands';
  import { highlightCode } from '../editor/syntax';
  import { downloadNoteAsMarkdown, downloadNoteAsText } from '../export';
  import { MOD_LABEL, SHIFT_MOD_LABEL } from '../platform';
  import type {
    CodeBlock,
    EditorBlock,
    Folder,
    ImageBlock,
    Note,
    TableBlock,
    TextBlock,
    TextBlockKind,
  } from '../types';
  import RichBlock from './RichBlock.svelte';
  import SlashMenu from './SlashMenu.svelte';
  import TableSizeGrid from './TableSizeGrid.svelte';

  interface Props {
    note: Note | null;
    folders: Folder[];
    onChangeContent: (noteId: string, content: string) => void;
    onEnsureNotePersisted?: () => Promise<string | null>;
    onMoveFolder: (noteId: string, folderId: string | null) => void;
    onTogglePin: (noteId: string) => void;
    onSoftDelete: (noteId: string) => void;
    onRestore: (noteId: string) => void;
    onPurge: (noteId: string) => void;
    onCreateNote: () => void;
    onBackMobile: () => void;
    onNotify: (msg: string) => void;
  }

  let {
    note,
    folders,
    onChangeContent,
    onEnsureNotePersisted,
    onMoveFolder,
    onTogglePin,
    onSoftDelete,
    onRestore,
    onPurge,
    onCreateNote,
    onBackMobile,
    onNotify,
  }: Props = $props();

  const MAX_HISTORY = 60;
  const COALESCE_MS = 700;

  let blocks = $state<EditorBlock[]>([]);
  let loadedNoteId = $state<string | null>(null);
  let domRevision = $state(0);
  let activeBlockIdx = $state(0);
  let selectedRange = $state<{ start: number; end: number } | null>(null);
  let isDragSelecting = $state(false);
  let copiedCodeBlockId = $state<string | null>(null);
  let showFormatBar = $state(false);
  let dragOver = $state(false);
  let editorSectionEl = $state<HTMLElement | null>(null);
  let scrollerEl = $state<HTMLDivElement | null>(null);
  let blocksRootEl = $state<HTMLDivElement | null>(null);
  let fileInputEl = $state<HTMLInputElement | null>(null);

  // Mouse cross-block drag selection tracking
  let dragOriginIdx = -1;
  let dragOriginY = 0;
  let dragStartedInsideBlock = false;
  let dragPointerActive = false;
  let suppressNextClick = false;

  // Folder picker downward popover state (replaces native <select> whose macOS menu opens upward/centered)
  let folderMenuOpen = $state(false);
  let folderBtnEl = $state<HTMLButtonElement | null>(null);
  let folderPopoverEl = $state<HTMLDivElement | null>(null);
  let folderFbLeft = $state(16);
  let folderFbTop = $state(52);

  // More actions (•••) downward popover state (Export, Pin, Delete)
  let moreMenuOpen = $state(false);
  let moreBtnEl = $state<HTMLButtonElement | null>(null);
  let morePopoverEl = $state<HTMLDivElement | null>(null);
  let moreFbLeft = $state(16);
  let moreFbTop = $state(52);

  // In-note Find bar (Cmd/Ctrl+F) state (CSS Custom Highlight API, zero DOM mutation)
  let findOpen = $state(false);
  let findQuery = $state('');
  let findMatchesCount = $state(0);
  let findActiveIdx = $state(0);
  let findInputEl = $state<HTMLInputElement | null>(null);
  let findCompEndAt: number | null = null;
  let findRanges: Range[] = [];

  // Document-level Undo / Redo history stacks
  let undoStack = $state<string[]>([]);
  let redoStack = $state<string[]>([]);
  let currentMarkdown = '';
  let lastHistoryPushAt = 0;

  // Image resolution cache map & Lightbox <dialog>
  let resolvedImages = $state<Record<string, string>>({});
  let lightboxSrc = $state('');
  let lightboxAlt = $state('');
  let lightboxDialogEl = $state<HTMLDialogElement | null>(null);
  let lightboxPressedOutside = false;

  // Slash command menu state
  let slashOpen = $state(false);
  let slashMode = $state<'list' | 'table-size'>('list');
  let slashBlockIdx = $state(-1);
  let slashQuery = $state('');
  let slashActiveIndex = $state(0);
  let slashAnchor = $state({ x: 24, y: 80, top: 60 });
  let slashTableRows = $state(3);
  let slashTableCols = $state(3);

  // Toolbar table size picker popover state
  let toolbarTableOpen = $state(false);
  let toolbarTableRows = $state(3);
  let toolbarTableCols = $state(3);
  let toolbarTableBtnEl = $state<HTMLButtonElement | null>(null);
  let toolbarTablePopoverEl = $state<HTMLDivElement | null>(null);
  let toolbarTableFbLeft = $state(16);
  let toolbarTableFbTop = $state(52);

  // Map blockId -> RichBlock / CodeBlock textarea refs for focus & slash token control
  let blockRefs: Record<
    string,
    { focus: (pos?: 'start' | 'end') => void; consumeSlashToken?: () => string } | undefined
  > = {};
  let codeRefs: Record<string, HTMLTextAreaElement | undefined> = {};

  function isTextBlock(blk: EditorBlock | undefined): blk is TextBlock {
    return Boolean(blk && blk.type !== 'table' && blk.type !== 'image' && blk.type !== 'code');
  }

  export function adoptNoteId(oldId: string, newId: string): void {
    if (loadedNoteId === oldId) {
      loadedNoteId = newId;
    }
  }

  export function focusTitle(): void {
    if (!note || isTrash) return;
    selectedRange = null;
    focusBlock(0, 'end');
  }

  export function dismissOverlays(): boolean {
    if (lightboxDialogEl?.open) {
      lightboxDialogEl.close();
      return true;
    }
    if (slashOpen) {
      closeSlashMenu();
      return true;
    }
    if (toolbarTableOpen) {
      closeToolbarTablePicker();
      return true;
    }
    if (folderMenuOpen) {
      closeFolderMenu();
      return true;
    }
    if (moreMenuOpen) {
      closeMoreMenu();
      return true;
    }
    if (findOpen) {
      closeFind();
      return true;
    }
    return false;
  }

  export function openFind(): void {
    if (!note) return;
    closeSlashMenu();
    closeToolbarTablePicker();
    closeFolderMenu();
    closeMoreMenu();
    findOpen = true;
    requestAnimationFrame(() => {
      findInputEl?.focus();
      findInputEl?.select();
      refreshFindHighlights(true);
    });
  }

  function clearFindHighlights(): void {
    findRanges = [];
    findMatchesCount = 0;
    findActiveIdx = 0;
    const cssHighlights = (
      globalThis as { CSS?: { highlights?: Map<string, { clear?: () => void }> } }
    ).CSS?.highlights;
    const HighlightCtor = (globalThis as { Highlight?: new (...ranges: AbstractRange[]) => { clear?: () => void } }).Highlight;
    if (cssHighlights) {
      for (const name of ['onememo-find', 'onememo-find-active']) {
        const existing = cssHighlights.get(name);
        existing?.clear?.();
        if (HighlightCtor) {
          // WebKit/WKWebView 仅调用 delete() 时可能残留旧高亮绘制，先替换为空 Highlight 再删除可强制立即重绘
          cssHighlights.set(name, new HighlightCtor());
        }
        cssHighlights.delete(name);
      }
    }
  }

  function closeFind(): void {
    findOpen = false;
    findQuery = '';
    clearFindHighlights();
  }

  function applyFindHighlights(scrollToActive: boolean): void {
    const cssHighlights = (
      globalThis as { CSS?: { highlights?: Map<string, { clear?: () => void }> } }
    ).CSS?.highlights;
    const HighlightCtor = (globalThis as { Highlight?: new (...ranges: AbstractRange[]) => { clear?: () => void } }).Highlight;
    if (cssHighlights && HighlightCtor) {
      cssHighlights.get('onememo-find')?.clear?.();
      cssHighlights.get('onememo-find-active')?.clear?.();
      if (findRanges.length > 0) {
        cssHighlights.set('onememo-find', new HighlightCtor(...findRanges));
        const active = findRanges[findActiveIdx];
        if (active) {
          cssHighlights.set('onememo-find-active', new HighlightCtor(active));
        } else {
          cssHighlights.set('onememo-find-active', new HighlightCtor());
          cssHighlights.delete('onememo-find-active');
        }
      } else {
        cssHighlights.set('onememo-find', new HighlightCtor());
        cssHighlights.set('onememo-find-active', new HighlightCtor());
        cssHighlights.delete('onememo-find');
        cssHighlights.delete('onememo-find-active');
      }
    }

    if (scrollToActive && findRanges[findActiveIdx]) {
      const container = findRanges[findActiveIdx].startContainer;
      const el =
        container.nodeType === Node.ELEMENT_NODE
          ? (container as HTMLElement)
          : container.parentElement;
      el?.scrollIntoView({ block: 'center', behavior: 'smooth' });
    }
  }

  function refreshFindHighlights(scrollToActive = false, rawQuery = findQuery): void {
    const term = rawQuery.trim().toLowerCase();
    if (!findOpen || !term || !blocksRootEl) {
      clearFindHighlights();
      return;
    }

    const ranges: Range[] = [];
    const walker = document.createTreeWalker(blocksRootEl, NodeFilter.SHOW_TEXT);
    let current = walker.nextNode();
    while (current) {
      const parent = current.parentElement;
      if (parent && parent.closest('.rich-editable, .code-block-highlight')) {
        const raw = current.textContent ?? '';
        const lower = raw.toLowerCase();
        let pos = 0;
        while (pos <= lower.length - term.length) {
          const hit = lower.indexOf(term, pos);
          if (hit === -1) break;
          const r = document.createRange();
          r.setStart(current, hit);
          r.setEnd(current, hit + term.length);
          ranges.push(r);
          pos = hit + term.length;
        }
      }
      current = walker.nextNode();
    }

    findRanges = ranges;
    findMatchesCount = ranges.length;
    if (ranges.length === 0) {
      findActiveIdx = 0;
    } else if (findActiveIdx >= ranges.length) {
      findActiveIdx = 0;
    }
    applyFindHighlights(scrollToActive);
  }

  function stepFindMatch(delta: 1 | -1): void {
    if (findRanges.length === 0) return;
    findActiveIdx = (findActiveIdx + delta + findRanges.length) % findRanges.length;
    applyFindHighlights(true);
  }

  const slashMatch = $derived(matchSlashCommands(slashQuery));
  const slashItems = $derived(slashMatch.items);
  const slashParsedDims = $derived(slashMatch.parsedTableDims);

  const supportsPopover =
    typeof HTMLElement !== 'undefined' && 'showPopover' in HTMLElement.prototype;

  $effect(() => {
    if (!note) {
      loadedNoteId = null;
      blocks = [];
      currentMarkdown = '';
      undoStack = [];
      redoStack = [];
      selectedRange = null;
      closeFind();
      closeMoreMenu();
      closeFolderMenu();
      closeSlashMenu();
      closeToolbarTablePicker();
      return;
    }
    if (note.id !== loadedNoteId) {
      loadedNoteId = note.id;
      blocks = markdownToBlocks(note.content);
      currentMarkdown = blocksToMarkdown(blocks);
      undoStack = [];
      redoStack = [];
      lastHistoryPushAt = 0;
      domRevision += 1;
      activeBlockIdx = 0;
      selectedRange = null;
      closeFind();
      closeMoreMenu();
      closeFolderMenu();
      closeSlashMenu();
      closeToolbarTablePicker();
      hydrateImages(blocks);
    }
  });

  $effect(() => {
    const active = findOpen;
    const q = findQuery;
    void blocks;
    void domRevision;
    if (!active) {
      clearFindHighlights();
      return;
    }
    const raf = requestAnimationFrame(() => {
      if (q.trim()) {
        refreshFindHighlights(false);
      } else {
        clearFindHighlights();
      }
    });
    return () => {
      cancelAnimationFrame(raf);
      if (!findOpen) clearFindHighlights();
    };
  });

  $effect(() => {
    if (!toolbarTableOpen) return;
    const onDocPointerDown = (e: PointerEvent) => {
      const target = e.target as Node;
      if (
        toolbarTablePopoverEl &&
        !toolbarTablePopoverEl.contains(target) &&
        toolbarTableBtnEl &&
        !toolbarTableBtnEl.contains(target)
      ) {
        closeToolbarTablePicker();
      }
    };
    const onWinKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        closeToolbarTablePicker();
      } else if (e.key === 'ArrowUp') {
        e.preventDefault();
        toolbarTableRows = clampTableDims(toolbarTableRows - 1, toolbarTableCols).rows;
      } else if (e.key === 'ArrowDown') {
        e.preventDefault();
        toolbarTableRows = clampTableDims(toolbarTableRows + 1, toolbarTableCols).rows;
      } else if (e.key === 'ArrowLeft') {
        e.preventDefault();
        toolbarTableCols = clampTableDims(toolbarTableRows, toolbarTableCols - 1).cols;
      } else if (e.key === 'ArrowRight') {
        e.preventDefault();
        toolbarTableCols = clampTableDims(toolbarTableRows, toolbarTableCols + 1).cols;
      } else if (e.key === 'Enter') {
        e.preventDefault();
        const r = toolbarTableRows;
        const c = toolbarTableCols;
        closeToolbarTablePicker();
        insertTable(r, c);
      }
    };
    document.addEventListener('pointerdown', onDocPointerDown);
    window.addEventListener('keydown', onWinKeyDown);
    return () => {
      document.removeEventListener('pointerdown', onDocPointerDown);
      window.removeEventListener('keydown', onWinKeyDown);
    };
  });

  $effect(() => {
    if (!folderMenuOpen) return;
    const onDocPointerDown = (e: PointerEvent) => {
      const target = e.target as Node;
      if (
        folderPopoverEl &&
        !folderPopoverEl.contains(target) &&
        folderBtnEl &&
        !folderBtnEl.contains(target)
      ) {
        closeFolderMenu();
      }
    };
    const onWinKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        closeFolderMenu();
        folderBtnEl?.focus();
      }
    };
    document.addEventListener('pointerdown', onDocPointerDown);
    window.addEventListener('keydown', onWinKeyDown);
    return () => {
      document.removeEventListener('pointerdown', onDocPointerDown);
      window.removeEventListener('keydown', onWinKeyDown);
    };
  });

  $effect(() => {
    if (!moreMenuOpen) return;
    const onDocPointerDown = (e: PointerEvent) => {
      const target = e.target as Node;
      if (
        morePopoverEl &&
        !morePopoverEl.contains(target) &&
        moreBtnEl &&
        !moreBtnEl.contains(target)
      ) {
        closeMoreMenu();
      }
    };
    const onWinKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        closeMoreMenu();
        moreBtnEl?.focus();
      }
    };
    document.addEventListener('pointerdown', onDocPointerDown);
    window.addEventListener('keydown', onWinKeyDown);
    return () => {
      document.removeEventListener('pointerdown', onDocPointerDown);
      window.removeEventListener('keydown', onWinKeyDown);
    };
  });

  function getSelectedBlocksSlice(): EditorBlock[] {
    if (!selectedRange || blocks.length === 0) return [];
    const start = Math.max(0, Math.min(selectedRange.start, blocks.length - 1));
    const end = Math.max(start, Math.min(selectedRange.end, blocks.length - 1));
    return blocks.slice(start, end + 1);
  }

  async function writeClipboardText(text: string): Promise<boolean> {
    try {
      if (navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(text);
        return true;
      }
    } catch {
      // Fallback for restricted WebView clipboard permissions
    }
    try {
      const ta = document.createElement('textarea');
      ta.value = text;
      ta.setAttribute('readonly', '');
      ta.style.position = 'fixed';
      ta.style.opacity = '0';
      ta.style.pointerEvents = 'none';
      document.body.appendChild(ta);
      ta.select();
      const ok = document.execCommand('copy');
      ta.remove();
      return ok;
    } catch {
      return false;
    }
  }

  // Multi-block & Full-note selection (Cmd/Ctrl+A & cross-block mouse drag) clipboard & dismiss handlers
  $effect(() => {
    if (!selectedRange) return;

    const clearSelectionState = () => {
      selectedRange = null;
    };

    const handleCopy = (e: ClipboardEvent) => {
      if (!note || !selectedRange) return;
      e.preventDefault();
      e.clipboardData?.setData('text/plain', blocksToMarkdown(getSelectedBlocksSlice()));
    };

    const handleCut = (e: ClipboardEvent) => {
      if (!note || !selectedRange) return;
      e.preventDefault();
      e.clipboardData?.setData('text/plain', blocksToMarkdown(getSelectedBlocksSlice()));
      if (!isTrash) {
        replaceSelectedRange([]);
      }
    };

    const handlePaste = (e: ClipboardEvent) => {
      if (!note || isTrash || !selectedRange) return;
      const dt = e.clipboardData;
      if (!dt) return;
      e.preventDefault();
      for (const item of Array.from(dt.items)) {
        if (item.type.startsWith('image/')) {
          const file = item.getAsFile();
          if (file) {
            const targetIdx = selectedRange.start;
            replaceSelectedRange([]);
            activeBlockIdx = Math.min(targetIdx, Math.max(0, blocks.length - 1));
            void insertImageFile(file);
            return;
          }
        }
      }
      const plain = dt.getData('text/plain');
      const parsed = markdownToBlocks(plain);
      replaceSelectedRange(parsed);
    };

    window.addEventListener('pointerdown', clearSelectionState);
    document.addEventListener('copy', handleCopy);
    document.addEventListener('cut', handleCut);
    document.addEventListener('paste', handlePaste);
    return () => {
      window.removeEventListener('pointerdown', clearSelectionState);
      document.removeEventListener('copy', handleCopy);
      document.removeEventListener('cut', handleCut);
      document.removeEventListener('paste', handlePaste);
    };
  });

  function hydrateImages(list: EditorBlock[]): void {
    for (const blk of list) {
      if (blk.type === 'image' && !resolvedImages[blk.src]) {
        void resolveImageSrc(blk.src).then((url) => {
          if (url) {
            resolvedImages = { ...resolvedImages, [blk.src]: url };
          }
        });
      }
    }
  }

  const isTrash = $derived(Boolean(note?.deleted_at));
  const meta = $derived(note ? extractNoteMeta(note.content) : null);
  const canUndo = $derived(undoStack.length > 0 && !isTrash);

  const activeTextBlock = $derived.by((): TextBlock | null => {
    const blk = blocks[activeBlockIdx];
    return isTextBlock(blk) ? blk : null;
  });

  const activeIsCodeBlock = $derived(blocks[activeBlockIdx]?.type === 'code');

  const currentFolderLabel = $derived.by(() => {
    if (!note?.folder_id) return '未分类';
    return folders.find((f) => f.id === note.folder_id)?.name ?? '未分类';
  });

  function toggleFolderMenu(): void {
    if (isTrash || !note) return;
    if (folderMenuOpen) {
      closeFolderMenu();
      return;
    }
    closeSlashMenu();
    closeToolbarTablePicker();
    closeMoreMenu();
    if (folderBtnEl && typeof window !== 'undefined') {
      const rect = folderBtnEl.getBoundingClientRect();
      const menuWidth = 176;
      folderFbLeft = Math.max(10, Math.min(rect.left, window.innerWidth - menuWidth - 10));
      folderFbTop = Math.round(rect.bottom + 6);
    }
    folderMenuOpen = true;
    if (folderPopoverEl && supportsPopover) {
      try {
        if (!folderPopoverEl.matches(':popover-open')) {
          folderPopoverEl.showPopover();
        }
      } catch {
        // Ignore if already open
      }
    }
  }

  function closeFolderMenu(): void {
    folderMenuOpen = false;
    if (folderPopoverEl && supportsPopover) {
      try {
        if (folderPopoverEl.matches(':popover-open')) {
          folderPopoverEl.hidePopover();
        }
      } catch {
        // Ignore if already closed
      }
    }
  }

  function toggleMoreMenu(): void {
    if (isTrash || !note) return;
    if (moreMenuOpen) {
      closeMoreMenu();
      return;
    }
    closeSlashMenu();
    closeToolbarTablePicker();
    closeFolderMenu();
    if (moreBtnEl && typeof window !== 'undefined') {
      const rect = moreBtnEl.getBoundingClientRect();
      const menuWidth = 192;
      moreFbLeft = Math.max(
        10,
        Math.min(rect.right - menuWidth, window.innerWidth - menuWidth - 10)
      );
      moreFbTop = Math.round(rect.bottom + 6);
    }
    moreMenuOpen = true;
    if (morePopoverEl && supportsPopover) {
      try {
        if (!morePopoverEl.matches(':popover-open')) {
          morePopoverEl.showPopover();
        }
      } catch {
        // Ignore if already open
      }
    }
  }

  function closeMoreMenu(): void {
    moreMenuOpen = false;
    if (morePopoverEl && supportsPopover) {
      try {
        if (morePopoverEl.matches(':popover-open')) {
          morePopoverEl.hidePopover();
        }
      } catch {
        // Ignore if already closed
      }
    }
  }

  function isBlockSelected(idx: number): boolean {
    return Boolean(selectedRange && idx >= selectedRange.start && idx <= selectedRange.end);
  }

  function selectAllNote(): void {
    if (!note || blocks.length === 0) return;
    closeSlashMenu();
    closeToolbarTablePicker();
    closeFolderMenu();
    closeMoreMenu();
    window.getSelection()?.removeAllRanges();
    selectedRange = { start: 0, end: blocks.length - 1 };
    editorSectionEl?.focus({ preventScroll: true });
  }

  function replaceSelectedRange(replacement: EditorBlock[], focusPos: 'start' | 'end' = 'end'): void {
    if (!selectedRange) return;
    const start = Math.max(0, Math.min(selectedRange.start, blocks.length - 1));
    const end = Math.max(start, Math.min(selectedRange.end, blocks.length - 1));
    const removed = blocks.slice(start, end + 1);
    const copy = [...blocks];
    copy.splice(start, end - start + 1, ...replacement);

    selectedRange = null;

    if (copy.length === 0) {
      copy.push({ id: nextBlockId(), type: 'h1', html: '' });
      copy.push({ id: nextBlockId(), type: 'p', html: '' });
    } else if (copy.length === 1 && copy[0].type === 'h1') {
      copy.push({ id: nextBlockId(), type: 'p', html: '' });
    }

    commit(copy, true);

    for (const blk of removed) {
      if (blk.type === 'image' && blk.src.startsWith('attachment://')) {
        const stillReferenced =
          copy.some((b) => b.type === 'image' && b.src === blk.src) ||
          undoStack.some((snap) => snap.includes(blk.src));
        if (!stillReferenced) {
          void deleteStoredAttachment(blk.src);
        }
      }
    }

    const focusIdx =
      replacement.length > 0
        ? Math.min(start + replacement.length - 1, copy.length - 1)
        : Math.min(start, copy.length - 1);
    focusBlock(focusIdx, focusPos);
  }

  function findBlockIdxAtY(clientY: number): number {
    if (!blocksRootEl || blocks.length === 0) return 0;
    const nodes = blocksRootEl.querySelectorAll<HTMLElement>('[data-block-idx]');
    if (nodes.length === 0) return 0;

    let closestIdx = 0;
    let minDist = Number.POSITIVE_INFINITY;
    for (const node of nodes) {
      const idx = Number(node.dataset.blockIdx);
      const rect = node.getBoundingClientRect();
      if (clientY >= rect.top && clientY <= rect.bottom) {
        return idx;
      }
      const dist = clientY < rect.top ? rect.top - clientY : clientY - rect.bottom;
      if (dist < minDist) {
        minDist = dist;
        closestIdx = idx;
      }
    }
    return closestIdx;
  }

  function handleScrollerPointerDown(e: PointerEvent): void {
    if (!note || blocks.length === 0 || e.button !== 0 || e.pointerType !== 'mouse') return;
    const target = e.target as HTMLElement | null;
    if (!target) return;
    if (target.closest('button, input, select, a, [popover], dialog')) return;

    const blockEl = target.closest<HTMLElement>('[data-block-idx]');
    dragOriginIdx = blockEl ? Number(blockEl.dataset.blockIdx) : findBlockIdxAtY(e.clientY);
    dragOriginY = e.clientY;
    dragStartedInsideBlock = Boolean(blockEl);
    dragPointerActive = true;
    isDragSelecting = false;

    const onWindowMove = (moveEvent: PointerEvent) => {
      if (!dragPointerActive) return;
      if ((moveEvent.buttons & 1) === 0) {
        finishDrag();
        return;
      }

      // 拖拽靠近滚动区顶部或底部边缘时自动滚动，方便长文档鼠标拖选全文
      if (scrollerEl) {
        const sr = scrollerEl.getBoundingClientRect();
        if (moveEvent.clientY < sr.top + 36) {
          scrollerEl.scrollTop -= 16;
        } else if (moveEvent.clientY > sr.bottom - 36) {
          scrollerEl.scrollTop += 16;
        }
      }

      const hoverIdx = findBlockIdxAtY(moveEvent.clientY);
      const crossedBlocks = hoverIdx !== dragOriginIdx;
      const draggedFromWhitespace =
        !dragStartedInsideBlock && Math.abs(moveEvent.clientY - dragOriginY) > 8;

      if (!isDragSelecting && (crossedBlocks || draggedFromWhitespace)) {
        isDragSelecting = true;
        closeSlashMenu();
        closeToolbarTablePicker();
        closeFolderMenu();
        closeMoreMenu();
      }

      if (isDragSelecting) {
        window.getSelection()?.removeAllRanges();
        const start = Math.min(dragOriginIdx, hoverIdx);
        const end = Math.max(dragOriginIdx, hoverIdx);
        selectedRange = { start, end };
      }
    };

    const finishDrag = () => {
      if (!dragPointerActive) return;
      dragPointerActive = false;
      window.removeEventListener('pointermove', onWindowMove);
      window.removeEventListener('pointerup', finishDrag);
      window.removeEventListener('pointercancel', finishDrag);

      if (isDragSelecting) {
        isDragSelecting = false;
        suppressNextClick = true;
        setTimeout(() => {
          suppressNextClick = false;
        }, 0);
        editorSectionEl?.focus({ preventScroll: true });
      }
    };

    window.addEventListener('pointermove', onWindowMove);
    window.addEventListener('pointerup', finishDrag);
    window.addEventListener('pointercancel', finishDrag);
  }

  function commit(nextBlocks: EditorBlock[], bumpRev = false, forceHistory = bumpRev): void {
    const nextMd = blocksToMarkdown(nextBlocks);
    const now = Date.now();
    if (nextMd !== currentMarkdown) {
      if (forceHistory || undoStack.length === 0 || now - lastHistoryPushAt > COALESCE_MS) {
        undoStack = [...undoStack.slice(-(MAX_HISTORY - 1)), currentMarkdown];
        lastHistoryPushAt = now;
      }
      redoStack = [];
      currentMarkdown = nextMd;
    }

    blocks = nextBlocks;
    if (bumpRev) domRevision += 1;
    if (!note || note.deleted_at) return;
    onChangeContent(note.id, nextMd);
  }

  export function undo(): void {
    if (!note || isTrash || undoStack.length === 0) return;
    selectedRange = null;
    const prevMd = undoStack[undoStack.length - 1];
    undoStack = undoStack.slice(0, -1);
    redoStack = [...redoStack.slice(-(MAX_HISTORY - 1)), currentMarkdown];
    currentMarkdown = prevMd;
    blocks = markdownToBlocks(prevMd);
    domRevision += 1;
    closeSlashMenu();
    hydrateImages(blocks);
    onChangeContent(note.id, prevMd);
  }

  export function redo(): void {
    if (!note || isTrash || redoStack.length === 0) return;
    selectedRange = null;
    const nextMd = redoStack[redoStack.length - 1];
    redoStack = redoStack.slice(0, -1);
    undoStack = [...undoStack.slice(-(MAX_HISTORY - 1)), currentMarkdown];
    currentMarkdown = nextMd;
    blocks = markdownToBlocks(nextMd);
    domRevision += 1;
    closeSlashMenu();
    hydrateImages(blocks);
    onChangeContent(note.id, nextMd);
  }

  function focusEndOrAppendParagraph(): void {
    if (isTrash || !note || suppressNextClick) return;
    selectedRange = null;
    const lastIdx = blocks.length - 1;
    const last = blocks[lastIdx];
    if (isTextBlock(last)) {
      focusBlock(lastIdx, 'end');
      return;
    }
    const copy = [...blocks, { id: nextBlockId(), type: 'p', html: '' } satisfies TextBlock];
    commit(copy, true, false);
    focusBlock(copy.length - 1, 'start');
  }

  function handleEditorKeyDown(e: KeyboardEvent): void {
    if (!note) return;
    const mod = (e.metaKey || e.ctrlKey) && !e.altKey;
    const key = e.key.toLowerCase();

    // Full-note Select All (Cmd/Ctrl + A) & In-note Find (Cmd/Ctrl + F)
    if (mod && key === 'f') {
      e.preventDefault();
      openFind();
      return;
    }
    if (mod && key === 'a') {
      const target = e.target as HTMLElement | null;
      if (target instanceof HTMLInputElement || target instanceof HTMLSelectElement) {
        return;
      }
      if (target instanceof HTMLTextAreaElement && target.classList.contains('code-block-textarea')) {
        const hasText = target.value.length > 0;
        const alreadyAllCode = target.selectionStart === 0 && target.selectionEnd === target.value.length;
        if (hasText && !alreadyAllCode) {
          return;
        }
      }
      e.preventDefault();
      selectAllNote();
      return;
    }

    if (selectedRange) {
      // 在 Windows WebView2 (Chromium) 中，空原生选区按 Ctrl+C / Ctrl+X 可能不触发 document copy/cut 事件，直接写入剪贴板保证跨平台一致
      if (mod && key === 'c') {
        e.preventDefault();
        void writeClipboardText(blocksToMarkdown(getSelectedBlocksSlice()));
        return;
      }
      if (mod && key === 'x') {
        e.preventDefault();
        const text = blocksToMarkdown(getSelectedBlocksSlice());
        void writeClipboardText(text);
        if (!isTrash) {
          replaceSelectedRange([]);
        }
        return;
      }
      if (mod && key === 'v') {
        return;
      }
      if (!isTrash && (e.key === 'Backspace' || e.key === 'Delete')) {
        e.preventDefault();
        replaceSelectedRange([]);
        return;
      }
      if (e.key === 'Escape') {
        e.preventDefault();
        selectedRange = null;
        return;
      }
      if (e.key === 'ArrowUp' || e.key === 'ArrowLeft') {
        e.preventDefault();
        const targetIdx = selectedRange.start;
        selectedRange = null;
        focusBlock(targetIdx, 'start');
        return;
      }
      if (e.key === 'ArrowDown' || e.key === 'ArrowRight') {
        e.preventDefault();
        const targetIdx = selectedRange.end;
        selectedRange = null;
        focusBlock(Math.min(targetIdx, Math.max(0, blocks.length - 1)), 'end');
        return;
      }
      if (!isTrash && !mod && !e.altKey && e.key.length === 1) {
        e.preventDefault();
        const kind: TextBlockKind = selectedRange.start === 0 ? 'h1' : 'p';
        replaceSelectedRange([{ id: nextBlockId(), type: kind, html: escapeHtml(e.key) }], 'end');
        return;
      }
    }

    if (isTrash || !mod) return;
    if (key === 'z' && !e.shiftKey) {
      e.preventDefault();
      undo();
    } else if ((key === 'z' && e.shiftKey) || (e.ctrlKey && key === 'y')) {
      e.preventDefault();
      redo();
    }
  }

  function focusBlock(index: number, pos: 'start' | 'end' = 'end'): void {
    const target = blocks[index];
    if (!target) return;
    activeBlockIdx = index;
    requestAnimationFrame(() => {
      if (target.type === 'code') {
        const ta = codeRefs[target.id];
        if (ta) {
          ta.focus();
          const offset = pos === 'start' ? 0 : ta.value.length;
          ta.setSelectionRange(offset, offset);
        }
      } else {
        blockRefs[target.id]?.focus(pos);
      }
    });
  }

  function handleTextChange(idx: number, html: string): void {
    const blk = blocks[idx];
    if (!isTextBlock(blk)) return;
    const copy = [...blocks];
    copy[idx] = { ...blk, html };
    commit(copy, false);
  }

  function handleBlockEnter(idx: number, beforeHtml: string, afterHtml: string): void {
    const blk = blocks[idx];
    if (!isTextBlock(blk)) return;
    const copy = [...blocks];

    // 支持行首输入 ``` 或 ```lang 后回车直接转为代码块
    if (idx > 0 && stripHtmlToText(afterHtml).trim() === '') {
      const fenceMatch = stripHtmlToText(beforeHtml).trim().match(/^```([a-zA-Z0-9_+-]*)$/);
      if (fenceMatch) {
        insertCodeBlockAt(idx, fenceMatch[1] ?? '', '', true);
        return;
      }
    }

    // 空待办/列表/引用回车自动退出当前列表模式，回归普通正文（苹果备忘录手感）
    if (
      (blk.type === 'todo' || blk.type === 'bullet' || blk.type === 'numbered' || blk.type === 'quote') &&
      stripHtmlToText(beforeHtml).trim() === '' &&
      stripHtmlToText(afterHtml).trim() === ''
    ) {
      copy[idx] = { id: blk.id, type: 'p', html: '' };
      commit(copy, true);
      focusBlock(idx, 'start');
      return;
    }

    copy[idx] = { ...blk, html: beforeHtml };

    const nextType: TextBlockKind =
      blk.type === 'todo'
        ? 'todo'
        : blk.type === 'bullet'
          ? 'bullet'
          : blk.type === 'numbered'
            ? 'numbered'
            : 'p';

    const inserted: TextBlock = {
      id: nextBlockId(),
      type: nextType,
      html: afterHtml,
      ...(nextType === 'todo' ? { checked: false } : {}),
    };

    copy.splice(idx + 1, 0, inserted);
    commit(copy, true);
    focusBlock(idx + 1, 'start');
  }

  function handleBackspaceAtStart(idx: number): void {
    const blk = blocks[idx];
    if (!isTextBlock(blk)) return;
    const copy = [...blocks];

    // 若是非普通正文块（标题/待办/列表/引用），行首退格先降级为普通正文
    if (blk.type !== 'p' && !(idx === 0 && blk.type === 'h1')) {
      copy[idx] = { id: blk.id, type: 'p', html: blk.html };
      commit(copy, true);
      focusBlock(idx, 'start');
      return;
    }

    if (idx === 0) return;
    const prev = copy[idx - 1];
    if (!isTextBlock(prev)) {
      if (stripHtmlToText(blk.html).trim() === '') {
        copy.splice(idx, 1);
        commit(copy, true);
        if (prev.type === 'code') {
          focusBlock(idx - 1, 'end');
        }
      }
      return;
    }

    // 合并至上一文本块末尾
    copy[idx - 1] = { ...prev, html: prev.html + blk.html };
    copy.splice(idx, 1);
    commit(copy, true);
    focusBlock(idx - 1, 'end');
  }

  function handleNavigate(idx: number, dir: 'up' | 'down'): void {
    const step = dir === 'up' ? -1 : 1;
    let cursor = idx + step;
    while (cursor >= 0 && cursor < blocks.length) {
      const candidate = blocks[cursor];
      if (isTextBlock(candidate) || candidate.type === 'code') {
        focusBlock(cursor, dir === 'up' ? 'end' : 'start');
        return;
      }
      cursor += step;
    }
  }

  function handleTransform(idx: number, kind: TextBlockKind, restHtml: string): void {
    const blk = blocks[idx];
    if (!isTextBlock(blk)) return;
    const copy = [...blocks];
    copy[idx] = {
      id: blk.id,
      type: kind,
      html: restHtml,
      ...(kind === 'todo' ? { checked: false } : {}),
    };
    commit(copy, true);
    focusBlock(idx, 'end');
  }

  function insertCodeBlockAt(idx: number, language = '', initialCode = '', replaceCurrent = false): void {
    if (isTrash || !note) return;
    const safeIdx = Math.min(Math.max(idx, 0), Math.max(blocks.length - 1, 0));
    const codeBlk: CodeBlock = {
      id: nextBlockId(),
      type: 'code',
      language: language.trim(),
      code: initialCode,
    };
    const copy = [...blocks];
    let targetIdx = safeIdx;

    if (replaceCurrent && safeIdx > 0) {
      copy.splice(safeIdx, 1, codeBlk);
      targetIdx = safeIdx;
    } else {
      copy.splice(safeIdx + 1, 0, codeBlk);
      targetIdx = safeIdx + 1;
    }

    if (targetIdx === copy.length - 1) {
      copy.push({ id: nextBlockId(), type: 'p', html: '' });
    }
    commit(copy, true);
    focusBlock(targetIdx, 'end');
  }

  function toggleActiveCodeBlock(): void {
    if (isTrash || !note) return;
    const idx = Math.min(Math.max(activeBlockIdx, 0), Math.max(blocks.length - 1, 0));
    const blk = blocks[idx];
    if (!blk) {
      insertCodeBlockAt(0);
      return;
    }
    if (blk.type === 'code') {
      // 取消代码块：还原为普通正文块
      const lines = blk.code.split('\n');
      const restored: TextBlock[] = lines.map((line) => ({
        id: nextBlockId(),
        type: 'p',
        html: escapeHtml(line),
      }));
      const copy = [...blocks];
      copy.splice(idx, 1, ...(restored.length > 0 ? restored : [{ id: nextBlockId(), type: 'p', html: '' } satisfies TextBlock]));
      commit(copy, true);
      focusBlock(idx, 'end');
      return;
    }
    if (isTextBlock(blk)) {
      const plain = stripHtmlToText(blk.html);
      const replaceCurrent = idx > 0;
      insertCodeBlockAt(idx, '', plain, replaceCurrent);
      return;
    }
    insertCodeBlockAt(idx, '', '', false);
  }

  function updateCodeBlock(idx: number, patch: Partial<Pick<CodeBlock, 'language' | 'code'>>): void {
    const blk = blocks[idx];
    if (!blk || blk.type !== 'code') return;
    const copy = [...blocks];
    copy[idx] = { ...blk, ...patch };
    commit(copy, false);
  }

  function handleCodeKeyDown(idx: number, e: KeyboardEvent): void {
    const blk = blocks[idx];
    if (!blk || blk.type !== 'code' || isTrash) return;
    const ta = e.currentTarget as HTMLTextAreaElement;
    const mod = (e.metaKey || e.ctrlKey) && !e.altKey;

    if (mod && e.key === 'Enter') {
      e.preventDefault();
      if (idx + 1 < blocks.length) {
        handleNavigate(idx, 'down');
      } else {
        const copy = [...blocks, { id: nextBlockId(), type: 'p', html: '' } satisfies TextBlock];
        commit(copy, true);
        focusBlock(copy.length - 1, 'start');
      }
      return;
    }

    if (e.key === 'Tab') {
      e.preventDefault();
      const start = ta.selectionStart;
      const end = ta.selectionEnd;
      const val = blk.code;

      if (!e.shiftKey) {
        const next = `${val.slice(0, start)}  ${val.slice(end)}`;
        updateCodeBlock(idx, { code: next });
        requestAnimationFrame(() => {
          ta.setSelectionRange(start + 2, start + 2);
        });
      } else {
        const lineStart = val.lastIndexOf('\n', start - 1) + 1;
        const prefix = val.slice(lineStart, lineStart + 2);
        const removeLen = prefix === '  ' ? 2 : prefix.startsWith(' ') || prefix.startsWith('\t') ? 1 : 0;
        if (removeLen > 0) {
          const next = val.slice(0, lineStart) + val.slice(lineStart + removeLen);
          updateCodeBlock(idx, { code: next });
          requestAnimationFrame(() => {
            ta.setSelectionRange(Math.max(lineStart, start - removeLen), Math.max(lineStart, end - removeLen));
          });
        }
      }
      return;
    }

    if (e.key === 'Enter' && !mod && !e.shiftKey) {
      // 自动继承当前行缩进
      const start = ta.selectionStart;
      const end = ta.selectionEnd;
      const val = blk.code;
      const lineStart = val.lastIndexOf('\n', start - 1) + 1;
      const currentLine = val.slice(lineStart, start);
      const indentMatch = currentLine.match(/^([ \t]+)/);
      if (indentMatch) {
        e.preventDefault();
        const indent = indentMatch[1];
        const next = `${val.slice(0, start)}\n${indent}${val.slice(end)}`;
        updateCodeBlock(idx, { code: next });
        requestAnimationFrame(() => {
          const pos = start + 1 + indent.length;
          ta.setSelectionRange(pos, pos);
        });
      }
      return;
    }

    if (e.key === 'Backspace' && blk.code === '' && ta.selectionStart === 0 && ta.selectionEnd === 0) {
      e.preventDefault();
      const copy = [...blocks];
      copy[idx] = { id: blk.id, type: 'p', html: '' };
      commit(copy, true);
      focusBlock(idx, 'start');
      return;
    }

    if (e.key === 'ArrowUp' && ta.selectionStart === ta.selectionEnd) {
      const before = blk.code.slice(0, ta.selectionStart);
      if (!before.includes('\n')) {
        e.preventDefault();
        handleNavigate(idx, 'up');
      }
      return;
    }

    if (e.key === 'ArrowDown' && ta.selectionStart === ta.selectionEnd) {
      const after = blk.code.slice(ta.selectionEnd);
      if (!after.includes('\n')) {
        e.preventDefault();
        handleNavigate(idx, 'down');
      }
    }
  }

  async function copyCodeBlock(blk: CodeBlock): Promise<void> {
    const ok = await writeClipboardText(blk.code);
    if (ok) {
      copiedCodeBlockId = blk.id;
      setTimeout(() => {
        if (copiedCodeBlockId === blk.id) copiedCodeBlockId = null;
      }, 1600);
    } else {
      onNotify('复制失败，请手动选中复制');
    }
  }

  function setActiveBlockType(kind: TextBlockKind): void {
    if (isTrash || !note) return;
    const idx = Math.min(Math.max(activeBlockIdx, 0), Math.max(blocks.length - 1, 0));
    const blk = blocks[idx];
    if (!isTextBlock(blk)) {
      const inserted: TextBlock = {
        id: nextBlockId(),
        type: kind,
        html: '',
        ...(kind === 'todo' ? { checked: false } : {}),
      };
      const copy = [...blocks];
      copy.splice(idx + 1, 0, inserted);
      commit(copy, true);
      focusBlock(idx + 1, 'start');
      return;
    }

    const nextKind: TextBlockKind = blk.type === kind && kind !== 'p' ? 'p' : kind;
    const copy = [...blocks];
    copy[idx] = {
      id: blk.id,
      type: nextKind,
      html: blk.html,
      ...(nextKind === 'todo' ? { checked: blk.checked ?? false } : {}),
    };
    commit(copy, true);
    focusBlock(idx, 'end');
  }

  function applyInlineStyle(cmd: 'bold' | 'italic' | 'underline' | 'strikeThrough' | 'code'): void {
    if (isTrash) return;
    const sel = window.getSelection();
    if (!sel || sel.rangeCount === 0) return;

    const anchorEl =
      sel.anchorNode?.nodeType === Node.ELEMENT_NODE
        ? (sel.anchorNode as HTMLElement)
        : sel.anchorNode?.parentElement;
    const editableRoot = anchorEl?.closest<HTMLElement>('.rich-editable');
    if (!editableRoot) return;

    if (cmd === 'code') {
      const range = sel.getRangeAt(0);
      const ancestorCode =
        range.commonAncestorContainer.nodeType === Node.ELEMENT_NODE
          ? (range.commonAncestorContainer as HTMLElement).closest('code')
          : range.commonAncestorContainer.parentElement?.closest('code');

      if (ancestorCode && editableRoot.contains(ancestorCode)) {
        const textNode = document.createTextNode(ancestorCode.textContent ?? '');
        ancestorCode.replaceWith(textNode);
        const nextRange = document.createRange();
        nextRange.selectNodeContents(textNode);
        nextRange.collapse(false);
        sel.removeAllRanges();
        sel.addRange(nextRange);
      } else if (!range.collapsed) {
        const code = document.createElement('code');
        code.textContent = range.toString();
        range.deleteContents();
        range.insertNode(code);
        range.setStartAfter(code);
        range.collapse(true);
        sel.removeAllRanges();
        sel.addRange(range);
      } else {
        return;
      }
    } else {
      document.execCommand(cmd);
    }
    editableRoot.dispatchEvent(new Event('input', { bubbles: true }));
  }

  function handlePasteMultiline(
    idx: number,
    beforeHtml: string,
    afterHtml: string,
    lines: string[]
  ): void {
    const blk = blocks[idx];
    if (!isTextBlock(blk)) return;

    const copy = [...blocks];
    const hasBefore = stripHtmlToText(beforeHtml).trim() !== '';
    const hasAfter = stripHtmlToText(afterHtml).trim() !== '';

    // 空块直接按 Markdown 解析为多块（支持粘贴待办清单、标题、列表、代码块或表格）
    if (!hasBefore && !hasAfter) {
      const parsed = markdownToBlocks(lines.join('\n'));
      const insertList = idx === 0 && parsed[0]?.type === 'p'
        ? [{ ...parsed[0], type: blk.type }, ...parsed.slice(1)]
        : parsed;
      copy.splice(idx, 1, ...insertList);
      commit(copy, true);
      const lastIdx = idx + insertList.length - 1;
      const lastBlk = copy[lastIdx];
      if (isTextBlock(lastBlk) || lastBlk?.type === 'code') {
        focusBlock(lastIdx, 'end');
      }
      return;
    }

    const firstLine = lines[0] ?? '';
    const restLines = lines.slice(1);
    copy[idx] = { ...blk, html: beforeHtml + escapeHtml(firstLine) };

    const extraBlocks = restLines.length > 0 ? markdownToBlocks(restLines.join('\n')) : [];
    if (extraBlocks.length > 0 && hasAfter) {
      const tail = extraBlocks[extraBlocks.length - 1];
      if (isTextBlock(tail)) {
        extraBlocks[extraBlocks.length - 1] = { ...tail, html: tail.html + afterHtml };
      } else {
        extraBlocks.push({ id: nextBlockId(), type: 'p', html: afterHtml });
      }
    } else if (hasAfter) {
      copy[idx] = { ...copy[idx], html: (copy[idx] as TextBlock).html + afterHtml } as TextBlock;
    }

    if (extraBlocks.length > 0) {
      copy.splice(idx + 1, 0, ...extraBlocks);
    }
    commit(copy, true);
    const focusIdx = idx + extraBlocks.length;
    const focusTarget = copy[focusIdx];
    if (isTextBlock(focusTarget) || focusTarget?.type === 'code') {
      focusBlock(focusIdx, 'end');
    }
  }

  function toggleTodoChecked(idx: number): void {
    if (isTrash) return;
    const blk = blocks[idx];
    if (!blk || blk.type !== 'todo') return;
    const copy = [...blocks];
    copy[idx] = { ...blk, checked: !blk.checked };
    commit(copy, false);
  }

  // ---------- Slash Command & Interactive Table Operations ----------

  function closeSlashMenu(): void {
    slashOpen = false;
    slashMode = 'list';
    slashBlockIdx = -1;
    slashQuery = '';
    slashActiveIndex = 0;
  }

  function openSlashTablePicker(): void {
    slashMode = 'table-size';
    if (slashParsedDims) {
      slashTableRows = slashParsedDims.rows;
      slashTableCols = slashParsedDims.cols;
    } else {
      slashTableRows = 3;
      slashTableCols = 3;
    }
  }

  function handleSlashChange(idx: number, payload: SlashTriggerPayload | null): void {
    if (isTrash || !note) {
      closeSlashMenu();
      return;
    }
    if (!payload) {
      if (slashOpen && slashBlockIdx === idx) {
        closeSlashMenu();
      }
      return;
    }
    const queryChanged = payload.query !== slashQuery || slashBlockIdx !== idx;
    slashBlockIdx = idx;
    slashQuery = payload.query;
    slashAnchor = payload.rect;
    slashOpen = true;
    if (queryChanged) {
      slashMode = 'list';
      slashActiveIndex = 0;
      const parsed = matchSlashCommands(payload.query).parsedTableDims;
      if (parsed) {
        slashTableRows = parsed.rows;
        slashTableCols = parsed.cols;
      }
    }
  }

  function handleSlashKeyDown(idx: number, e: KeyboardEvent): boolean {
    if (!slashOpen || slashBlockIdx !== idx) return false;

    if (slashMode === 'table-size') {
      if (e.key === 'ArrowUp') {
        slashTableRows = clampTableDims(slashTableRows - 1, slashTableCols).rows;
        return true;
      }
      if (e.key === 'ArrowDown') {
        slashTableRows = clampTableDims(slashTableRows + 1, slashTableCols).rows;
        return true;
      }
      if (e.key === 'ArrowLeft') {
        slashTableCols = clampTableDims(slashTableRows, slashTableCols - 1).cols;
        return true;
      }
      if (e.key === 'ArrowRight') {
        slashTableCols = clampTableDims(slashTableRows, slashTableCols + 1).cols;
        return true;
      }
      if (e.key === 'Enter') {
        confirmSlashTable(slashTableRows, slashTableCols);
        return true;
      }
      if (e.key === 'Tab') {
        return true;
      }
      if (e.key === 'Escape' || e.key === 'Backspace') {
        slashMode = 'list';
        return true;
      }
      return false;
    }

    if (e.key === 'Escape') {
      closeSlashMenu();
      return true;
    }

    if (slashItems.length === 0) return false;

    if (e.key === 'ArrowDown') {
      slashActiveIndex = (slashActiveIndex + 1) % slashItems.length;
      return true;
    }
    if (e.key === 'ArrowUp') {
      slashActiveIndex = (slashActiveIndex - 1 + slashItems.length) % slashItems.length;
      return true;
    }
    if (e.key === 'ArrowRight') {
      const current = slashItems[slashActiveIndex] ?? slashItems[0];
      if (current?.id === 'table' && !slashParsedDims) {
        openSlashTablePicker();
        return true;
      }
      return false;
    }
    if (e.key === 'Enter' || e.key === 'Tab') {
      const chosen = slashItems[slashActiveIndex] ?? slashItems[0];
      if (chosen) {
        handleSelectSlashCommand(chosen);
      }
      return true;
    }
    return false;
  }

  function handleSelectSlashCommand(item: SlashCommandItem): void {
    if (isTrash || !note) {
      closeSlashMenu();
      return;
    }

    if (item.id === 'table') {
      if (slashParsedDims) {
        confirmSlashTable(slashParsedDims.rows, slashParsedDims.cols);
      } else {
        openSlashTablePicker();
      }
      return;
    }

    const idx = slashBlockIdx;
    const blk = blocks[idx];
    if (!isTextBlock(blk)) {
      closeSlashMenu();
      return;
    }

    const cleanedHtml = (blockRefs[blk.id]?.consumeSlashToken?.() ?? blk.html).trimEnd();
    closeSlashMenu();

    if (item.id === 'image') {
      const copy = [...blocks];
      copy[idx] = { ...blk, html: cleanedHtml };
      commit(copy, true);
      activeBlockIdx = idx;
      fileInputEl?.click();
      return;
    }

    if (item.id === 'code') {
      const isRemainingEmpty = stripHtmlToText(cleanedHtml).trim() === '';
      if (isRemainingEmpty && idx > 0) {
        insertCodeBlockAt(idx, '', '', true);
      } else {
        const copy = [...blocks];
        copy[idx] = { ...blk, html: cleanedHtml };
        blocks = copy;
        insertCodeBlockAt(idx, '', '', false);
      }
      return;
    }

    const targetKind: TextBlockKind = item.id;
    const copy = [...blocks];
    copy[idx] = {
      id: blk.id,
      type: targetKind,
      html: cleanedHtml,
      ...(targetKind === 'todo' ? { checked: false } : {}),
    };
    commit(copy, true);
    focusBlock(idx, 'end');
  }

  function confirmSlashTable(rows: number, cols: number): void {
    const idx = slashBlockIdx;
    const blk = blocks[idx];
    if (!isTextBlock(blk)) {
      closeSlashMenu();
      insertTable(rows, cols);
      return;
    }

    const cleanedHtml = (blockRefs[blk.id]?.consumeSlashToken?.() ?? blk.html).trimEnd();
    const isRemainingEmpty = stripHtmlToText(cleanedHtml).trim() === '';
    closeSlashMenu();

    const { rows: safeRows, cols: safeCols } = clampTableDims(rows, cols);
    const tableBlock = buildTableBlock(safeRows, safeCols);
    const trailingPara: TextBlock = { id: nextBlockId(), type: 'p', html: '' };
    const copy = [...blocks];

    let insertedTableIdx = idx;
    if (isRemainingEmpty && idx > 0) {
      copy.splice(idx, 1, tableBlock, trailingPara);
      insertedTableIdx = idx;
    } else {
      copy[idx] = { ...blk, html: cleanedHtml };
      copy.splice(idx + 1, 0, tableBlock, trailingPara);
      insertedTableIdx = idx + 1;
    }

    commit(copy, true);
    activeBlockIdx = insertedTableIdx;
    requestAnimationFrame(() => {
      blockRefs[`${tableBlock.id}_0_0`]?.focus('end');
    });
    onNotify(`已插入 ${safeRows} 行 × ${safeCols} 列表格，按 Tab 键切换单元格`);
  }

  function buildTableBlock(rows: number, cols: number): TableBlock {
    return {
      id: nextBlockId(),
      type: 'table',
      rows: Array.from({ length: rows }, () => Array.from({ length: cols }, () => '')),
    };
  }

  function toggleToolbarTablePicker(): void {
    if (isTrash || !note) return;
    if (toolbarTableOpen) {
      closeToolbarTablePicker();
      return;
    }
    closeSlashMenu();
    toolbarTableRows = 3;
    toolbarTableCols = 3;
    if (toolbarTableBtnEl && typeof window !== 'undefined') {
      const rect = toolbarTableBtnEl.getBoundingClientRect();
      const panelWidth = 236;
      toolbarTableFbLeft = Math.max(
        10,
        Math.min(rect.right - panelWidth, window.innerWidth - panelWidth - 10)
      );
      toolbarTableFbTop = Math.round(rect.bottom + 6);
    }
    toolbarTableOpen = true;
    if (toolbarTablePopoverEl && supportsPopover) {
      try {
        if (!toolbarTablePopoverEl.matches(':popover-open')) {
          toolbarTablePopoverEl.showPopover();
        }
      } catch {
        // Ignore if already open
      }
    }
  }

  function closeToolbarTablePicker(): void {
    toolbarTableOpen = false;
    if (toolbarTablePopoverEl && supportsPopover) {
      try {
        if (toolbarTablePopoverEl.matches(':popover-open')) {
          toolbarTablePopoverEl.hidePopover();
        }
      } catch {
        // Ignore if already closed
      }
    }
  }

  function insertTable(rows = 2, cols = 3): void {
    if (isTrash || !note) return;
    const { rows: safeRows, cols: safeCols } = clampTableDims(rows, cols);
    const idx = Math.min(Math.max(activeBlockIdx, 0), Math.max(blocks.length - 1, 0));
    const tableBlock = buildTableBlock(safeRows, safeCols);
    const trailingPara: TextBlock = { id: nextBlockId(), type: 'p', html: '' };
    const copy = [...blocks];
    copy.splice(idx + 1, 0, tableBlock, trailingPara);
    commit(copy, true);
    activeBlockIdx = idx + 1;
    requestAnimationFrame(() => {
      blockRefs[`${tableBlock.id}_0_0`]?.focus('end');
    });
    onNotify(`已插入 ${safeRows} 行 × ${safeCols} 列表格，按 Tab 键切换单元格`);
  }

  function updateTableCell(blockIdx: number, rowIdx: number, colIdx: number, html: string): void {
    const blk = blocks[blockIdx];
    if (!blk || blk.type !== 'table') return;
    const nextRows = blk.rows.map((r, ri) =>
      ri === rowIdx ? r.map((c, ci) => (ci === colIdx ? html : c)) : r
    );
    const copy = [...blocks];
    copy[blockIdx] = { ...blk, rows: nextRows };
    commit(copy, false);
  }

  function addTableRow(blockIdx: number): void {
    const blk = blocks[blockIdx];
    if (!blk || blk.type !== 'table') return;
    const cols = blk.rows[0]?.length ?? 2;
    const copy = [...blocks];
    copy[blockIdx] = { ...blk, rows: [...blk.rows, Array.from({ length: cols }, () => '')] };
    commit(copy, true);
  }

  function removeTableRow(blockIdx: number): void {
    const blk = blocks[blockIdx];
    if (!blk || blk.type !== 'table' || blk.rows.length <= 1) return;
    const copy = [...blocks];
    copy[blockIdx] = { ...blk, rows: blk.rows.slice(0, -1) };
    commit(copy, true);
  }

  function addTableCol(blockIdx: number): void {
    const blk = blocks[blockIdx];
    if (!blk || blk.type !== 'table') return;
    const copy = [...blocks];
    copy[blockIdx] = { ...blk, rows: blk.rows.map((r) => [...r, '']) };
    commit(copy, true);
  }

  function removeTableCol(blockIdx: number): void {
    const blk = blocks[blockIdx];
    if (!blk || blk.type !== 'table' || (blk.rows[0]?.length ?? 0) <= 1) return;
    const copy = [...blocks];
    copy[blockIdx] = { ...blk, rows: blk.rows.map((r) => r.slice(0, -1)) };
    commit(copy, true);
  }

  function deleteBlock(blockIdx: number): void {
    const removed = blocks[blockIdx];
    const copy = [...blocks];
    copy.splice(blockIdx, 1);
    if (copy.length === 0) {
      copy.push({ id: nextBlockId(), type: 'h1', html: '' });
    }
    commit(copy, true);

    if (removed?.type === 'image' && removed.src.startsWith('attachment://')) {
      const stillReferenced =
        copy.some((b) => b.type === 'image' && b.src === removed.src) ||
        undoStack.some((snap) => snap.includes(removed.src));
      if (!stillReferenced) {
        void deleteStoredAttachment(removed.src);
      }
    }
  }

  function handleTableCellTab(blockIdx: number, rowIdx: number, colIdx: number, shift: boolean): void {
    const blk = blocks[blockIdx];
    if (!blk || blk.type !== 'table') return;
    const totalRows = blk.rows.length;
    const totalCols = blk.rows[0]?.length ?? 1;
    let nextR = rowIdx;
    let nextC = colIdx + (shift ? -1 : 1);

    if (nextC >= totalCols) {
      nextC = 0;
      nextR += 1;
      if (nextR >= totalRows) {
        addTableRow(blockIdx);
      }
    } else if (nextC < 0) {
      nextR -= 1;
      nextC = totalCols - 1;
      if (nextR < 0) return;
    }

    const cellKey = `${blk.id}_${nextR}_${nextC}`;
    requestAnimationFrame(() => blockRefs[cellKey]?.focus('end'));
  }

  // ---------- Local Image Insert (Picker / Paste / Drag & Drop) ----------

  async function insertImageFile(file: File): Promise<void> {
    if (isTrash || !note) return;
    if (!file.type.startsWith('image/')) {
      onNotify('仅支持插入图片文件');
      return;
    }
    try {
      const targetNoteId = (onEnsureNotePersisted ? await onEnsureNotePersisted() : note.id) ?? note.id;
      const saved = await processAndStoreImage(targetNoteId, file);
      const resolvedUrl = await resolveImageSrc(saved.src);
      resolvedImages = { ...resolvedImages, [saved.src]: resolvedUrl };

      const imgBlock: ImageBlock = {
        id: nextBlockId(),
        type: 'image',
        src: saved.src,
        alt: saved.alt,
        size: 'md',
      };
      const trailingPara: TextBlock = { id: nextBlockId(), type: 'p', html: '' };
      const idx = Math.min(Math.max(activeBlockIdx, 0), blocks.length - 1);
      const copy = [...blocks];
      copy.splice(idx + 1, 0, imgBlock, trailingPara);
      commit(copy, true);
      focusBlock(idx + 2, 'start');
      onNotify('图片已压缩并离线保存至本地');
    } catch {
      onNotify('图片处理失败，请更换图片重试');
    }
  }

  function cycleImageSize(blockIdx: number): void {
    const blk = blocks[blockIdx];
    if (!blk || blk.type !== 'image') return;
    const order: Array<'sm' | 'md' | 'full'> = ['sm', 'md', 'full'];
    const nextSize = order[(order.indexOf(blk.size) + 1) % order.length];
    const copy = [...blocks];
    copy[blockIdx] = { ...blk, size: nextSize };
    commit(copy, false);
  }

  function openImageLightbox(src: string, alt: string): void {
    lightboxSrc = resolvedImages[src] || src;
    lightboxAlt = alt || '图片预览';
    lightboxDialogEl?.showModal();
  }

  function getNumberedOrder(idx: number): number {
    let count = 1;
    for (let i = idx - 1; i >= 0; i -= 1) {
      if (blocks[i].type === 'numbered') count += 1;
      else break;
    }
    return count;
  }

  function formatFullDate(ts: number): string {
    const d = new Date(ts);
    return `${d.getFullYear()}年${d.getMonth() + 1}月${d.getDate()}日 ${d.toTimeString().slice(0, 5)}`;
  }

  function blockClassName(type: TextBlockKind): string {
    switch (type) {
      case 'h1':
        return 'block-h1';
      case 'h2':
        return 'block-h2';
      case 'h3':
        return 'block-h3';
      case 'quote':
        return 'block-body block-quote';
      default:
        return 'block-body';
    }
  }

  function blockPlaceholder(idx: number, type: TextBlockKind): string {
    if (idx === 0) return '输入标题...';
    if (type === 'h2') return '副标题';
    if (type === 'h3') return '小标题';
    if (type === 'todo') return '待办事项...';
    if (type === 'quote') return '引用内容...';
    if (idx === 1 && blocks.length === 2) return '开始输入，键入 / 快捷插入表格与格式，支持 # 标题、[] 待办、粘贴图片...';
    return '';
  }

  function imageWidthClass(size: 'sm' | 'md' | 'full'): string {
    if (size === 'sm') return 'max-w-[260px]';
    if (size === 'md') return 'max-w-[460px]';
    return 'w-full';
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<section
  bind:this={editorSectionEl}
  tabindex="-1"
  aria-label="备忘录编辑器"
  class="flex-1 min-w-0 flex flex-col h-full relative outline-none"
  style="background: var(--m-editor);"
  onkeydown={handleEditorKeyDown}
  ondragover={(e) => {
    if (!isTrash && note) {
      e.preventDefault();
      dragOver = true;
    }
  }}
  ondragleave={() => {
    dragOver = false;
  }}
  ondrop={(e) => {
    e.preventDefault();
    dragOver = false;
    const files = e.dataTransfer?.files;
    if (files && files.length > 0) {
      for (const f of Array.from(files)) {
        if (f.type.startsWith('image/')) {
          void insertImageFile(f);
        }
      }
    }
  }}
>
  <!-- Hidden Image File Picker -->
  <input
    bind:this={fileInputEl}
    type="file"
    accept="image/*"
    class="hidden"
    onchange={(e) => {
      const input = e.currentTarget as HTMLInputElement;
      const file = input.files?.[0];
      if (file) void insertImageFile(file);
      input.value = '';
    }}
  />

  <!-- Top Editor Toolbar (Apple Notes Restrained Aesthetic) -->
  <header
    class="min-h-12 px-3 sm:px-4 flex items-center justify-between gap-2 border-b shrink-0 relative"
    style="border-color: var(--m-border);"
  >
    <div class="flex items-center gap-2 min-w-0">
      <button
        type="button"
        class="min-[560px]:hidden touch-btn inline-flex items-center gap-0.5 pr-1.5 rounded-lg text-xs font-medium"
        style="color: var(--m-accent);"
        onclick={onBackMobile}
      >
        <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2">
          <polyline points="15 18 9 12 15 6" />
        </svg>
        <span>返回</span>
      </button>

      {#if note}
        <!-- Downward Folder Picker Dropdown (Popover API + CSS Anchor Positioning per Modern Web Guidance) -->
        <button
          bind:this={folderBtnEl}
          type="button"
          disabled={isTrash}
          data-keep-draft="true"
          aria-label="选择文件夹"
          aria-expanded={folderMenuOpen}
          class="folder-picker-anchor inline-flex items-center gap-1.5 text-xs px-2.5 py-1 rounded-md outline-none max-w-[160px] transition-opacity hover:opacity-85 disabled:opacity-60 disabled:cursor-default"
          style="background: {folderMenuOpen ? 'var(--m-active)' : 'var(--m-hover)'}; color: {folderMenuOpen ? 'var(--m-fg)' : 'var(--m-muted)'};"
          onclick={toggleFolderMenu}
        >
          <span class="truncate">{currentFolderLabel}</span>
          {#if !isTrash}
            <svg
              aria-hidden="true"
              width="11"
              height="11"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              stroke-width="2.2"
              class="shrink-0 transition-transform duration-150 {folderMenuOpen ? 'rotate-180' : ''}"
            >
              <polyline points="6 9 12 15 18 9" />
            </svg>
          {/if}
        </button>

        <div
          bind:this={folderPopoverEl}
          data-keep-draft="true"
          popover="manual"
          class="folder-picker-popover rounded-xl border shadow-xl overflow-hidden"
          class:folder-picker-popover-open={folderMenuOpen}
          style="
            --folder-fb-left: {folderFbLeft}px;
            --folder-fb-top: {folderFbTop}px;
            background: var(--m-card);
            border-color: var(--m-border);
          "
        >
          <div class="w-44 max-h-64 overflow-y-auto thin-scroll p-1 space-y-0.5 text-xs">
            <button
              type="button"
              class="w-full px-2.5 py-1.5 rounded-lg flex items-center justify-between gap-2 text-left transition-colors"
              style="background: {!note.folder_id ? 'var(--m-active)' : 'transparent'}; color: {!note.folder_id ? 'var(--m-fg)' : 'var(--m-muted)'};"
              onclick={() => {
                closeFolderMenu();
                onMoveFolder(note.id, null);
              }}
            >
              <span class="truncate">未分类</span>
              {#if !note.folder_id}
                <svg aria-hidden="true" width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" class="shrink-0" style="color: var(--m-accent);">
                  <polyline points="20 6 9 17 4 12" />
                </svg>
              {/if}
            </button>
            {#each folders as f (f.id)}
              <button
                type="button"
                class="w-full px-2.5 py-1.5 rounded-lg flex items-center justify-between gap-2 text-left transition-colors"
                style="background: {note.folder_id === f.id ? 'var(--m-active)' : 'transparent'}; color: {note.folder_id === f.id ? 'var(--m-fg)' : 'var(--m-muted)'};"
                onclick={() => {
                  closeFolderMenu();
                  onMoveFolder(note.id, f.id);
                }}
              >
                <span class="truncate">{f.name}</span>
                {#if note.folder_id === f.id}
                  <svg aria-hidden="true" width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" class="shrink-0" style="color: var(--m-accent);">
                    <polyline points="20 6 9 17 4 12" />
                  </svg>
                {/if}
              </button>
            {/each}
          </div>
        </div>

        {#if isTrash}
          <span class="text-xs truncate" style="color: var(--m-muted);">废纸篓只读</span>
        {/if}
      {/if}
    </div>

    {#if note && !isTrash}
      <div class="flex items-center gap-0.5 sm:gap-1">
        <!-- Aa Format Panel Toggle (Desktop inline; mobile puts it on bottom thumb bar) -->
        <button
          type="button"
          class="hidden min-[560px]:inline-flex px-2 py-1 rounded-lg text-xs font-semibold transition-colors"
          style="background: {showFormatBar ? 'var(--m-accent-soft)' : 'transparent'}; color: {showFormatBar ? 'var(--m-accent)' : 'var(--m-muted)'};"
          title="排版格式（多级标题 / 加粗 / 斜体 / 列表）"
          onmousedown={(e) => e.preventDefault()}
          onclick={() => (showFormatBar = !showFormatBar)}
        >
          Aa
        </button>

        <button
          type="button"
          class="hidden min-[560px]:inline-flex p-1.5 rounded-lg transition-colors"
          style="background: {activeTextBlock?.type === 'todo' ? 'var(--m-accent-soft)' : 'transparent'}; color: {activeTextBlock?.type === 'todo' ? 'var(--m-accent)' : 'var(--m-muted)'};"
          title="待办清单"
          aria-label="待办清单"
          onmousedown={(e) => e.preventDefault()}
          onclick={() => setActiveBlockType('todo')}
        >
          <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9">
            <circle cx="12" cy="12" r="9" />
            <path d="M8.5 12.5l2.2 2.2 4.8-5.2" />
          </svg>
        </button>

        <button
          bind:this={toolbarTableBtnEl}
          type="button"
          class="hidden min-[560px]:inline-flex toolbar-table-anchor p-1.5 rounded-lg transition-colors"
          style="background: {toolbarTableOpen ? 'var(--m-accent-soft)' : 'transparent'}; color: {toolbarTableOpen ? 'var(--m-accent)' : 'var(--m-muted)'};"
          title="插入表格（选择行列数，或输入 /table）"
          aria-label="插入表格"
          aria-expanded={toolbarTableOpen}
          onmousedown={(e) => e.preventDefault()}
          onclick={toggleToolbarTablePicker}
        >
          <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9">
            <rect x="3" y="4" width="18" height="16" rx="2" />
            <line x1="3" y1="10" x2="21" y2="10" />
            <line x1="3" y1="15" x2="21" y2="15" />
            <line x1="9" y1="4" x2="9" y2="20" />
            <line x1="15" y1="4" x2="15" y2="20" />
          </svg>
        </button>

        <!-- Viewport-aware Toolbar Table Size Picker Popover -->
        <div
          bind:this={toolbarTablePopoverEl}
          data-keep-draft="true"
          popover="manual"
          role="dialog"
          tabindex="-1"
          aria-label="选择插入表格的行列数"
          class="toolbar-table-popover rounded-2xl border shadow-xl overflow-hidden"
          class:toolbar-table-popover-open={toolbarTableOpen}
          style="
            --table-fb-left: {toolbarTableFbLeft}px;
            --table-fb-top: {toolbarTableFbTop}px;
            background: var(--m-card);
            border-color: var(--m-border);
          "
          onmousedown={(e) => e.preventDefault()}
        >
          <TableSizeGrid
            rows={toolbarTableRows}
            cols={toolbarTableCols}
            onHoverChange={(r, c) => {
              toolbarTableRows = r;
              toolbarTableCols = c;
            }}
            onSelect={(r, c) => {
              closeToolbarTablePicker();
              insertTable(r, c);
            }}
          />
        </div>

        <button
          type="button"
          class="hidden min-[560px]:inline-flex p-1.5 rounded-lg transition-colors"
          style="color: var(--m-muted);"
          title="插入图片（也可直接粘贴或拖拽图片）"
          aria-label="插入图片"
          onclick={() => fileInputEl?.click()}
        >
          <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9">
            <rect x="3" y="3" width="18" height="18" rx="2" />
            <circle cx="8.5" cy="8.5" r="1.5" />
            <polyline points="21 15 16 10 5 21" />
          </svg>
        </button>

        <span class="hidden min-[560px]:inline-block w-px h-4 mx-1" style="background: var(--m-border);"></span>

        <!-- More Actions Button (•••): Pin / Export / Delete -->
        <button
          bind:this={moreBtnEl}
          type="button"
          data-keep-draft="true"
          class="more-menu-anchor touch-btn flex items-center justify-center rounded-lg transition-colors"
          style="background: {moreMenuOpen ? 'var(--m-hover)' : 'transparent'}; color: {moreMenuOpen ? 'var(--m-fg)' : 'var(--m-muted)'};"
          title="更多操作"
          aria-label="更多操作"
          aria-expanded={moreMenuOpen}
          onclick={toggleMoreMenu}
        >
          <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" fill="currentColor">
            <circle cx="5" cy="12" r="1.8" />
            <circle cx="12" cy="12" r="1.8" />
            <circle cx="19" cy="12" r="1.8" />
          </svg>
        </button>

        <div
          bind:this={morePopoverEl}
          data-keep-draft="true"
          popover="manual"
          class="more-menu-popover rounded-xl border shadow-xl overflow-hidden"
          class:more-menu-popover-open={moreMenuOpen}
          style="
            --more-fb-left: {moreFbLeft}px;
            --more-fb-top: {moreFbTop}px;
            background: var(--m-card);
            border-color: var(--m-border);
          "
        >
          <div class="w-48 p-1 space-y-0.5 text-xs">
            <button
              type="button"
              class="w-full px-2.5 py-2 rounded-lg flex items-center justify-between gap-2 text-left transition-colors hover:opacity-85"
              style="color: {note.is_pinned ? 'var(--m-accent)' : 'var(--m-fg)'};"
              onclick={() => {
                closeMoreMenu();
                onTogglePin(note.id);
              }}
            >
              <span class="flex items-center gap-2">
                <svg aria-hidden="true" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9">
                  <path d="M12 17v5" />
                  <path d="M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1z" />
                </svg>
                <span>{note.is_pinned ? '取消置顶' : '置顶备忘录'}</span>
              </span>
              <span class="text-[11px] opacity-55">{MOD_LABEL}P</span>
            </button>

            <button
              type="button"
              class="w-full px-2.5 py-2 rounded-lg flex items-center gap-2 text-left transition-colors hover:opacity-85"
              style="color: var(--m-fg);"
              onclick={() => {
                downloadNoteAsMarkdown(note);
                closeMoreMenu();
                onNotify('已导出 Markdown 文件');
              }}
            >
              <svg aria-hidden="true" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9">
                <path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" />
                <polyline points="7 10 12 15 17 10" />
                <line x1="12" y1="15" x2="12" y2="3" />
              </svg>
              <span>导出 Markdown (.md)</span>
            </button>

            <button
              type="button"
              class="w-full px-2.5 py-2 rounded-lg flex items-center gap-2 text-left transition-colors hover:opacity-85"
              style="color: var(--m-fg);"
              onclick={() => {
                downloadNoteAsText(note);
                closeMoreMenu();
                onNotify('已导出纯文本文件');
              }}
            >
              <svg aria-hidden="true" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9">
                <path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z" />
                <polyline points="14 2 14 8 20 8" />
                <line x1="8" y1="13" x2="16" y2="13" />
                <line x1="8" y1="17" x2="13" y2="17" />
              </svg>
              <span>导出纯文本 (.txt)</span>
            </button>

            <div class="my-1 border-t" style="border-color: var(--m-border);"></div>

            <button
              type="button"
              class="w-full px-2.5 py-2 rounded-lg flex items-center gap-2 text-left transition-colors hover:opacity-85"
              style="color: var(--m-danger);"
              onclick={() => {
                closeMoreMenu();
                onSoftDelete(note.id);
              }}
            >
              <svg aria-hidden="true" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9">
                <polyline points="3 6 5 6 21 6" />
                <path d="M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6" />
                <path d="M10 11v6M14 11v6" />
              </svg>
              <span>移至最近删除</span>
            </button>
          </div>
        </div>
      </div>
    {:else if note && isTrash}
      <div class="flex items-center gap-1.5">
        <button
          type="button"
          class="touch-btn px-2.5 py-1 rounded-lg text-xs font-medium"
          style="background: var(--m-accent-soft); color: var(--m-accent);"
          onclick={() => onRestore(note.id)}
        >
          恢复
        </button>
        <button
          type="button"
          class="touch-btn px-2.5 py-1 rounded-lg text-xs font-medium"
          style="background: color-mix(in srgb, var(--m-danger) 12%, transparent); color: var(--m-danger);"
          onclick={() => onPurge(note.id)}
        >
          彻底删除
        </button>
      </div>
    {/if}
  </header>

  <!-- Floating In-Note Find Popover (Top-Right of Editor, Cmd/Ctrl+F) -->
  {#if note && findOpen}
    <div
      data-keep-draft="true"
      class="absolute top-14 right-4 z-30 w-[min(296px,calc(100%-24px))] rounded-xl border px-2 py-1.5 shadow-xl flex items-center gap-1.5 text-xs"
      style="background: var(--m-card); border-color: var(--m-border); color: var(--m-fg);"
    >
      <div class="relative flex-1 flex items-center min-w-0">
        <svg
          aria-hidden="true"
          class="absolute left-2 pointer-events-none"
          width="13"
          height="13"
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
          bind:this={findInputEl}
          bind:value={findQuery}
          type="text"
          aria-label="在当前备忘录中查找"
          placeholder="查找..."
          class="w-full pl-7 pr-12 py-1 rounded-lg text-xs outline-none bg-transparent"
          style="color: var(--m-fg);"
          oncompositionend={(e) => {
            findCompEndAt = e.timeStamp;
          }}
          oninput={(e) => {
            const val = (e.currentTarget as HTMLInputElement).value;
            findQuery = val;
            findActiveIdx = 0;
            refreshFindHighlights(true, val);
          }}
          onkeydown={(e) => {
            if (e.key === 'Escape') {
              if (e.isComposing) return;
              e.preventDefault();
              closeFind();
            } else if (e.key === 'Enter') {
              if (isImeConfirmEvent(e, findCompEndAt)) return;
              e.preventDefault();
              stepFindMatch(e.shiftKey ? -1 : 1);
            }
          }}
        />
        {#if findQuery.trim()}
          <span
            class="absolute right-1 text-[11px] tabular-nums pointer-events-none"
            style="color: {findMatchesCount > 0 ? 'var(--m-muted)' : 'var(--m-danger)'};"
          >
            {findMatchesCount > 0 ? `${findActiveIdx + 1}/${findMatchesCount}` : '0/0'}
          </span>
        {/if}
      </div>

      <span class="w-px h-4 shrink-0" style="background: var(--m-border);"></span>

      <div class="flex items-center gap-0.5 shrink-0">
        <button
          type="button"
          disabled={findMatchesCount === 0}
          class="p-1 rounded-md transition-colors hover:opacity-80 disabled:opacity-30 disabled:cursor-default"
          style="color: var(--m-fg);"
          title="上一个 (Shift+Enter)"
          aria-label="上一个匹配"
          onclick={() => stepFindMatch(-1)}
        >
          <svg aria-hidden="true" width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2">
            <polyline points="18 15 12 9 6 15" />
          </svg>
        </button>
        <button
          type="button"
          disabled={findMatchesCount === 0}
          class="p-1 rounded-md transition-colors hover:opacity-80 disabled:opacity-30 disabled:cursor-default"
          style="color: var(--m-fg);"
          title="下一个 (Enter)"
          aria-label="下一个匹配"
          onclick={() => stepFindMatch(1)}
        >
          <svg aria-hidden="true" width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2">
            <polyline points="6 9 12 15 18 9" />
          </svg>
        </button>
        <button
          type="button"
          class="p-1 rounded-md transition-colors hover:opacity-80"
          style="color: var(--m-muted);"
          title="关闭 (Esc)"
          aria-label="关闭查找"
          onclick={closeFind}
        >
          <svg aria-hidden="true" width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2">
            <line x1="18" y1="6" x2="6" y2="18" />
            <line x1="6" y1="6" x2="18" y2="18" />
          </svg>
        </button>
      </div>
    </div>
  {/if}

  <!-- Progressive Disclosure Apple Notes-style Format Strip (Aa, wraps cleanly when narrow) -->
  {#if note && !isTrash && showFormatBar}
    <div
      class="px-3.5 py-2 border-b flex flex-wrap items-center gap-x-2 gap-y-1.5 shrink-0 text-xs"
      style="background: var(--m-sidebar); border-color: var(--m-border);"
    >
      <!-- Block Heading / Paragraph Levels -->
      <div class="flex flex-wrap items-center gap-1 pr-2 border-r" style="border-color: var(--m-border);">
        {#each [
          { kind: 'h1' as const, label: '标题' },
          { kind: 'h2' as const, label: '副标题' },
          { kind: 'h3' as const, label: '小标题' },
          { kind: 'p' as const, label: '正文' },
        ] as item (item.kind)}
          <button
            type="button"
            class="px-2 py-1 rounded-md transition-colors"
            style="background: {activeTextBlock?.type === item.kind ? 'var(--m-accent-soft)' : 'transparent'}; color: {activeTextBlock?.type === item.kind ? 'var(--m-accent)' : 'var(--m-fg)'}; font-weight: {item.kind === 'p' ? '400' : '600'};"
            onmousedown={(e) => e.preventDefault()}
            onclick={() => setActiveBlockType(item.kind)}
          >
            {item.label}
          </button>
        {/each}
      </div>

      <!-- Inline Text Formatting -->
      <div class="flex flex-wrap items-center gap-1 pr-2 border-r" style="border-color: var(--m-border);">
        <button
          type="button"
          class="w-7 h-7 rounded-md font-bold hover:opacity-80"
          style="background: var(--m-hover); color: var(--m-fg);"
          title="加粗 ({MOD_LABEL}B)"
          onmousedown={(e) => e.preventDefault()}
          onclick={() => applyInlineStyle('bold')}
        >
          B
        </button>
        <button
          type="button"
          class="w-7 h-7 rounded-md italic hover:opacity-80"
          style="background: var(--m-hover); color: var(--m-fg);"
          title="斜体 ({MOD_LABEL}I)"
          onmousedown={(e) => e.preventDefault()}
          onclick={() => applyInlineStyle('italic')}
        >
          I
        </button>
        <button
          type="button"
          class="w-7 h-7 rounded-md underline hover:opacity-80"
          style="background: var(--m-hover); color: var(--m-fg);"
          title="下划线 ({MOD_LABEL}U)"
          onmousedown={(e) => e.preventDefault()}
          onclick={() => applyInlineStyle('underline')}
        >
          U
        </button>
        <button
          type="button"
          class="w-7 h-7 rounded-md line-through hover:opacity-80"
          style="background: var(--m-hover); color: var(--m-fg);"
          title="删除线 ({SHIFT_MOD_LABEL}X)"
          onmousedown={(e) => e.preventDefault()}
          onclick={() => applyInlineStyle('strikeThrough')}
        >
          S
        </button>
        <button
          type="button"
          class="px-2 h-7 rounded-md font-mono hover:opacity-80"
          style="background: var(--m-hover); color: var(--m-fg);"
          title="等宽代码 ({MOD_LABEL}E)"
          onmousedown={(e) => e.preventDefault()}
          onclick={() => applyInlineStyle('code')}
        >
          &lt;/&gt;
        </button>
      </div>

      <!-- List, Quote & Code Block Controls -->
      <div class="flex flex-wrap items-center gap-1">
        {#each [
          { kind: 'bullet' as const, label: '• 列表' },
          { kind: 'numbered' as const, label: '1. 编号' },
          { kind: 'quote' as const, label: '❝ 引用' },
        ] as item (item.kind)}
          <button
            type="button"
            class="px-2 py-1 rounded-md transition-colors"
            style="background: {activeTextBlock?.type === item.kind ? 'var(--m-accent-soft)' : 'transparent'}; color: {activeTextBlock?.type === item.kind ? 'var(--m-accent)' : 'var(--m-muted)'};"
            onmousedown={(e) => e.preventDefault()}
            onclick={() => setActiveBlockType(item.kind)}
          >
            {item.label}
          </button>
        {/each}
        <button
          type="button"
          class="px-2 py-1 rounded-md font-mono transition-colors"
          style="background: {activeIsCodeBlock ? 'var(--m-accent-soft)' : 'transparent'}; color: {activeIsCodeBlock ? 'var(--m-accent)' : 'var(--m-muted)'};"
          title="代码块（/code 或输入 ``` 后按空格/回车）"
          onmousedown={(e) => e.preventDefault()}
          onclick={toggleActiveCodeBlock}
        >
          &lt;/&gt; 代码块
        </button>
      </div>
    </div>
  {/if}

  <!-- Drag Overlay Hint -->
  {#if dragOver}
    <div
      class="absolute inset-3 z-30 rounded-2xl border-2 border-dashed flex items-center justify-center pointer-events-none"
      style="border-color: var(--m-accent); background: color-mix(in srgb, var(--m-editor) 85%, transparent);"
    >
      <span class="text-sm font-medium" style="color: var(--m-accent);">松开鼠标即可插入本地图片</span>
    </div>
  {/if}

  <!-- Editor Main Scroll Area -->
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    bind:this={scrollerEl}
    class="editor-scroller flex-1 overflow-y-auto thin-scroll px-5 sm:px-9 py-6"
    onpointerdown={handleScrollerPointerDown}
    onscroll={() => {
      if (slashOpen) closeSlashMenu();
    }}
    onclick={(e) => {
      if (moreMenuOpen) closeMoreMenu();
      if (suppressNextClick) return;
      if (e.target === e.currentTarget) {
        focusEndOrAppendParagraph();
      }
    }}
  >
    {#if !note}
      <div class="h-full flex flex-col items-center justify-center text-center py-16">
        <div
          class="w-12 h-12 rounded-2xl flex items-center justify-center mb-3"
          style="background: var(--m-hover); color: var(--m-muted);"
        >
          <svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6">
            <path d="M12 20h9" />
            <path d="M16.5 3.5a2.121 2.121 0 0 1 3 3L7 19l-4 1 1-4L16.5 3.5z" />
          </svg>
        </div>
        <p class="text-sm font-medium mb-1">暂无选中的备忘录</p>
        <p class="text-xs mb-4" style="color: var(--m-muted);">按 Alt+N 或点击下方按钮快速开始记录</p>
        <button
          type="button"
          class="px-3.5 py-1.5 rounded-lg text-xs font-medium"
          style="background: var(--m-accent); color: #ffffff;"
          onclick={onCreateNote}
        >
          新建备忘录
        </button>
      </div>
    {:else}
      <div class="w-full">
        <!-- Apple Notes Date & Word Count Meta -->
        <div class="text-xs mb-4 flex items-center justify-between" style="color: var(--m-muted);">
          <span>{isTrash ? '已删除 · ' : ''}{formatFullDate(note.updated_at)}</span>
          <span class="tabular-nums opacity-80">{meta?.charCount ?? 0} 字</span>
        </div>

        <!-- Structured Rich Blocks -->
        <div
          bind:this={blocksRootEl}
          class="space-y-1.5"
          class:select-none={isDragSelecting}
        >
          {#each blocks as block, idx (block.id)}
            <div
              data-block-idx={idx}
              class:block-item-selected={isBlockSelected(idx)}
            >
            {#if block.type === 'table'}
              <!-- Interactive Plain Grid Table Block (No Header Styling, Visible Column Lines) -->
              <div
                class="table-block-card my-3.5 rounded-xl border overflow-hidden group"
                style="border-color: var(--m-table-border); background: var(--m-editor);"
              >
                <div class="overflow-x-auto thin-scroll">
                  <table class="w-full border-collapse text-sm">
                    <tbody>
                      {#each block.rows as row, rIdx}
                        {@const isLastRow = rIdx === block.rows.length - 1}
                        <tr>
                          {#each row as cellHtml, cIdx}
                            {@const isLastCol = cIdx === row.length - 1}
                            <td
                              class="px-3 py-2 align-top min-w-[96px]"
                              style="
                                border-right: {isLastCol ? 'none' : '1px solid var(--m-table-border)'};
                                border-bottom: {isLastRow ? 'none' : '1px solid var(--m-table-border)'};
                                font-weight: 400;
                                color: var(--m-fg);
                              "
                            >
                              <RichBlock
                                bind:this={blockRefs[`${block.id}_${rIdx}_${cIdx}`]}
                                html={cellHtml}
                                revision={domRevision}
                                disabled={isTrash}
                                placeholder=""
                                className="text-xs leading-relaxed"
                                onFocus={() => {
                                  selectedRange = null;
                                  activeBlockIdx = idx;
                                }}
                                onChange={(nextHtml) => updateTableCell(idx, rIdx, cIdx, nextHtml)}
                                onTab={(shift) => handleTableCellTab(idx, rIdx, cIdx, shift)}
                              />
                            </td>
                          {/each}
                        </tr>
                      {/each}
                    </tbody>
                  </table>
                </div>

                <!-- Hidden by default; reveals smoothly on hover or while editing a cell -->
                {#if !isTrash}
                  <div
                    class="grid grid-rows-[0fr] opacity-0 pointer-events-none transition-[grid-template-rows,opacity] duration-150 group-hover:grid-rows-[1fr] group-hover:opacity-100 group-hover:pointer-events-auto group-focus-within:grid-rows-[1fr] group-focus-within:opacity-100 group-focus-within:pointer-events-auto"
                  >
                    <div class="overflow-hidden">
                      <div
                        class="px-2.5 py-1.5 border-t flex flex-wrap items-center justify-between gap-2 text-xs"
                        style="background: var(--m-sidebar); border-color: var(--m-border); color: var(--m-muted);"
                      >
                        <div class="flex items-center gap-1.5">
                          <button
                            type="button"
                            class="px-1.5 py-0.5 rounded hover:opacity-80"
                            style="background: var(--m-hover);"
                            onmousedown={(e) => e.preventDefault()}
                            onclick={() => addTableRow(idx)}
                          >
                            + 行
                          </button>
                          <button
                            type="button"
                            class="px-1.5 py-0.5 rounded hover:opacity-80"
                            style="background: var(--m-hover);"
                            onmousedown={(e) => e.preventDefault()}
                            onclick={() => addTableCol(idx)}
                          >
                            + 列
                          </button>
                          {#if block.rows.length > 1}
                            <button
                              type="button"
                              class="px-1.5 py-0.5 rounded hover:opacity-80"
                              onmousedown={(e) => e.preventDefault()}
                              onclick={() => removeTableRow(idx)}
                            >
                              - 行
                            </button>
                          {/if}
                          {#if (block.rows[0]?.length ?? 0) > 1}
                            <button
                              type="button"
                              class="px-1.5 py-0.5 rounded hover:opacity-80"
                              onmousedown={(e) => e.preventDefault()}
                              onclick={() => removeTableCol(idx)}
                            >
                              - 列
                            </button>
                          {/if}
                        </div>
                        <button
                          type="button"
                          class="px-1.5 py-0.5 rounded hover:opacity-80"
                          style="color: var(--m-danger);"
                          onmousedown={(e) => e.preventDefault()}
                          onclick={() => deleteBlock(idx)}
                        >
                          删除表格
                        </button>
                      </div>
                    </div>
                  </div>
                {/if}
              </div>
            {:else if block.type === 'code'}
              <!-- Code Block (Monospace, Indentation, Language Tag & Copy) -->
              <div
                class="code-block-card my-3 rounded-xl border overflow-hidden group"
                style="border-color: var(--m-border); background: var(--m-code-block-bg);"
              >
                <div
                  class="px-3 py-1.5 border-b flex items-center justify-between gap-2 text-xs"
                  style="border-color: var(--m-border); color: var(--m-muted);"
                >
                  <input
                    type="text"
                    list="onememo-code-langs"
                    disabled={isTrash}
                    value={block.language}
                    aria-label="代码语言"
                    placeholder="plain text"
                    class="bg-transparent outline-none font-mono text-[11px] w-28"
                    style="color: var(--m-muted);"
                    onfocus={() => {
                      selectedRange = null;
                      activeBlockIdx = idx;
                    }}
                    oninput={(e) =>
                      updateCodeBlock(idx, { language: (e.currentTarget as HTMLInputElement).value })
                    }
                  />
                  <div class="flex items-center gap-1.5">
                    <button
                      type="button"
                      class="px-2 py-0.5 rounded text-[11px] transition-opacity hover:opacity-80"
                      style="background: var(--m-hover); color: {copiedCodeBlockId === block.id ? 'var(--m-success)' : 'var(--m-muted)'};"
                      onmousedown={(e) => e.preventDefault()}
                      onclick={() => void copyCodeBlock(block)}
                    >
                      {copiedCodeBlockId === block.id ? '已复制' : '复制'}
                    </button>
                    {#if !isTrash}
                      <button
                        type="button"
                        class="opacity-0 group-hover:opacity-100 focus:opacity-100 [@media(hover:none)]:opacity-100 px-1.5 py-0.5 rounded text-[11px] transition-opacity"
                        style="color: var(--m-danger);"
                        onmousedown={(e) => e.preventDefault()}
                        onclick={() => deleteBlock(idx)}
                      >
                        删除
                      </button>
                    {/if}
                  </div>
                </div>
                <div class="code-block-editor thin-scroll">
                  <pre class="code-block-highlight" aria-hidden="true">{@html highlightCode(block.code, block.language)}{block.code.endsWith('\n') ? ' ' : ''}</pre>
                  <textarea
                    bind:this={codeRefs[block.id]}
                    value={block.code}
                    readonly={isTrash}
                    rows="2"
                    spellcheck="false"
                    autocapitalize="off"
                    autocomplete="off"
                    aria-label="代码块内容"
                    placeholder="输入代码...（Tab 缩进，⌘/Ctrl + Enter 退出代码块）"
                    class="code-block-textarea block w-full h-full"
                    onfocus={() => {
                      selectedRange = null;
                      activeBlockIdx = idx;
                    }}
                    oninput={(e) =>
                      updateCodeBlock(idx, { code: (e.currentTarget as HTMLTextAreaElement).value })
                    }
                    onkeydown={(e) => handleCodeKeyDown(idx, e)}
                  ></textarea>
                </div>
              </div>
            {:else if block.type === 'image'}
              <!-- Local Inline Image Block -->
              <figure class="my-3 {imageWidthClass(block.size)} group">
                <div
                  class="relative rounded-xl overflow-hidden border"
                  style="border-color: var(--m-border); background: var(--m-hover);"
                >
                  {#if resolvedImages[block.src] || !block.src.startsWith('attachment://')}
                    <button
                      type="button"
                      class="block w-full p-0 border-0 bg-transparent cursor-zoom-in"
                      onclick={() => openImageLightbox(block.src, block.alt)}
                    >
                      <img
                        src={resolvedImages[block.src] || block.src}
                        alt={block.alt || '备忘录图片'}
                        class="block w-full h-auto max-h-[460px] object-contain"
                        loading="lazy"
                      />
                    </button>
                  {:else}
                    <div class="py-10 text-center text-xs" style="color: var(--m-muted);">正在加载本地图片...</div>
                  {/if}

                  {#if !isTrash}
                    <div class="absolute top-2 right-2 opacity-0 group-hover:opacity-100 focus-within:opacity-100 [@media(hover:none)]:opacity-100 transition-opacity flex items-center gap-1">
                      <button
                        type="button"
                        class="px-2 py-1 rounded-md text-xs font-medium shadow-sm"
                        style="background: var(--m-card); color: var(--m-fg);"
                        onclick={() => cycleImageSize(idx)}
                      >
                        {block.size === 'sm' ? '小图' : block.size === 'md' ? '适中' : '铺满'}
                      </button>
                      <button
                        type="button"
                        class="px-2 py-1 rounded-md text-xs font-medium shadow-sm"
                        style="background: var(--m-card); color: var(--m-danger);"
                        onclick={() => deleteBlock(idx)}
                      >
                        删除
                      </button>
                    </div>
                  {/if}
                </div>
              </figure>
            {:else if block.type === 'todo'}
              <div class="flex items-start gap-2.5 py-0.5">
                <button
                  type="button"
                  disabled={isTrash}
                  aria-label={block.checked ? '取消完成' : '标记完成'}
                  class="check-circle {block.checked ? 'checked' : ''}"
                  onclick={() => toggleTodoChecked(idx)}
                >
                  {#if block.checked}
                    <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="3" stroke-linecap="round" stroke-linejoin="round">
                      <polyline points="20 6 9 17 4 12" />
                    </svg>
                  {/if}
                </button>
                <div class="flex-1 min-w-0">
                  <RichBlock
                    bind:this={blockRefs[block.id]}
                    html={block.html}
                    revision={domRevision}
                    disabled={isTrash}
                    placeholder={blockPlaceholder(idx, block.type)}
                    className="block-body {block.checked ? 'todo-done' : ''}"
                    allowSlashMenu={!isTrash}
                    onFocus={() => {
                      selectedRange = null;
                      activeBlockIdx = idx;
                    }}
                    onChange={(h) => handleTextChange(idx, h)}
                    onEnter={(b, a) => handleBlockEnter(idx, b, a)}
                    onBackspaceAtStart={() => handleBackspaceAtStart(idx)}
                    onNavigate={(d) => handleNavigate(idx, d)}
                    onPasteImage={(f) => void insertImageFile(f)}
                    onPasteMultiline={(b, a, lines) => handlePasteMultiline(idx, b, a, lines)}
                    onSlashChange={(p) => handleSlashChange(idx, p)}
                    onSlashKeyDown={(e) => handleSlashKeyDown(idx, e)}
                  />
                </div>
              </div>
            {:else if block.type === 'bullet'}
              <div class="flex items-start gap-2.5 py-0.5 pl-1">
                <span class="mt-2 w-1.5 h-1.5 rounded-full shrink-0" style="background: var(--m-muted);"></span>
                <div class="flex-1 min-w-0">
                  <RichBlock
                    bind:this={blockRefs[block.id]}
                    html={block.html}
                    revision={domRevision}
                    disabled={isTrash}
                    placeholder="列表项..."
                    className="block-body"
                    allowSlashMenu={!isTrash}
                    onFocus={() => {
                      selectedRange = null;
                      activeBlockIdx = idx;
                    }}
                    onChange={(h) => handleTextChange(idx, h)}
                    onEnter={(b, a) => handleBlockEnter(idx, b, a)}
                    onBackspaceAtStart={() => handleBackspaceAtStart(idx)}
                    onNavigate={(d) => handleNavigate(idx, d)}
                    onPasteImage={(f) => void insertImageFile(f)}
                    onPasteMultiline={(b, a, lines) => handlePasteMultiline(idx, b, a, lines)}
                    onSlashChange={(p) => handleSlashChange(idx, p)}
                    onSlashKeyDown={(e) => handleSlashKeyDown(idx, e)}
                  />
                </div>
              </div>
            {:else if block.type === 'numbered'}
              <div class="flex items-start gap-2 py-0.5 pl-1">
                <span class="text-xs tabular-nums pt-1 shrink-0 min-w-[18px]" style="color: var(--m-muted);">
                  {getNumberedOrder(idx)}.
                </span>
                <div class="flex-1 min-w-0">
                  <RichBlock
                    bind:this={blockRefs[block.id]}
                    html={block.html}
                    revision={domRevision}
                    disabled={isTrash}
                    placeholder="编号项..."
                    className="block-body"
                    allowSlashMenu={!isTrash}
                    onFocus={() => {
                      selectedRange = null;
                      activeBlockIdx = idx;
                    }}
                    onChange={(h) => handleTextChange(idx, h)}
                    onEnter={(b, a) => handleBlockEnter(idx, b, a)}
                    onBackspaceAtStart={() => handleBackspaceAtStart(idx)}
                    onNavigate={(d) => handleNavigate(idx, d)}
                    onPasteImage={(f) => void insertImageFile(f)}
                    onPasteMultiline={(b, a, lines) => handlePasteMultiline(idx, b, a, lines)}
                    onSlashChange={(p) => handleSlashChange(idx, p)}
                    onSlashKeyDown={(e) => handleSlashKeyDown(idx, e)}
                  />
                </div>
              </div>
            {:else}
              <RichBlock
                bind:this={blockRefs[block.id]}
                html={block.html}
                revision={domRevision}
                disabled={isTrash}
                placeholder={blockPlaceholder(idx, block.type)}
                className={blockClassName(block.type)}
                allowMarkdownShortcuts={idx > 0}
                allowSlashMenu={!isTrash}
                onFocus={() => {
                  selectedRange = null;
                  activeBlockIdx = idx;
                }}
                onChange={(h) => handleTextChange(idx, h)}
                onEnter={(b, a) => handleBlockEnter(idx, b, a)}
                onBackspaceAtStart={() => handleBackspaceAtStart(idx)}
                onNavigate={(d) => handleNavigate(idx, d)}
                onTransform={(k, r) => handleTransform(idx, k, r)}
                onTransformCodeBlock={(lang) => insertCodeBlockAt(idx, lang, '', true)}
                onPasteImage={(f) => void insertImageFile(f)}
                onPasteMultiline={(b, a, lines) => handlePasteMultiline(idx, b, a, lines)}
                onSlashChange={(p) => handleSlashChange(idx, p)}
                onSlashKeyDown={(e) => handleSlashKeyDown(idx, e)}
              />
            {/if}
            </div>
          {/each}
        </div>

        <!-- Auto-detected URLs bar -->
        {#if meta && meta.urls.length > 0}
          <div class="mt-7 pt-4 border-t" style="border-color: var(--m-border);">
            <div class="text-xs mb-2" style="color: var(--m-muted);">识别到的链接</div>
            <div class="flex flex-wrap gap-2">
              {#each meta.urls as url (url)}
                <a
                  href={url}
                  target="_blank"
                  rel="noopener noreferrer"
                  class="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-lg border text-xs transition-opacity hover:opacity-80 max-w-full"
                  style="background: var(--m-hover); border-color: var(--m-border); color: var(--m-accent);"
                >
                  <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" class="shrink-0">
                    <path d="M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71" />
                    <path d="M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71" />
                  </svg>
                  <span class="truncate">{url.replace(/^https?:\/\//, '')}</span>
                </a>
              {/each}
            </div>
          </div>
        {/if}

        <!-- Clickable bottom whitespace to continue writing (Apple Notes ergonomics) -->
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div
          class="min-h-[110px] cursor-text"
          onclick={focusEndOrAppendParagraph}
        ></div>
      </div>

      <datalist id="onememo-code-langs">
        <option value="plaintext"></option>
        <option value="typescript"></option>
        <option value="javascript"></option>
        <option value="python"></option>
        <option value="rust"></option>
        <option value="go"></option>
        <option value="java"></option>
        <option value="sql"></option>
        <option value="bash"></option>
        <option value="json"></option>
        <option value="html"></option>
        <option value="css"></option>
        <option value="markdown"></option>
        <option value="yaml"></option>
      </datalist>
    {/if}
  </div>

  <!-- Mobile Bottom Quick-Format Accessory Bar (Tracks Soft Keyboard & Safe Area) -->
  {#if note && !isTrash}
    <div
      class="min-[560px]:hidden shrink-0 border-t px-2 py-1.5 flex items-center justify-around gap-1 text-xs"
      style="background: var(--m-sidebar); border-color: var(--m-border); margin-bottom: var(--kb-offset);"
    >
      <button
        type="button"
        class="touch-btn px-2.5 rounded-lg font-semibold flex items-center justify-center"
        style="background: {showFormatBar ? 'var(--m-accent-soft)' : 'transparent'}; color: {showFormatBar ? 'var(--m-accent)' : 'var(--m-fg)'};"
        aria-label="排版格式"
        onmousedown={(e) => e.preventDefault()}
        onclick={() => (showFormatBar = !showFormatBar)}
      >
        Aa
      </button>

      <button
        type="button"
        class="touch-btn rounded-lg flex items-center justify-center"
        style="background: {activeTextBlock?.type === 'todo' ? 'var(--m-accent-soft)' : 'transparent'}; color: {activeTextBlock?.type === 'todo' ? 'var(--m-accent)' : 'var(--m-fg)'};"
        aria-label="待办清单"
        onmousedown={(e) => e.preventDefault()}
        onclick={() => setActiveBlockType('todo')}
      >
        <svg aria-hidden="true" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9">
          <circle cx="12" cy="12" r="9" />
          <path d="M8.5 12.5l2.2 2.2 4.8-5.2" />
        </svg>
      </button>

      <button
        type="button"
        class="touch-btn rounded-lg font-bold flex items-center justify-center"
        style="color: var(--m-fg);"
        aria-label="加粗"
        onmousedown={(e) => e.preventDefault()}
        onclick={() => applyInlineStyle('bold')}
      >
        B
      </button>

      <button
        type="button"
        class="touch-btn rounded-lg flex items-center justify-center"
        style="color: var(--m-fg);"
        aria-label="插入表格"
        onmousedown={(e) => e.preventDefault()}
        onclick={() => insertTable(3, 3)}
      >
        <svg aria-hidden="true" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9">
          <rect x="3" y="4" width="18" height="16" rx="2" />
          <line x1="3" y1="10" x2="21" y2="10" />
          <line x1="3" y1="15" x2="21" y2="15" />
          <line x1="9" y1="4" x2="9" y2="20" />
          <line x1="15" y1="4" x2="15" y2="20" />
        </svg>
      </button>

      <button
        type="button"
        class="touch-btn rounded-lg flex items-center justify-center"
        style="color: var(--m-fg);"
        aria-label="插入图片"
        onclick={() => fileInputEl?.click()}
      >
        <svg aria-hidden="true" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9">
          <rect x="3" y="3" width="18" height="18" rx="2" />
          <circle cx="8.5" cy="8.5" r="1.5" />
          <polyline points="21 15 16 10 5 21" />
        </svg>
      </button>

      <button
        type="button"
        disabled={!canUndo}
        class="touch-btn rounded-lg flex items-center justify-center disabled:opacity-35"
        style="color: var(--m-muted);"
        aria-label="撤销"
        onmousedown={(e) => e.preventDefault()}
        onclick={undo}
      >
        <svg aria-hidden="true" width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9">
          <polyline points="9 14 4 9 9 4" />
          <path d="M20 20v-7a4 4 0 0 0-4-4H4" />
        </svg>
      </button>
    </div>
  {/if}

  <!-- Slash Command Popover (Caret-anchored) -->
  <SlashMenu
    open={slashOpen && Boolean(note) && !isTrash}
    mode={slashMode}
    query={slashQuery}
    items={slashItems}
    activeIndex={slashActiveIndex}
    parsedTableDims={slashParsedDims}
    tableRows={slashTableRows}
    tableCols={slashTableCols}
    anchorPos={slashAnchor}
    onHoverIndex={(i) => (slashActiveIndex = i)}
    onSelectCommand={handleSelectSlashCommand}
    onHoverTableSize={(r, c) => {
      slashTableRows = r;
      slashTableCols = c;
    }}
    onSelectTableSize={confirmSlashTable}
    onBackToList={() => (slashMode = 'list')}
    onClose={closeSlashMenu}
  />

  <!-- Native Image Lightbox <dialog> (Modern Web Guidance) -->
  <dialog
    bind:this={lightboxDialogEl}
    closedby="any"
    aria-label="图片放大预览"
    class="m-auto rounded-2xl shadow-2xl"
    onpointerdown={(e) => {
      if (!('closedBy' in HTMLDialogElement.prototype) && lightboxDialogEl) {
        const r = lightboxDialogEl.getBoundingClientRect();
        lightboxPressedOutside =
          e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom;
      }
    }}
    onpointerup={(e) => {
      if (!('closedBy' in HTMLDialogElement.prototype) && lightboxDialogEl && lightboxPressedOutside) {
        const r = lightboxDialogEl.getBoundingClientRect();
        const out = e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom;
        if (out) lightboxDialogEl.close();
      }
      lightboxPressedOutside = false;
    }}
  >
    <div class="rounded-2xl border overflow-hidden" style="background: var(--m-card); border-color: var(--m-border);">
      <div class="px-4 py-2.5 border-b flex items-center justify-between text-xs" style="border-color: var(--m-border);">
        <span class="truncate font-medium">{lightboxAlt}</span>
        <form method="dialog">
          <button type="submit" class="px-2 py-0.5 rounded" style="background: var(--m-hover); color: var(--m-muted);">
            关闭
          </button>
        </form>
      </div>
      {#if lightboxSrc}
        <img src={lightboxSrc} alt={lightboxAlt} class="block max-w-[88vw] max-h-[75vh] object-contain" />
      {/if}
    </div>
  </dialog>
</section>
