import type { EditorBlock, TextBlock, TextBlockKind } from '../types';
import {
  blocksToMarkdown,
  blocksToRichHtml,
  escapeHtml,
  inlineHtmlToMarkdown,
  sanitizeInlineHtml,
  stripHtmlToText,
} from './markdown';

export interface DocRangeSpan {
  startIdx: number;
  endIdx: number;
  startEl: HTMLElement | null;
  endEl: HTMLElement | null;
}

export interface DocSlashMatch {
  query: string;
  endOffset: number;
  length: number;
  rect: { x: number; y: number; top: number };
}

export interface MarkdownShortcutMatch {
  kind?: TextBlockKind;
  codeLang?: string;
  divider?: boolean;
  restHtml: string;
}

export interface FormattedSelectionPayload {
  markdown: string;
  html: string;
}

function isInsideIsolatedBlock(root: HTMLElement, node: Node | null): boolean {
  let cur: Node | null = node;
  while (cur && cur !== root) {
    if (cur instanceof HTMLElement && cur.getAttribute('contenteditable') === 'false') {
      return true;
    }
    cur = cur.parentNode;
  }
  return false;
}

export function findDocBlockEl(root: HTMLElement, node: Node | null): HTMLElement | null {
  if (!node || !root.contains(node)) return null;
  if (isInsideIsolatedBlock(root, node)) return null;
  const el = node.nodeType === Node.ELEMENT_NODE ? (node as HTMLElement) : node.parentElement;
  if (!el) return null;
  const found = el.closest<HTMLElement>('[data-doc-block-id]');
  if (!found || !root.contains(found)) return null;
  return found;
}

export function getDocBlockIdx(blockEl: HTMLElement | null): number {
  if (!blockEl) return -1;
  const parsed = Number(blockEl.dataset.docBlockIdx);
  return Number.isInteger(parsed) ? parsed : -1;
}

export function findTextPosition(
  container: HTMLElement,
  targetOffset: number
): { node: Node; offset: number } | null {
  const walker = document.createTreeWalker(container, NodeFilter.SHOW_TEXT);
  let walked = 0;
  let lastNode: Node | null = null;
  let current = walker.nextNode();
  while (current) {
    const len = current.textContent?.length ?? 0;
    if (targetOffset <= walked + len) {
      return { node: current, offset: Math.max(0, targetOffset - walked) };
    }
    walked += len;
    lastNode = current;
    current = walker.nextNode();
  }
  if (lastNode) {
    return { node: lastNode, offset: lastNode.textContent?.length ?? 0 };
  }
  return null;
}

export function getCaretTextOffset(el: HTMLElement): number | null {
  const sel = window.getSelection();
  if (!sel || sel.rangeCount === 0 || !sel.isCollapsed || !el.contains(sel.anchorNode)) {
    return null;
  }
  const range = sel.getRangeAt(0);
  const probe = document.createRange();
  probe.selectNodeContents(el);
  probe.setEnd(range.startContainer, range.startOffset);
  return probe.toString().length;
}

export function setCaretInBlock(
  docRoot: HTMLElement | null,
  blockEl: HTMLElement,
  pos: 'start' | 'end' | number = 'end'
): void {
  if (docRoot && document.activeElement !== docRoot) {
    docRoot.focus({ preventScroll: true });
  }
  const sel = window.getSelection();
  if (!sel) return;

  const range = document.createRange();
  if (typeof pos === 'number') {
    const textPos = findTextPosition(blockEl, Math.max(0, pos));
    if (textPos) {
      range.setStart(textPos.node, textPos.offset);
      range.collapse(true);
    } else {
      range.selectNodeContents(blockEl);
      range.collapse(pos <= 0);
    }
  } else if (pos === 'end' && blockEl.lastChild?.nodeType === Node.TEXT_NODE) {
    // 显式落到末尾文本节点（含 <code> 后的零宽锚点），防止 WebKit/Chromium 将光标吸回 <code> 内部
    const lastText = blockEl.lastChild as Text;
    range.setStart(lastText, lastText.data.length);
    range.collapse(true);
  } else if (pos === 'start' && blockEl.firstChild?.nodeType === Node.TEXT_NODE) {
    range.setStart(blockEl.firstChild, 0);
    range.collapse(true);
  } else {
    range.selectNodeContents(blockEl);
    range.collapse(pos === 'start');
  }
  sel.removeAllRanges();
  sel.addRange(range);
}

