/** @public */
export const LOCALES = ['ja', 'en'] as const;
export type Locale = (typeof LOCALES)[number];

export function parseLocale(value: string | null): Locale | null {
  return LOCALES.find((locale) => locale === value) ?? null;
}

export function chooseLocale(input: {
  saved: Locale | null;
  browserLanguage: string | undefined;
}): Locale {
  return input.saved ?? (/^ja(-|$)/i.test(input.browserLanguage ?? '') ? 'ja' : 'en');
}
