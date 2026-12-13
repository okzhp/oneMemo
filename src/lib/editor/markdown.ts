import type { CodeBlock, DividerBlock, EditorBlock, ImageBlock, NoteMeta, TableBlock, TextBlock } from '../types';

let blockCounter = 0;
export function nextBlockId(): string {
  blockCounter += 1;
  return `blk_${Date.now().toString(36)}_${blockCounter}`;
}

export function escapeHtml(raw: string): string {
  return raw
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}

function unescapeHtml(raw: string): string {
  return raw
    .replace(/&quot;/g, '"')
    .replace(/&gt;/g, '>')
    .replace(/&lt;/g, '<')
    .replace(/&amp;/g, '&');
}

/**
 * 严格白名单清理行内 HTML，仅保留苹果备忘录风格支持的轻量语义标签，防止粘贴污染和 XSS
 */
export function sanitizeInlineHtml(dirty: string): string {
  if (!dirty) return '';
  if (typeof document === 'undefined') return dirty;

  const tpl = document.createElement('template');
  tpl.innerHTML = dirty;

  const cleanNode = (node: Node): string => {
    if (node.nodeType === Node.TEXT_NODE) {
      return escapeHtml((node.textContent ?? '').replace(/\u200B/g, ''));
    }
    if (node.nodeType !== Node.ELEMENT_NODE) {
      return '';
    }
    const el = node as HTMLElement;
    const tag = el.tagName.toLowerCase();
    const inner = Array.from(el.childNodes).map(cleanNode).join('');

    switch (tag) {
      case 'b':
      case 'strong':
        return inner ? `<strong>${inner}</strong>` : '';
      case 'i':
      case 'em':
        return inner ? `<em>${inner}</em>` : '';
      case 'u':
        return inner ? `<u>${inner}</u>` : '';
      case 's':
      case 'del':
      case 'strike':
        return inner ? `<s>${inner}</s>` : '';
      case 'code':
        return inner ? `<code>${inner}</code>` : '';
      case 'a': {
        const href = (el.getAttribute('href') ?? '').trim();
        if (/^https?:\/\//i.test(href) || /^mailto:/i.test(href)) {
          return `<a href="${escapeHtml(href)}" target="_blank" rel="noopener noreferrer">${inner || escapeHtml(href)}</a>`;
        }
        return inner;
      }
      case 'br':
        return '';
      default:
        return inner;
    }
  };

  return Array.from(tpl.content.childNodes).map(cleanNode).join('');
}

/**
 * 将 Markdown 行内语法（**加粗**、*斜体*、<u>下划线</u>、~~删除线~~、`代码`、[文](链)）转为安全行内 HTML
 */
export function inlineMarkdownToHtml(md: string): string {
  if (!md) return '';

  // 先保护 `code` 片段
  const codeSlots: string[] = [];
  let text = md.replace(/`([^`]+)`/g, (_m, code: string) => {
    const idx = codeSlots.length;
    codeSlots.push(`<code>${escapeHtml(code)}</code>`);
    return `\u0000CODE_${idx}\u0000`;
  });

  // 保护 <u>...</u>
  const underlineSlots: string[] = [];
  text = text.replace(/<u>([\s\S]*?)<\/u>/gi, (_m, inner: string) => {
    const idx = underlineSlots.length;
    underlineSlots.push(`<u>${inlineMarkdownToHtml(inner)}</u>`);
    return `\u0000U_${idx}\u0000`;
  });

  text = escapeHtml(text);

  // Markdown 链接 [text](url)
  text = text.replace(
    /\[([^\]]+)\]\((https?:\/\/[^\s)]+)\)/g,
    '<a href="$2" target="_blank" rel="noopener noreferrer">$1</a>'
  );

  // 删除线 ~~text~~
  text = text.replace(/~~([^~]+)~~/g, '<s>$1</s>');

  // 加粗 **text**
  text = text.replace(/\*\*([^*]+)\*\*/g, '<strong>$1</strong>');

  // 斜体 *text*
  text = text.replace(/\*([^*]+)\*/g, '<em>$1</em>');

  // 还原 <u> 与 <code>
  text = text.replace(/\u0000U_(\d+)\u0000/g, (_m, idx: string) => underlineSlots[Number(idx)] ?? '');
  text = text.replace(/\u0000CODE_(\d+)\u0000/g, (_m, idx: string) => codeSlots[Number(idx)] ?? '');

  return text;
}

/**
 * 将安全行内 HTML 还原为干净的 Markdown 文本，便于 SQLite 存储与全文检索
 */
export function inlineHtmlToMarkdown(html: string): string {
  if (!html) return '';
  if (typeof document === 'undefined') {
    return unescapeHtml(html.replace(/<[^>]+>/g, ''));
  }

  const tpl = document.createElement('template');
  tpl.innerHTML = html;

  const toMd = (node: Node): string => {
    if (node.nodeType === Node.TEXT_NODE) {
      return (node.textContent ?? '').replace(/\u00a0/g, ' ').replace(/\u200B/g, '');
    }
    if (node.nodeType !== Node.ELEMENT_NODE) return '';

    const el = node as HTMLElement;
    const tag = el.tagName.toLowerCase();
    const inner = Array.from(el.childNodes).map(toMd).join('');

    switch (tag) {
      case 'b':
      case 'strong':
        return inner ? `**${inner}**` : '';
      case 'i':
      case 'em':
        return inner ? `*${inner}*` : '';
      case 'u':
        return inner ? `<u>${inner}</u>` : '';
      case 's':
      case 'del':
      case 'strike':
        return inner ? `~~${inner}~~` : '';
      case 'code':
        return inner ? `\`${inner}\`` : '';
      case 'a': {
        const href = el.getAttribute('href') ?? '';
        if (!href) return inner;
        return `[${inner || href}](${href})`;
      }
      case 'br':
        return '';
      default:
        return inner;
    }
  };

  return Array.from(tpl.content.childNodes).map(toMd).join('').trimEnd();
}