export function isCaretAtBlockStart(el: HTMLElement): boolean {
  const sel = window.getSelection();
  if (!sel || sel.rangeCount === 0 || !sel.isCollapsed || !el.contains(sel.anchorNode)) {
    return false;
  }
  const range = sel.getRangeAt(0);
  const pre = document.createRange();
  pre.selectNodeContents(el);
  pre.setEnd(range.startContainer, range.startOffset);
  return pre.toString().replace(/\u200B/g, '').length === 0;
}

export function isCaretAtBlockEnd(el: HTMLElement): boolean {
  const sel = window.getSelection();
  if (!sel || sel.rangeCount === 0 || !sel.isCollapsed || !el.contains(sel.anchorNode)) {
    return false;
  }
  const range = sel.getRangeAt(0);
  const post = document.createRange();
  post.selectNodeContents(el);
  post.setStart(range.endContainer, range.endOffset);
  return post.toString().replace(/\u200B/g, '').length === 0;
}

export function extractBeforeHtml(el: HTMLElement, range: Range): string {
  const pre = document.createRange();
  pre.selectNodeContents(el);
  if (el.contains(range.startContainer)) {
    pre.setEnd(range.startContainer, range.startOffset);
  } else {
    return '';
  }
  const div = document.createElement('div');
  div.appendChild(pre.cloneContents());
  return sanitizeInlineHtml(div.innerHTML);
}

export function extractAfterHtml(el: HTMLElement, range: Range): string {
  const post = document.createRange();
  post.selectNodeContents(el);
  if (el.contains(range.endContainer)) {
    post.setStart(range.endContainer, range.endOffset);
  } else {
    return '';
  }
  const div = document.createElement('div');
  div.appendChild(post.cloneContents());
  return sanitizeInlineHtml(div.innerHTML);
}

export function splitBlockHtmlAtRange(el: HTMLElement, range: Range): [string, string] {
  return [extractBeforeHtml(el, range), extractAfterHtml(el, range)];
}

function resolveBoundaryBlockIdx(
  root: HTMLElement,
  container: Node,
  offset: number,
  isEnd: boolean,
  totalBlocks: number
): number {
  if (totalBlocks === 0) return -1;

  const directText = findDocBlockEl(root, container);
  if (directText) {
    return getDocBlockIdx(directText);
  }

  if (container === root) {
    const childCount = root.childNodes.length;
    if (childCount === 0) return 0;
    const childIdx = isEnd
      ? Math.max(0, Math.min(offset - 1, childCount - 1))
      : Math.max(0, Math.min(offset, childCount - 1));
    const child = root.childNodes[childIdx];
    if (child instanceof HTMLElement && child.dataset.blockIdx !== undefined) {
      return Number(child.dataset.blockIdx);
    }
    return isEnd ? totalBlocks - 1 : 0;
  }

  const el = container.nodeType === Node.ELEMENT_NODE ? (container as HTMLElement) : container.parentElement;
  const wrap = el?.closest<HTMLElement>('[data-block-idx]');
  if (wrap && root.contains(wrap)) {
    const idx = Number(wrap.dataset.blockIdx);
    if (Number.isInteger(idx)) return idx;
  }
  return isEnd ? totalBlocks - 1 : 0;
}

