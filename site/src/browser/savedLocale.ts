import { type Locale, parseLocale } from '../domain/locale.ts';

const key = 'gashuu-site.lang';

export function readSavedLocale(getStorage: () => Storage): Locale | null {
  try {
    return parseLocale(getStorage().getItem(key));
  } catch {
    return null;
  }
}

export function saveLocale(getStorage: () => Storage, locale: Locale): void {
  try {
    getStorage().setItem(key, locale);
  } catch {
    // The link still works when the browser blocks storage.
  }
}
