import type { ThemePreference } from './types';

const STORAGE_KEY = 'onememo-color-scheme';

export function getSavedTheme(): ThemePreference {
  try {
    const val = localStorage.getItem(STORAGE_KEY);
    if (val === 'light' || val === 'dark') {
      return val;
    }
  } catch {
    // ignore storage access errors
  }
  return 'system';
}

export function resolveEffectiveTheme(pref: ThemePreference): 'light' | 'dark' {
  if (pref === 'light' || pref === 'dark') return pref;
  if (typeof window !== 'undefined' && window.matchMedia?.('(prefers-color-scheme: dark)').matches) {
    return 'dark';
  }
  return 'light';
}

export function applyThemePreference(pref: ThemePreference): void {
  const meta = document.querySelector<HTMLMetaElement>('meta[name="color-scheme"]');
  if (meta) {
    meta.setAttribute('content', pref === 'system' ? 'light dark' : pref);
  }

  try {
    if (pref === 'system') {
      localStorage.removeItem(STORAGE_KEY);
    } else {
      localStorage.setItem(STORAGE_KEY, pref);
    }
  } catch {
    // ignore storage access errors
  }
}

export function listenThemeStorageSync(onUpdate: (pref: ThemePreference) => void): () => void {
  const handler = (event: StorageEvent) => {
    if (event.key !== STORAGE_KEY) return;
    const pref = getSavedTheme();
    applyThemePreference(pref);
    onUpdate(pref);
  };
  window.addEventListener('storage', handler);
  return () => window.removeEventListener('storage', handler);
}
