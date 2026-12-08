/**
 * 轻量平台检测，用于在 macOS 与 Windows 间展示符合各自系统习惯的快捷键文案（⌘ vs Ctrl）
 */
export function isMacPlatform(): boolean {
  if (typeof navigator === 'undefined') return false;
  const nav = navigator as Navigator & { userAgentData?: { platform?: string } };
  const platform = nav.userAgentData?.platform || navigator.platform || navigator.userAgent || '';
  return /mac|iphone|ipad|ipod/i.test(platform);
}

export const MOD_LABEL = isMacPlatform() ? '⌘' : 'Ctrl+';
export const SHIFT_MOD_LABEL = isMacPlatform() ? '⌘⇧' : 'Ctrl+Shift+';
