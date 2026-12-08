import { escapeHtml } from './markdown';

const KEYWORDS = new Set([
  // JS / TS / Java / C / C++ / C#
  'const', 'let', 'var', 'function', 'return', 'if', 'else', 'for', 'while', 'do', 'switch', 'case',
  'break', 'continue', 'default', 'try', 'catch', 'finally', 'throw', 'new', 'class', 'extends',
  'implements', 'interface', 'type', 'enum', 'namespace', 'import', 'export', 'from', 'as', 'async',
  'await', 'yield', 'typeof', 'instanceof', 'in', 'of', 'void', 'delete', 'this', 'super', 'static',
  'public', 'private', 'protected', 'readonly', 'abstract', 'override', 'package', 'final', 'struct',
  'union', 'typedef', 'sizeof', 'extern', 'inline', 'virtual', 'template', 'typename', 'using',
  // Python
  'def', 'elif', 'pass', 'lambda', 'with', 'assert', 'raise', 'global', 'nonlocal', 'del', 'and',
  'or', 'not', 'is', 'match',
  // Rust
  'fn', 'mut', 'pub', 'mod', 'use', 'crate', 'impl', 'trait', 'where', 'loop', 'move', 'ref',
  'unsafe', 'dyn', 'self', 'Self',
  // Go
  'func', 'go', 'defer', 'chan', 'select', 'range', 'fallthrough', 'map',
  // SQL
  'SELECT', 'FROM', 'WHERE', 'INSERT', 'INTO', 'VALUES', 'UPDATE', 'SET', 'DELETE', 'CREATE',
  'TABLE', 'ALTER', 'DROP', 'INDEX', 'JOIN', 'LEFT', 'RIGHT', 'INNER', 'OUTER', 'ON', 'GROUP',
  'ORDER', 'BY', 'HAVING', 'LIMIT', 'OFFSET', 'DISTINCT', 'UNION', 'ALL', 'AS', 'AND', 'OR', 'NOT',
  'NULL', 'IS', 'IN', 'LIKE', 'EXISTS', 'PRIMARY', 'KEY', 'FOREIGN', 'REFERENCES', 'CASE', 'WHEN',
  'THEN', 'ELSE', 'END', 'BEGIN', 'COMMIT', 'ROLLBACK',
  'select', 'from', 'where', 'insert', 'into', 'values', 'update', 'set', 'create', 'table',
  'alter', 'drop', 'index', 'join', 'left', 'right', 'inner', 'outer', 'group', 'order', 'having',
  'limit', 'offset', 'distinct', 'primary', 'key', 'foreign', 'references', 'when', 'then', 'end',
  // Shell
  'echo', 'fi', 'then', 'elif', 'done', 'esac', 'local', 'source', 'exit', 'trap', 'shift',
]);

const LITERALS = new Set([
  'true', 'false', 'null', 'undefined', 'NaN', 'Infinity',
  'True', 'False', 'None', 'nil', 'NULL', 'TRUE', 'FALSE',
]);

const BUILTIN_TYPES = new Set([
  'string', 'number', 'boolean', 'any', 'unknown', 'never', 'object', 'symbol', 'bigint',
  'int', 'int8', 'int16', 'int32', 'int64', 'uint', 'uint8', 'uint16', 'uint32', 'uint64',
  'i8', 'i16', 'i32', 'i64', 'i128', 'isize', 'u8', 'u16', 'u32', 'u64', 'u128', 'usize',
  'f32', 'f64', 'float', 'double', 'char', 'bool', 'str', 'byte', 'rune', 'error',
  'String', 'Vec', 'Option', 'Result', 'Box', 'Arc', 'Rc', 'HashMap', 'HashSet',
  'Promise', 'Array', 'Record', 'Map', 'Set', 'Error', 'Date', 'RegExp', 'JSON', 'Math', 'Console',
  'TEXT', 'INTEGER', 'REAL', 'BLOB', 'VARCHAR', 'INT', 'BIGINT', 'BOOLEAN', 'TIMESTAMP',
]);

function span(cls: string, raw: string): string {
  return `<span class="${cls}">${escapeHtml(raw)}</span>`;
}

function highlightMarkup(code: string): string {
  const tokenRe =
    /(<!--[\s\S]*?-->)|(<\/?[A-Za-z][\w:-]*)|(\/?>)|([A-Za-z_:][\w:.-]*(?=\s*=))|("[^"]*"|'[^']*')/g;
  let out = '';
  let last = 0;
  for (const m of code.matchAll(tokenRe)) {
    const idx = m.index ?? 0;
    if (idx > last) out += escapeHtml(code.slice(last, idx));
    const [full, comment, tag, close, attr, str] = m;
    if (comment) out += span('tok-comment', comment);
    else if (tag) out += span('tok-keyword', tag);
    else if (close) out += span('tok-op', close);
    else if (attr) out += span('tok-prop', attr);
    else if (str) out += span('tok-string', str);
    else out += escapeHtml(full);
    last = idx + full.length;
  }
  if (last < code.length) out += escapeHtml(code.slice(last));
  return out;
}

