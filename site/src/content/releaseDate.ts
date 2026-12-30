import type { Locale } from '../domain/locale.ts';

export function formatReleaseDate(publishedOn: string, locale: Locale): string {
  return new Intl.DateTimeFormat(locale, { dateStyle: 'long', timeZone: 'UTC' }).format(
    new Date(publishedOn),
  );
}