export function getRangeDocSpan(
  root: HTMLElement,
  range: Range,
  totalBlocks: number
): DocRangeSpan | null {
  if (totalBlocks === 0) return null;
  if (!root.contains(range.startContainer) && range.startContainer !== root) return null;
  if (!root.contains(range.endContainer) && range.endContainer !== root) return null;

  let startIdx = resolveBoundaryBlockIdx(
    root,
    range.startContainer,
    range.startOffset,
    false,
    totalBlocks
  );
  let endIdx = resolveBoundaryBlockIdx(
    root,
    range.endContainer,
    range.endOffset,
    true,
    totalBlocks
  );
  if (startIdx < 0 || endIdx < 0) return null;
  if (startIdx > endIdx) {
    const tmp = startIdx;
    startIdx = endIdx;
    endIdx = tmp;
  }

  const startEl = root.querySelector<HTMLElement>(`[data-doc-block-idx="${startIdx}"]`);
  const endEl = root.querySelector<HTMLElement>(`[data-doc-block-idx="${endIdx}"]`);
  return { startIdx, endIdx, startEl, endEl };
}

function wrapHtmlWithAncestorInlineTags(
  innerHtml: string,
  commonAncestor: Node,
  stopAt: HTMLElement
): string {
  if (!innerHtml) return '';
  let wrapped = innerHtml;
  let cur: HTMLElement | null =
    commonAncestor.nodeType === Node.ELEMENT_NODE
      ? (commonAncestor as HTMLElement)
      : commonAncestor.parentElement;

  while (cur && cur !== stopAt && stopAt.contains(cur)) {
    const tag = cur.tagName.toLowerCase();
    switch (tag) {
      case 'b':
      case 'strong':
        wrapped = `<strong>${wrapped}</strong>`;
        break;
      case 'i':
      case 'em':
        wrapped = `<em>${wrapped}</em>`;
        break;
      case 'u':
        wrapped = `<u>${wrapped}</u>`;
        break;
      case 's':
      case 'del':
      case 'strike':
        wrapped = `<s>${wrapped}</s>`;
        break;
      case 'code':
        wrapped = `<code>${wrapped}</code>`;
        break;
      case 'a': {
        const href = (cur.getAttribute('href') ?? '').trim();
        if (/^https?:\/\//i.test(href) || /^mailto:/i.test(href)) {
          wrapped = `<a href="${escapeHtml(href)}" target="_blank" rel="noopener noreferrer">${wrapped}</a>`;
        }
        break;
      }
    }
    cur = cur.parentElement;
  }
  return wrapped;
}

export function extractInlineHtmlFromRange(blockEl: HTMLElement, range: Range): string {
  const div = document.createElement('div');
  div.appendChild(range.cloneContents());
  const cleaned = sanitizeInlineHtml(div.innerHTML);
  return wrapHtmlWithAncestorInlineTags(cleaned, range.commonAncestorContainer, blockEl);
}

function isTextBlockItem(blk: EditorBlock | undefined): blk is TextBlock {
  return Boolean(
    blk &&
      blk.type !== 'table' &&
      blk.type !== 'image' &&
      blk.type !== 'code' &&
      blk.type !== 'divider'
  );
}

/**
 * 提取选区内容并同时输出保留格式的 Markdown（text/plain）与语义化 HTML（text/html）
 */
