<script lang="ts">
  import { sanitizeInlineHtml } from '../editor/markdown';
  import type { TextBlockKind } from '../types';

  interface Props {
    html: string;
    revision: number;
    placeholder?: string;
    disabled?: boolean;
    className?: string;
    allowMarkdownShortcuts?: boolean;
    onChange: (html: string) => void;
    onFocus?: () => void;
    onEnter?: (beforeHtml: string, afterHtml: string) => void;
    onBackspaceAtStart?: () => void;
    onNavigate?: (dir: 'up' | 'down') => void;
    onTransform?: (kind: TextBlockKind, restHtml: string) => void;
    onPasteImage?: (file: File) => void;
    onTab?: (shift: boolean) => void;
  }

  let {
    html,
    revision,
    placeholder = '',
    disabled = false,
    className = '',
    allowMarkdownShortcuts = false,
    onChange,
    onFocus,
    onEnter,
    onBackspaceAtStart,
    onNavigate,
    onTransform,
    onPasteImage,
    onTab,
  }: Props = $props();

  let el = $state<HTMLDivElement | null>(null);
  let composing = false;
  let lastSyncedRev = -1;
  let lastEmittedHtml = '';

  $effect(() => {
    if (!el) return;
    // 仅在切换笔记/块类型或外部主动同步时刷新 DOM，避免中文输入时光标跳动
    const needSync = revision !== lastSyncedRev || (document.activeElement !== el && html !== lastEmittedHtml);
    if (needSync) {
      el.innerHTML = html;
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
    if (!allowMarkdownShortcuts || !onTransform || !el) return false;
    const text = (el.textContent ?? '').replace(/\u00a0/g, ' ');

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

  function handleInput(): void {
    if (composing) return;
    if (checkMarkdownShortcut()) return;
    emitCurrent();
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
    } else if (!range.collapsed) {
      const code = document.createElement('code');
      code.textContent = range.toString();
      range.deleteContents();
      range.insertNode(code);
      range.setStartAfter(code);
      range.collapse(true);
      sel.removeAllRanges();
      sel.addRange(range);
    }
    emitCurrent();
  }

  function handleKeyDown(e: KeyboardEvent): void {
    if (composing || e.isComposing) return;

    const mod = e.metaKey || e.ctrlKey;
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

    // 粘贴纯文本或消毒后的轻量行内格式，避免带入外部杂乱字号与背景色
    e.preventDefault();
    const rawHtml = dt.getData('text/html');
    const plain = dt.getData('text/plain');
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
  oncompositionend={() => {
    composing = false;
    handleInput();
  }}
  oninput={handleInput}
  onkeydown={handleKeyDown}
  onpaste={handlePaste}
></div>