export function stripHtmlToText(html: string): string {
  return unescapeHtml(html.replace(/<[^>]+>/g, ''))
    .replace(/\u00a0/g, ' ')
    .replace(/\u200B/g, '');
}

function splitUnescapedPipes(raw: string): string[] {
  const cells: string[] = [];
  let current = '';
  for (let i = 0; i < raw.length; i += 1) {
    const ch = raw[i];
    if (ch === '\\' && raw[i + 1] === '|') {
      current += '|';
      i += 1;
      continue;
    }
    if (ch === '|') {
      cells.push(current);
      current = '';
      continue;
    }
    current += ch;
  }
  cells.push(current);
  return cells;
}

function splitTableRow(line: string): string[] {
  const trimmed = line.trim().replace(/^\|/, '').replace(/(?<!\\)\|$/, '');
  return splitUnescapedPipes(trimmed).map((cell) => inlineMarkdownToHtml(cell.trim()));
}

function isTableSeparator(line: string): boolean {
  return /^\s*(?:\|(?:\s*:?-{2,}:?\s*\|)+|(?:\s*:?-{2,}:?\s*\|)+\s*:?-{2,}:?\s*\|?)\s*$/.test(line);
}

/**
 * 将 Markdown 文档解析为可编辑块列表（支持多级标题、待办、列表、引用、代码块、表格、图片）
 */