export function extractSelectedFormatted(
  root: HTMLElement,
  range: Range,
  blocks: EditorBlock[],
  resolveImgSrc?: (src: string) => string
): FormattedSelectionPayload {
  const span = getRangeDocSpan(root, range, blocks.length);
  if (!span) {
    const plain = range.toString().replace(/\u200B/g, '');
    return { markdown: plain, html: escapeHtml(plain) };
  }

  // 1. 单块选区
  if (span.startIdx === span.endIdx) {
    const blk = blocks[span.startIdx];
    if (!blk) {
      const plain = range.toString().replace(/\u200B/g, '');
      return { markdown: plain, html: escapeHtml(plain) };
    }
    if (!isTextBlockItem(blk) || !span.startEl || !span.startEl.contains(range.startContainer)) {
      return {
        markdown: blocksToMarkdown([blk]),
        html: blocksToRichHtml([blk], resolveImgSrc),
      };
    }

    const sliceHtml = extractInlineHtmlFromRange(span.startEl, range);
    const beforeEmpty = stripHtmlToText(extractBeforeHtml(span.startEl, range)).length === 0;
    const afterEmpty = stripHtmlToText(extractAfterHtml(span.startEl, range)).length === 0;

    if (beforeEmpty && afterEmpty && blk.type !== 'p') {
      const fullBlk: TextBlock = { ...blk, html: sliceHtml };
      return {
        markdown: blocksToMarkdown([fullBlk]),
        html: blocksToRichHtml([fullBlk], resolveImgSrc),
      };
    }

    return {
      markdown: inlineHtmlToMarkdown(sliceHtml),
      html: sliceHtml,
    };
  }

  // 2. 跨块选区
  const selectedBlocks: EditorBlock[] = [];
  for (let i = span.startIdx; i <= span.endIdx; i += 1) {
    const blk = blocks[i];
    if (!blk) continue;

    if (
      i === span.startIdx &&
      isTextBlockItem(blk) &&
      span.startEl &&
      span.startEl.contains(range.startContainer)
    ) {
      const r = document.createRange();
      r.selectNodeContents(span.startEl);
      r.setStart(range.startContainer, range.startOffset);
      const sliceHtml = extractInlineHtmlFromRange(span.startEl, r);
      const startAtBeginning = stripHtmlToText(extractBeforeHtml(span.startEl, range)).length === 0;
      selectedBlocks.push({
        ...blk,
        type: startAtBeginning ? blk.type : 'p',
        html: sliceHtml,
      });
    } else if (
      i === span.endIdx &&
      isTextBlockItem(blk) &&
      span.endEl &&
      span.endEl.contains(range.endContainer)
    ) {
      const r = document.createRange();
      r.selectNodeContents(span.endEl);
      r.setEnd(range.endContainer, range.endOffset);
      const sliceHtml = extractInlineHtmlFromRange(span.endEl, r);
      selectedBlocks.push({ ...blk, html: sliceHtml });
    } else {
      selectedBlocks.push(blk);
    }
  }

  return {
    markdown: blocksToMarkdown(selectedBlocks),
    html: blocksToRichHtml(selectedBlocks, resolveImgSrc),
  };
}

export function extractSelectedTextAcrossBlocks(
  root: HTMLElement,
  range: Range,
  blocks: EditorBlock[]
): string {
  return extractSelectedFormatted(root, range, blocks).markdown;
}

/**
 * 为块内每个行内 <code> 标签补齐外侧零宽文本锚点，确保在标签后（或前）始终可顺利跳出继续输入普通文字
 */
export function ensureCodeBoundaryAnchors(el: HTMLElement): void {
  const codes = el.querySelectorAll('code');
  if (codes.length === 0) return;

  for (const code of Array.from(codes)) {
    const parent = code.parentNode;
    if (!parent) continue;

    const next = code.nextSibling;
    if (!next || next.nodeType !== Node.TEXT_NODE || (next.textContent ?? '').length === 0) {
      parent.insertBefore(document.createTextNode('\u200B'), next);
    }

    const prev = code.previousSibling;
    if (!prev || prev.nodeType !== Node.TEXT_NODE || (prev.textContent ?? '').length === 0) {
      parent.insertBefore(document.createTextNode('\u200B'), code);
    }
  }
}

/**
 * 在 <code> 标签边缘按左/右方向键时，平滑跳出到外侧文本节点，避免光标被吸附在标签内
 */
