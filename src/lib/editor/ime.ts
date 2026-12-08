/**
 * 检测 Enter 等快捷键是否属于中文/日文/韩文输入法（IME）选词确认事件。
 * 兼容 Safari / macOS / iOS WKWebView 的 WebKit bug 165004（compositionend 先于 keydown 触发）。
 */
export function isImeConfirmEvent(
  event: KeyboardEvent,
  lastCompositionEndAt: number | null
): boolean {
  if (event.isComposing || event.keyCode === 229) {
    return true;
  }
  if (lastCompositionEndAt !== null && Math.abs(event.timeStamp - lastCompositionEndAt) < 50) {
    return true;
  }
  return false;
}
