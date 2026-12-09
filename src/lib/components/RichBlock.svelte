<script lang="ts">
  import { isImeConfirmEvent } from '../editor/ime';
  import { sanitizeInlineHtml } from '../editor/markdown';
  import type { SlashTriggerPayload } from '../editor/slashCommands';
  import type { TextBlockKind } from '../types';

  interface Props {
    html: string;
    revision: number;
    placeholder?: string;
    disabled?: boolean;
    className?: string;
    allowMarkdownShortcuts?: boolean;
    allowSlashMenu?: boolean;
    onChange: (html: string) => void;
    onFocus?: () => void;
    onEnter?: (beforeHtml: string, afterHtml: string) => void;
    onBackspaceAtStart?: () => void;
    onNavigate?: (dir: 'up' | 'down') => void;
    onTransform?: (kind: TextBlockKind, restHtml: string) => void;
    onTransformCodeBlock?: (language: string) => void;
    onPasteImage?: (file: File) => void;
    onPasteMultiline?: (beforeHtml: string, afterHtml: string, lines: string[]) => void;
    onTab?: (shift: boolean) => void;
    onSlashChange?: (payload: SlashTriggerPayload | null) => void;
    onSlashKeyDown?: (e: KeyboardEvent) => boolean;
  }

  let {
    html,
    revision,
    placeholder = '',
    disabled = false,
    className = '',
    allowMarkdownShortcuts = false,
    allowSlashMenu = false,
    onChange,
    onFocus,
    onEnter,
    onBackspaceAtStart,
    onNavigate,
    onTransform,
    onTransformCodeBlock,
    onPasteImage,
    onPasteMultiline,
    onTab,
    onSlashChange,
    onSlashKeyDown,
  }: Props = $props();

  let el = $state<HTMLDivElement | null>(null);
  let composing = false;
  let lastCompositionEndAt: number | null = null;
  let lastSyncedRev = -1;
  let lastEmittedHtml = '';
  let lastSlashSpan: { endOffset: number; length: number } | null = null;

  function initHtml(node: HTMLDivElement, initialHtml: string) {
    // 挂载瞬间同步写入 innerHTML，避免新块首帧出现空白或占位符闪烁
    node.innerHTML = initialHtml;
    lastSyncedRev = revision;
    lastEmittedHtml = initialHtml;
    return {};
  }

  $effect(() => {
    if (!el) return;
    // 仅在切换笔记/块类型或外部主动同步时刷新 DOM，且内容一致时跳过写入，避免同步闪烁与光标跳动
    const needSync = revision !== lastSyncedRev || (document.activeElement !== el && html !== lastEmittedHtml);
    if (needSync) {
      if (el.innerHTML !== html) {
        const isFocused = document.activeElement === el;
        const savedCaret = isFocused ? getCaretTextOffset() : null;
        el.innerHTML = html;
        if (isFocused && savedCaret !== null) {
          const totalLen = (el.textContent ?? '').length;
          const pos = findTextPosition(el, Math.min(savedCaret, totalLen));
          const sel = window.getSelection();
          if (pos && sel) {
            const range = document.createRange();
            range.setStart(pos.node, pos.offset);
            range.collapse(true);
            sel.removeAllRanges();
            sel.addRange(range);
          }
        }
      }
      lastSyncedRev = revision;
      lastEmittedHtml = html;
    }
  });

  export function focus(pos: 'start' | 'end' = 'end'): void {
    if (!el) return;
    el.focus();
    const sel = window.getSelection();
    if (!sel) return;
    const range = document.createRange();
    range.selectNodeContents(el);
    range.collapse(pos === 'start');
    sel.removeAllRanges();
    sel.addRange(range);
  }

  function findTextPosition(root: HTMLElement, targetOffset: number): { node: Node; offset: number } | null {
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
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

  function getCaretTextOffset(): number | null {
    if (!el) return null;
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

  function syncSlashTrigger(): void {
    if (!allowSlashMenu || disabled || !el || !onSlashChange) return;
    const sel = window.getSelection();
    if (!sel || sel.rangeCount === 0 || !sel.isCollapsed || !el.contains(sel.anchorNode)) {
      lastSlashSpan = null;
      onSlashChange(null);
      return;
    }

    const range = sel.getRangeAt(0);
    const beforeRange = document.createRange();
    beforeRange.selectNodeContents(el);
    beforeRange.setEnd(range.startContainer, range.startOffset);
    const rawBefore = beforeRange.toString();
    const beforeText = rawBefore.replace(/\u00a0/g, ' ');
    const lastSlash = beforeText.lastIndexOf('/');

    if (lastSlash < 0) {
      lastSlashSpan = null;
      onSlashChange(null);
      return;
    }

    // 仅在行首或空白字符后触发 `/`，避免在链接（https://）或日期（2026/12/07）中误触
    if (lastSlash > 0 && !/\s/.test(beforeText[lastSlash - 1])) {
      lastSlashSpan = null;
      onSlashChange(null);
      return;
    }

    const query = beforeText.slice(lastSlash + 1);
    const isStandardQuery = /^[^\s/]{0,20}$/.test(query);
    const isTableDimsQuery = /^[a-zA-Z\u4e00-\u9fa5]+\s+\d{0,2}(?:[\sxX*×]\d{0,2})?$/.test(query);

    if (!isStandardQuery && !isTableDimsQuery) {
      lastSlashSpan = null;
      onSlashChange(null);
      return;
    }

    const rects = range.getClientRects();
    const candidate = rects.length > 0 ? rects[rects.length - 1] : range.getBoundingClientRect();
    const fallbackRect = el.getBoundingClientRect();
    const useFallback = candidate.width === 0 && candidate.height === 0;
    const x = useFallback ? fallbackRect.left : candidate.left;
    const top = useFallback ? fallbackRect.top : candidate.top;
    const y = useFallback ? fallbackRect.bottom : candidate.bottom || candidate.top + 22;

    lastSlashSpan = {
      endOffset: rawBefore.length,
      length: 1 + query.length,
    };
    onSlashChange({ query, rect: { x, y, top } });
  }

  /**
   * 清除当前激活的 `/command` 文本片段，保留块内其余富文本内容并返回清理后的安全 HTML
   */
  export function consumeSlashToken(): string {
    if (!el) return '';
    const liveEnd = getCaretTextOffset();
    const span = lastSlashSpan;

    if (span && span.length > 0) {
      const endOffset = liveEnd ?? span.endOffset;
      const startOffset = Math.max(0, endOffset - span.length);
      const startPos = findTextPosition(el, startOffset);
      const endPos = findTextPosition(el, endOffset);

      if (startPos && endPos) {
        const delRange = document.createRange();
        delRange.setStart(startPos.node, startPos.offset);
        delRange.setEnd(endPos.node, endPos.offset);
        delRange.deleteContents();

        const sel = window.getSelection();
        if (sel && document.activeElement === el) {
          delRange.collapse(true);
          sel.removeAllRanges();
          sel.addRange(delRange);
        }
      }
    }

    lastSlashSpan = null;
    const cleaned = sanitizeInlineHtml(el.innerHTML);
    lastEmittedHtml = cleaned;
    return cleaned;
  }

  function isCaretAtStart(): boolean {
    if (!el) return false;
    const sel = window.getSelection();
    if (!sel || sel.rangeCount === 0 || !sel.isCollapsed) return false;
    const range = sel.getRangeAt(0);
    const probe = document.createRange();
    probe.selectNodeContents(el);
    probe.setEnd(range.startContainer, range.startOffset);
    return probe.toString().length === 0;
  }

  function isCaretAtEnd(): boolean {
    if (!el) return false;
    const sel = window.getSelection();
    if (!sel || sel.rangeCount === 0 || !sel.isCollapsed) return false;
    const range = sel.getRangeAt(0);
    const probe = document.createRange();
    probe.selectNodeContents(el);
    probe.setStart(range.endContainer, range.endOffset);
    return probe.toString().length === 0;
  }

  function splitHtmlAtCaret(): [string, string] {
    if (!el) return ['', ''];
    const sel = window.getSelection();
    if (!sel || sel.rangeCount === 0) {
      return [sanitizeInlineHtml(el.innerHTML), ''];
    }
    const range = sel.getRangeAt(0);

    const beforeRange = document.createRange();
    beforeRange.selectNodeContents(el);
    beforeRange.setEnd(range.startContainer, range.startOffset);
    const beforeFrag = beforeRange.cloneContents();
    const beforeWrap = document.createElement('div');
    beforeWrap.appendChild(beforeFrag);

    const afterRange = document.createRange();
    afterRange.selectNodeContents(el);
    afterRange.setStart(range.endContainer, range.endOffset);
    const afterFrag = afterRange.cloneContents();
    const afterWrap = document.createElement('div');
    afterWrap.appendChild(afterFrag);

    return [sanitizeInlineHtml(beforeWrap.innerHTML), sanitizeInlineHtml(afterWrap.innerHTML)];
  }

  function emitCurrent(): void {
    if (!el) return;
    const cleaned = sanitizeInlineHtml(el.innerHTML);
    lastEmittedHtml = cleaned;
    onChange(cleaned);
  }

  function checkMarkdownShortcut(): boolean {
    if (!allowMarkdownShortcuts || !el) return false;
    const text = (el.textContent ?? '').replace(/\u00a0/g, ' ');

    if (onTransformCodeBlock) {
      const codeFence = text.match(/^```([a-zA-Z0-9_+-]*)\s$/);
      if (codeFence) {
        onTransformCodeBlock(codeFence[1] ?? '');
        return true;
      }
    }

    if (!onTransform) return false;

    const patterns: Array<[RegExp, TextBlockKind]> = [
      [/^###\s(.*)$/, 'h3'],
      [/^##\s(.*)$/, 'h2'],
      [/^#\s(.*)$/, 'h1'],
      [/^(?:- )?\[\]\s(.*)$/, 'todo'],
      [/^- \[ \]\s(.*)$/, 'todo'],
      [/^[-*]\s(.*)$/, 'bullet'],
      [/^1\.\s(.*)$/, 'numbered'],
      [/^>\s(.*)$/, 'quote'],
    ];

    for (const [regex, targetKind] of patterns) {
      const m = text.match(regex);
      if (m) {
        onTransform(targetKind, sanitizeInlineHtml(m[1] ?? ''));
        return true;
      }
    }
    return false;
  }

  /**
   * 实时识别行内反引号包裹语法（`code`），在输入闭合反引号后立即转为 <code> 节点，
   * 并在 <code> 后放置零宽字符文本节点，防止 WebKit 光标被吸附在 <code> 内部
   */
  function convertLiveInlineCode(): boolean {
    if (!el) return false;
    const sel = window.getSelection();
    if (!sel || sel.rangeCount === 0 || !sel.isCollapsed || !el.contains(sel.anchorNode)) {
      return false;
    }
    const anchorNode = sel.anchorNode;
    if (!anchorNode || anchorNode.nodeType !== Node.TEXT_NODE) {
      return false;
    }
    if (anchorNode.parentElement?.closest('code')) {
      return false;
    }

    const textNode = anchorNode as Text;
    const fullText = textNode.data;
    const caretOffset = sel.anchorOffset;
    const before = fullText.slice(0, caretOffset);

    // 匹配光标前刚闭合的 `内容`（排除 ``` 代码块围栏，要求前导非反引号且内容非空）
    const match = before.match(/(^|[^`])`([^`\n]+)`$/);
    if (!match) return false;

    const codeContent = match[2];
    if (!codeContent || codeContent.trim() === '') return false;

    const matchStart = before.length - codeContent.length - 2;
    const prefixText = fullText.slice(0, matchStart);
    const suffixText = fullText.slice(caretOffset);

    const parent = textNode.parentNode;
    if (!parent) return false;

    const frag = document.createDocumentFragment();
    if (prefixText) {
      frag.appendChild(document.createTextNode(prefixText));
    }
    const codeEl = document.createElement('code');
    codeEl.textContent = codeContent;
    frag.appendChild(codeEl);

    const afterNode = document.createTextNode(suffixText.length > 0 ? suffixText : '\u200B');
    frag.appendChild(afterNode);

    parent.replaceChild(frag, textNode);

    const nextRange = document.createRange();
    nextRange.setStart(afterNode, suffixText.length > 0 ? 0 : 1);
    nextRange.collapse(true);
    sel.removeAllRanges();
    sel.addRange(nextRange);
    return true;
  }

  function handleInput(): void {
    if (composing) return;
    if (checkMarkdownShortcut()) {
      lastSlashSpan = null;
      onSlashChange?.(null);
      return;
    }
    convertLiveInlineCode();
    emitCurrent();
    syncSlashTrigger();
  }

  function wrapSelectionInCode(): void {
    const sel = window.getSelection();
    if (!sel || sel.rangeCount === 0 || !el || !el.contains(sel.anchorNode)) return;
    const range = sel.getRangeAt(0);
    const ancestorCode =
      range.commonAncestorContainer.nodeType === Node.ELEMENT_NODE
        ? (range.commonAncestorContainer as HTMLElement).closest('code')
        : range.commonAncestorContainer.parentElement?.closest('code');

    if (ancestorCode && el.contains(ancestorCode)) {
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
      const afterNode = document.createTextNode('\u200B');
      code.after(afterNode);
      const nextRange = document.createRange();
      nextRange.setStart(afterNode, 1);
      nextRange.collapse(true);
      sel.removeAllRanges();
      sel.addRange(nextRange);
    }
    emitCurrent();
  }

  function handleKeyDown(e: KeyboardEvent): void {
    if (composing || isImeConfirmEvent(e, lastCompositionEndAt)) return;

    if (allowSlashMenu && onSlashKeyDown && onSlashKeyDown(e)) {
      e.preventDefault();
      return;
    }

    const mod = (e.metaKey || e.ctrlKey) && !e.altKey;
    // 选中文字后直接按反引号 `，快速包裹为行内等宽代码
    if (!mod && !e.altKey && e.key === '`') {
      const sel = window.getSelection();
      if (sel && !sel.isCollapsed && el && el.contains(sel.anchorNode)) {
        e.preventDefault();
        wrapSelectionInCode();
        return;
      }
    }

    if (mod) {
      const key = e.key.toLowerCase();
      if (key === 'b') {
        e.preventDefault();
        document.execCommand('bold');
        emitCurrent();
        return;
      }
      if (key === 'i') {
        e.preventDefault();
        document.execCommand('italic');
        emitCurrent();
        return;
      }
      if (key === 'u') {
        e.preventDefault();
        document.execCommand('underline');
        emitCurrent();
        return;
      }
      if (e.shiftKey && key === 'x') {
        e.preventDefault();
        document.execCommand('strikeThrough');
        emitCurrent();
        return;
      }
      if (key === 'e') {
        e.preventDefault();
        wrapSelectionInCode();
        return;
      }
    }

    if (e.key === 'Tab' && onTab) {
      e.preventDefault();
      onTab(e.shiftKey);
      return;
    }

    if (e.key === 'Enter' && !e.shiftKey && onEnter) {
      e.preventDefault();
      const [before, after] = splitHtmlAtCaret();
      onEnter(before, after);
      return;
    }

    if (e.key === 'Backspace' && onBackspaceAtStart && isCaretAtStart()) {
      e.preventDefault();
      onBackspaceAtStart();
      return;
    }

    if (e.key === 'ArrowUp' && onNavigate && isCaretAtStart()) {
      e.preventDefault();
      onNavigate('up');
      return;
    }

    if (e.key === 'ArrowDown' && onNavigate && isCaretAtEnd()) {
      e.preventDefault();
      onNavigate('down');
    }
  }

  function handlePaste(e: ClipboardEvent): void {
    const dt = e.clipboardData;
    if (!dt) return;

    // 优先检测剪贴板图片粘贴
    if (onPasteImage) {
      for (const item of Array.from(dt.items)) {
        if (item.type.startsWith('image/')) {
          const file = item.getAsFile();
          if (file) {
            e.preventDefault();
            onPasteImage(file);
            return;
          }
        }
      }
    }

    // 粘贴多行纯文本时按行自动拆块（表格单元格内未传入 onPasteMultiline，仍压为单行）
    e.preventDefault();
    const rawHtml = dt.getData('text/html');
    const plain = dt.getData('text/plain');
    if (onPasteMultiline && /\r?\n/.test(plain)) {
      const [beforeHtml, afterHtml] = splitHtmlAtCaret();
      const lines = plain.replace(/\r\n/g, '\n').split('\n');
      lastSlashSpan = null;
      onSlashChange?.(null);
      onPasteMultiline(beforeHtml, afterHtml, lines);
      return;
    }
    if (rawHtml && !plain.includes('\n')) {
      const clean = sanitizeInlineHtml(rawHtml);
      document.execCommand('insertHTML', false, clean);
    } else {
      document.execCommand('insertText', false, plain.replace(/\r?\n/g, ' '));
    }
    emitCurrent();
  }
</script>

<div
  bind:this={el}
  use:initHtml={html}
  contenteditable={!disabled}
  role="textbox"
  tabindex={disabled ? -1 : 0}
  aria-multiline="false"
  data-placeholder={placeholder}
  class="rich-editable {className}"
  onfocus={() => onFocus?.()}
  oncompositionstart={() => {
    composing = true;
  }}
  oncompositionend={(e) => {
    composing = false;
    lastCompositionEndAt = e.timeStamp;
    handleInput();
  }}
  oninput={handleInput}
  onkeydown={handleKeyDown}
  onkeyup={(e) => {
    if (allowSlashMenu && (e.key === 'ArrowLeft' || e.key === 'ArrowRight' || e.key === 'Home' || e.key === 'End')) {
      syncSlashTrigger();
    }
  }}
  onclick={() => {
    if (allowSlashMenu) syncSlashTrigger();
  }}
  onpaste={handlePaste}
></div>