export function tryEscapeCodeBoundaryOnArrow(el: HTMLElement, dir: 'left' | 'right'): boolean {
  const sel = window.getSelection();
  if (!sel || sel.rangeCount === 0 || !sel.isCollapsed || !el.contains(sel.anchorNode)) {
    return false;
  }

  const anchorEl =
    sel.anchorNode?.nodeType === Node.ELEMENT_NODE
      ? (sel.anchorNode as HTMLElement)
      : sel.anchorNode?.parentElement;
  const codeEl = anchorEl?.closest('code');
  if (!codeEl || !el.contains(codeEl)) return false;

  const range = sel.getRangeAt(0);
  const isEmptyTag = (codeEl.textContent ?? '').replace(/\u200B/g, '').length === 0;
  if (dir === 'right') {
    const post = document.createRange();
    post.selectNodeContents(codeEl);
    post.setStart(range.endContainer, range.endOffset);
    if (post.toString().replace(/\u200B/g, '').length > 0) return false;

    ensureCodeBoundaryAnchors(el);
    const next = codeEl.nextSibling;
    if (next && next.nodeType === Node.TEXT_NODE) {
      const nextText = next as Text;
      const offset = nextText.data.startsWith('\u200B') ? 1 : 0;
      const nextRange = document.createRange();
      nextRange.setStart(nextText, offset);
      nextRange.collapse(true);
      sel.removeAllRanges();
      sel.addRange(nextRange);
      if (isEmptyTag) codeEl.remove();
      return true;
    }
  } else {
    const pre = document.createRange();
    pre.selectNodeContents(codeEl);
    pre.setEnd(range.startContainer, range.startOffset);
    if (pre.toString().replace(/\u200B/g, '').length > 0) return false;

    ensureCodeBoundaryAnchors(el);
    const prev = codeEl.previousSibling;
    if (prev && prev.nodeType === Node.TEXT_NODE) {
      const prevText = prev as Text;
      const offset = prevText.data.endsWith('\u200B')
        ? Math.max(0, prevText.data.length - 1)
        : prevText.data.length;
      const nextRange = document.createRange();
      nextRange.setStart(prevText, offset);
      nextRange.collapse(true);
      sel.removeAllRanges();
      sel.addRange(nextRange);
      if (isEmptyTag) codeEl.remove();
      return true;
    }
  }

  return false;
}

/**
 * 点击/轻触 <code> 标签右侧空白区域时，若浏览器将光标误放进 <code> 内部末尾，自动移至标签外侧继续输入
 */
export function escapeCodeCaretIfClickedOutside(el: HTMLElement, clientX: number): boolean {
  const sel = window.getSelection();
  if (!sel || sel.rangeCount === 0 || !sel.isCollapsed || !el.contains(sel.anchorNode)) {
    return false;
  }

  const anchorEl =
    sel.anchorNode?.nodeType === Node.ELEMENT_NODE
      ? (sel.anchorNode as HTMLElement)
      : sel.anchorNode?.parentElement;
  const codeEl = anchorEl?.closest('code');
  if (!codeEl || !el.contains(codeEl)) return false;

  const rects = codeEl.getClientRects();
  if (rects.length === 0) return false;
  const lastRect = rects[rects.length - 1];
  const firstRect = rects[0];
  const range = sel.getRangeAt(0);

  // 点击在标签右侧外部 -> 移到标签后方外侧文本节点
  if (clientX >= lastRect.right - 2) {
    const post = document.createRange();
    post.selectNodeContents(codeEl);
    post.setStart(range.endContainer, range.endOffset);
    if (post.toString().length === 0) {
      ensureCodeBoundaryAnchors(el);
      const next = codeEl.nextSibling;
      if (next && next.nodeType === Node.TEXT_NODE) {
        const nextText = next as Text;
        const offset = nextText.data.startsWith('\u200B') ? 1 : 0;
        const nextRange = document.createRange();
        nextRange.setStart(nextText, offset);
        nextRange.collapse(true);
        sel.removeAllRanges();
        sel.addRange(nextRange);
        return true;
      }
    }
  }

  // 点击在标签左侧外部 -> 移到标签前方外侧文本节点
  if (clientX <= firstRect.left + 2) {
    const pre = document.createRange();
    pre.selectNodeContents(codeEl);
    pre.setEnd(range.startContainer, range.startOffset);
    if (pre.toString().length === 0) {
      ensureCodeBoundaryAnchors(el);
      const prev = codeEl.previousSibling;
      if (prev && prev.nodeType === Node.TEXT_NODE) {
        const prevText = prev as Text;
        const offset = prevText.data.endsWith('\u200B')
          ? Math.max(0, prevText.data.length - 1)
          : prevText.data.length;
        const nextRange = document.createRange();
        nextRange.setStart(prevText, offset);
        nextRange.collapse(true);
        sel.removeAllRanges();
        sel.addRange(nextRange);
        return true;
      }
    }
  }

  return false;
}

