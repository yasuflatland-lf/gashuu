import type { Locale } from '../src/domain/locale.ts';
import { LOCALES } from '../src/domain/locale.ts';
import { localePath } from '../src/domain/site.ts';

export type PageSpec = Readonly<{
  outputFile: string;
  locale: Locale;
  canonicalPath: string;
  choosesLanguage: boolean;
}>;

export const PAGES: readonly PageSpec[] = [
  {
    outputFile: 'index.html',
    locale: 'ja',
    canonicalPath: localePath('ja'),
    choosesLanguage: true,
  },
  ...LOCALES.map((locale) => ({
    outputFile: `${locale}/index.html`,
    locale,
    canonicalPath: localePath(locale),
    choosesLanguage: false,
  })),
];
