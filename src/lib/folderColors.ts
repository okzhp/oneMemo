export interface FolderColorPreset {
  id: string;
  label: string;
  value: string;
}

/** 内置文件夹配色（兼顾浅色与深色模式清晰辨识度） */
export const FOLDER_COLOR_PRESETS: FolderColorPreset[] = [
  { id: 'amber', label: '琥珀橙', value: '#f59e0b' },
  { id: 'blue', label: '晴空蓝', value: '#3b82f6' },
  { id: 'emerald', label: '翡翠绿', value: '#10b981' },
  { id: 'rose', label: '玫瑰红', value: '#f43f5e' },
  { id: 'violet', label: '紫罗兰', value: '#8b5cf6' },
  { id: 'cyan', label: '青碧色', value: '#06b6d4' },
  { id: 'pink', label: '樱花粉', value: '#ec4899' },
  { id: 'slate', label: '石墨灰', value: '#64748b' },
];

export const DEFAULT_FOLDER_COLOR = FOLDER_COLOR_PRESETS[0].value;