function highlightCss(code: string): string {
  const tokenRe =
    /(\/\*[\s\S]*?\*\/)|("[^"\n]*"|'[^'\n]*')|(@[a-zA-Z-]+)|(--[a-zA-Z0-9_-]+)|([a-zA-Z-]+(?=\s*:))|(#[0-9a-fA-F]{3,8}\b)|(\b\d+(?:\.\d+)?(?:px|rem|em|vh|vw|dvh|%|ms|s|deg|fr)?\b)|([.#][a-zA-Z_-][\w-]*)/g;
  let out = '';
  let last = 0;
  for (const m of code.matchAll(tokenRe)) {
    const idx = m.index ?? 0;
    if (idx > last) out += escapeHtml(code.slice(last, idx));
    const [full, comment, str, atRule, cssVar, prop, hex, num, selector] = m;
    if (comment) out += span('tok-comment', comment);
    else if (str) out += span('tok-string', str);
    else if (atRule) out += span('tok-keyword', atRule);
    else if (cssVar || prop) out += span('tok-prop', full);
    else if (hex || num) out += span('tok-number', full);
    else if (selector) out += span('tok-fn', selector);
    else out += escapeHtml(full);
    last = idx + full.length;
  }
  if (last < code.length) out += escapeHtml(code.slice(last));
  return out;
}

function highlightJson(code: string): string {
  const tokenRe =
    /("(?:\\.|[^"\\])*"(?=\s*:))|("(?:\\.|[^"\\])*")|(\b(?:true|false|null)\b)|(-?\b\d+(?:\.\d+)?(?:[eE][+-]?\d+)?\b)/g;
  let out = '';
  let last = 0;
  for (const m of code.matchAll(tokenRe)) {
    const idx = m.index ?? 0;
    if (idx > last) out += escapeHtml(code.slice(last, idx));
    const [full, key, str, lit, num] = m;
    if (key) out += span('tok-prop', key);
    else if (str) out += span('tok-string', str);
    else if (lit || num) out += span('tok-number', full);
    else out += escapeHtml(full);
    last = idx + full.length;
  }
  if (last < code.length) out += escapeHtml(code.slice(last));
  return out;
}

/**
 * 零依赖轻量代码语法高亮器，支持常见编程语言及未指定语言时的智能通用高亮
 */
export function highlightCode(code: string, rawLanguage = ''): string {
  if (!code) return '';
  const lang = rawLanguage.trim().toLowerCase();

  if (lang === 'plaintext' || lang === 'text' || lang === 'txt') {
    return escapeHtml(code);
  }
  if (lang === 'html' || lang === 'xml' || lang === 'svg' || lang === 'svelte' || lang === 'vue') {
    return highlightMarkup(code);
  }
  if (lang === 'css' || lang === 'scss' || lang === 'less') {
    return highlightCss(code);
  }
  if (lang === 'json' || lang === 'jsonc') {
    return highlightJson(code);
  }

  // 通用编程语法词法扫描：注释、字符串、装饰器/宏、属性键、数字、函数名、关键字与类型
  const tokenRe =
    /(\/\*[\s\S]*?\*\/|\/\/[^\n]*|(?<![A-Za-z0-9_])#[^\n]*|--[^\n]*)|("""[\s\S]*?"""|'''[\s\S]*?'''|"(?:\\.|[^"\\\n])*"|'(?:\\.|[^'\\\n])*'|`(?:\\.|[^`\\])*`)|(@[A-Za-z_]\w*|\b[A-Za-z_]\w*!)|(\b0[xXbBoO][\da-fA-F_]+\b|\b\d+(?:\.\d+)?(?:[eE][+-]?\d+)?\b)|(\b[A-Za-z_]\w*(?=\s*\())|(\b[A-Za-z_]\w*\b)|(===|!==|=>|->|::|<=|>=|&&|\|\|)/g;

  let out = '';
  let last = 0;

  for (const m of code.matchAll(tokenRe)) {
    const idx = m.index ?? 0;
    if (idx > last) {
      out += escapeHtml(code.slice(last, idx));
    }
    const [full, comment, str, decorator, num, fnName, ident, op] = m;

    if (comment) {
      out += span('tok-comment', comment);
    } else if (str) {
      // JSON / YAML 键名样式优先识别（后跟冒号）
      const after = code.slice(idx + full.length);
      if (str.startsWith('"') && /^\s*:/.test(after)) {
        out += span('tok-prop', str);
      } else {
        out += span('tok-string', str);
      }
    } else if (decorator) {
      out += span('tok-prop', decorator);
    } else if (num) {
      out += span('tok-number', num);
    } else if (fnName) {
      if (KEYWORDS.has(fnName)) {
        out += span('tok-keyword', fnName);
      } else {
        out += span('tok-fn', fnName);
      }
    } else if (ident) {
      if (KEYWORDS.has(ident)) {
        out += span('tok-keyword', ident);
      } else if (LITERALS.has(ident)) {
        out += span('tok-number', ident);
      } else if (BUILTIN_TYPES.has(ident) || /^[A-Z][A-Za-z0-9_]*$/.test(ident)) {
        out += span('tok-type', ident);
      } else {
        out += escapeHtml(ident);
      }
    } else if (op) {
      out += span('tok-op', op);
    } else {
      out += escapeHtml(full);
    }

    last = idx + full.length;
  }

  if (last < code.length) {
    out += escapeHtml(code.slice(last));
  }

  return out;
}
