import { memoApi } from './api';
import { extractNoteMeta } from './editor/markdown';
import type { BackupBundle, Note } from './types';

function sanitizeFilename(raw: string): string {
  const cleaned = raw
    .replace(/[\\/:*?"<>|]/g, '_')
    .replace(/\s+/g, ' ')
    .trim()
    .slice(0, 60);
  return cleaned || 'oneMemo';
}

function triggerBlobDownload(filename: string, content: string, mimeType: string): void {
  const blob = new Blob([content], { type: mimeType });
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = filename;
  document.body.appendChild(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

async function exportTextFile(filename: string, content: string, mimeType: string): Promise<string> {
  if (memoApi.isNative()) {
    const savedPath = await memoApi.saveExportFile(filename, content);
    if (savedPath) return savedPath;
  }
  triggerBlobDownload(filename, content, mimeType);
  return `浏览器下载目录/${filename}`;
}

/** 导出单条备忘录为 Markdown (.md)，返回实际保存路径 */
export async function downloadNoteAsMarkdown(note: Note): Promise<string> {
  const meta = extractNoteMeta(note.content);
  const filename = `${sanitizeFilename(meta.title)}.md`;
  return exportTextFile(filename, note.content, 'text/markdown;charset=utf-8');
}

/** 导出单条备忘录为纯文本 (.txt)，返回实际保存路径 */
export async function downloadNoteAsText(note: Note): Promise<string> {
  const meta = extractNoteMeta(note.content);
  const lines = note.content.replace(/\r\n/g, '\n').split('\n');
  const out: string[] = [];
  let inCode = false;
  let fenceLen = 3;

  for (const line of lines) {
    if (inCode) {
      const closeMatch = line.match(/^(`{3,})\s*$/);
      if (closeMatch && closeMatch[1].length >= fenceLen) {
        inCode = false;
      } else {
        out.push(line);
      }
      continue;
    }
    const openMatch = line.match(/^(`{3,})\s*([^\s`]*)\s*$/);
    if (openMatch) {
      inCode = true;
      fenceLen = openMatch[1].length;
      continue;
    }
    out.push(
      line
        .replace(/^#{1,3}\s+/, '')
        .replace(/^- \[x\]\s?/i, '[已完成] ')
        .replace(/^- \[ \]\s?/i, '[待办] ')
        .replace(/<\/?u>/gi, '')
        .replace(/(\*\*|~~|\*|`)/g, '')
    );
  }

  const filename = `${sanitizeFilename(meta.title)}.txt`;
  return exportTextFile(filename, out.join('\n'), 'text/plain;charset=utf-8');
}

/** 导出全库 JSON 备份包，返回实际保存路径 */
export async function downloadBackupBundle(bundle: BackupBundle): Promise<string> {
  const dateStr = new Date(bundle.exported_at).toISOString().slice(0, 10);
  const filename = `oneMemo-backup-${dateStr}.json`;
  return exportTextFile(
    filename,
    JSON.stringify(bundle, null, 2),
    'application/json;charset=utf-8'
  );
}

/** 解析并校验用户选择的 JSON 备份文件 */
export async function parseBackupFile(file: File): Promise<BackupBundle> {
  const text = await file.text();
  const parsed = JSON.parse(text) as Partial<BackupBundle>;
  if (!Array.isArray(parsed.folders) || !Array.isArray(parsed.notes)) {
    throw new Error('备份文件格式无效');
  }
  return {
    schema_version: typeof parsed.schema_version === 'number' ? parsed.schema_version : 1,
    exported_at: typeof parsed.exported_at === 'number' ? parsed.exported_at : Date.now(),
    folders: parsed.folders,
    notes: parsed.notes,
    attachments: Array.isArray(parsed.attachments) ? parsed.attachments : [],
  };
}
