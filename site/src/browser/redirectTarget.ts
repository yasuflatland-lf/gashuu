import type { Locale } from '../domain/locale.ts';
import { localePath } from '../domain/site.ts';

export function redirectTarget(
  locale: Locale,
  url: { search: string; hash: string },
): string | null {
  return locale === 'en' ? localePath(locale) + url.search + url.hash : null;
}
