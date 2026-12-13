<script lang="ts">
  import { memoApi } from '../api';
  import {
    consumeSlashTokenInBlock,
    detectMarkdownShortcut,
    detectSlashTrigger,
    ensureCodeBoundaryAnchors,
    escapeCodeCaretIfClickedOutside,
    extractAfterHtml,
    extractBeforeHtml,
    extractSelectedFormatted,
    findDocBlockEl,
    getDocBlockIdx,
    getRangeDocSpan,
    isCaretAtBlockEnd,
    isCaretAtBlockStart,
    prepareBackspacePastCodeAnchor,
    setCaretInBlock,
    splitBlockHtmlAtRange,
    syncEmptyCodeTags,
    tryConvertBacktickInlineCode,
    tryEscapeCodeBoundaryOnArrow,
    tryRemoveEmptyCodeOnBackspace,
  } from '../editor/docSelection';
  import { isImeConfirmEvent } from '../editor/ime';
  import { deleteStoredAttachment, processAndStoreImage, resolveImageSrc } from '../editor/image';
  import {
    blocksToMarkdown,
    blocksToRichHtml,
    escapeHtml,
    extractNoteMeta,
    inlineMarkdownToHtml,
    markdownToBlocks,
    nextBlockId,
    sanitizeInlineHtml,
    stripHtmlToText,
  } from '../editor/markdown';
  import {
    clampTableDims,
    loadSlashUsage,
    matchSlashCommands,
    recordSlashUsage,
    type SlashCommandItem,
    type SlashTriggerPayload,
    type SlashUsageMap,
  } from '../editor/slashCommands';
  import { highlightCode } from '../editor/syntax';
  import { downloadNoteAsMarkdown, downloadNoteAsText } from '../export';
  import { MOD_LABEL } from '../platform';
  import type {
    CodeBlock,
    DividerBlock,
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
    isTrashView?: boolean;
    hasSearchQuery?: boolean;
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
    isTrashView = false,
    hasSearchQuery = false,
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
  let docMountKey = $state(0);
  let activeBlockIdx = $state(0);
  let selectedRange = $state<{ start: number; end: number } | null>(null);
  let copiedCodeBlockId = $state<string | null>(null);
  let showFormatBar = $state(false);
  let mobileTablePickerOpen = $state(false);
  let inlineFormatState = $state({
    bold: false,
    italic: false,
    underline: false,
    strikeThrough: false,
    code: false,
  });
  let dragOver = $state(false);
  let editorSectionEl = $state<HTMLElement | null>(null);
  let scrollerEl = $state<HTMLDivElement | null>(null);
  let blocksRootEl = $state<HTMLDivElement | null>(null);
  let fileInputEl = $state<HTMLInputElement | null>(null);

  // Unified contenteditable document tracking (non-reactive DOM caches)
  let docComposing = false;
  let docCompEndAt: number | null = null;
  let docBlockEls: Record<string, HTMLElement | undefined> = {};
  let docBlockSyncedHtml: Record<string, string> = {};
  let docSlashSpan: { blockId: string; endOffset: number; length: number } | null = null;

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

  // Editor right-click context menu (copy image; desktop text selection uses native OS menu)
  type EditorContextPayload = {
    kind: 'image';
    src: string;
    imgEl: HTMLImageElement | null;
    inLightbox: boolean;
  };
  let editorContext = $state<EditorContextPayload | null>(null);
  let editorContextPopoverEl = $state<HTMLDivElement | null>(null);
  let lightboxContextMenuEl = $state<HTMLDivElement | null>(null);
  let editorContextLeft = $state(16);
  let editorContextTop = $state(16);

  // Body heading collapse state (H1/H2/H3 with idx > 0; parent heading folds child subheadings)
  const FOLDED_HEADINGS_STORAGE_KEY = 'onememo_folded_headings_v1';
  let collapsedHeadingIds = $state<Set<string>>(new Set());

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

  // Desktop floating scroll-to-top / scroll-to-bottom controls
  const SCROLL_EDGE_THRESHOLD = 12;
  let canScrollTop = $state(false);
  let canScrollBottom = $state(false);
  let scrollTopBtnEl = $state<HTMLButtonElement | null>(null);
  let scrollBottomBtnEl = $state<HTMLButtonElement | null>(null);
  let scrollAnimRaf: number | null = null;

  // Image resolution cache map & Lightbox <dialog>
  let resolvedImages = $state<Record<string, string>>({});
  let failedImages = $state<Record<string, boolean>>({});
  const hydratingImages = new Set<string>();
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
  let slashUsage = $state<SlashUsageMap>(loadSlashUsage());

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
    return Boolean(
      blk &&
        blk.type !== 'table' &&
        blk.type !== 'image' &&
        blk.type !== 'code' &&
        blk.type !== 'divider'
    );
  }

  function headingLevel(blk: EditorBlock | undefined): 0 | 1 | 2 | 3 {
    if (!blk) return 0;
    if (blk.type === 'h1') return 1;
    if (blk.type === 'h2') return 2;
    if (blk.type === 'h3') return 3;
    return 0;
  }

  function getHeadingSectionEnd(list: EditorBlock[], headingIdx: number): number {
    const level = headingLevel(list[headingIdx]);
    if (headingIdx <= 0 || level === 0) return headingIdx;
    let j = headingIdx + 1;
    while (j < list.length) {
      const nextLvl = headingLevel(list[j]);
      if (nextLvl > 0 && nextLvl <= level) break;
      j += 1;
    }
    return j - 1;
  }

  function getFoldedChildCount(idx: number): number {
    return Math.max(0, getHeadingSectionEnd(blocks, idx) - idx);
  }

  function readFoldedHeadingStore(): Record<string, number[]> {
    try {
      const raw = localStorage.getItem(FOLDED_HEADINGS_STORAGE_KEY);
      if (!raw) return {};
      const parsed = JSON.parse(raw) as Record<string, unknown>;
      const out: Record<string, number[]> = {};
      for (const [k, v] of Object.entries(parsed)) {
        if (Array.isArray(v)) {
          const clean = v.filter((n): n is number => typeof n === 'number' && Number.isInteger(n) && n > 0);
          if (clean.length > 0) out[k] = clean;
        }
      }
      return out;
    } catch {
      return {};
    }
  }

  function loadFoldedHeadingIdsForNote(noteId: string, list: EditorBlock[]): Set<string> {
    if (!noteId || noteId.startsWith('draft_')) return new Set();
    const store = readFoldedHeadingStore();
    const indices = store[noteId] ?? [];
    const next = new Set<string>();
    for (const idx of indices) {
      const blk = list[idx];
      if (idx > 0 && headingLevel(blk) > 0) {
        next.add(blk.id);
      }
    }
    return next;
  }

  function persistFoldedHeadings(noteId: string | null, list: EditorBlock[], collapsed: Set<string>): void {
    if (!noteId || noteId.startsWith('draft_')) return;
    try {
      const store = readFoldedHeadingStore();
      const indices: number[] = [];
      for (let i = 1; i < list.length; i += 1) {
        if (headingLevel(list[i]) > 0 && collapsed.has(list[i].id)) {
          indices.push(i);
        }
      }
      if (indices.length > 0) {
        store[noteId] = indices;
      } else {
        delete store[noteId];
      }
      const keys = Object.keys(store);
      if (keys.length > 200) {
        for (const k of keys.slice(0, keys.length - 200)) {
          delete store[k];
        }
      }
      localStorage.setItem(FOLDED_HEADINGS_STORAGE_KEY, JSON.stringify(store));
    } catch {
      // ignore storage errors
    }
  }

  function pruneCollapsedHeadingIds(list: EditorBlock[]): void {
    if (collapsedHeadingIds.size === 0) return;
    let changed = false;
    const next = new Set<string>();
    for (let i = 1; i < list.length; i += 1) {
      if (headingLevel(list[i]) > 0 && collapsedHeadingIds.has(list[i].id)) {
        next.add(list[i].id);
      }
    }
    if (next.size !== collapsedHeadingIds.size) {
      changed = true;
    }
    if (changed) {
      collapsedHeadingIds = next;
      persistFoldedHeadings(loadedNoteId, list, next);
    }
  }

  function toggleHeadingCollapse(blockId: string): void {
    const next = new Set(collapsedHeadingIds);
    if (next.has(blockId)) {
      next.delete(blockId);
    } else {
      next.add(blockId);
    }
    collapsedHeadingIds = next;
    persistFoldedHeadings(loadedNoteId, blocks, next);
    requestAnimationFrame(updateEditorScrollState);
  }

  function expandHeadingById(blockId: string): void {
    if (!collapsedHeadingIds.has(blockId)) return;
    const next = new Set(collapsedHeadingIds);
    next.delete(blockId);
    collapsedHeadingIds = next;
    persistFoldedHeadings(loadedNoteId, blocks, next);
    requestAnimationFrame(updateEditorScrollState);
  }

  function expandHeadingsCoveringIndex(targetIdx: number): boolean {
    if (collapsedHeadingIds.size === 0 || targetIdx <= 0) return false;
    const toExpand: string[] = [];
    for (let i = 1; i < targetIdx; i += 1) {
      const blk = blocks[i];
      if (headingLevel(blk) > 0 && collapsedHeadingIds.has(blk.id)) {
        if (targetIdx <= getHeadingSectionEnd(blocks, i)) {
          toExpand.push(blk.id);
        }
      }
    }
    if (toExpand.length === 0) return false;
    const next = new Set(collapsedHeadingIds);
    for (const id of toExpand) next.delete(id);
    collapsedHeadingIds = next;
    persistFoldedHeadings(loadedNoteId, blocks, next);
    requestAnimationFrame(updateEditorScrollState);
    return true;
  }

  const hiddenBlockIndices = $derived.by((): Set<number> => {
    const hidden = new Set<number>();
    if (collapsedHeadingIds.size === 0) return hidden;
    let activeFoldLevel: number | null = null;
    for (let i = 0; i < blocks.length; i += 1) {
      const blk = blocks[i];
      const lvl = headingLevel(blk);
      if (activeFoldLevel !== null) {
        if (lvl > 0 && lvl <= activeFoldLevel) {
          activeFoldLevel = null;
        } else {
          hidden.add(i);
          continue;
        }
      }
      if (i > 0 && lvl > 0 && collapsedHeadingIds.has(blk.id)) {
        activeFoldLevel = lvl;
      }
    }
    return hidden;
  });

  export function adoptNoteId(oldId: string, newId: string): void {
    if (loadedNoteId === oldId) {
      loadedNoteId = newId;
      persistFoldedHeadings(newId, blocks, collapsedHeadingIds);
    }
  }

  function blockContentSignature(blk: EditorBlock): string {
    if (blk.type === 'divider') {
      return 'divider';
    }
    if (blk.type === 'code') {
      return `code:${blk.language}\u0000${blk.code}`;
    }
    if (blk.type === 'image') {
      return `image:${blk.src}\u0000${blk.alt}\u0000${blk.size}`;
    }
    if (blk.type === 'table') {
      return `table:${JSON.stringify(blk.rows)}`;
    }
    return `${blk.type}:${blk.checked ? '1' : '0'}\u0000${blk.html}`;
  }

  /**
   * 外部同步更新时按内容与位置复用已有 block.id，避免 {#each (block.id)} 整篇销毁重建导致的闪烁、图片重载与滚动跳动
   */
  function reconcileExternalBlocks(prev: EditorBlock[], next: EditorBlock[]): EditorBlock[] {
    if (prev.length === 0 || next.length === 0) return next;

    const result: Array<EditorBlock | null> = new Array(next.length).fill(null);
    const usedPrev = new Set<number>();

    // 1. 复完全相同的前缀块（保持对象引用不变）
    let prefix = 0;
    while (
      prefix < prev.length &&
      prefix < next.length &&
      blockContentSignature(prev[prefix]) === blockContentSignature(next[prefix])
    ) {
      result[prefix] = prev[prefix];
      usedPrev.add(prefix);
      prefix += 1;
    }

    // 2. 复用完全相同的后缀块（在中部插入/编辑时不动下方 DOM）
    let prevTail = prev.length - 1;
    let nextTail = next.length - 1;
    while (
      prevTail >= prefix &&
      nextTail >= prefix &&
      blockContentSignature(prev[prevTail]) === blockContentSignature(next[nextTail])
    ) {
      result[nextTail] = prev[prevTail];
      usedPrev.add(prevTail);
      prevTail -= 1;
      nextTail -= 1;
    }

    // 3. 中间差异区：优先按完整内容签名（或图片 src）复用，保证图片块与未改动块零重建
    const prevBySig = new Map<string, number[]>();
    const prevImagesBySrc = new Map<string, number[]>();
    for (let i = prefix; i <= prevTail; i += 1) {
      const sig = blockContentSignature(prev[i]);
      const bucket = prevBySig.get(sig);
      if (bucket) bucket.push(i);
      else prevBySig.set(sig, [i]);

      const blk = prev[i];
      if (blk.type === 'image') {
        const imgBucket = prevImagesBySrc.get(blk.src);
        if (imgBucket) imgBucket.push(i);
        else prevImagesBySrc.set(blk.src, [i]);
      }
    }

    for (let j = prefix; j <= nextTail; j += 1) {
      const candidate = next[j];
      const sig = blockContentSignature(candidate);
      const exactIdx = prevBySig.get(sig)?.find((idx) => !usedPrev.has(idx));
      if (exactIdx !== undefined) {
        result[j] = prev[exactIdx];
        usedPrev.add(exactIdx);
        continue;
      }
      if (candidate.type === 'image') {
        const imgIdx = prevImagesBySrc.get(candidate.src)?.find((idx) => !usedPrev.has(idx));
        if (imgIdx !== undefined) {
          result[j] = { ...candidate, id: prev[imgIdx].id };
          usedPrev.add(imgIdx);
        }
      }
    }

    // 4. 其余被原地编辑的块：若同位置（或剩余池中）类型一致，复用原 block.id 实现原地无感更新
    const remainingByType = new Map<string, number[]>();
    for (let i = prefix; i <= prevTail; i += 1) {
      if (usedPrev.has(i)) continue;
      const t = prev[i].type;
      const bucket = remainingByType.get(t);
      if (bucket) bucket.push(i);
      else remainingByType.set(t, [i]);
    }

    for (let j = prefix; j <= nextTail; j += 1) {
      if (result[j]) continue;
      const candidate = next[j];
      const samePosIdx = j <= prevTail && !usedPrev.has(j) && prev[j].type === candidate.type ? j : undefined;
      const reuseIdx =
        samePosIdx ?? remainingByType.get(candidate.type)?.find((idx) => !usedPrev.has(idx));
      if (reuseIdx !== undefined) {
        result[j] = { ...candidate, id: prev[reuseIdx].id };
        usedPrev.add(reuseIdx);
      } else {
        result[j] = candidate;
      }
    }

    return result.map((b, idx) => b ?? next[idx]);
  }

  export function syncExternalContent(noteId: string, content: string): void {
    if (loadedNoteId !== noteId) return;
    const parsedBlocks = markdownToBlocks(content);
    const nextMd = blocksToMarkdown(parsedBlocks);
    if (nextMd === currentMarkdown) {
      retryUnresolvedImages();
      return;
    }

    const reconciled = reconcileExternalBlocks(blocks, parsedBlocks);
    blocks = reconciled;
    currentMarkdown = nextMd;
    domRevision += 1;
    pruneCollapsedHeadingIds(reconciled);
    if (selectedRange && selectedRange.end >= reconciled.length) {
      selectedRange = null;
    }
    hydrateImages(reconciled, true);
  }

  export function retryUnresolvedImages(): void {
    if (blocks.length === 0) return;
    const hasPending = blocks.some(
      (b) => b.type === 'image' && b.src.startsWith('attachment://') && !resolvedImages[b.src]
    );
    if (hasPending) {
      hydrateImages(blocks, true);
    }
  }

  export function focusTitle(): void {
    if (!note || isTrash) return;
    selectedRange = null;
    focusBlock(0, 'end');
  }

  export function dismissOverlays(): boolean {
    if (editorContext) {
      closeEditorContextMenu();
      return true;
    }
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
    if (mobileTablePickerOpen) {
      mobileTablePickerOpen = false;
      return true;
    }
    if (showFormatBar && typeof window !== 'undefined' && window.innerWidth < 560) {
      showFormatBar = false;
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
      const wrap = el?.closest<HTMLElement>('[data-block-idx]');
      const matchIdx = wrap ? Number(wrap.dataset.blockIdx) : -1;
      if (Number.isInteger(matchIdx) && hiddenBlockIndices.has(matchIdx)) {
        expandHeadingsCoveringIndex(matchIdx);
        requestAnimationFrame(() => {
          el?.scrollIntoView({ block: 'center', behavior: 'smooth' });
        });
      } else {
        el?.scrollIntoView({ block: 'center', behavior: 'smooth' });
      }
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

  const slashMatch = $derived(matchSlashCommands(slashQuery, slashUsage));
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
      collapsedHeadingIds = new Set();
      closeFind();
      closeEditorContextMenu();
      closeMoreMenu();
      closeFolderMenu();
      closeSlashMenu();
      closeToolbarTablePicker();
      mobileTablePickerOpen = false;
      return;
    }
    if (note.id !== loadedNoteId) {
      loadedNoteId = note.id;
      const parsed = markdownToBlocks(note.content);
      blocks = parsed;
      currentMarkdown = blocksToMarkdown(parsed);
      collapsedHeadingIds = loadFoldedHeadingIdsForNote(note.id, parsed);
      undoStack = [];
      redoStack = [];
      lastHistoryPushAt = 0;
      domRevision += 1;
      activeBlockIdx = 0;
      selectedRange = null;
      docSlashSpan = null;
      failedImages = {};
      closeFind();
      closeEditorContextMenu();
      closeMoreMenu();
      closeFolderMenu();
      closeSlashMenu();
      closeToolbarTablePicker();
      mobileTablePickerOpen = false;
      hydrateImages(parsed);
    }
  });

  function cancelSmoothScroll(): void {
    if (scrollAnimRaf !== null) {
      cancelAnimationFrame(scrollAnimRaf);
      scrollAnimRaf = null;
    }
  }

  function updateEditorScrollState(): void {
    if (!scrollerEl || !note) {
      canScrollTop = false;
      canScrollBottom = false;
      return;
    }
    const maxScroll = scrollerEl.scrollHeight - scrollerEl.clientHeight;
    if (maxScroll <= SCROLL_EDGE_THRESHOLD) {
      if (document.activeElement === scrollTopBtnEl || document.activeElement === scrollBottomBtnEl) {
        editorSectionEl?.focus({ preventScroll: true });
      }
      canScrollTop = false;
      canScrollBottom = false;
      return;
    }

    const nextTop = scrollerEl.scrollTop > SCROLL_EDGE_THRESHOLD;
    const nextBottom = scrollerEl.scrollTop < maxScroll - SCROLL_EDGE_THRESHOLD;

    if (!nextTop && document.activeElement === scrollTopBtnEl) {
      editorSectionEl?.focus({ preventScroll: true });
    }
    if (!nextBottom && document.activeElement === scrollBottomBtnEl) {
      editorSectionEl?.focus({ preventScroll: true });
    }

    canScrollTop = nextTop;
    canScrollBottom = nextBottom;
  }

  function smoothScrollEditorTo(target: 'top' | 'bottom'): void {
    if (!scrollerEl) return;
    cancelSmoothScroll();

    const el = scrollerEl;
    const startTop = el.scrollTop;
    const initialMax = Math.max(0, el.scrollHeight - el.clientHeight);
    const initialDest = target === 'top' ? 0 : initialMax;
    const distance = Math.abs(initialDest - startTop);

    if (distance < 1) {
      updateEditorScrollState();
      return;
    }

    if (window.matchMedia?.('(prefers-reduced-motion: reduce)').matches) {
      el.scrollTop = initialDest;
      updateEditorScrollState();
      return;
    }

    const duration = Math.min(520, Math.max(280, Math.round(240 + distance * 0.12)));
    const startTime = performance.now();

    const step = (now: number) => {
      if (scrollerEl !== el) {
        scrollAnimRaf = null;
        return;
      }
      const elapsed = now - startTime;
      const progress = Math.min(1, elapsed / duration);
      const eased = 1 - Math.pow(1 - progress, 3);
      const liveDest = target === 'top' ? 0 : Math.max(0, el.scrollHeight - el.clientHeight);
      el.scrollTop = startTop + (liveDest - startTop) * eased;
      updateEditorScrollState();

      if (progress < 1) {
        scrollAnimRaf = requestAnimationFrame(step);
      } else {
        el.scrollTop = liveDest;
        scrollAnimRaf = null;
        updateEditorScrollState();
      }
    };

    scrollAnimRaf = requestAnimationFrame(step);
  }

  $effect(() => {
    const el = scrollerEl;
    const root = blocksRootEl;
    void loadedNoteId;
    void blocks;
    void resolvedImages;

    if (!el || !note) {
      cancelSmoothScroll();
      canScrollTop = false;
      canScrollBottom = false;
      return;
    }

    const raf = requestAnimationFrame(updateEditorScrollState);
    const ro =
      typeof ResizeObserver !== 'undefined'
        ? new ResizeObserver(() => {
            updateEditorScrollState();
          })
        : null;
    ro?.observe(el);
    if (root) ro?.observe(root);

    return () => {
      cancelAnimationFrame(raf);
      ro?.disconnect();
    };
  });

  $effect(() => {
    const el = scrollerEl;
    if (!el) return;
    const stopAnim = () => cancelSmoothScroll();
    el.addEventListener('wheel', stopAnim, { passive: true });
    el.addEventListener('touchstart', stopAnim, { passive: true });
    return () => {
      cancelSmoothScroll();
      el.removeEventListener('wheel', stopAnim);
      el.removeEventListener('touchstart', stopAnim);
    };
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

  $effect(() => {
    if (!editorContext) return;
    const onDocPointerDown = (e: PointerEvent) => {
      const target = e.target as Node;
      if (
        !editorContextPopoverEl?.contains(target) &&
        !lightboxContextMenuEl?.contains(target)
      ) {
        closeEditorContextMenu();
      }
    };
    const onWinKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        closeEditorContextMenu();
      }
    };
    document.addEventListener('pointerdown', onDocPointerDown);
    window.addEventListener('keydown', onWinKeyDown);
    return () => {
      document.removeEventListener('pointerdown', onDocPointerDown);
      window.removeEventListener('keydown', onWinKeyDown);
    };
  });

  function closeEditorContextMenu(): void {
    editorContext = null;
    if (editorContextPopoverEl && supportsPopover) {
      try {
        if (editorContextPopoverEl.matches(':popover-open')) {
          editorContextPopoverEl.hidePopover();
        }
      } catch {
        // Ignore if already closed
      }
    }
  }

  function openEditorContextMenu(payload: EditorContextPayload, e: MouseEvent): void {
    closeSlashMenu();
    closeToolbarTablePicker();
    closeFolderMenu();
    closeMoreMenu();

    const menuWidth = 140;
    const menuHeight = 52;
    const margin = 8;

    let left = e.clientX;
    if (left + menuWidth > window.innerWidth - margin) {
      left = Math.max(margin, window.innerWidth - menuWidth - margin);
    }
    left = Math.max(margin, left);

    let top = e.clientY;
    if (top + menuHeight > window.innerHeight - margin) {
      top = Math.max(margin, window.innerHeight - menuHeight - margin);
    }
    top = Math.max(margin, top);

    editorContextLeft = Math.round(left);
    editorContextTop = Math.round(top);
    editorContext = payload;

    if (editorContextPopoverEl && supportsPopover) {
      try {
        if (payload.kind === 'image' && payload.inLightbox) {
          // 模态灯箱内直接渲染在 <dialog> 内部，避免 Top Layer 外元素被 modal dialog 置为 inert
          if (editorContextPopoverEl.matches(':popover-open')) {
            editorContextPopoverEl.hidePopover();
          }
        } else if (!editorContextPopoverEl.matches(':popover-open')) {
          editorContextPopoverEl.showPopover();
        }
      } catch {
        // Ignore popover state errors
      }
    }
  }

  function handleEditorContextMenu(e: MouseEvent): void {
    const target = e.target as HTMLElement | null;
    if (!target) return;

    // 1. 右键图片（正文图片或放大预览灯箱内的图片）保留自定义「复制图片」菜单
    const imgEl =
      target instanceof HTMLImageElement ? target : target.closest<HTMLImageElement>('img');
    if (imgEl && (imgEl.currentSrc || imgEl.src)) {
      e.preventDefault();
      e.stopPropagation();
      const inLightbox = Boolean(lightboxDialogEl?.contains(imgEl));
      openEditorContextMenu(
        { kind: 'image', src: imgEl.currentSrc || imgEl.src, imgEl, inLightbox },
        e
      );
      return;
    }

    // 2. 桌面端与移动端选中文字均交由系统原生右键菜单处理（复制/剪切/粘贴/查询等）；空白处由全局监听静默拦截
    if (editorContext) {
      closeEditorContextMenu();
    }
  }

  async function imageToPngBlob(src: string, existingImg: HTMLImageElement | null): Promise<Blob> {
    const img =
      existingImg && existingImg.complete && existingImg.naturalWidth > 0
        ? existingImg
        : await new Promise<HTMLImageElement>((resolve, reject) => {
            const el = new Image();
            el.crossOrigin = 'anonymous';
            el.onload = () => resolve(el);
            el.onerror = () => reject(new Error('load image failed'));
            el.src = src;
          });

    const canvas = document.createElement('canvas');
    canvas.width = img.naturalWidth || img.width;
    canvas.height = img.naturalHeight || img.height;
    const ctx = canvas.getContext('2d');
    if (!ctx) throw new Error('canvas context unavailable');
    ctx.drawImage(img, 0, 0);

    return new Promise<Blob>((resolve, reject) => {
      canvas.toBlob((blob) => {
        if (blob) resolve(blob);
        else reject(new Error('canvas toBlob failed'));
      }, 'image/png');
    });
  }

  function blobToBase64(blob: Blob): Promise<string> {
    return new Promise<string>((resolve, reject) => {
      const reader = new FileReader();
      reader.onload = () => {
        const res = typeof reader.result === 'string' ? reader.result : '';
        const comma = res.indexOf(',');
        if (comma >= 0) resolve(res.slice(comma + 1));
        else reject(new Error('invalid data url'));
      };
      reader.onerror = () => reject(reader.error ?? new Error('read blob failed'));
      reader.readAsDataURL(blob);
    });
  }

  function isDesktopTauriRuntime(): boolean {
    return (
      typeof window !== 'undefined' &&
      '__TAURI_INTERNALS__' in window &&
      !/android|iphone|ipad|ipod/i.test(navigator.userAgent)
    );
  }

  async function copyImageToClipboard(
    src: string,
    existingImg: HTMLImageElement | null
  ): Promise<void> {
    // 桌面端 Tauri 优先走系统原生剪贴板命令，绕过 WKWebView / WebView2 瞬态激活与自定义协议限制
    if (isDesktopTauriRuntime()) {
      try {
        const pngBlob = await imageToPngBlob(src, existingImg);
        const pngBase64 = await blobToBase64(pngBlob);
        await memoApi.copyImageToClipboard(pngBase64);
        onNotify('已复制图片');
        return;
      } catch {
        // 原生写入失败时降级到 Web Clipboard API
      }
    }

    try {
      if (!navigator.clipboard?.write || typeof ClipboardItem === 'undefined') {
        throw new Error('clipboard image write unsupported');
      }
      // 同步将 Promise 传入 ClipboardItem，避免 Safari / WKWebView 异步等待后丢失用户手势激活
      const pngBlobPromise = imageToPngBlob(src, existingImg);
      await navigator.clipboard.write([new ClipboardItem({ 'image/png': pngBlobPromise })]);
      onNotify('已复制图片');
    } catch {
      onNotify('复制图片失败，请重试');
    }
  }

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

  async function writeClipboardFormatted(markdown: string, html: string): Promise<boolean> {
    try {
      if (navigator.clipboard?.write && typeof ClipboardItem !== 'undefined') {
        const item = new ClipboardItem({
          'text/plain': new Blob([markdown], { type: 'text/plain' }),
          'text/html': new Blob([html], { type: 'text/html' }),
        });
        await navigator.clipboard.write([item]);
        return true;
      }
    } catch {
      // Fallback for restricted WebView clipboard permissions
    }
    try {
      let handled = false;
      const onCopy = (ev: ClipboardEvent) => {
        if (!ev.clipboardData) return;
        ev.preventDefault();
        ev.clipboardData.setData('text/plain', markdown);
        ev.clipboardData.setData('text/html', html);
        handled = true;
      };
      document.addEventListener('copy', onCopy, { once: true });
      const ta = document.createElement('textarea');
      ta.value = markdown;
      ta.setAttribute('readonly', '');
      ta.style.position = 'fixed';
      ta.style.opacity = '0';
      ta.style.pointerEvents = 'none';
      document.body.appendChild(ta);
      ta.select();
      const ok = document.execCommand('copy');
      ta.remove();
      document.removeEventListener('copy', onCopy);
      if (ok || handled) return true;
    } catch {
      // Fallback to plain text
    }
    return writeClipboardText(markdown);
  }

  // Multi-block & Full-note selection (Cmd/Ctrl+A & cross-block mouse drag) clipboard & dismiss handlers
  $effect(() => {
    if (!selectedRange) return;

    const clearSelectionState = (e: PointerEvent) => {
      if (e.button === 2) return;
      if (editorContextPopoverEl?.contains(e.target as Node)) return;
      selectedRange = null;
    };

    const handleCopy = (e: ClipboardEvent) => {
      if (!note || !selectedRange) return;
      e.preventDefault();
      const slice = getSelectedBlocksSlice();
      e.clipboardData?.setData('text/plain', blocksToMarkdown(slice));
      e.clipboardData?.setData(
        'text/html',
        blocksToRichHtml(slice, (src) => resolvedImages[src] || src)
      );
    };

    const handleCut = (e: ClipboardEvent) => {
      if (!note || !selectedRange) return;
      e.preventDefault();
      const slice = getSelectedBlocksSlice();
      e.clipboardData?.setData('text/plain', blocksToMarkdown(slice));
      e.clipboardData?.setData(
        'text/html',
        blocksToRichHtml(slice, (src) => resolvedImages[src] || src)
      );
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

  function hydrateImages(list: EditorBlock[], forceRetry = false): void {
    for (const blk of list) {
      if (blk.type !== 'image' || !blk.src.startsWith('attachment://')) continue;
      if (resolvedImages[blk.src] || hydratingImages.has(blk.src)) continue;
      if (!forceRetry && failedImages[blk.src]) continue;

      if (failedImages[blk.src]) {
        const nextFailed = { ...failedImages };
        delete nextFailed[blk.src];
        failedImages = nextFailed;
      }

      const targetSrc = blk.src;
      hydratingImages.add(targetSrc);
      void resolveImageSrc(targetSrc)
        .then((url) => {
          if (url) {
            resolvedImages = { ...resolvedImages, [targetSrc]: url };
            if (failedImages[targetSrc]) {
              const nextFailed = { ...failedImages };
              delete nextFailed[targetSrc];
              failedImages = nextFailed;
            }
          } else {
            failedImages = { ...failedImages, [targetSrc]: true };
          }
        })
        .catch(() => {
          failedImages = { ...failedImages, [targetSrc]: true };
        })
        .finally(() => {
          hydratingImages.delete(targetSrc);
        });
    }
  }

  const isTrash = $derived(Boolean(note?.deleted_at));
  const meta = $derived(note ? extractNoteMeta(note.content) : null);
  const canUndo = $derived(undoStack.length > 0 && !isTrash);
  const canRedo = $derived(redoStack.length > 0 && !isTrash);

  function dismissMobileKeyboard(): void {
    if (document.activeElement instanceof HTMLElement) {
      document.activeElement.blur();
    }
  }

  const activeTextBlock = $derived.by((): TextBlock | null => {
    const blk = blocks[activeBlockIdx];
    return isTextBlock(blk) ? blk : null;
  });

  const activeIsCodeBlock = $derived(blocks[activeBlockIdx]?.type === 'code');

  const currentFolder = $derived.by((): Folder | null => {
    if (!note?.folder_id) return null;
    return folders.find((f) => f.id === note.folder_id) ?? null;
  });

  const currentFolderLabel = $derived(currentFolder?.name ?? '未分类');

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
      const menuWidth = 192;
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
      const menuWidth = 200;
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
    selectedRange = null;
    if (blocksRootEl) {
      if (!isTrash) {
        blocksRootEl.focus({ preventScroll: true });
      }
      const sel = window.getSelection();
      if (sel) {
        const range = document.createRange();
        range.selectNodeContents(blocksRootEl);
        sel.removeAllRanges();
        sel.addRange(range);
        return;
      }
    }
    window.getSelection()?.removeAllRanges();
    selectedRange = { start: 0, end: blocks.length - 1 };
    editorSectionEl?.focus({ preventScroll: true });
  }

  function cleanupUnreferencedImages(removed: EditorBlock[], nextBlocks: EditorBlock[]): void {
    for (const blk of removed) {
      if (blk.type === 'image' && blk.src.startsWith('attachment://')) {
        const stillReferenced =
          nextBlocks.some((b) => b.type === 'image' && b.src === blk.src) ||
          undoStack.some((snap) => snap.includes(blk.src));
        if (!stillReferenced) {
          void deleteStoredAttachment(blk.src);
        }
      }
    }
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
    cleanupUnreferencedImages(removed, copy);

    const focusIdx =
      replacement.length > 0
        ? Math.min(start + replacement.length - 1, copy.length - 1)
        : Math.min(start, copy.length - 1);
    focusBlock(focusIdx, focusPos);
  }

  // ---------- Unified contenteditable="true" Document Engine ----------

  function isEventInIsolatedDocBlock(target: EventTarget | null): boolean {
    if (!blocksRootEl || !(target instanceof Node)) return false;
    let cur: Node | null = target;
    while (cur && cur !== blocksRootEl) {
      if (
        cur instanceof HTMLElement &&
        (cur.classList.contains('doc-isolated-block') ||
          cur.getAttribute('contenteditable') === 'false' ||
          cur instanceof HTMLInputElement ||
          cur instanceof HTMLTextAreaElement ||
          cur instanceof HTMLButtonElement)
      ) {
        return true;
      }
      cur = cur.parentNode;
    }
    return false;
  }

  function syncDocBlock(
    node: HTMLElement,
    params: { id: string; html: string; rev: number }
  ): { update: (next: { id: string; html: string; rev: number }) => void; destroy: () => void } {
    let currentId = params.id;
    let currentRev = params.rev;
    docBlockEls[currentId] = node;
    node.innerHTML = params.html;
    ensureCodeBoundaryAnchors(node);
    docBlockSyncedHtml[currentId] = params.html;

    return {
      update(next) {
        if (next.id !== currentId) {
          if (docBlockEls[currentId] === node) delete docBlockEls[currentId];
          delete docBlockSyncedHtml[currentId];
          currentId = next.id;
          docBlockEls[currentId] = node;
        }
        const revChanged = next.rev !== currentRev;
        currentRev = next.rev;
        const needsSync = revChanged || next.html !== docBlockSyncedHtml[currentId];
        if (needsSync) {
          if (sanitizeInlineHtml(node.innerHTML) !== next.html) {
            node.innerHTML = next.html;
          }
          ensureCodeBoundaryAnchors(node);
          docBlockSyncedHtml[currentId] = next.html;
        }
      },
      destroy() {
        if (docBlockEls[currentId] === node) {
          delete docBlockEls[currentId];
        }
        delete docBlockSyncedHtml[currentId];
      },
    };
  }

  function deleteCrossBlockRange(range: Range, replacementText = ''): boolean {
    if (!blocksRootEl || isTrash || blocks.length === 0) return false;
    const span = getRangeDocSpan(blocksRootEl, range, blocks.length);
    if (!span || span.startIdx === span.endIdx) return false;

    const startBlk = blocks[span.startIdx];
    const endBlk = blocks[span.endIdx];
    const removed = blocks.slice(span.startIdx, span.endIdx + 1);
    const copy = [...blocks];

    const beforeHtml =
      isTextBlock(startBlk) && span.startEl && span.startEl.contains(range.startContainer)
        ? extractBeforeHtml(span.startEl, range)
        : '';
    const afterHtml =
      isTextBlock(endBlk) && span.endEl && span.endEl.contains(range.endContainer)
        ? extractAfterHtml(span.endEl, range)
        : '';

    const insertedHtml = replacementText ? escapeHtml(replacementText) : '';
    const caretOffset = stripHtmlToText(beforeHtml).length + replacementText.length;

    const mergedBlock: TextBlock = isTextBlock(startBlk)
      ? { ...startBlk, html: beforeHtml + insertedHtml + afterHtml }
      : isTextBlock(endBlk)
        ? {
            ...endBlk,
            type: span.startIdx === 0 ? 'h1' : endBlk.type,
            html: insertedHtml + afterHtml,
          }
        : {
            id: nextBlockId(),
            type: span.startIdx === 0 ? 'h1' : 'p',
            html: insertedHtml,
          };

    copy.splice(span.startIdx, span.endIdx - span.startIdx + 1, mergedBlock);

    if (copy.length === 0) {
      copy.push({ id: nextBlockId(), type: 'h1', html: '' });
      copy.push({ id: nextBlockId(), type: 'p', html: '' });
    } else if (copy.length === 1 && copy[0].type === 'h1') {
      copy.push({ id: nextBlockId(), type: 'p', html: '' });
    }

    closeSlashMenu();
    commit(copy, true);
    cleanupUnreferencedImages(removed, copy);
    focusBlock(Math.min(span.startIdx, copy.length - 1), caretOffset);
    return true;
  }

  function splitCrossBlockOnEnter(range: Range): boolean {
    if (!blocksRootEl || isTrash || blocks.length === 0) return false;
    const span = getRangeDocSpan(blocksRootEl, range, blocks.length);
    if (!span || span.startIdx === span.endIdx) return false;

    const startBlk = blocks[span.startIdx];
    const endBlk = blocks[span.endIdx];
    const removed = blocks.slice(span.startIdx, span.endIdx + 1);
    const copy = [...blocks];

    const beforeHtml =
      isTextBlock(startBlk) && span.startEl && span.startEl.contains(range.startContainer)
        ? extractBeforeHtml(span.startEl, range)
        : '';
    const afterHtml =
      isTextBlock(endBlk) && span.endEl && span.endEl.contains(range.endContainer)
        ? extractAfterHtml(span.endEl, range)
        : '';

    const firstBlock: TextBlock = isTextBlock(startBlk)
      ? { ...startBlk, html: beforeHtml }
      : { id: nextBlockId(), type: span.startIdx === 0 ? 'h1' : 'p', html: beforeHtml };
    const nextType: TextBlockKind =
      firstBlock.type === 'todo'
        ? 'todo'
        : firstBlock.type === 'bullet'
          ? 'bullet'
          : firstBlock.type === 'numbered'
            ? 'numbered'
            : 'p';
    const secondBlock: TextBlock = {
      id: nextBlockId(),
      type: nextType,
      html: afterHtml,
      ...(nextType === 'todo' ? { checked: false } : {}),
    };

    copy.splice(span.startIdx, span.endIdx - span.startIdx + 1, firstBlock, secondBlock);
    closeSlashMenu();
    commit(copy, true);
    cleanupUnreferencedImages(removed, copy);
    focusBlock(span.startIdx + 1, 'start');
    return true;
  }

  function syncSingleBlockFromDom(idx: number, blockEl: HTMLElement): void {
    const blk = blocks[idx];
    if (!isTextBlock(blk)) return;
    const clean = sanitizeInlineHtml(blockEl.innerHTML);
    if (clean === '' && blockEl.innerHTML !== '' && !blockEl.querySelector('code[data-empty-tag="true"]')) {
      blockEl.innerHTML = '';
      setCaretInBlock(blocksRootEl, blockEl, 'start');
    }
    docBlockSyncedHtml[blk.id] = clean;
    handleTextChange(idx, clean);
  }

  function syncSpanBlocksFromDom(startIdx: number, endIdx: number): void {
    if (blocks.length === 0) return;
    const lo = Math.max(0, Math.min(startIdx, blocks.length - 1));
    const hi = Math.max(lo, Math.min(endIdx, blocks.length - 1));
    let changed = false;
    const copy = [...blocks];
    for (let i = lo; i <= hi; i += 1) {
      const blk = copy[i];
      if (!isTextBlock(blk)) continue;
      const el = docBlockEls[blk.id];
      if (!el) continue;
      const clean = sanitizeInlineHtml(el.innerHTML);
      docBlockSyncedHtml[blk.id] = clean;
      if (clean !== blk.html) {
        copy[i] = { ...blk, html: clean };
        changed = true;
      }
    }
    if (changed) {
      commit(copy, false);
    }
  }

  function recoverDocDomDrift(): void {
    if (!blocksRootEl) return;
    const nextBlocks: EditorBlock[] = [];
    for (const child of Array.from(blocksRootEl.children)) {
      if (!(child instanceof HTMLElement)) continue;
      const id = child.dataset.blockId;
      const existing = id ? blocks.find((b) => b.id === id) : undefined;
      if (existing && !isTextBlock(existing)) {
        nextBlocks.push(existing);
        continue;
      }
      const textHost = child.querySelector<HTMLElement>('[data-doc-block-id]') ?? child;
      const html = sanitizeInlineHtml(textHost.innerHTML);
      if (existing && isTextBlock(existing)) {
        nextBlocks.push({ ...existing, html });
      } else {
        nextBlocks.push({
          id: nextBlockId(),
          type: nextBlocks.length === 0 ? 'h1' : 'p',
          html,
        });
      }
    }

    if (nextBlocks.length === 0) {
      nextBlocks.push({ id: nextBlockId(), type: 'h1', html: '' });
      nextBlocks.push({ id: nextBlockId(), type: 'p', html: '' });
    }
    docMountKey += 1;
    commit(nextBlocks, true);
    focusBlock(Math.min(activeBlockIdx, nextBlocks.length - 1), 'end');
  }

  function handleDocCompositionStart(e: CompositionEvent): void {
    if (isEventInIsolatedDocBlock(e.target)) return;
    docComposing = true;
  }

  function handleDocCompositionEnd(e: CompositionEvent): void {
    if (isEventInIsolatedDocBlock(e.target)) return;
    docComposing = false;
    docCompEndAt = e.timeStamp;
    handleDocInput(e);
  }

  function handleDocBeforeInput(e: InputEvent): void {
    if (isTrash || !blocksRootEl || isEventInIsolatedDocBlock(e.target)) return;
    const type = e.inputType;

    if (type === 'historyUndo') {
      e.preventDefault();
      undo();
      return;
    }
    if (type === 'historyRedo') {
      e.preventDefault();
      redo();
      return;
    }

    if (docComposing || e.isComposing) return;

    const sel = window.getSelection();
    if (!sel || sel.rangeCount === 0) return;
    const range = sel.getRangeAt(0);
    const span = getRangeDocSpan(blocksRootEl, range, blocks.length);
    if (!span) return;

    const isCrossBlock = span.startIdx !== span.endIdx;

    if (type === 'insertParagraph' || type === 'insertLineBreak') {
      e.preventDefault();
      if (isCrossBlock) {
        splitCrossBlockOnEnter(range);
      } else if (span.startEl) {
        const [beforeHtml, afterHtml] = splitBlockHtmlAtRange(span.startEl, range);
        handleBlockEnter(span.startIdx, beforeHtml, afterHtml);
      }
      return;
    }

    if (
      isCrossBlock &&
      (type === 'deleteContentBackward' ||
        type === 'deleteContentForward' ||
        type === 'deleteByCut' ||
        type === 'deleteByDrag' ||
        type === 'deleteWordBackward' ||
        type === 'deleteWordForward' ||
        type === 'deleteSoftLineBackward' ||
        type === 'deleteHardLineBackward' ||
        type === 'deleteContent')
    ) {
      e.preventDefault();
      deleteCrossBlockRange(range);
      return;
    }

    if (isCrossBlock && (type === 'insertText' || type === 'insertReplacementText')) {
      e.preventDefault();
      deleteCrossBlockRange(range, e.data ?? '');
      return;
    }

    if (!isCrossBlock && range.collapsed && span.startEl) {
      if (type === 'deleteContentBackward') {
        if (tryRemoveEmptyCodeOnBackspace(span.startEl)) {
          e.preventDefault();
          syncSingleBlockFromDom(span.startIdx, span.startEl);
          return;
        }
        if (isCaretAtBlockStart(span.startEl)) {
          e.preventDefault();
          handleBackspaceAtStart(span.startIdx);
          return;
        }
        prepareBackspacePastCodeAnchor(span.startEl);
        return;
      }
      if (type === 'deleteContentForward' && isCaretAtBlockEnd(span.startEl)) {
        e.preventDefault();
        handleDeleteAtEnd(span.startIdx);
      }
    }
  }

  function handleDocInput(e: Event): void {
    if (isTrash || !blocksRootEl || isEventInIsolatedDocBlock(e.target)) return;
    if (docComposing) return;

    if (blocksRootEl.children.length !== blocks.length) {
      recoverDocDomDrift();
      return;
    }

    const sel = window.getSelection();
    const blockEl =
      findDocBlockEl(blocksRootEl, sel?.anchorNode ?? null) ??
      (blocks[activeBlockIdx] ? docBlockEls[blocks[activeBlockIdx].id] ?? null : null);

    if (!blockEl) {
      if (sel?.anchorNode && blocksRootEl.contains(sel.anchorNode)) {
        recoverDocDomDrift();
      }
      return;
    }

    const idx = getDocBlockIdx(blockEl);
    const blk = blocks[idx];
    if (idx < 0 || !isTextBlock(blk)) return;
    activeBlockIdx = idx;

    const convertedFence = syncEmptyCodeTags(blockEl, idx > 0);
    if (!convertedFence) {
      tryConvertBacktickInlineCode(blockEl);
    }

    const shortcut = detectMarkdownShortcut(blockEl, idx > 0);
    if (shortcut) {
      if (shortcut.divider) {
        closeSlashMenu();
        insertDividerAt(idx, true);
        return;
      }
      if (shortcut.codeLang !== undefined) {
        closeSlashMenu();
        insertCodeBlockAt(idx, shortcut.codeLang, '', true);
        return;
      }
      if (shortcut.kind) {
        closeSlashMenu();
        handleTransform(idx, shortcut.kind, shortcut.restHtml);
        return;
      }
    }

    syncSingleBlockFromDom(idx, blockEl);

    const slash = detectSlashTrigger(blockEl);
    if (slash) {
      docSlashSpan = { blockId: blk.id, endOffset: slash.endOffset, length: slash.length };
      handleSlashChange(idx, { query: slash.query, rect: slash.rect });
    } else {
      if (docSlashSpan?.blockId === blk.id) docSlashSpan = null;
      handleSlashChange(idx, null);
    }
  }

  function handleDocKeyDown(e: KeyboardEvent): void {
    if (isTrash || !blocksRootEl || isEventInIsolatedDocBlock(e.target)) return;

    const sel = window.getSelection();
    const range = sel && sel.rangeCount > 0 ? sel.getRangeAt(0) : null;
    const span = range ? getRangeDocSpan(blocksRootEl, range, blocks.length) : null;
    const curIdx = span ? span.startIdx : activeBlockIdx;

    if (slashOpen && slashBlockIdx === curIdx && !e.isComposing) {
      if (handleSlashKeyDown(curIdx, e)) {
        e.preventDefault();
        return;
      }
    }

    const mod = (e.metaKey || e.ctrlKey) && !e.altKey;
    const key = e.key.toLowerCase();
    if (mod) {
      if (key === 'b') {
        e.preventDefault();
        applyInlineStyle('bold');
        return;
      }
      if (key === 'i') {
        e.preventDefault();
        applyInlineStyle('italic');
        return;
      }
      if (key === 'u') {
        e.preventDefault();
        applyInlineStyle('underline');
        return;
      }
      if (key === 'e') {
        e.preventDefault();
        applyInlineStyle('code');
        return;
      }
      if (e.shiftKey && key === 'x') {
        e.preventDefault();
        applyInlineStyle('strikeThrough');
        return;
      }
    }

    if (!range || !span) return;
    const isCrossBlock = span.startIdx !== span.endIdx;

    if (e.key === 'Enter' && !e.shiftKey) {
      if (isImeConfirmEvent(e, docCompEndAt)) return;
      e.preventDefault();
      if (isCrossBlock) {
        splitCrossBlockOnEnter(range);
      } else if (span.startEl) {
        const [beforeHtml, afterHtml] = splitBlockHtmlAtRange(span.startEl, range);
        handleBlockEnter(span.startIdx, beforeHtml, afterHtml);
      }
      return;
    }

    if (e.key === 'Backspace' && !e.isComposing) {
      if (isCrossBlock) {
        e.preventDefault();
        deleteCrossBlockRange(range);
        return;
      }
      if (range.collapsed && span.startEl) {
        if (tryRemoveEmptyCodeOnBackspace(span.startEl)) {
          e.preventDefault();
          syncSingleBlockFromDom(span.startIdx, span.startEl);
          return;
        }
        if (isCaretAtBlockStart(span.startEl)) {
          e.preventDefault();
          handleBackspaceAtStart(span.startIdx);
          return;
        }
        prepareBackspacePastCodeAnchor(span.startEl);
      }
      return;
    }

    if (e.key === 'Delete' && !e.isComposing) {
      if (isCrossBlock) {
        e.preventDefault();
        deleteCrossBlockRange(range);
        return;
      }
      if (range.collapsed && span.startEl && isCaretAtBlockEnd(span.startEl)) {
        e.preventDefault();
        handleDeleteAtEnd(span.startIdx);
      }
      return;
    }

    // 在行内 <code> 标签边界按左右方向键或 End 键时平滑跳出到普通文本区域
    if (!isCrossBlock && range.collapsed && span.startEl && !e.shiftKey && !mod && !e.altKey) {
      if (e.key === 'ArrowRight' && tryEscapeCodeBoundaryOnArrow(span.startEl, 'right')) {
        e.preventDefault();
        return;
      }
      if (e.key === 'ArrowLeft' && tryEscapeCodeBoundaryOnArrow(span.startEl, 'left')) {
        e.preventDefault();
        return;
      }
      if (e.key === 'End' && span.startEl.querySelector('code')) {
        ensureCodeBoundaryAnchors(span.startEl);
        setCaretInBlock(blocksRootEl, span.startEl, 'end');
        e.preventDefault();
        return;
      }
    }

    // 上/下键跨过折叠区或进入相邻代码块（文本块之间由原生 contenteditable 自由移动与选区）
    if (e.key === 'ArrowUp' && !e.shiftKey && range.collapsed && span.startEl && isCaretAtBlockStart(span.startEl)) {
      let prevIdx = span.startIdx - 1;
      while (prevIdx >= 0 && hiddenBlockIndices.has(prevIdx)) prevIdx -= 1;
      if (prevIdx >= 0 && (blocks[prevIdx]?.type === 'code' || prevIdx !== span.startIdx - 1)) {
        e.preventDefault();
        focusBlock(prevIdx, 'end');
      }
      return;
    }
    if (e.key === 'ArrowDown' && !e.shiftKey && range.collapsed && span.startEl && isCaretAtBlockEnd(span.startEl)) {
      let nextIdx = span.startIdx + 1;
      while (nextIdx < blocks.length && hiddenBlockIndices.has(nextIdx)) nextIdx += 1;
      if (nextIdx < blocks.length && (blocks[nextIdx]?.type === 'code' || nextIdx !== span.startIdx + 1)) {
        e.preventDefault();
        focusBlock(nextIdx, 'start');
      }
    }
  }

  function handleDocCopy(e: ClipboardEvent): void {
    if (!blocksRootEl || isEventInIsolatedDocBlock(e.target)) return;
    const sel = window.getSelection();
    if (!sel || sel.rangeCount === 0 || sel.isCollapsed) return;
    const range = sel.getRangeAt(0);
    const span = getRangeDocSpan(blocksRootEl, range, blocks.length);
    if (!span) return;

    const { markdown, html } = extractSelectedFormatted(
      blocksRootEl,
      range,
      blocks,
      (src) => resolvedImages[src] || src
    );
    e.preventDefault();
    e.clipboardData?.setData('text/plain', markdown);
    e.clipboardData?.setData('text/html', html);
  }

  function handleDocCut(e: ClipboardEvent): void {
    if (!blocksRootEl || isEventInIsolatedDocBlock(e.target)) return;
    const sel = window.getSelection();
    if (!sel || sel.rangeCount === 0 || sel.isCollapsed) return;
    const range = sel.getRangeAt(0);
    const span = getRangeDocSpan(blocksRootEl, range, blocks.length);
    if (!span) return;

    const { markdown, html } = extractSelectedFormatted(
      blocksRootEl,
      range,
      blocks,
      (src) => resolvedImages[src] || src
    );
    e.preventDefault();
    e.clipboardData?.setData('text/plain', markdown);
    e.clipboardData?.setData('text/html', html);
    if (!isTrash) {
      if (span.startIdx !== span.endIdx) {
        deleteCrossBlockRange(range);
      } else if (span.startEl) {
        range.deleteContents();
        ensureCodeBoundaryAnchors(span.startEl);
        syncSingleBlockFromDom(span.startIdx, span.startEl);
      }
    }
  }

  function handleDocPaste(e: ClipboardEvent): void {
    if (isTrash || !blocksRootEl || isEventInIsolatedDocBlock(e.target)) return;
    const dt = e.clipboardData;
    if (!dt) return;

    const sel = window.getSelection();
    const range = sel && sel.rangeCount > 0 ? sel.getRangeAt(0) : null;
    const span = range ? getRangeDocSpan(blocksRootEl, range, blocks.length) : null;

    // 1. 优先支持剪贴板粘贴图片
    for (const item of Array.from(dt.items)) {
      if (item.type.startsWith('image/')) {
        const file = item.getAsFile();
        if (file) {
          e.preventDefault();
          if (range && span && span.startIdx !== span.endIdx) {
            deleteCrossBlockRange(range);
          }
          void insertImageFile(file);
          return;
        }
      }
    }

    const plain = dt.getData('text/plain');
    const lines = plain.replace(/\r\n/g, '\n').split('\n');

    // 2. 跨块选区粘贴
    if (range && span && span.startIdx !== span.endIdx) {
      e.preventDefault();
      if (lines.length <= 1) {
        deleteCrossBlockRange(range, plain);
        return;
      }
      const startBlk = blocks[span.startIdx];
      const endBlk = blocks[span.endIdx];
      const removed = blocks.slice(span.startIdx, span.endIdx + 1);
      const beforeHtml =
        isTextBlock(startBlk) && span.startEl && span.startEl.contains(range.startContainer)
          ? extractBeforeHtml(span.startEl, range)
          : '';
      const afterHtml =
        isTextBlock(endBlk) && span.endEl && span.endEl.contains(range.endContainer)
          ? extractAfterHtml(span.endEl, range)
          : '';

      const baseBlk: TextBlock = isTextBlock(startBlk)
        ? { ...startBlk, html: '' }
        : { id: nextBlockId(), type: span.startIdx === 0 ? 'h1' : 'p', html: '' };
      const copy = [...blocks];
      copy.splice(span.startIdx, span.endIdx - span.startIdx + 1, baseBlk);
      blocks = copy;
      cleanupUnreferencedImages(removed, copy);
      handlePasteMultiline(span.startIdx, beforeHtml, afterHtml, lines);
      return;
    }

    // 3. 单块粘贴
    if (range && span && span.startEl) {
      e.preventDefault();
      if (lines.length > 1) {
        const [beforeHtml, afterHtml] = splitBlockHtmlAtRange(span.startEl, range);
        handlePasteMultiline(span.startIdx, beforeHtml, afterHtml, lines);
        return;
      }
      // 空普通段落粘贴带块级 Markdown 前缀的单行内容（如 `## 标题`、`- [ ] 待办`、`---`）时保留块格式
      const curBlk = blocks[span.startIdx];
      if (
        curBlk &&
        isTextBlock(curBlk) &&
        curBlk.type === 'p' &&
        stripHtmlToText(curBlk.html).trim() === ''
      ) {
        const parsedSingle = markdownToBlocks(plain);
        if (parsedSingle.length === 1 && parsedSingle[0].type !== 'p') {
          const copy = [...blocks];
          copy.splice(span.startIdx, 1, parsedSingle[0]);
          if (parsedSingle[0].type === 'divider' && span.startIdx === copy.length - 1) {
            copy.push({ id: nextBlockId(), type: 'p', html: '' });
          }
          commit(copy, true);
          focusBlock(
            parsedSingle[0].type === 'divider'
              ? Math.min(span.startIdx + 1, copy.length - 1)
              : span.startIdx,
            'end'
          );
          return;
        }
      }
      const htmlData = dt.getData('text/html');
      const insertHtml = htmlData ? sanitizeInlineHtml(htmlData) : escapeHtml(plain);
      document.execCommand('insertHTML', false, insertHtml);
      ensureCodeBoundaryAnchors(span.startEl);
      syncSingleBlockFromDom(span.startIdx, span.startEl);
    }
  }

  function handleDocClick(e: MouseEvent): void {
    const target = e.target as HTMLElement | null;
    if (!target) return;
    if (e.metaKey || e.ctrlKey) {
      const anchor = target.closest('a');
      if (anchor?.href) {
        e.preventDefault();
        window.open(anchor.href, '_blank', 'noopener,noreferrer');
        return;
      }
    }
    if (blocksRootEl) {
      const blkEl = findDocBlockEl(blocksRootEl, target);
      const idx = getDocBlockIdx(blkEl);
      if (idx >= 0 && blkEl) {
        selectedRange = null;
        activeBlockIdx = idx;
        escapeCodeCaretIfClickedOutside(blkEl, e.clientX);
        syncEmptyCodeTags(blkEl, false);
      }
    }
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
    pruneCollapsedHeadingIds(blocks);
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
    pruneCollapsedHeadingIds(blocks);
    closeSlashMenu();
    hydrateImages(blocks);
    onChangeContent(note.id, nextMd);
  }

  function focusEndOrAppendParagraph(): void {
    if (isTrash || !note) return;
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
      // 在 Windows WebView2 (Chromium) 中，空原生选区按 Ctrl+C / Ctrl+X 可能不触发 document copy/cut 事件，直接写入带格式剪贴板保证跨平台一致
      if (mod && key === 'c') {
        e.preventDefault();
        const slice = getSelectedBlocksSlice();
        void writeClipboardFormatted(
          blocksToMarkdown(slice),
          blocksToRichHtml(slice, (src) => resolvedImages[src] || src)
        );
        return;
      }
      if (mod && key === 'x') {
        e.preventDefault();
        const slice = getSelectedBlocksSlice();
        void writeClipboardFormatted(
          blocksToMarkdown(slice),
          blocksToRichHtml(slice, (src) => resolvedImages[src] || src)
        );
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

  function focusBlock(index: number, pos: 'start' | 'end' | number = 'end'): void {
    const target = blocks[index];
    if (!target) return;
    if (hiddenBlockIndices.has(index)) {
      expandHeadingsCoveringIndex(index);
    }
    activeBlockIdx = index;
    requestAnimationFrame(() => {
      if (target.type === 'code') {
        const ta = codeRefs[target.id];
        if (ta) {
          ta.focus();
          const offset = typeof pos === 'number' ? Math.max(0, Math.min(pos, ta.value.length)) : pos === 'start' ? 0 : ta.value.length;
          ta.setSelectionRange(offset, offset);
        }
      } else if (isTextBlock(target)) {
        const el = docBlockEls[target.id];
        if (el) {
          setCaretInBlock(blocksRootEl, el, pos);
        }
      } else {
        blockRefs[target.id]?.focus(typeof pos === 'number' ? 'end' : pos);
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

    // 支持行首输入 --- 后回车直接转为分隔线
    if (idx > 0 && stripHtmlToText(afterHtml).trim() === '') {
      const beforeTrimmed = stripHtmlToText(beforeHtml).trim();
      if (/^-{3,}$/.test(beforeTrimmed)) {
        insertDividerAt(idx, true);
        return;
      }
      // 支持行首输入 ``` 或 ```lang 后回车直接转为代码块
      const fenceMatch = beforeTrimmed.match(/^```([a-zA-Z0-9_+-]*)$/);
      if (fenceMatch) {
        insertCodeBlockAt(idx, fenceMatch[1] ?? '', '', true);
        return;
      }
    }

    // 在已折叠标题内回车时自动展开，确保新插入的正文行可见
    if (collapsedHeadingIds.has(blk.id)) {
      expandHeadingById(blk.id);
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
      if (collapsedHeadingIds.has(blk.id)) {
        expandHeadingById(blk.id);
      }
      copy[idx] = { id: blk.id, type: 'p', html: blk.html };
      commit(copy, true);
      focusBlock(idx, 'start');
      return;
    }

    if (idx === 0) return;

    // 若上一块处于折叠隐藏状态，先展开该折叠区，避免盲合并隐藏内容
    if (hiddenBlockIndices.has(idx - 1)) {
      expandHeadingsCoveringIndex(idx - 1);
      return;
    }

    const prev = copy[idx - 1];
    if (prev.type === 'divider') {
      copy.splice(idx - 1, 1);
      commit(copy, true);
      focusBlock(idx - 1, 'start');
      return;
    }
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

    // 合并至上一文本块末尾，并将光标精准留在拼接处
    const joinOffset = stripHtmlToText(prev.html).length;
    copy[idx - 1] = { ...prev, html: prev.html + blk.html };
    copy.splice(idx, 1);
    commit(copy, true);
    focusBlock(idx - 1, joinOffset);
  }

  function handleDeleteAtEnd(idx: number): void {
    if (idx >= blocks.length - 1) return;
    const blk = blocks[idx];
    const next = blocks[idx + 1];
    if (!isTextBlock(blk)) return;

    // 若当前标题处于折叠状态，按 Delete 先展开避免误删隐藏内容
    if (collapsedHeadingIds.has(blk.id)) {
      expandHeadingById(blk.id);
      return;
    }

    const copy = [...blocks];
    if (next.type === 'divider') {
      copy.splice(idx + 1, 1);
      commit(copy, true);
      focusBlock(idx, 'end');
      return;
    }

    if (isTextBlock(next)) {
      const joinOffset = stripHtmlToText(blk.html).length;
      copy[idx] = { ...blk, html: blk.html + next.html };
      copy.splice(idx + 1, 1);
      commit(copy, true);
      focusBlock(idx, joinOffset);
      return;
    }

    if (stripHtmlToText(blk.html).trim() === '' && idx > 0) {
      copy.splice(idx, 1);
      commit(copy, true);
      focusBlock(Math.min(idx, copy.length - 1), 'start');
    }
  }

  function handleNavigate(idx: number, dir: 'up' | 'down'): void {
    const step = dir === 'up' ? -1 : 1;
    let cursor = idx + step;
    while (cursor >= 0 && cursor < blocks.length) {
      if (hiddenBlockIndices.has(cursor)) {
        cursor += step;
        continue;
      }
      const candidate = blocks[cursor];
      if (isTextBlock(candidate) || candidate.type === 'code') {
        focusBlock(cursor, dir === 'up' ? 'end' : 'start');
        return;
      }
      cursor += step;
    }
  }

  function insertDividerAt(idx: number, replaceCurrent = false): void {
    if (isTrash || !note) return;
    const safeIdx = Math.min(Math.max(idx, 0), Math.max(blocks.length - 1, 0));
    const dividerBlk: DividerBlock = {
      id: nextBlockId(),
      type: 'divider',
    };
    const copy = [...blocks];
    let dividerIdx = safeIdx;

    if (replaceCurrent && safeIdx > 0) {
      copy.splice(safeIdx, 1, dividerBlk);
      dividerIdx = safeIdx;
    } else {
      copy.splice(safeIdx + 1, 0, dividerBlk);
      dividerIdx = safeIdx + 1;
    }

    const nextBlk = copy[dividerIdx + 1];
    if (!nextBlk || !isTextBlock(nextBlk)) {
      copy.splice(dividerIdx + 1, 0, { id: nextBlockId(), type: 'p', html: '' });
    }
    commit(copy, true);
    focusBlock(dividerIdx + 1, 'start');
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
    if (nextKind !== 'h1' && nextKind !== 'h2' && nextKind !== 'h3' && collapsedHeadingIds.has(blk.id)) {
      expandHeadingById(blk.id);
    }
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

  function syncInlineFormatState(): void {
    const reset = () => {
      if (
        inlineFormatState.bold ||
        inlineFormatState.italic ||
        inlineFormatState.underline ||
        inlineFormatState.strikeThrough ||
        inlineFormatState.code
      ) {
        inlineFormatState = {
          bold: false,
          italic: false,
          underline: false,
          strikeThrough: false,
          code: false,
        };
      }
    };

    if (isTrash || !note || !blocksRootEl) {
      reset();
      return;
    }

    const sel = window.getSelection();
    if (!sel || sel.rangeCount === 0) {
      for (const emptyCode of Array.from(
        blocksRootEl.querySelectorAll<HTMLElement>('code[data-empty-tag="true"]')
      )) {
        if ((emptyCode.textContent ?? '').replace(/\u200B/g, '').length === 0) {
          emptyCode.remove();
        }
      }
      reset();
      return;
    }

    for (const emptyCode of Array.from(
      blocksRootEl.querySelectorAll<HTMLElement>('code[data-empty-tag="true"]')
    )) {
      if (
        (emptyCode.textContent ?? '').replace(/\u200B/g, '').length === 0 &&
        (!sel.anchorNode || !emptyCode.contains(sel.anchorNode))
      ) {
        emptyCode.remove();
      }
    }

    const anchorEl =
      sel.anchorNode?.nodeType === Node.ELEMENT_NODE
        ? (sel.anchorNode as HTMLElement)
        : sel.anchorNode?.parentElement;
    const docBlkEl = findDocBlockEl(blocksRootEl, sel.anchorNode);
    if (docBlkEl) {
      const nextIdx = getDocBlockIdx(docBlkEl);
      if (nextIdx >= 0 && nextIdx !== activeBlockIdx) {
        activeBlockIdx = nextIdx;
      }
    }
    const editableRoot = docBlkEl ?? anchorEl?.closest<HTMLElement>('.rich-editable');
    if (!editableRoot || !blocksRootEl.contains(editableRoot)) {
      reset();
      return;
    }

    const queryCmd = (cmd: 'bold' | 'italic' | 'underline' | 'strikeThrough', fallbackSel: string): boolean => {
      try {
        return document.queryCommandState(cmd);
      } catch {
        return Boolean(anchorEl?.closest(fallbackSel));
      }
    };

    const range = sel.getRangeAt(0);
    const codeEl =
      range.commonAncestorContainer.nodeType === Node.ELEMENT_NODE
        ? (range.commonAncestorContainer as HTMLElement).closest('code')
        : range.commonAncestorContainer.parentElement?.closest('code');
    const inCode = Boolean(codeEl && editableRoot.contains(codeEl));

    const next = {
      bold: queryCmd('bold', 'b, strong'),
      italic: queryCmd('italic', 'i, em'),
      underline: queryCmd('underline', 'u'),
      strikeThrough: queryCmd('strikeThrough', 's, strike, del'),
      code: inCode,
    };

    if (
      next.bold !== inlineFormatState.bold ||
      next.italic !== inlineFormatState.italic ||
      next.underline !== inlineFormatState.underline ||
      next.strikeThrough !== inlineFormatState.strikeThrough ||
      next.code !== inlineFormatState.code
    ) {
      inlineFormatState = next;
    }
  }

  $effect(() => {
    if (!note || isTrash) {
      inlineFormatState = {
        bold: false,
        italic: false,
        underline: false,
        strikeThrough: false,
        code: false,
      };
      return;
    }
    const onSelectionChange = () => syncInlineFormatState();
    document.addEventListener('selectionchange', onSelectionChange);
    return () => {
      document.removeEventListener('selectionchange', onSelectionChange);
    };
  });

  function applyInlineStyle(cmd: 'bold' | 'italic' | 'underline' | 'strikeThrough' | 'code'): void {
    if (isTrash || !blocksRootEl) return;
    const sel = window.getSelection();
    if (!sel || sel.rangeCount === 0) return;

    const range = sel.getRangeAt(0);
    const anchorEl =
      sel.anchorNode?.nodeType === Node.ELEMENT_NODE
        ? (sel.anchorNode as HTMLElement)
        : sel.anchorNode?.parentElement;
    const docSpan = getRangeDocSpan(blocksRootEl, range, blocks.length);
    const tableCellEditable = !docSpan ? anchorEl?.closest<HTMLElement>('.rich-editable') : null;
    const editableRoot = docSpan?.startEl ?? tableCellEditable;
    if (!editableRoot) return;

    if (cmd === 'code') {
      if (docSpan && docSpan.startIdx !== docSpan.endIdx) return;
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
        ensureCodeBoundaryAnchors(editableRoot);
        const afterNode = code.nextSibling;
        const nextRange = document.createRange();
        if (afterNode && afterNode.nodeType === Node.TEXT_NODE) {
          const afterText = afterNode as Text;
          nextRange.setStart(afterText, afterText.data.startsWith('\u200B') ? 1 : 0);
        } else {
          nextRange.setStartAfter(code);
        }
        nextRange.collapse(true);
        sel.removeAllRanges();
        sel.addRange(nextRange);
      } else {
        return;
      }
    } else {
      document.execCommand(cmd);
    }

    if (docSpan) {
      syncSpanBlocksFromDom(docSpan.startIdx, docSpan.endIdx);
    } else if (tableCellEditable) {
      tableCellEditable.dispatchEvent(new Event('input', { bubbles: true }));
    }
    syncInlineFormatState();
    requestAnimationFrame(() => syncInlineFormatState());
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
    copy[idx] = { ...blk, html: beforeHtml + inlineMarkdownToHtml(firstLine) };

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
    docSlashSpan = null;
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

  function consumeActiveSlashToken(blk: TextBlock): string {
    const el = docBlockEls[blk.id];
    if (el && docSlashSpan && docSlashSpan.blockId === blk.id) {
      const cleaned = consumeSlashTokenInBlock(el, docSlashSpan);
      docBlockSyncedHtml[blk.id] = cleaned;
      docSlashSpan = null;
      return cleaned.trimEnd();
    }
    docSlashSpan = null;
    return (blockRefs[blk.id]?.consumeSlashToken?.() ?? blk.html).trimEnd();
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

    const cleanedHtml = consumeActiveSlashToken(blk);
    closeSlashMenu();
    slashUsage = recordSlashUsage(item.id, slashUsage);

    if (item.id === 'image') {
      const copy = [...blocks];
      copy[idx] = { ...blk, html: cleanedHtml };
      commit(copy, true);
      activeBlockIdx = idx;
      fileInputEl?.click();
      return;
    }

    if (item.id === 'divider') {
      const isRemainingEmpty = stripHtmlToText(cleanedHtml).trim() === '';
      if (isRemainingEmpty && idx > 0) {
        insertDividerAt(idx, true);
      } else {
        const copy = [...blocks];
        copy[idx] = { ...blk, html: cleanedHtml };
        blocks = copy;
        insertDividerAt(idx, false);
      }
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

    const cleanedHtml = consumeActiveSlashToken(blk);
    const isRemainingEmpty = stripHtmlToText(cleanedHtml).trim() === '';
    closeSlashMenu();
    slashUsage = recordSlashUsage('table', slashUsage);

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
      const panelWidth = 252;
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

  function formatMetaDate(ts: number): string {
    const d = new Date(ts);
    const now = new Date();
    const hhmm = d.toTimeString().slice(0, 5);
    if (d.getFullYear() === now.getFullYear()) {
      return `${d.getMonth() + 1}月${d.getDate()}日 ${hhmm}`;
    }
    return `${d.getFullYear()}年${d.getMonth() + 1}月${d.getDate()}日 ${hhmm}`;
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
  data-editor-surface="true"
  tabindex="-1"
  aria-label="备忘录编辑器"
  class="flex-1 min-w-0 flex flex-col h-full relative outline-none"
  style="background: var(--m-editor);"
  onkeydown={handleEditorKeyDown}
  oncontextmenu={handleEditorContextMenu}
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

  <!-- Top Editor Toolbar (Apple Notes Restrained Aesthetic; hidden on desktop when no note selected) -->
  <header
    class="{note ? 'flex' : 'flex min-[560px]:hidden'} min-h-[56px] min-[560px]:min-h-12 px-3.5 min-[560px]:px-4 items-center justify-between gap-2 border-b shrink-0 relative"
    style="border-color: var(--m-border);"
  >
    <div class="flex items-center gap-1.5 min-[560px]:gap-2 min-w-0">
      <button
        type="button"
        class="min-[560px]:hidden touch-btn -ml-1.5 inline-flex items-center justify-center rounded-lg"
        style="color: var(--m-accent);"
        aria-label="返回"
        onclick={onBackMobile}
      >
        <svg aria-hidden="true" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round">
          <polyline points="15 18 9 12 15 6" />
        </svg>
      </button>
    </div>

    {#if note && !isTrash}
      <div class="flex items-center gap-0.5 sm:gap-1">
        <!-- Aa Format Panel Toggle (Desktop inline; mobile puts it on bottom thumb bar) -->
        <button
          type="button"
          class="hidden min-[560px]:inline-flex touch-btn {showFormatBar ? 'btn-hover-accent' : 'btn-hover'} items-center justify-center px-2 rounded-lg text-sm font-semibold"
          style="background: {showFormatBar ? 'var(--m-accent-soft)' : 'transparent'}; color: {showFormatBar ? 'var(--m-accent)' : 'var(--m-muted)'};"
          aria-label="排版格式"
          onmousedown={(e) => e.preventDefault()}
          onclick={() => (showFormatBar = !showFormatBar)}
        >
          Aa
        </button>

        <button
          type="button"
          class="hidden min-[560px]:inline-flex touch-btn {activeTextBlock?.type === 'todo' ? 'btn-hover-accent' : 'btn-hover'} items-center justify-center rounded-lg"
          style="background: {activeTextBlock?.type === 'todo' ? 'var(--m-accent-soft)' : 'transparent'}; color: {activeTextBlock?.type === 'todo' ? 'var(--m-accent)' : 'var(--m-muted)'};"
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
          bind:this={toolbarTableBtnEl}
          type="button"
          class="hidden min-[560px]:inline-flex toolbar-table-anchor touch-btn {toolbarTableOpen ? 'btn-hover-accent' : 'btn-hover'} items-center justify-center rounded-lg"
          style="background: {toolbarTableOpen ? 'var(--m-accent-soft)' : 'transparent'}; color: {toolbarTableOpen ? 'var(--m-accent)' : 'var(--m-muted)'};"
          aria-label="插入表格"
          aria-expanded={toolbarTableOpen}
          onmousedown={(e) => e.preventDefault()}
          onclick={toggleToolbarTablePicker}
        >
          <svg aria-hidden="true" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9">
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
          class="hidden min-[560px]:inline-flex touch-btn btn-hover items-center justify-center rounded-lg"
          style="color: var(--m-muted);"
          aria-label="插入图片"
          onclick={() => fileInputEl?.click()}
        >
          <svg aria-hidden="true" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9">
            <rect x="3" y="3" width="18" height="18" rx="2" />
            <circle cx="8.5" cy="8.5" r="1.5" />
            <polyline points="21 15 16 10 5 21" />
          </svg>
        </button>

        <span class="hidden min-[560px]:inline-block w-px h-4 mx-1" style="background: var(--m-border);"></span>

        <!-- Mobile In-Note Find Button (aligned identically with main NoteList header) -->
        <button
          type="button"
          class="min-[560px]:hidden mobile-header-icon-btn touch-btn inline-flex items-center justify-center rounded-xl transition-colors"
          style={findOpen ? 'background: var(--m-accent-soft); color: var(--m-accent);' : undefined}
          aria-label="文内查找"
          onclick={openFind}
        >
          <svg aria-hidden="true" class="w-[22px] h-[22px]" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
            <circle cx="11" cy="11" r="8" />
            <line x1="21" y1="21" x2="16.65" y2="16.65" />
          </svg>
        </button>

        <!-- More Actions Button (⋮): aligned identically with main NoteList header on mobile -->
        <button
          bind:this={moreBtnEl}
          type="button"
          data-keep-draft="true"
          class="more-menu-anchor mobile-header-icon-btn touch-btn btn-hover flex items-center justify-center rounded-xl min-[560px]:rounded-lg -mr-1.5 min-[560px]:mr-0"
          style="background: {moreMenuOpen ? 'var(--m-hover)' : 'transparent'};"
          aria-label="更多操作"
          aria-expanded={moreMenuOpen}
          onclick={toggleMoreMenu}
        >
          <svg
            aria-hidden="true"
            class="w-[22px] h-[22px] min-[560px]:w-[18px] min-[560px]:h-[18px]"
            viewBox="0 0 24 24"
            fill="currentColor"
          >
            <circle cx="12" cy="5.5" r="1.75" />
            <circle cx="12" cy="12" r="1.75" />
            <circle cx="12" cy="18.5" r="1.75" />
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
          <div class="w-48 p-1.5 space-y-0.5 text-sm">
            <button
              type="button"
              class="btn-hover w-full px-2.5 py-2.5 min-[560px]:py-2 rounded-lg flex items-center gap-2 text-left"
              style="color: var(--m-fg);"
              onclick={async () => {
                closeMoreMenu();
                const fullMd = blocksToMarkdown(blocks);
                const fullHtml = blocksToRichHtml(blocks, (src) => resolvedImages[src] || src);
                const ok = await writeClipboardFormatted(fullMd, fullHtml);
                onNotify(ok ? '已复制全文' : '复制全文失败，请重试');
              }}
            >
              <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">
                <rect x="9" y="9" width="13" height="13" rx="2" />
                <path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1" />
              </svg>
              <span>复制全文</span>
            </button>

            <button
              type="button"
              class="{note.is_pinned ? 'btn-hover-accent' : 'btn-hover'} w-full px-2.5 py-2.5 min-[560px]:py-2 rounded-lg flex items-center gap-2 text-left"
              style="color: {note.is_pinned ? 'var(--m-accent)' : 'var(--m-fg)'};"
              onclick={() => {
                closeMoreMenu();
                onTogglePin(note.id);
              }}
            >
              <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9">
                <path d="M12 17v5" />
                <path d="M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1z" />
              </svg>
              <span>{note.is_pinned ? '取消置顶' : '置顶'}</span>
            </button>

            <button
              type="button"
              class="btn-hover w-full px-2.5 py-2.5 min-[560px]:py-2 rounded-lg flex items-center gap-2 text-left"
              style="color: var(--m-fg);"
              onclick={async () => {
                closeMoreMenu();
                try {
                  const savedPath = await downloadNoteAsMarkdown(note);
                  onNotify(`已导出 Markdown 至 ${savedPath}`);
                } catch {
                  onNotify('导出 Markdown 失败，请重试');
                }
              }}
            >
              <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9">
                <path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" />
                <polyline points="7 10 12 15 17 10" />
                <line x1="12" y1="15" x2="12" y2="3" />
              </svg>
              <span>导出 Markdown</span>
            </button>

            <button
              type="button"
              class="btn-hover w-full px-2.5 py-2.5 min-[560px]:py-2 rounded-lg flex items-center gap-2 text-left"
              style="color: var(--m-fg);"
              onclick={async () => {
                closeMoreMenu();
                try {
                  const savedPath = await downloadNoteAsText(note);
                  onNotify(`已导出纯文本 至 ${savedPath}`);
                } catch {
                  onNotify('导出纯文本失败，请重试');
                }
              }}
            >
              <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9">
                <path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z" />
                <polyline points="14 2 14 8 20 8" />
                <line x1="8" y1="13" x2="16" y2="13" />
                <line x1="8" y1="17" x2="13" y2="17" />
              </svg>
              <span>导出纯文本</span>
            </button>

            <div class="my-1 border-t" style="border-color: var(--m-border);"></div>

            <button
              type="button"
              class="btn-hover-danger w-full px-2.5 py-2.5 min-[560px]:py-2 rounded-lg flex items-center gap-2 text-left"
              style="color: var(--m-danger);"
              onclick={() => {
                closeMoreMenu();
                onSoftDelete(note.id);
              }}
            >
              <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9">
                <polyline points="3 6 5 6 21 6" />
                <path d="M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6" />
                <path d="M10 11v6M14 11v6" />
              </svg>
              <span>删除</span>
            </button>
          </div>
        </div>
      </div>
    {:else if note && isTrash}
      <div class="flex items-center gap-1.5">
        <button
          type="button"
          class="touch-btn btn-hover-accent px-3 py-1 rounded-lg text-[13px] font-medium"
          style="background: var(--m-accent-soft); color: var(--m-accent);"
          onclick={() => onRestore(note.id)}
        >
          恢复
        </button>
        <button
          type="button"
          class="touch-btn btn-hover-danger px-3 py-1 rounded-lg text-[13px] font-medium"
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
      class="absolute top-14 right-3 min-[560px]:right-4 z-30 w-[min(320px,calc(100%-24px))] rounded-xl border px-2.5 py-1.5 shadow-xl flex items-center gap-1.5 text-sm"
      style="background: var(--m-card); border-color: var(--m-border); color: var(--m-fg);"
    >
      <div class="relative flex-1 flex items-center min-w-0">
        <svg
          aria-hidden="true"
          class="absolute left-2 pointer-events-none"
          width="15"
          height="15"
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
          enterkeyhint="search"
          aria-label="在当前备忘录中查找"
          placeholder="查找..."
          class="w-full pl-8 pr-12 py-1.5 min-[560px]:py-1 rounded-lg text-base min-[560px]:text-sm outline-none bg-transparent"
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
            class="absolute right-1 text-xs tabular-nums pointer-events-none"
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
          class="btn-hover p-2 min-[560px]:p-1.5 rounded-md disabled:opacity-30 disabled:cursor-default"
          style="color: var(--m-fg);"
          aria-label="上一个匹配"
          onclick={() => stepFindMatch(-1)}
        >
          <svg aria-hidden="true" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2">
            <polyline points="18 15 12 9 6 15" />
          </svg>
        </button>
        <button
          type="button"
          disabled={findMatchesCount === 0}
          class="btn-hover p-2 min-[560px]:p-1.5 rounded-md disabled:opacity-30 disabled:cursor-default"
          style="color: var(--m-fg);"
          aria-label="下一个匹配"
          onclick={() => stepFindMatch(1)}
        >
          <svg aria-hidden="true" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2">
            <polyline points="6 9 12 15 18 9" />
          </svg>
        </button>
        <button
          type="button"
          class="btn-hover p-2 min-[560px]:p-1.5 rounded-md"
          style="color: var(--m-muted);"
          aria-label="关闭查找"
          onclick={closeFind}
        >
          <svg aria-hidden="true" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2">
            <line x1="18" y1="6" x2="6" y2="18" />
            <line x1="6" y1="6" x2="18" y2="18" />
          </svg>
        </button>
      </div>
    </div>
  {/if}

  <!-- Progressive Disclosure Apple Notes-style Format Strip (Desktop >= 560px; Mobile renders bottom thumb sheet) -->
  {#if note && !isTrash && showFormatBar}
    <div
      class="hidden min-[560px]:flex px-3.5 py-2 border-b flex-wrap items-center gap-x-2 gap-y-1.5 shrink-0 text-[13px]"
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
            class="{activeTextBlock?.type === item.kind ? 'btn-hover-accent' : 'btn-hover'} px-2.5 py-1 rounded-md"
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
          class="btn-hover-surface w-8 h-8 rounded-md text-sm font-bold"
          style="background: var(--m-hover); color: var(--m-fg);"
          aria-label="加粗"
          onmousedown={(e) => e.preventDefault()}
          onclick={() => applyInlineStyle('bold')}
        >
          B
        </button>
        <button
          type="button"
          class="btn-hover-surface w-8 h-8 rounded-md text-sm italic"
          style="background: var(--m-hover); color: var(--m-fg);"
          aria-label="斜体"
          onmousedown={(e) => e.preventDefault()}
          onclick={() => applyInlineStyle('italic')}
        >
          I
        </button>
        <button
          type="button"
          class="btn-hover-surface w-8 h-8 rounded-md text-sm underline"
          style="background: var(--m-hover); color: var(--m-fg);"
          aria-label="下划线"
          onmousedown={(e) => e.preventDefault()}
          onclick={() => applyInlineStyle('underline')}
        >
          U
        </button>
        <button
          type="button"
          class="btn-hover-surface w-8 h-8 rounded-md text-sm line-through"
          style="background: var(--m-hover); color: var(--m-fg);"
          aria-label="删除线"
          onmousedown={(e) => e.preventDefault()}
          onclick={() => applyInlineStyle('strikeThrough')}
        >
          S
        </button>
        <button
          type="button"
          class="btn-hover-surface px-2.5 h-8 rounded-md text-sm font-mono"
          style="background: var(--m-hover); color: var(--m-fg);"
          aria-label="等宽代码"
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
            class="{activeTextBlock?.type === item.kind ? 'btn-hover-accent' : 'btn-hover'} px-2.5 py-1 rounded-md"
            style="background: {activeTextBlock?.type === item.kind ? 'var(--m-accent-soft)' : 'transparent'}; color: {activeTextBlock?.type === item.kind ? 'var(--m-accent)' : 'var(--m-muted)'};"
            onmousedown={(e) => e.preventDefault()}
            onclick={() => setActiveBlockType(item.kind)}
          >
            {item.label}
          </button>
        {/each}
        <button
          type="button"
          class="{activeIsCodeBlock ? 'btn-hover-accent' : 'btn-hover'} px-2.5 py-1 rounded-md font-mono"
          style="background: {activeIsCodeBlock ? 'var(--m-accent-soft)' : 'transparent'}; color: {activeIsCodeBlock ? 'var(--m-accent)' : 'var(--m-muted)'};"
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
    class="editor-scroller flex-1 overflow-y-auto thin-scroll px-4 min-[560px]:px-5 sm:px-9 py-4 min-[560px]:py-6"
    onpointerdown={() => {
      cancelSmoothScroll();
    }}
    onscroll={() => {
      updateEditorScrollState();
      if (slashOpen) closeSlashMenu();
      if (folderMenuOpen) closeFolderMenu();
      if (editorContext) closeEditorContextMenu();
    }}
    onclick={(e) => {
      if (moreMenuOpen) closeMoreMenu();
      if (e.target === e.currentTarget) {
        focusEndOrAppendParagraph();
      }
    }}
  >
    {#if !note}
      {#if isTrashView}
        <div class="h-full flex flex-col items-center justify-center text-center px-6 py-16 select-none">
          <div
            class="w-14 h-14 rounded-2xl border flex items-center justify-center mb-4"
            style="background: var(--m-hover); border-color: var(--m-border); color: var(--m-muted);"
          >
            <svg
              aria-hidden="true"
              width="24"
              height="24"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              stroke-width="1.5"
              stroke-linecap="round"
              stroke-linejoin="round"
            >
              <polyline points="3 6 5 6 21 6" />
              <path d="M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6" />
              <path d="M10 11v6M14 11v6" />
              <path d="M9 6V4a1 1 0 0 1 1-1h4a1 1 0 0 1 1 1v2" />
            </svg>
          </div>
          <p class="text-[15px] font-medium mb-1.5 tracking-tight opacity-85">
            {hasSearchQuery ? '未找到匹配的已删除备忘录' : '最近删除为空'}
          </p>
          <p class="text-[13px] leading-relaxed max-w-[260px]" style="color: var(--m-muted);">
            {hasSearchQuery
              ? '尝试更换关键词或清除搜索条件'
              : '删除的备忘录会在此保留 30 天，到期后自动永久清理'}
          </p>
        </div>
      {:else}
        <div class="h-full flex flex-col items-center justify-center text-center py-16 select-none">
          <div
            class="w-14 h-14 rounded-2xl flex items-center justify-center mb-3"
            style="background: var(--m-hover); color: var(--m-muted);"
          >
            <svg aria-hidden="true" width="26" height="26" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6">
              <path d="M12 20h9" />
              <path d="M16.5 3.5a2.121 2.121 0 0 1 3 3L7 19l-4 1 1-4L16.5 3.5z" />
            </svg>
          </div>
          <p class="text-base font-medium mb-1">暂无选中的备忘录</p>
          <p class="text-sm mb-4" style="color: var(--m-muted);">按 {MOD_LABEL}N 或点击下方按钮快速开始记录</p>
          <button
            type="button"
            class="btn-hover-solid px-4 py-2 rounded-lg text-sm font-medium"
            style="background: var(--m-accent); color: #ffffff;"
            onclick={onCreateNote}
          >
            新建备忘录
          </button>
        </div>
      {/if}
    {:else}
      <div class="w-full">
        <!-- Apple Notes Date, Inline Folder Picker & Word Count Meta -->
        <div class="text-[13px] mb-4 flex items-center justify-between gap-2" style="color: var(--m-muted);">
          <div class="flex items-center gap-1.5 min-w-0 flex-wrap">
            <span class="shrink-0">{isTrash ? '已删除 · ' : ''}{formatMetaDate(note.updated_at)}</span>
            <span aria-hidden="true" class="opacity-50 shrink-0">·</span>
            <button
              bind:this={folderBtnEl}
              type="button"
              disabled={isTrash}
              data-keep-draft="true"
              aria-label="选择文件夹"
              aria-expanded={folderMenuOpen}
              class="folder-picker-anchor btn-hover inline-flex items-center gap-1 text-[13px] px-1.5 py-0.5 -mx-1 rounded-md outline-none max-w-[160px] min-[560px]:max-w-[200px] disabled:opacity-60 disabled:cursor-default"
              style="background: {folderMenuOpen ? 'var(--m-active)' : 'transparent'}; color: {folderMenuOpen ? 'var(--m-fg)' : 'var(--m-muted)'};"
              onclick={toggleFolderMenu}
            >
              <svg
                aria-hidden="true"
                width="14"
                height="14"
                viewBox="0 0 24 24"
                fill={currentFolder?.color ? 'currentColor' : 'none'}
                fill-opacity={currentFolder?.color ? '0.2' : '0'}
                stroke="currentColor"
                stroke-width="1.8"
                class="shrink-0"
                style="color: {currentFolder?.color ?? 'currentColor'};"
              >
                <path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z" />
              </svg>
              <span class="truncate">{currentFolderLabel}</span>
              {#if !isTrash}
                <svg
                  aria-hidden="true"
                  width="12"
                  height="12"
                  viewBox="0 0 24 24"
                  fill="none"
                  stroke="currentColor"
                  stroke-width="2.1"
                  class="shrink-0 opacity-75 transition-transform duration-150 {folderMenuOpen ? 'rotate-180' : ''}"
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
              <div class="w-48 max-h-64 overflow-y-auto thin-scroll p-1.5 space-y-0.5 text-sm">
                <button
                  type="button"
                  class="{!note.folder_id ? '' : 'btn-hover'} w-full px-2.5 py-2.5 min-[560px]:py-1.5 rounded-lg flex items-center justify-between gap-2 text-left transition-colors"
                  style="background: {!note.folder_id ? 'var(--m-active)' : 'transparent'}; color: {!note.folder_id ? 'var(--m-fg)' : 'var(--m-muted)'};"
                  onclick={() => {
                    closeFolderMenu();
                    onMoveFolder(note.id, null);
                  }}
                >
                  <span class="truncate">未分类</span>
                  {#if !note.folder_id}
                    <svg aria-hidden="true" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" class="shrink-0" style="color: var(--m-accent);">
                      <polyline points="20 6 9 17 4 12" />
                    </svg>
                  {/if}
                </button>
                {#each folders as f (f.id)}
                  <button
                    type="button"
                    class="{note.folder_id === f.id ? '' : 'btn-hover'} w-full px-2.5 py-2.5 min-[560px]:py-1.5 rounded-lg flex items-center justify-between gap-2 text-left transition-colors"
                    style="background: {note.folder_id === f.id ? 'var(--m-active)' : 'transparent'}; color: {note.folder_id === f.id ? 'var(--m-fg)' : 'var(--m-muted)'};"
                    onclick={() => {
                      closeFolderMenu();
                      onMoveFolder(note.id, f.id);
                    }}
                  >
                    <span class="flex items-center gap-2 min-w-0">
                      <svg
                        aria-hidden="true"
                        width="14"
                        height="14"
                        viewBox="0 0 24 24"
                        fill={f.color ? 'currentColor' : 'none'}
                        fill-opacity={f.color ? '0.2' : '0'}
                        stroke="currentColor"
                        stroke-width="2"
                        class="shrink-0"
                        style="color: {f.color ?? 'currentColor'};"
                      >
                        <path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z" />
                      </svg>
                      <span class="truncate">{f.name}</span>
                    </span>
                    {#if note.folder_id === f.id}
                      <svg aria-hidden="true" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" class="shrink-0" style="color: var(--m-accent);">
                        <polyline points="20 6 9 17 4 12" />
                      </svg>
                    {/if}
                  </button>
                {/each}
              </div>
            </div>
          </div>
          <span class="tabular-nums opacity-80 shrink-0">{meta?.charCount ?? 0} 字</span>
        </div>

        <!-- Unified contenteditable="true" Document Container (Cross-line Character-level Selection) -->
        {#key docMountKey}
          <!-- svelte-ignore a11y_click_events_have_key_events -->
          <div
            bind:this={blocksRootEl}
            contenteditable={!isTrash}
            role="textbox"
            tabindex={isTrash ? -1 : 0}
            aria-multiline="true"
            aria-label="备忘录正文"
            spellcheck="false"
            class="editor-doc-root space-y-1.5 outline-none"
            oncompositionstart={handleDocCompositionStart}
            oncompositionend={handleDocCompositionEnd}
            onbeforeinput={handleDocBeforeInput}
            oninput={handleDocInput}
            onkeydown={handleDocKeyDown}
            oncopy={handleDocCopy}
            oncut={handleDocCut}
            onpaste={handleDocPaste}
            onclick={handleDocClick}
          >
            {#each blocks as block, idx (block.id)}
              {@const isFoldedHidden = hiddenBlockIndices.has(idx)}
              <div
                data-block-idx={idx}
                data-block-id={block.id}
                contenteditable={block.type === 'table' || block.type === 'code' || block.type === 'image' || block.type === 'divider' ? 'false' : undefined}
                aria-hidden={isFoldedHidden ? 'true' : undefined}
                class:doc-isolated-block={block.type === 'table' || block.type === 'code' || block.type === 'image' || block.type === 'divider'}
                class:doc-block-folded={isFoldedHidden}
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
                                className="text-sm leading-relaxed"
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
                        class="px-2.5 py-1.5 border-t flex flex-wrap items-center justify-between gap-2 text-[13px]"
                        style="background: var(--m-sidebar); border-color: var(--m-border); color: var(--m-muted);"
                      >
                        <div class="flex items-center gap-1.5">
                          <button
                            type="button"
                            class="btn-hover-surface px-2.5 py-2 min-[560px]:px-1.5 min-[560px]:py-0.5 rounded-md min-[560px]:rounded"
                            style="background: var(--m-hover);"
                            onmousedown={(e) => e.preventDefault()}
                            onclick={() => addTableRow(idx)}
                          >
                            + 行
                          </button>
                          <button
                            type="button"
                            class="btn-hover-surface px-2.5 py-2 min-[560px]:px-1.5 min-[560px]:py-0.5 rounded-md min-[560px]:rounded"
                            style="background: var(--m-hover);"
                            onmousedown={(e) => e.preventDefault()}
                            onclick={() => addTableCol(idx)}
                          >
                            + 列
                          </button>
                          {#if block.rows.length > 1}
                            <button
                              type="button"
                              class="btn-hover px-2.5 py-2 min-[560px]:px-1.5 min-[560px]:py-0.5 rounded-md min-[560px]:rounded"
                              onmousedown={(e) => e.preventDefault()}
                              onclick={() => removeTableRow(idx)}
                            >
                              - 行
                            </button>
                          {/if}
                          {#if (block.rows[0]?.length ?? 0) > 1}
                            <button
                              type="button"
                              class="btn-hover px-2.5 py-2 min-[560px]:px-1.5 min-[560px]:py-0.5 rounded-md min-[560px]:rounded"
                              onmousedown={(e) => e.preventDefault()}
                              onclick={() => removeTableCol(idx)}
                            >
                              - 列
                            </button>
                          {/if}
                        </div>
                        <button
                          type="button"
                          class="btn-hover-danger px-2.5 py-2 min-[560px]:px-1.5 min-[560px]:py-0.5 rounded-md min-[560px]:rounded"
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
                    class="bg-transparent outline-none font-mono text-[13px] min-[560px]:text-xs w-32"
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
                      class="btn-hover-surface px-2.5 py-1.5 min-[560px]:px-2 min-[560px]:py-0.5 rounded text-xs"
                      style="background: var(--m-hover); color: {copiedCodeBlockId === block.id ? 'var(--m-success)' : 'var(--m-muted)'};"
                      onmousedown={(e) => e.preventDefault()}
                      onclick={() => void copyCodeBlock(block)}
                    >
                      {copiedCodeBlockId === block.id ? '已复制' : '复制'}
                    </button>
                    {#if !isTrash}
                      <button
                        type="button"
                        class="btn-hover-danger opacity-0 group-hover:opacity-100 focus:opacity-100 [@media(hover:none)]:opacity-100 px-2.5 py-1.5 min-[560px]:px-1.5 min-[560px]:py-0.5 rounded text-xs transition-opacity"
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
                        onerror={() => {
                          if (block.src.startsWith('attachment://')) {
                            const nextResolved = { ...resolvedImages };
                            delete nextResolved[block.src];
                            resolvedImages = nextResolved;
                            failedImages = { ...failedImages, [block.src]: true };
                          }
                        }}
                      />
                    </button>
                  {:else if failedImages[block.src]}
                    <button
                      type="button"
                      class="w-full py-10 px-4 text-center text-sm flex flex-col items-center justify-center gap-1.5 transition-opacity hover:opacity-80"
                      style="color: var(--m-muted);"
                      onclick={() => hydrateImages([block], true)}
                    >
                      <span>图片加载失败，点击重试</span>
                    </button>
                  {:else}
                    <div class="py-10 text-center text-sm" style="color: var(--m-muted);">正在加载本地图片...</div>
                  {/if}

                  {#if !isTrash}
                    <div class="absolute top-2 right-2 opacity-0 group-hover:opacity-100 focus-within:opacity-100 [@media(hover:none)]:opacity-100 transition-opacity flex items-center gap-1">
                      <button
                        type="button"
                        class="btn-hover px-2.5 py-1 rounded-md text-[13px] font-medium shadow-sm"
                        style="background: var(--m-card); color: var(--m-fg);"
                        onclick={() => cycleImageSize(idx)}
                      >
                        {block.size === 'sm' ? '小图' : block.size === 'md' ? '适中' : '铺满'}
                      </button>
                      <button
                        type="button"
                        class="btn-hover-danger px-2.5 py-1 rounded-md text-[13px] font-medium shadow-sm"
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
                  contenteditable="false"
                  disabled={isTrash}
                  aria-label={block.checked ? '取消完成' : '标记完成'}
                  class="check-circle select-none {block.checked ? 'checked' : ''}"
                  onclick={() => toggleTodoChecked(idx)}
                >
                  {#if block.checked}
                    <svg aria-hidden="true" width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="3" stroke-linecap="round" stroke-linejoin="round">
                      <polyline points="20 6 9 17 4 12" />
                    </svg>
                  {/if}
                </button>
                <div class="flex-1 min-w-0">
                  <div
                    data-doc-block-id={block.id}
                    data-doc-block-idx={idx}
                    data-placeholder={blockPlaceholder(idx, block.type)}
                    class="rich-editable doc-block-text block-body {block.checked ? 'todo-done' : ''}"
                    use:syncDocBlock={{ id: block.id, html: block.html, rev: domRevision }}
                  ></div>
                </div>
              </div>
            {:else if block.type === 'bullet'}
              <div class="flex items-start gap-2.5 py-0.5 pl-1">
                <span contenteditable="false" class="mt-2.5 w-2 h-2 rounded-full shrink-0 select-none" style="background: var(--m-muted);"></span>
                <div class="flex-1 min-w-0">
                  <div
                    data-doc-block-id={block.id}
                    data-doc-block-idx={idx}
                    data-placeholder="列表项..."
                    class="rich-editable doc-block-text block-body"
                    use:syncDocBlock={{ id: block.id, html: block.html, rev: domRevision }}
                  ></div>
                </div>
              </div>
            {:else if block.type === 'numbered'}
              <div class="flex items-start gap-2 py-0.5 pl-1">
                <span contenteditable="false" class="text-sm tabular-nums pt-0.5 shrink-0 min-w-[20px] select-none" style="color: var(--m-muted);">
                  {getNumberedOrder(idx)}.
                </span>
                <div class="flex-1 min-w-0">
                  <div
                    data-doc-block-id={block.id}
                    data-doc-block-idx={idx}
                    data-placeholder="编号项..."
                    class="rich-editable doc-block-text block-body"
                    use:syncDocBlock={{ id: block.id, html: block.html, rev: domRevision }}
                  ></div>
                </div>
              </div>
            {:else if block.type === 'divider'}
              <div class="divider-block-wrap group/divider my-2.5 py-2 flex items-center gap-2 select-none">
                <hr class="divider-block-line flex-1 border-0" />
                {#if !isTrash}
                  <button
                    type="button"
                    contenteditable="false"
                    aria-label="删除分隔线"
                    class="btn-hover-danger opacity-0 group-hover/divider:opacity-100 focus-visible:opacity-100 [@media(hover:none)]:opacity-70 px-1.5 py-0.5 rounded text-xs transition-opacity shrink-0"
                    style="color: var(--m-muted); background: var(--m-hover);"
                    onmousedown={(e) => e.preventDefault()}
                    onclick={() => deleteBlock(idx)}
                  >
                    删除
                  </button>
                {/if}
              </div>
            {:else if idx > 0 && (block.type === 'h1' || block.type === 'h2' || block.type === 'h3')}
              {@const foldedCount = getFoldedChildCount(idx)}
              {@const isHeadingFolded = collapsedHeadingIds.has(block.id)}
              {@const canFoldHeading = foldedCount > 0 || isHeadingFolded}
              <div class="heading-fold-row heading-fold-{block.type} group/heading">
                {#if canFoldHeading}
                  <button
                    type="button"
                    contenteditable="false"
                    aria-expanded={!isHeadingFolded}
                    aria-label={isHeadingFolded ? '展开标题下内容' : '折叠标题下内容'}
                    class="heading-fold-btn select-none"
                    class:is-folded={isHeadingFolded}
                    onmousedown={(e) => e.preventDefault()}
                    onclick={() => toggleHeadingCollapse(block.id)}
                  >
                    <svg
                      aria-hidden="true"
                      class="heading-fold-chevron"
                      class:folded={isHeadingFolded}
                      width="14"
                      height="14"
                      viewBox="0 0 24 24"
                      fill="none"
                      stroke="currentColor"
                      stroke-width="2.4"
                      stroke-linecap="round"
                      stroke-linejoin="round"
                    >
                      <polyline points="6 9 12 15 18 9" />
                    </svg>
                  </button>
                {/if}
                <div class="flex-1 min-w-0 flex items-baseline gap-2">
                  <div
                    data-doc-block-id={block.id}
                    data-doc-block-idx={idx}
                    data-placeholder={blockPlaceholder(idx, block.type)}
                    class="rich-editable doc-block-text flex-1 min-w-0 {blockClassName(block.type)}"
                    use:syncDocBlock={{ id: block.id, html: block.html, rev: domRevision }}
                  ></div>
                  {#if isHeadingFolded && foldedCount > 0}
                    <button
                      type="button"
                      contenteditable="false"
                      aria-label="展开折叠内容"
                      class="heading-folded-pill select-none shrink-0"
                      onmousedown={(e) => e.preventDefault()}
                      onclick={() => toggleHeadingCollapse(block.id)}
                    >
                      ···
                    </button>
                  {/if}
                </div>
              </div>
            {:else}
              <div
                data-doc-block-id={block.id}
                data-doc-block-idx={idx}
                data-placeholder={blockPlaceholder(idx, block.type)}
                class="rich-editable doc-block-text {blockClassName(block.type)}"
                use:syncDocBlock={{ id: block.id, html: block.html, rev: domRevision }}
              ></div>
            {/if}
              </div>
            {/each}
          </div>
        {/key}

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

  <!-- Desktop Floating Scroll-to-Top / Scroll-to-Bottom Circular Buttons -->
  {#if note && (canScrollTop || canScrollBottom)}
    <div
      data-keep-draft="true"
      class="hidden min-[560px]:flex flex-col items-center gap-2 absolute bottom-5 right-5 z-20 pointer-events-none"
    >
      {#if canScrollTop}
        <button
          bind:this={scrollTopBtnEl}
          type="button"
          aria-label="滚动到最顶部"
          class="editor-scroll-fab pointer-events-auto w-9 h-9 rounded-full border flex items-center justify-center"
          onmousedown={(e) => e.preventDefault()}
          onclick={() => smoothScrollEditorTo('top')}
        >
          <svg
            aria-hidden="true"
            width="16"
            height="16"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
            stroke-linecap="round"
            stroke-linejoin="round"
          >
            <line x1="5" y1="5" x2="19" y2="5" />
            <polyline points="6 14 12 8 18 14" />
            <line x1="12" y1="8" x2="12" y2="20" />
          </svg>
        </button>
      {/if}
      {#if canScrollBottom}
        <button
          bind:this={scrollBottomBtnEl}
          type="button"
          aria-label="滚动到最底部"
          class="editor-scroll-fab pointer-events-auto w-9 h-9 rounded-full border flex items-center justify-center"
          onmousedown={(e) => e.preventDefault()}
          onclick={() => smoothScrollEditorTo('bottom')}
        >
          <svg
            aria-hidden="true"
            width="16"
            height="16"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
            stroke-linecap="round"
            stroke-linejoin="round"
          >
            <line x1="12" y1="4" x2="12" y2="16" />
            <polyline points="6 10 12 16 18 10" />
            <line x1="5" y1="19" x2="19" y2="19" />
          </svg>
        </button>
      {/if}
    </div>
  {/if}

  <!-- Mobile Bottom Thumb-Zone Dock: Format Sheet + Table Preset Sheet + Quick Accessory Bar -->
  {#if note && !isTrash}
    <div
      class="min-[560px]:hidden shrink-0"
      style="margin-bottom: var(--kb-offset);"
    >
      <!-- Mobile Thumb-Zone Format Sheet (Aa) -->
      {#if showFormatBar}
        <div
          data-keep-draft="true"
          class="mobile-sheet-enter border-t px-3 py-2.5 space-y-2 shadow-[0_-6px_20px_-8px_rgba(0,0,0,0.12)]"
          style="background: var(--m-card); border-color: var(--m-border);"
        >
          <!-- Row 1: Headings & Paragraph Levels -->
          <div class="grid grid-cols-4 gap-1.5">
            {#each [
              { kind: 'h1' as const, label: '标题' },
              { kind: 'h2' as const, label: '副标题' },
              { kind: 'h3' as const, label: '小标题' },
              { kind: 'p' as const, label: '正文' },
            ] as item (item.kind)}
              {@const active = activeTextBlock?.type === item.kind}
              <button
                type="button"
                aria-pressed={active}
                class="min-h-[38px] px-2 rounded-lg text-[14px] transition-colors flex items-center justify-center"
                style="
                  background: {active ? 'var(--m-accent-soft)' : 'var(--m-hover)'};
                  color: {active ? 'var(--m-accent)' : 'var(--m-fg)'};
                  box-shadow: {active ? 'inset 0 0 0 1.5px color-mix(in srgb, var(--m-accent) 45%, transparent)' : 'none'};
                  font-weight: {item.kind === 'p' ? '400' : '600'};
                "
                onpointerdown={(e) => e.preventDefault()}
                onmousedown={(e) => e.preventDefault()}
                onclick={() => setActiveBlockType(item.kind)}
              >
                {item.label}
              </button>
            {/each}
          </div>

          <!-- Row 2: Lists, Quote & Code Block (Dedicated Row) -->
          <div class="grid grid-cols-4 gap-1.5">
            {#each [
              { kind: 'bullet' as const, label: '• 列表' },
              { kind: 'numbered' as const, label: '1. 编号' },
              { kind: 'quote' as const, label: '❝ 引用' },
            ] as item (item.kind)}
              {@const active = activeTextBlock?.type === item.kind}
              <button
                type="button"
                aria-pressed={active}
                class="min-h-[38px] px-2 rounded-lg text-[13.5px] transition-colors flex items-center justify-center whitespace-nowrap"
                style="
                  background: {active ? 'var(--m-accent-soft)' : 'var(--m-hover)'};
                  color: {active ? 'var(--m-accent)' : 'var(--m-fg)'};
                  box-shadow: {active ? 'inset 0 0 0 1.5px color-mix(in srgb, var(--m-accent) 45%, transparent)' : 'none'};
                "
                onpointerdown={(e) => e.preventDefault()}
                onmousedown={(e) => e.preventDefault()}
                onclick={() => setActiveBlockType(item.kind)}
              >
                {item.label}
              </button>
            {/each}

            <button
              type="button"
              aria-pressed={activeIsCodeBlock}
              class="min-h-[38px] px-1.5 rounded-lg text-[12.5px] font-mono transition-colors flex items-center justify-center whitespace-nowrap"
              style="
                background: {activeIsCodeBlock ? 'var(--m-accent-soft)' : 'var(--m-hover)'};
                color: {activeIsCodeBlock ? 'var(--m-accent)' : 'var(--m-fg)'};
                box-shadow: {activeIsCodeBlock ? 'inset 0 0 0 1.5px color-mix(in srgb, var(--m-accent) 45%, transparent)' : 'none'};
              "
              onpointerdown={(e) => e.preventDefault()}
              onmousedown={(e) => e.preventDefault()}
              onclick={toggleActiveCodeBlock}
            >
              &lt;/&gt; 代码
            </button>
          </div>

          <!-- Row 3: Inline Styles (with Active State Indicators) + Close -->
          <div class="flex items-center gap-1.5">
            <button
              type="button"
              aria-label="加粗"
              aria-pressed={inlineFormatState.bold}
              class="flex-1 min-h-[40px] rounded-lg text-[15px] font-bold flex items-center justify-center transition-colors"
              style="
                background: {inlineFormatState.bold ? 'var(--m-accent-soft)' : 'var(--m-hover)'};
                color: {inlineFormatState.bold ? 'var(--m-accent)' : 'var(--m-fg)'};
                box-shadow: {inlineFormatState.bold ? 'inset 0 0 0 1.5px color-mix(in srgb, var(--m-accent) 50%, transparent)' : 'none'};
              "
              onpointerdown={(e) => e.preventDefault()}
              onmousedown={(e) => e.preventDefault()}
              onclick={() => applyInlineStyle('bold')}
            >
              B
            </button>
            <button
              type="button"
              aria-label="斜体"
              aria-pressed={inlineFormatState.italic}
              class="flex-1 min-h-[40px] rounded-lg text-[15px] italic flex items-center justify-center transition-colors"
              style="
                background: {inlineFormatState.italic ? 'var(--m-accent-soft)' : 'var(--m-hover)'};
                color: {inlineFormatState.italic ? 'var(--m-accent)' : 'var(--m-fg)'};
                box-shadow: {inlineFormatState.italic ? 'inset 0 0 0 1.5px color-mix(in srgb, var(--m-accent) 50%, transparent)' : 'none'};
              "
              onpointerdown={(e) => e.preventDefault()}
              onmousedown={(e) => e.preventDefault()}
              onclick={() => applyInlineStyle('italic')}
            >
              I
            </button>
            <button
              type="button"
              aria-label="下划线"
              aria-pressed={inlineFormatState.underline}
              class="flex-1 min-h-[40px] rounded-lg text-[15px] underline flex items-center justify-center transition-colors"
              style="
                background: {inlineFormatState.underline ? 'var(--m-accent-soft)' : 'var(--m-hover)'};
                color: {inlineFormatState.underline ? 'var(--m-accent)' : 'var(--m-fg)'};
                box-shadow: {inlineFormatState.underline ? 'inset 0 0 0 1.5px color-mix(in srgb, var(--m-accent) 50%, transparent)' : 'none'};
              "
              onpointerdown={(e) => e.preventDefault()}
              onmousedown={(e) => e.preventDefault()}
              onclick={() => applyInlineStyle('underline')}
            >
              U
            </button>
            <button
              type="button"
              aria-label="删除线"
              aria-pressed={inlineFormatState.strikeThrough}
              class="flex-1 min-h-[40px] rounded-lg text-[15px] line-through flex items-center justify-center transition-colors"
              style="
                background: {inlineFormatState.strikeThrough ? 'var(--m-accent-soft)' : 'var(--m-hover)'};
                color: {inlineFormatState.strikeThrough ? 'var(--m-accent)' : 'var(--m-fg)'};
                box-shadow: {inlineFormatState.strikeThrough ? 'inset 0 0 0 1.5px color-mix(in srgb, var(--m-accent) 50%, transparent)' : 'none'};
              "
              onpointerdown={(e) => e.preventDefault()}
              onmousedown={(e) => e.preventDefault()}
              onclick={() => applyInlineStyle('strikeThrough')}
            >
              S
            </button>
            <button
              type="button"
              aria-label="等宽代码"
              aria-pressed={inlineFormatState.code}
              class="flex-1 min-h-[40px] rounded-lg text-[13px] font-mono flex items-center justify-center transition-colors"
              style="
                background: {inlineFormatState.code ? 'var(--m-accent-soft)' : 'var(--m-hover)'};
                color: {inlineFormatState.code ? 'var(--m-accent)' : 'var(--m-fg)'};
                box-shadow: {inlineFormatState.code ? 'inset 0 0 0 1.5px color-mix(in srgb, var(--m-accent) 50%, transparent)' : 'none'};
              "
              onpointerdown={(e) => e.preventDefault()}
              onmousedown={(e) => e.preventDefault()}
              onclick={() => applyInlineStyle('code')}
            >
              &lt;/&gt;
            </button>
            <button
              type="button"
              class="w-10 min-h-[40px] rounded-lg flex items-center justify-center shrink-0"
              style="color: var(--m-muted);"
              aria-label="收起格式面板"
              onpointerdown={(e) => e.preventDefault()}
              onmousedown={(e) => e.preventDefault()}
              onclick={() => (showFormatBar = false)}
            >
              <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2">
                <line x1="18" y1="6" x2="6" y2="18" />
                <line x1="6" y1="6" x2="18" y2="18" />
              </svg>
            </button>
          </div>
        </div>
      {/if}

      <!-- Mobile Quick Table Preset Sheet -->
      {#if mobileTablePickerOpen}
        <div
          data-keep-draft="true"
          class="mobile-sheet-enter border-t px-3 py-2.5 flex items-center justify-between gap-2 shadow-[0_-6px_20px_-8px_rgba(0,0,0,0.12)]"
          style="background: var(--m-card); border-color: var(--m-border);"
        >
          <span class="text-xs font-medium shrink-0" style="color: var(--m-muted);">插入表格</span>
          <div class="flex items-center gap-1.5 overflow-x-auto mobile-no-scrollbar">
            {#each [
              { rows: 2, cols: 2 },
              { rows: 3, cols: 3 },
              { rows: 3, cols: 4 },
              { rows: 4, cols: 4 },
            ] as preset (`${preset.rows}x${preset.cols}`)}
              <button
                type="button"
                class="shrink-0 min-h-[38px] px-3 rounded-lg text-[13px] font-medium tabular-nums transition-colors"
                style="background: var(--m-hover); color: var(--m-fg);"
                onpointerdown={(e) => e.preventDefault()}
                onmousedown={(e) => e.preventDefault()}
                onclick={() => {
                  mobileTablePickerOpen = false;
                  insertTable(preset.rows, preset.cols);
                }}
              >
                {preset.rows} × {preset.cols}
              </button>
            {/each}
          </div>
          <button
            type="button"
            class="w-9 min-h-[38px] rounded-lg flex items-center justify-center shrink-0"
            style="color: var(--m-muted);"
            aria-label="取消插入表格"
            onpointerdown={(e) => e.preventDefault()}
            onmousedown={(e) => e.preventDefault()}
            onclick={() => (mobileTablePickerOpen = false)}
          >
            <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2">
              <line x1="18" y1="6" x2="6" y2="18" />
              <line x1="6" y1="6" x2="18" y2="18" />
            </svg>
          </button>
        </div>
      {/if}

      <!-- Quick-Format Accessory Bar -->
      <div
        class="border-t px-1.5 py-1 flex items-center justify-between gap-0.5 overflow-x-auto mobile-no-scrollbar text-sm"
        style="background: var(--m-sidebar); border-color: var(--m-border);"
      >
        <button
          type="button"
          class="touch-btn shrink-0 px-2.5 rounded-lg font-semibold flex items-center justify-center transition-colors"
          style="background: {showFormatBar ? 'var(--m-accent-soft)' : 'transparent'}; color: {showFormatBar ? 'var(--m-accent)' : 'var(--m-fg)'};"
          aria-label="排版格式"
          aria-expanded={showFormatBar}
          onpointerdown={(e) => e.preventDefault()}
          onmousedown={(e) => e.preventDefault()}
          onclick={() => {
            mobileTablePickerOpen = false;
            showFormatBar = !showFormatBar;
            if (showFormatBar) syncInlineFormatState();
          }}
        >
          Aa
        </button>

        <button
          type="button"
          class="touch-btn shrink-0 rounded-lg flex items-center justify-center transition-colors"
          style="background: {activeTextBlock?.type === 'todo' ? 'var(--m-accent-soft)' : 'transparent'}; color: {activeTextBlock?.type === 'todo' ? 'var(--m-accent)' : 'var(--m-fg)'};"
          aria-label="待办清单"
          onpointerdown={(e) => e.preventDefault()}
          onmousedown={(e) => e.preventDefault()}
          onclick={() => setActiveBlockType('todo')}
        >
          <svg aria-hidden="true" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9">
            <circle cx="12" cy="12" r="9" />
            <path d="M8.5 12.5l2.2 2.2 4.8-5.2" />
          </svg>
        </button>

        <button
          type="button"
          class="touch-btn shrink-0 rounded-lg flex items-center justify-center transition-colors"
          style="background: {mobileTablePickerOpen ? 'var(--m-accent-soft)' : 'transparent'}; color: {mobileTablePickerOpen ? 'var(--m-accent)' : 'var(--m-fg)'};"
          aria-label="插入表格"
          aria-expanded={mobileTablePickerOpen}
          onpointerdown={(e) => e.preventDefault()}
          onmousedown={(e) => e.preventDefault()}
          onclick={() => {
            showFormatBar = false;
            mobileTablePickerOpen = !mobileTablePickerOpen;
          }}
        >
          <svg aria-hidden="true" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9">
            <rect x="3" y="4" width="18" height="16" rx="2" />
            <line x1="3" y1="10" x2="21" y2="10" />
            <line x1="3" y1="15" x2="21" y2="15" />
            <line x1="9" y1="4" x2="9" y2="20" />
            <line x1="15" y1="4" x2="15" y2="20" />
          </svg>
        </button>

        <button
          type="button"
          class="touch-btn shrink-0 rounded-lg flex items-center justify-center"
          style="color: var(--m-fg);"
          aria-label="插入图片"
          onclick={() => fileInputEl?.click()}
        >
          <svg aria-hidden="true" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9">
            <rect x="3" y="3" width="18" height="18" rx="2" />
            <circle cx="8.5" cy="8.5" r="1.5" />
            <polyline points="21 15 16 10 5 21" />
          </svg>
        </button>

        <button
          type="button"
          disabled={!canUndo}
          class="touch-btn shrink-0 rounded-lg flex items-center justify-center disabled:opacity-30"
          style="color: var(--m-muted);"
          aria-label="撤销"
          onmousedown={(e) => e.preventDefault()}
          onclick={undo}
        >
          <svg aria-hidden="true" width="19" height="19" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9">
            <polyline points="9 14 4 9 9 4" />
            <path d="M20 20v-7a4 4 0 0 0-4-4H4" />
          </svg>
        </button>

        <button
          type="button"
          disabled={!canRedo}
          class="touch-btn shrink-0 rounded-lg flex items-center justify-center disabled:opacity-30"
          style="color: var(--m-muted);"
          aria-label="重做"
          onmousedown={(e) => e.preventDefault()}
          onclick={redo}
        >
          <svg aria-hidden="true" width="19" height="19" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9">
            <polyline points="15 14 20 9 15 4" />
            <path d="M4 20v-7a4 4 0 0 1 4-4h12" />
          </svg>
        </button>

        <span class="shrink-0 w-px h-5 mx-0.5" style="background: var(--m-border);"></span>

        <button
          type="button"
          class="touch-btn shrink-0 rounded-lg flex items-center justify-center"
          style="color: var(--m-muted);"
          aria-label="收起键盘"
          onclick={() => {
            showFormatBar = false;
            mobileTablePickerOpen = false;
            dismissMobileKeyboard();
          }}
        >
          <svg aria-hidden="true" width="19" height="19" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
            <polyline points="6 9 12 15 18 9" />
          </svg>
        </button>
      </div>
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
    class="lightbox-dialog m-auto rounded-2xl shadow-2xl"
    onclose={() => closeEditorContextMenu()}
    onpointerdown={(e) => {
      if (lightboxContextMenuEl?.contains(e.target as Node)) return;
      if (!('closedBy' in HTMLDialogElement.prototype) && lightboxDialogEl) {
        const r = lightboxDialogEl.getBoundingClientRect();
        lightboxPressedOutside =
          e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom;
      }
    }}
    onpointerup={(e) => {
      if (lightboxContextMenuEl?.contains(e.target as Node)) {
        lightboxPressedOutside = false;
        return;
      }
      if (!('closedBy' in HTMLDialogElement.prototype) && lightboxDialogEl && lightboxPressedOutside) {
        const r = lightboxDialogEl.getBoundingClientRect();
        const out = e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom;
        if (out) lightboxDialogEl.close();
      }
      lightboxPressedOutside = false;
    }}
  >
    <div
      class="flex flex-col max-w-[calc(100vw-32px)] max-h-[calc(100dvh-32px)] rounded-2xl border overflow-hidden"
      style="background: var(--m-card); border-color: var(--m-border);"
    >
      <div class="px-4 py-2.5 border-b flex items-center justify-between gap-3 text-sm shrink-0" style="border-color: var(--m-border);">
        <span class="truncate font-medium">{lightboxAlt}</span>
        <form method="dialog" class="shrink-0">
          <button type="submit" class="btn-hover-surface px-2.5 py-0.5 rounded" style="background: var(--m-hover); color: var(--m-muted);">
            关闭
          </button>
        </form>
      </div>
      {#if lightboxSrc}
        <div class="flex-1 min-h-0 flex items-center justify-center p-2 overflow-hidden">
          <img
            src={lightboxSrc}
            alt={lightboxAlt}
            class="block max-w-[calc(100vw-48px)] max-h-[calc(100dvh-96px)] w-auto h-auto object-contain rounded-lg"
          />
        </div>
      {/if}
    </div>
    {#if editorContext?.kind === 'image' && editorContext.inLightbox}
      <div
        bind:this={lightboxContextMenuEl}
        data-keep-draft="true"
        class="fixed z-20 rounded-xl border shadow-xl overflow-hidden"
        style="
          left: {editorContextLeft}px;
          top: {editorContextTop}px;
          background: var(--m-card);
          border-color: var(--m-border);
        "
      >
        <div class="w-32 p-1.5 space-y-0.5 text-sm">
          <button
            type="button"
            class="btn-hover w-full px-2.5 py-1.5 rounded-lg flex items-center gap-2 text-left"
            style="color: var(--m-fg);"
            onmousedown={(e) => e.preventDefault()}
            onclick={() => {
              const target = editorContext;
              closeEditorContextMenu();
              if (target && target.kind === 'image') {
                void copyImageToClipboard(target.src, target.imgEl);
              }
            }}
          >
            <svg aria-hidden="true" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
              <rect x="9" y="9" width="13" height="13" rx="2" />
              <path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1" />
            </svg>
            <span>复制图片</span>
          </button>
        </div>
      </div>
    {/if}
  </dialog>

  <!-- Editor Right-Click Context Menu Popover (Copy Image) -->
  <div
    bind:this={editorContextPopoverEl}
    data-keep-draft="true"
    popover="manual"
    class="editor-context-popover rounded-xl border shadow-xl overflow-hidden"
    class:editor-context-popover-open={Boolean(editorContext && !editorContext.inLightbox)}
    style="
      --sf-left: {editorContextLeft}px;
      --sf-top: {editorContextTop}px;
      background: var(--m-card);
      border-color: var(--m-border);
    "
  >
    {#if editorContext && !editorContext.inLightbox}
      <div class="w-32 p-1.5 space-y-0.5 text-sm">
        <button
          type="button"
          class="btn-hover w-full px-2.5 py-1.5 rounded-lg flex items-center gap-2 text-left"
          style="color: var(--m-fg);"
          onmousedown={(e) => e.preventDefault()}
          onclick={() => {
            const target = editorContext;
            closeEditorContextMenu();
            if (target) {
              void copyImageToClipboard(target.src, target.imgEl);
            }
          }}
        >
          <svg aria-hidden="true" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
            <rect x="9" y="9" width="13" height="13" rx="2" />
            <path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1" />
          </svg>
          <span>复制图片</span>
        </button>
      </div>
    {/if}
  </div>
</section>