/**
 * 光标紧贴 <code> 后方的零宽锚点按 Backspace 时，跳过不可见的 \u200B 直接回退到 <code> 末尾，避免需要按两次退格
 */
export function prepareBackspacePastCodeAnchor(el: HTMLElement): void {
  const sel = window.getSelection();
  if (!sel || sel.rangeCount === 0 || !sel.isCollapsed || !el.contains(sel.anchorNode)) return;
  const node = sel.anchorNode;
  if (!node || node.nodeType !== Node.TEXT_NODE) return;
  const textNode = node as Text;
  const offset = sel.anchorOffset;
  if (offset <= 0) return;

  const before = textNode.data.slice(0, offset);
  if (before !== '\u200B') return;
  const prev = textNode.previousSibling;
  if (!(prev instanceof HTMLElement) || prev.tagName.toLowerCase() !== 'code') return;

  const nextRange = document.createRange();
  nextRange.selectNodeContents(prev);
  nextRange.collapse(false);
  sel.removeAllRanges();
  sel.addRange(nextRange);
}

/**
 * 光标处于空 <code> 标签内（先输入 `` 打开后未输入内容）按 Backspace 时直接移除该空标签
 */
export function tryRemoveEmptyCodeOnBackspace(el: HTMLElement): boolean {
  const sel = window.getSelection();
  if (!sel || sel.rangeCount === 0 || !sel.isCollapsed || !el.contains(sel.anchorNode)) {
    return false;
  }
  const anchorEl =
    sel.anchorNode?.nodeType === Node.ELEMENT_NODE
      ? (sel.anchorNode as HTMLElement)
      : sel.anchorNode?.parentElement;
  const codeEl = anchorEl?.closest('code');
  if (!codeEl || !el.contains(codeEl)) return false;

  if ((codeEl.textContent ?? '').replace(/\u200B/g, '').length > 0) {
    return false;
  }

  const prev = codeEl.previousSibling;
  const next = codeEl.nextSibling;
  codeEl.remove();

  const nextRange = document.createRange();
  if (prev && prev.nodeType === Node.TEXT_NODE) {
    const prevText = prev as Text;
    nextRange.setStart(prevText, prevText.data.length);
  } else if (next && next.nodeType === Node.TEXT_NODE) {
    nextRange.setStart(next, 0);
  } else {
    nextRange.selectNodeContents(el);
    nextRange.collapse(true);
  }
  nextRange.collapse(true);
  sel.removeAllRanges();
  sel.addRange(nextRange);
  return true;
}

/**
 * 同步空 <code> 标签状态：
 * 1. 行首输入 `` 后再输入第 3 个反引号 ` 时，自动还原为纯文本 ``` 以兼容代码块语法
 * 2. 在空标签内输入首字符后去除 data-empty-tag 标记
 * 3. 清理光标已离开且仍为空的占位标签
 */
