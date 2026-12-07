import { memoApi } from '../api';

const MAX_IMAGE_WIDTH = 1440;
const JPEG_QUALITY = 0.84;

export interface ProcessedImage {
  src: string;
  alt: string;
  width: number;
  height: number;
}

/**
 * 将本地/剪贴板图片压缩为轻量化格式，并通过 Rust 附件表离线落盘；
 * 返回 `attachment://<id>` 引用（或 Web 预览时的压缩 data URI）
 */
export async function processAndStoreImage(noteId: string, file: File): Promise<ProcessedImage> {
  const dataUrl = await readFileAsDataUrl(file);
  const { compressedBase64, mimeType, width, height } = await compressImage(dataUrl, file.type);

  const att = await memoApi.saveAttachment({
    note_id: noteId,
    mime_type: mimeType,
    data_base64: compressedBase64,
    width,
    height,
  });

  const alt = file.name ? file.name.replace(/\.[^.]+$/, '') : '图片';
  return {
    src: `attachment://${att.id}`,
    alt,
    width,
    height,
  };
}

const attachmentCache = new Map<string, string>();

/**
 * 解析图片地址：支持直接 data/http URL 与本地 `attachment://<id>` SQLite 附件
 */
export async function resolveImageSrc(src: string): Promise<string> {
  if (!src.startsWith('attachment://')) {
    return src;
  }
  const id = src.slice('attachment://'.length);
  const cached = attachmentCache.get(id);
  if (cached) return cached;

  const att = await memoApi.getAttachment(id);
  if (!att) return '';
  const resolved = `data:${att.mime_type};base64,${att.data_base64}`;
  attachmentCache.set(id, resolved);
  return resolved;
}

/**
 * 清理本地不再被引用的 `attachment://<id>` 附件与内存缓存
 */
export async function deleteStoredAttachment(src: string): Promise<void> {
  if (!src.startsWith('attachment://')) return;
  const id = src.slice('attachment://'.length);
  attachmentCache.delete(id);
  try {
    await memoApi.deleteAttachment(id);
  } catch {
    // 忽略孤立附件清理失败，不影响主编辑流程
  }
}

function readFileAsDataUrl(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result ?? ''));
    reader.onerror = () => reject(new Error('读取图片文件失败'));
    reader.readAsDataURL(file);
  });
}

function compressImage(
  dataUrl: string,
  originalMime: string
): Promise<{ compressedBase64: string; mimeType: string; width: number; height: number }> {
  return new Promise((resolve, reject) => {
    const img = new Image();
    img.onload = () => {
      const scale = img.naturalWidth > MAX_IMAGE_WIDTH ? MAX_IMAGE_WIDTH / img.naturalWidth : 1;
      const width = Math.max(1, Math.round(img.naturalWidth * scale));
      const height = Math.max(1, Math.round(img.naturalHeight * scale));

      const canvas = document.createElement('canvas');
      canvas.width = width;
      canvas.height = height;
      const ctx = canvas.getContext('2d');
      if (!ctx) {
        const fallbackBase64 = dataUrl.split(',')[1] ?? '';
        resolve({
          compressedBase64: fallbackBase64,
          mimeType: originalMime || 'image/png',
          width,
          height,
        });
        return;
      }

      ctx.drawImage(img, 0, 0, width, height);
      const outputMime = originalMime === 'image/png' ? 'image/png' : 'image/jpeg';
      const outUrl =
        outputMime === 'image/png'
          ? canvas.toDataURL('image/png')
          : canvas.toDataURL('image/jpeg', JPEG_QUALITY);
      const base64 = outUrl.split(',')[1] ?? '';
      resolve({ compressedBase64: base64, mimeType: outputMime, width, height });
    };
    img.onerror = () => reject(new Error('无法解析该图片格式'));
    img.src = dataUrl;
  });
}