export function markdownToBlocks(content: string): EditorBlock[] {
  const lines = (content || '').replace(/\r\n/g, '\n').split('\n');
  const blocks: EditorBlock[] = [];
  let i = 0;

  while (i < lines.length) {
    const line = lines[i];

    // 围栏代码块识别（支持 ``` 或更长反引号围栏）
    const fenceMatch = line.match(/^(`{3,})\s*([^\s`]*)\s*$/);
    if (fenceMatch) {
      const fence = fenceMatch[1];
      const language = fenceMatch[2] ?? '';
      const codeLines: string[] = [];
      i += 1;
      const closeRe = new RegExp('^`{' + fence.length + ',}\\s*$');
      while (i < lines.length && !closeRe.test(lines[i])) {
        codeLines.push(lines[i]);
        i += 1;
      }
      if (i < lines.length) {
        i += 1; // 跳过结束围栏
      }
      blocks.push({
        id: nextBlockId(),
        type: 'code',
        language,
        code: codeLines.join('\n'),
      } satisfies CodeBlock);
      continue;
    }

    // GFM 表格识别
    if (
      line.trim().startsWith('|') &&
      i + 1 < lines.length &&
      isTableSeparator(lines[i + 1])
    ) {
      const rows: string[][] = [splitTableRow(line)];
      i += 2;
      while (i < lines.length && lines[i].trim().startsWith('|')) {
        rows.push(splitTableRow(lines[i]));
        i += 1;
      }
      const colCount = Math.max(1, ...rows.map((r) => r.length));
      const normalized = rows.map((r) => {
        const copy = [...r];
        while (copy.length < colCount) copy.push('');
        return copy;
      });
      blocks.push({
        id: nextBlockId(),
        type: 'table',
        rows: normalized,
      } satisfies TableBlock);
      continue;
    }

    // 水平分隔线（--- / *** / ___）
    if (/^\s*(?:-{3,}|\*{3,}|_{3,})\s*$/.test(line)) {
      blocks.push({ id: nextBlockId(), type: 'divider' } satisfies DividerBlock);
      i += 1;
      continue;
    }

    // 图片块：![alt|size](src)
    const imgMatch = line.trim().match(/^!\[([^\]]*)\]\(([^)]+)\)$/);
    if (imgMatch) {
      const rawAlt = imgMatch[1] ?? '';
      const [altPart, sizePart] = rawAlt.split('|');
      const size = sizePart === 'sm' || sizePart === 'full' ? sizePart : 'md';
      blocks.push({
        id: nextBlockId(),
        type: 'image',
        alt: altPart ?? '',
        src: imgMatch[2],
        size,
      } satisfies ImageBlock);
      i += 1;
      continue;
    }

    // 多级标题 H1 / H2 / H3
    const h3 = line.match(/^###\s+(.*)$/);
    if (h3) {
      blocks.push({ id: nextBlockId(), type: 'h3', html: inlineMarkdownToHtml(h3[1]) });
      i += 1;
      continue;
    }
    const h2 = line.match(/^##\s+(.*)$/);
    if (h2) {
      blocks.push({ id: nextBlockId(), type: 'h2', html: inlineMarkdownToHtml(h2[1]) });
      i += 1;
      continue;
    }
    const h1 = line.match(/^#\s*(.*)$/);
    if (h1 && (line.startsWith('# ') || line === '#')) {
      blocks.push({ id: nextBlockId(), type: 'h1', html: inlineMarkdownToHtml(h1[1]) });
      i += 1;
      continue;
    }

    // 待办清单
    const todo = line.match(/^- \[([ xX])\]\s?(.*)$/);
    if (todo) {
      blocks.push({
        id: nextBlockId(),
        type: 'todo',
        checked: todo[1].toLowerCase() === 'x',
        html: inlineMarkdownToHtml(todo[2]),
      });
      i += 1;
      continue;
    }

    // 无序列表
    const bullet = line.match(/^[-*]\s+(.*)$/);
    if (bullet) {
      blocks.push({ id: nextBlockId(), type: 'bullet', html: inlineMarkdownToHtml(bullet[1]) });
      i += 1;
      continue;
    }

    // 有序列表
    const numbered = line.match(/^\d+\.\s+(.*)$/);
    if (numbered) {
      blocks.push({ id: nextBlockId(), type: 'numbered', html: inlineMarkdownToHtml(numbered[1]) });
      i += 1;
      continue;
    }

    // 引用
    const quote = line.match(/^>\s?(.*)$/);
    if (quote) {
      blocks.push({ id: nextBlockId(), type: 'quote', html: inlineMarkdownToHtml(quote[1]) });
      i += 1;
      continue;
    }

    // 普通段落（跳过表格/标题间的孤立多余空行时仍保留空段落支持）
    if (line === '' && blocks.length > 0 && blocks[blocks.length - 1].type === 'table') {
      i += 1;
      continue;
    }

    blocks.push({
      id: nextBlockId(),
      type: 'p',
      html: inlineMarkdownToHtml(line),
    } satisfies TextBlock);
    i += 1;
  }

  if (blocks.length === 0) {
    blocks.push({ id: nextBlockId(), type: 'h1', html: '' });
    blocks.push({ id: nextBlockId(), type: 'p', html: '' });
  } else if (blocks.length === 1 && blocks[0].type === 'h1') {
    blocks.push({ id: nextBlockId(), type: 'p', html: '' });
  }

  return blocks;
}

/**
 * 将块列表序列化回干净的 Markdown 文本
 */
export function blocksToMarkdown(blocks: EditorBlock[]): string {
  let numSeq = 0;
  const lines: string[] = [];

  for (const block of blocks) {
    if (block.type !== 'numbered') {
      numSeq = 0;
    }

    switch (block.type) {
      case 'h1':
        lines.push(`# ${inlineHtmlToMarkdown(block.html)}`);
        break;
      case 'h2':
        lines.push(`## ${inlineHtmlToMarkdown(block.html)}`);
        break;
      case 'h3':
        lines.push(`### ${inlineHtmlToMarkdown(block.html)}`);
        break;
      case 'todo':
        lines.push(`- [${block.checked ? 'x' : ' '}] ${inlineHtmlToMarkdown(block.html)}`);
        break;
      case 'bullet':
        lines.push(`- ${inlineHtmlToMarkdown(block.html)}`);
        break;
      case 'numbered':
        numSeq += 1;
        lines.push(`${numSeq}. ${inlineHtmlToMarkdown(block.html)}`);
        break;
      case 'quote':
        lines.push(`> ${inlineHtmlToMarkdown(block.html)}`);
        break;
      case 'p':
        lines.push(inlineHtmlToMarkdown(block.html));
        break;
      case 'code': {
        const backtickRuns = block.code.match(/`{3,}/g) ?? [];
        const maxTicks = backtickRuns.reduce((m, s) => Math.max(m, s.length), 2);
        const fence = '`'.repeat(Math.max(3, maxTicks + 1));
        const lang = block.language.trim();
        lines.push(`${fence}${lang}`);
        if (block.code.length > 0) {
          lines.push(block.code);
        }
        lines.push(fence);
        break;
      }
      case 'divider':
        lines.push('---');
        break;
      case 'image': {
        const metaAlt = block.size === 'md' ? block.alt : `${block.alt}|${block.size}`;
        lines.push(`![${metaAlt}](${block.src})`);
        break;
      }
      case 'table': {
        const rows = block.rows;
        if (rows.length === 0) break;
        const cols = Math.max(1, rows[0].length);
        const encodeRow = (r: string[]) =>
          `| ${r.map((cell) => inlineHtmlToMarkdown(cell).replace(/\|/g, '\\|')).join(' | ')} |`;
        lines.push(encodeRow(rows[0]));
        lines.push(`| ${Array.from({ length: cols }, () => '---').join(' | ')} |`);
        for (let rIdx = 1; rIdx < rows.length; rIdx += 1) {
          lines.push(encodeRow(rows[rIdx]));
        }
        break;
      }
    }
  }

  return lines.join('\n');
}

/**
 * 将块列表序列化为干净、语义化的标准 HTML，供剪贴板带格式复制使用（兼容 Word / 飞书 / Notion / Apple Notes 等）
 */
export function blocksToRichHtml(
  blocks: EditorBlock[],
  resolveImgSrc?: (src: string) => string
): string {
  const out: string[] = [];
  let i = 0;

  while (i < blocks.length) {
    const blk = blocks[i];

    if (blk.type === 'bullet') {
      const items: string[] = [];
      while (i < blocks.length && blocks[i].type === 'bullet') {
        items.push(`<li>${(blocks[i] as TextBlock).html || '<br>'}</li>`);
        i += 1;
      }
      out.push(`<ul>${items.join('')}</ul>`);
      continue;
    }

    if (blk.type === 'numbered') {
      const items: string[] = [];
      while (i < blocks.length && blocks[i].type === 'numbered') {
        items.push(`<li>${(blocks[i] as TextBlock).html || '<br>'}</li>`);
        i += 1;
      }
      out.push(`<ol>${items.join('')}</ol>`);
      continue;
    }

    if (blk.type === 'todo') {
      const items: string[] = [];
      while (i < blocks.length && blocks[i].type === 'todo') {
        const todo = blocks[i] as TextBlock;
        const prefix = todo.checked ? '☑ ' : '☐ ';
        const inner = todo.checked && todo.html ? `<s>${todo.html}</s>` : todo.html || '<br>';
        items.push(`<li>${prefix}${inner}</li>`);
        i += 1;
      }
      out.push(`<ul style="list-style:none;padding-left:0;">${items.join('')}</ul>`);
      continue;
    }

    switch (blk.type) {
      case 'h1':
        out.push(`<h1>${blk.html || '<br>'}</h1>`);
        break;
      case 'h2':
        out.push(`<h2>${blk.html || '<br>'}</h2>`);
        break;
      case 'h3':
        out.push(`<h3>${blk.html || '<br>'}</h3>`);
        break;
      case 'quote':
        out.push(`<blockquote><p>${blk.html || '<br>'}</p></blockquote>`);
        break;
      case 'p':
        out.push(`<p>${blk.html || '<br>'}</p>`);
        break;
      case 'divider':
        out.push('<hr>');
        break;
      case 'code': {
        const langAttr = blk.language.trim()
          ? ` class="language-${escapeHtml(blk.language.trim())}"`
          : '';
        out.push(`<pre><code${langAttr}>${escapeHtml(blk.code)}</code></pre>`);
        break;
      }
      case 'image': {
        const resolved = resolveImgSrc ? resolveImgSrc(blk.src) : blk.src;
        out.push(`<p><img src="${escapeHtml(resolved)}" alt="${escapeHtml(blk.alt)}"></p>`);
        break;
      }
      case 'table': {
        const rowsHtml = blk.rows
          .map(
            (r) =>
              `<tr>${r.map((cell) => `<td style="border:1px solid #d4d4d8;padding:6px 10px;">${cell || '<br>'}</td>`).join('')}</tr>`
          )
          .join('');
        out.push(`<table style="border-collapse:collapse;"><tbody>${rowsHtml}</tbody></table>`);
        break;
      }
    }
    i += 1;
  }

  return out.join('');
}

/**
 * 提取备忘录列表展示所需的首行标题、次行摘要、待办进度、表格/图片标记与链接
 */
export function extractNoteMeta(content: string): NoteMeta {
  const lines = (content || '').replace(/\r\n/g, '\n').split('\n');
  let title = '';
  let summary = '';
  let totalTodos = 0;
  let doneTodos = 0;
  let hasTable = false;
  let hasImage = false;
  let hasCode = false;
  let charCount = 0;
  let inCodeFence = false;
  let codeFenceLen = 3;

  for (let i = 0; i < lines.length; i += 1) {
    const line = lines[i];
    const raw = line.trim();

    if (inCodeFence) {
      const closeMatch = line.match(/^(`{3,})\s*$/);
      if (closeMatch && closeMatch[1].length >= codeFenceLen) {
        inCodeFence = false;
        continue;
      }
      if (raw) {
        charCount += raw.replace(/\s/g, '').length;
        if (!title) {
          title = raw;
        } else if (!summary) {
          summary = raw;
        }
      }
      continue;
    }

    const openFence = line.match(/^(`{3,})\s*([^\s`]*)\s*$/);
    if (openFence) {
      inCodeFence = true;
      codeFenceLen = openFence[1].length;
      hasCode = true;
      continue;
    }

    if (!raw) continue;

    if (isTableSeparator(raw)) {
      hasTable = true;
      continue;
    }

    if (/^(?:-{3,}|\*{3,}|_{3,})$/.test(raw)) {
      continue;
    }

    if (/^!\[[^\]]*\]\([^)]+\)$/.test(raw)) {
      hasImage = true;
      if (title && !summary) summary = '[图片]';
      continue;
    }

    const todoMatch = raw.match(/^- \[([ xX])\]\s*(.*)$/);
    if (todoMatch) {
      totalTodos += 1;
      const done = todoMatch[1].toLowerCase() === 'x';
      if (done) doneTodos += 1;
      const cleanTodo = stripMarkdownDecorators(todoMatch[2]);
      charCount += cleanTodo.replace(/\s/g, '').length;
      if (!title) {
        title = cleanTodo;
      } else if (!summary && cleanTodo) {
        summary = `${done ? '✓ ' : '○ '}${cleanTodo}`;
      }
      continue;
    }

    if (raw.startsWith('|') && raw.endsWith('|')) {
      hasTable = true;
      const cleanCells = splitUnescapedPipes(raw.slice(1, -1))
        .map((c) => stripMarkdownDecorators(c.trim()))
        .filter(Boolean)
        .join(' · ');
      charCount += cleanCells.replace(/\s/g, '').length;
      if (title && !summary && cleanCells) {
        summary = cleanCells;
      }
      continue;
    }

    const plain = stripMarkdownDecorators(
      raw
        .replace(/^#{1,3}\s*/, '')
        .replace(/^[-*]\s+/, '')
        .replace(/^\d+\.\s+/, '')
        .replace(/^>\s?/, '')
    );
    charCount += plain.replace(/\s/g, '').length;

    if (!title && plain) {
      title = plain;
    } else if (!summary && plain) {
      summary = plain;
    }
  }

  return {
    title: title || '新建备忘录',
    summary: summary || (hasCode ? '[代码块]' : ''),
    totalTodos,
    doneTodos,
    hasTable,
    hasImage,
    hasCode,
    charCount,
  };
}

/**
 * 判断备忘录内容是否实质为空（无文本、无图片、无表格、无代码块）
 */
export function isNoteContentEmpty(content: string): boolean {
  const blocks = markdownToBlocks(content);
  return blocks.every((blk) => {
    if (
      blk.type === 'image' ||
      blk.type === 'table' ||
      blk.type === 'code' ||
      blk.type === 'divider'
    ) {
      return false;
    }
    return stripHtmlToText(blk.html).trim() === '';
  });
}

function stripMarkdownDecorators(line: string): string {
  return line
    .replace(/\[([^\]]+)\]\((https?:\/\/[^\s)]+)\)/g, '$1')
    .replace(/<\/?u>/gi, '')
    .replace(/(\*\*|~~|\*|`)/g, '')
    .trim();
}