export function syncEmptyCodeTags(el: HTMLElement, allowCodeFence = false): boolean {
  const codes = Array.from(el.querySelectorAll<HTMLElement>('code'));
  if (codes.length === 0) return false;

  const sel = window.getSelection();
  const activeNode = sel && sel.rangeCount > 0 ? sel.anchorNode : null;

  for (const codeEl of codes) {
    const cleanCodeText = (codeEl.textContent ?? '').replace(/\u200B/g, '');

    if (
      allowCodeFence &&
      codeEl.dataset.emptyTag === 'true' &&
      cleanCodeText === '`' &&
      (el.textContent ?? '').replace(/\u200B/g, '') === '`'
    ) {
      const fenceNode = document.createTextNode('```');
      el.innerHTML = '';
      el.appendChild(fenceNode);
      if (sel) {
        const nextRange = document.createRange();
        nextRange.setStart(fenceNode, 3);
        nextRange.collapse(true);
        sel.removeAllRanges();
        sel.addRange(nextRange);
      }
      return true;
    }

    if (codeEl.dataset.emptyTag === 'true' && cleanCodeText.length > 0) {
      delete codeEl.dataset.emptyTag;
    } else if (cleanCodeText.length === 0 && (!activeNode || !codeEl.contains(activeNode))) {
      codeEl.remove();
    }
  }

  return false;
}

/**
 * 实时识别行内反引号语法：
 * 1. `code` 闭合时转为 <code> 标签并将光标置于标签外侧
 * 2. 输入 `` 时立即生成空 <code> 标签并将光标置于标签内部，支持先输入 `` 再输入标签文字
 */
