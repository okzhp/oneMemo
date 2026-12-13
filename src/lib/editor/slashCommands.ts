export type SlashCommandId =
  | 'table'
  | 'h1'
  | 'h2'
  | 'h3'
  | 'todo'
  | 'bullet'
  | 'numbered'
  | 'quote'
  | 'code'
  | 'divider'
  | 'image';

export interface TableDimensions {
  rows: number;
  cols: number;
}

export interface SlashTriggerPayload {
  query: string;
  rect: { x: number; y: number; top: number };
}

export interface SlashCommandItem {
  id: SlashCommandId;
  command: string;
  label: string;
  description: string;
  keywords: string[];
  hasSubPicker?: boolean;
}

export interface SlashMatchResult {
  items: SlashCommandItem[];
  parsedTableDims: TableDimensions | null;
}

export const MIN_TABLE_ROWS = 1;
export const MAX_TABLE_ROWS = 10;
export const MIN_TABLE_COLS = 1;
export const MAX_TABLE_COLS = 8;

const SLASH_USAGE_STORAGE_KEY = 'onememo_slash_usage_v1';

export type SlashUsageMap = Partial<Record<SlashCommandId, number>>;

export function loadSlashUsage(): SlashUsageMap {
  try {
    const raw = localStorage.getItem(SLASH_USAGE_STORAGE_KEY);
    if (!raw) return {};
    const parsed = JSON.parse(raw) as Record<string, unknown>;
    const out: SlashUsageMap = {};
    for (const cmd of SLASH_COMMANDS) {
      const count = parsed[cmd.id];
      if (typeof count === 'number' && Number.isFinite(count) && count > 0) {
        out[cmd.id] = Math.floor(count);
      }
    }
    return out;
  } catch {
    return {};
  }
}

export function recordSlashUsage(id: SlashCommandId, prev?: SlashUsageMap): SlashUsageMap {
  const base = prev ? { ...prev } : loadSlashUsage();
  base[id] = (base[id] ?? 0) + 1;
  try {
    localStorage.setItem(SLASH_USAGE_STORAGE_KEY, JSON.stringify(base));
  } catch {
    // ignore storage errors
  }
  return base;
}

export const SLASH_COMMANDS: SlashCommandItem[] = [
  {
    id: 'table',
    command: '/table',
    label: '表格',
    description: '插入交互式表格，支持快捷选择行列数',
    keywords: ['table', 'tab', 'tbl', 'bg', 'biaoge', '表格'],
    hasSubPicker: true,
  },
  {
    id: 'todo',
    command: '/todo',
    label: '待办清单',
    description: '可勾选的任务列表项',
    keywords: ['todo', 'check', 'checklist', 'db', 'daiban', '待办', '清单'],
  },
  {
    id: 'h1',
    command: '/h1',
    label: '一级标题',
    description: '大号主标题（H1）',
    keywords: ['h1', 'heading1', 'title', 'bt', 'biaoti', '大标题', '一级标题', '标题'],
  },
  {
    id: 'h2',
    command: '/h2',
    label: '二级标题',
    description: '章节副标题（H2）',
    keywords: ['h2', 'heading2', 'subtitle', 'fbt', 'fubiaoti', '副标题', '二级标题'],
  },
  {
    id: 'h3',
    command: '/h3',
    label: '三级标题',
    description: '小节标题（H3）',
    keywords: ['h3', 'heading3', 'xbt', 'xiaobiaoti', '小标题', '三级标题'],
  },
  {
    id: 'bullet',
    command: '/bullet',
    label: '无序列表',
    description: '圆点项目符号列表',
    keywords: ['bullet', 'ul', 'list', 'lb', 'liebiao', '无序列表', '列表'],
  },
  {
    id: 'numbered',
    command: '/numbered',
    label: '有序列表',
    description: '自动递增编号列表',
    keywords: ['numbered', 'num', 'ol', 'bh', 'bianhao', '有序列表', '编号'],
  },
  {
    id: 'quote',
    command: '/quote',
    label: '引用',
    description: '强调摘录或批注引用块',
    keywords: ['quote', 'blockquote', 'yy', 'yinyong', '引用'],
  },
  {
    id: 'code',
    command: '/code',
    label: '代码块',
    description: '等宽字体代码片段，支持缩进与复制',
    keywords: ['code', 'codeblock', 'pre', 'dm', 'daima', '代码', '代码块'],
  },
  {
    id: 'divider',
    command: '/divider',
    label: '分隔线',
    description: '插入水平分隔线（---）',
    keywords: ['divider', 'hr', 'line', 'fgx', 'fengexian', '分隔线', '分割线', '---'],
  },
  {
    id: 'image',
    command: '/image',
    label: '图片',
    description: '选择并离线保存本地图片',
    keywords: ['image', 'img', 'pic', 'tp', 'tupian', '图片'],
  },
];

