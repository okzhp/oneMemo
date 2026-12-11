import type { EditorBlock, TextBlockKind } from '../types';
import { blocksToMarkdown, escapeHtml, sanitizeInlineHtml, stripHtmlToText } from './markdown';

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
  restHtml: string;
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
  return pre.toString().length === 0;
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
  return post.toString().length === 0;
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

export function extractSelectedTextAcrossBlocks(
  root: HTMLElement,
  range: Range,
  blocks: EditorBlock[]
): string {
  const span = getRangeDocSpan(root, range, blocks.length);
  if (!span) return range.toString();
  if (span.startIdx === span.endIdx) {
    return range.toString();
  }

  const parts: string[] = [];
  for (let i = span.startIdx; i <= span.endIdx; i += 1) {
    const blk = blocks[i];
    if (!blk) continue;

    if (i === span.startIdx && span.startEl && span.startEl.contains(range.startContainer)) {
      const r = document.createRange();
      r.selectNodeContents(span.startEl);
      r.setStart(range.startContainer, range.startOffset);
      parts.push(r.toString());
    } else if (i === span.endIdx && span.endEl && span.endEl.contains(range.endContainer)) {
      const r = document.createRange();
      r.selectNodeContents(span.endEl);
      r.setEnd(range.endContainer, range.endOffset);
      parts.push(r.toString());
    } else if (
      blk.type === 'table' ||
      blk.type === 'code' ||
      blk.type === 'image'
    ) {
      parts.push(blocksToMarkdown([blk]));
    } else {
      parts.push(stripHtmlToText(blk.html));
    }
  }

  return parts.join('\n');
}

/**
 * 实时识别行内反引号语法 `code` 并转为 <code> 标签（仅在非 <code> 内且光标刚闭合反引号时触发）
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
  const match = before.match(/(^|[^`])`([^`\n]+)`$/);
  if (!match) return false;

  const codeText = match[2];
  if (!codeText) return false;

  const openTickIdx = before.length - codeText.length - 2;
  const prefix = textNode.data.slice(0, openTickIdx);
  const suffix = textNode.data.slice(offset);
  const parent = textNode.parentNode;
  if (!parent) return false;

  const codeEl = document.createElement('code');
  codeEl.textContent = codeText;
  const afterText = document.createTextNode(suffix.length > 0 ? suffix : '\u200B');

  const frag = document.createDocumentFragment();
  if (prefix) frag.appendChild(document.createTextNode(prefix));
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

/**
 * 行首 Markdown 快捷输入检测（# / ## / ### / [] / - / 1. / > / ```）
 */
export function detectMarkdownShortcut(
  el: HTMLElement,
  allowShortcuts: boolean
): MarkdownShortcutMatch | null {
  if (!allowShortcuts) return null;
  const raw = el.textContent ?? '';
  const fenceMatch = raw.match(/^```([a-zA-Z0-9_+-]*)[\s\u00A0]$/);
  if (fenceMatch) {
    return { codeLang: fenceMatch[1] ?? '', restHtml: '' };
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

  const match = beforeText.match(/(?:^|\s)(\/([^\s/]*))$/);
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