export function tryConvertBacktickInlineCode(el: HTMLElement): boolean {
  const sel = window.getSelection();
  if (!sel || sel.rangeCount === 0 || !sel.isCollapsed) return false;
  const anchorNode = sel.anchorNode;
  if (!anchorNode || anchorNode.nodeType !== Node.TEXT_NODE || !el.contains(anchorNode)) {
    return false;
  }
  if (anchorNode.parentElement?.closest('code')) return false;

  const textNode = anchorNode as Text;
  const offset = sel.anchorOffset;
  const before = textNode.data.slice(0, offset);
  const parent = textNode.parentNode;
  if (!parent) return false;

  // 1. 经典闭合语法：`内容`
  const match = before.match(/(^|[^`])`([^`\n]+)`$/);
  if (match && match[2] && match[2].trim() !== '') {
    const codeText = match[2];
    const openTickIdx = before.length - codeText.length - 2;
    const prefix = textNode.data.slice(0, openTickIdx);
    const suffix = textNode.data.slice(offset);

    const codeEl = document.createElement('code');
    codeEl.textContent = codeText;
    const afterText = document.createTextNode(suffix.length > 0 ? suffix : '\u200B');

    const frag = document.createDocumentFragment();
    if (prefix) frag.appendChild(document.createTextNode(prefix));
    else frag.appendChild(document.createTextNode('\u200B'));
    frag.appendChild(codeEl);
    frag.appendChild(afterText);
    parent.replaceChild(frag, textNode);

    const nextRange = document.createRange();
    nextRange.setStart(afterText, suffix.length > 0 ? 0 : 1);
    nextRange.collapse(true);
    sel.removeAllRanges();
    sel.addRange(nextRange);
    return true;
  }

  // 2. 空双反引号语法：输入 `` 立即进入 <code> 标签内输入文字
  const emptyPair = before.match(/(^|[^`])``$/);
  if (emptyPair) {
    const openIdx = before.length - 2;
    const prefix = textNode.data.slice(0, openIdx);
    const suffix = textNode.data.slice(offset);

    const codeEl = document.createElement('code');
    codeEl.dataset.emptyTag = 'true';
    const innerText = document.createTextNode('\u200B');
    codeEl.appendChild(innerText);
    const afterText = document.createTextNode(suffix.length > 0 ? suffix : '\u200B');

    const frag = document.createDocumentFragment();
    if (prefix) frag.appendChild(document.createTextNode(prefix));
    else frag.appendChild(document.createTextNode('\u200B'));
    frag.appendChild(codeEl);
    frag.appendChild(afterText);
    parent.replaceChild(frag, textNode);

    const nextRange = document.createRange();
    nextRange.setStart(innerText, 1);
    nextRange.collapse(true);
    sel.removeAllRanges();
    sel.addRange(nextRange);
    return true;
  }

  return false;
}

/**
 * 行首 Markdown 快捷输入检测（# / ## / ### / [] / - / 1. / > / ``` / ---）
 */
export function detectMarkdownShortcut(
  el: HTMLElement,
  allowShortcuts: boolean
): MarkdownShortcutMatch | null {
  if (!allowShortcuts) return null;
  const raw = (el.textContent ?? '').replace(/\u200B/g, '');
  const fenceMatch = raw.match(/^```([a-zA-Z0-9_+-]*)[\s\u00A0]$/);
  if (fenceMatch) {
    return { codeLang: fenceMatch[1] ?? '', restHtml: '' };
  }

  if (/^-{3,}[\s\u00A0]$/.test(raw)) {
    return { divider: true, restHtml: '' };
  }

  const patterns: Array<[RegExp, TextBlockKind]> = [
    [/^#\s(.+)?$/, 'h1'],
    [/^##\s(.+)?$/, 'h2'],
    [/^###\s(.+)?$/, 'h3'],
    [/^(\[\]|\[ \]|-\s\[\]|-\s\[ \])\s(.*)?$/, 'todo'],
    [/^[-*]\s(.*)?$/, 'bullet'],
    [/^\d+\.\s(.*)?$/, 'numbered'],
    [/^>\s(.*)?$/, 'quote'],
  ];

  for (const [re, kind] of patterns) {
    const m = raw.match(re);
    if (m) {
      const rest = (m[m.length - 1] ?? '').trimStart();
      return { kind, restHtml: escapeHtml(rest) };
    }
  }
  return null;
}

export function detectSlashTrigger(el: HTMLElement): DocSlashMatch | null {
  const sel = window.getSelection();
  if (!sel || sel.rangeCount === 0 || !sel.isCollapsed || !el.contains(sel.anchorNode)) {
    return null;
  }

  const range = sel.getRangeAt(0);
  const pre = document.createRange();
  pre.selectNodeContents(el);
  pre.setEnd(range.startContainer, range.startOffset);
  const beforeText = pre.toString();

  const match = beforeText.match(/(?:^|\s|\u200B)(\/([^\s/]*))$/);
  if (!match) return null;

  const fullToken = match[1];
  const query = match[2] ?? '';
  const rect = range.getBoundingClientRect();
  const fallbackRect = el.getBoundingClientRect();
  const hasCaretRect = rect.width > 0 || rect.height > 0 || rect.left > 0 || rect.top > 0;

  return {
    query,
    endOffset: beforeText.length,
    length: fullToken.length,
    rect: {
      x: hasCaretRect ? rect.left : fallbackRect.left,
      y: hasCaretRect ? rect.bottom : fallbackRect.bottom,
      top: hasCaretRect ? rect.top : fallbackRect.top,
    },
  };
}

export function consumeSlashTokenInBlock(
  el: HTMLElement,
  span: { endOffset: number; length: number }
): string {
  const startOffset = Math.max(0, span.endOffset - span.length);
  const startPos = findTextPosition(el, startOffset);
  const endPos = findTextPosition(el, span.endOffset);
  if (startPos && endPos) {
    const range = document.createRange();
    range.setStart(startPos.node, startPos.offset);
    range.setEnd(endPos.node, endPos.offset);
    range.deleteContents();
    const cleaned = sanitizeInlineHtml(el.innerHTML);
    el.innerHTML = cleaned;
    return cleaned;
  }
  return sanitizeInlineHtml(el.innerHTML);
}