export function clampTableDims(rows: number, cols: number): TableDimensions {
  return {
    rows: Math.min(MAX_TABLE_ROWS, Math.max(MIN_TABLE_ROWS, Math.round(rows))),
    cols: Math.min(MAX_TABLE_COLS, Math.max(MIN_TABLE_COLS, Math.round(cols))),
  };
}

/**
 * 解析形如 `table 3x4`、`tab 4*3`、`table 3 4`、`表格3x3` 的行列简写
 */
function extractTableQueryAndDims(rawQuery: string): {
  term: string;
  dims: TableDimensions | null;
} {
  const trimmed = rawQuery.trim();
  if (!trimmed) {
    return { term: '', dims: null };
  }

  // 支持 `table 3x4` / `tab 3*4` / `tab 3 4` / `table3x4`
  const m = trimmed.match(/^([a-zA-Z\u4e00-\u9fa5]+)\s*(\d{1,2})\s*[xX*×\s]\s*(\d{1,2})$/);
  if (m) {
    const base = m[1].toLowerCase();
    const rows = Number(m[2]);
    const cols = Number(m[3]);
    const tableCmd = SLASH_COMMANDS[0];
    const matchesTable = tableCmd.keywords.some((kw) => kw.startsWith(base) || base === kw);
    if (matchesTable && Number.isFinite(rows) && Number.isFinite(cols)) {
      return { term: base, dims: clampTableDims(rows, cols) };
    }
  }

  return { term: trimmed.toLowerCase(), dims: null };
}

/**
 * 按精确匹配 > 主命令前缀 > 别名/中文前缀 > 中文子串 匹配斜杠快捷命令，
 * 同匹配度（及无关键词展开时）按使用频率降序排列，默认顺序兜底。
 * 英文/拼音仅做前缀匹配，避免如 `photo` 误匹配 `/to` 等跨词串味。
 */
export function matchSlashCommands(rawQuery: string, usage: SlashUsageMap = {}): SlashMatchResult {
  const { term, dims } = extractTableQueryAndDims(rawQuery);
  if (!term) {
    const sorted = SLASH_COMMANDS.map((item, idx) => ({
      item,
      idx,
      freq: usage[item.id] ?? 0,
    }))
      .sort((a, b) => b.freq - a.freq || a.idx - b.idx)
      .map((entry) => entry.item);
    return { items: sorted, parsedTableDims: null };
  }

  const isAsciiQuery = /^[a-z0-9]+$/i.test(term);
  const scored: Array<{ item: SlashCommandItem; score: number; freq: number; idx: number }> = [];

  for (let idx = 0; idx < SLASH_COMMANDS.length; idx += 1) {
    const item = SLASH_COMMANDS[idx];
    const cmdName = item.command.slice(1).toLowerCase();
    const labelLower = item.label.toLowerCase();
    let score = 0;

    if (cmdName === term || labelLower === term || item.keywords.includes(term)) {
      score = 100;
    } else if (cmdName.startsWith(term)) {
      score = 90;
    } else if (labelLower.startsWith(term) || item.keywords.some((kw) => kw.startsWith(term))) {
      score = 75;
    } else if (
      !isAsciiQuery &&
      (labelLower.includes(term) || item.keywords.some((kw) => kw.includes(term)))
    ) {
      score = 50;
    }

    if (score > 0) {
      scored.push({ item, score, freq: usage[item.id] ?? 0, idx });
    }
  }

  scored.sort((a, b) => b.score - a.score || b.freq - a.freq || a.idx - b.idx);
  return {
    items: scored.map((entry) => entry.item),
    parsedTableDims: dims,
  };
}
