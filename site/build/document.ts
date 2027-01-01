import type { SiteCopy } from '../src/content/copy.ts';
import type { Locale } from '../src/domain/locale.ts';
import { LOCALES } from '../src/domain/locale.ts';
import { localePath, SITE_ORIGIN, sitePath } from '../src/domain/site.ts';
import type { PageSpec } from './pages.ts';

const ogLocales: Record<Locale, string> = { ja: 'ja_JP', en: 'en_US' };

function escapeHtml(value: string): string {
  return value
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;')
    .replaceAll("'", '&#39;');
}

export function renderDocument(input: {
  page: PageSpec;
  copy: SiteCopy;
  body: string;
  assets: Readonly<{ styles: readonly string[]; scripts: readonly string[] }>;
  inlineHeadScript?: string;
}): string {
  const { page, copy, body, assets, inlineHeadScript } = input;
  if (page.choosesLanguage !== (inlineHeadScript !== undefined)) {
    throw new Error('Provide inlineHeadScript exactly when choosesLanguage is true');
  }

  const title = escapeHtml(copy.meta.title);
  const description = escapeHtml(copy.meta.description);
  const canonical = escapeHtml(SITE_ORIGIN + page.canonicalPath);
  const head = [
    '<meta charset="UTF-8">',
    '<meta name="viewport" content="width=device-width, initial-scale=1.0">',
    `<title>${title}</title>`,
    `<meta name="description" content="${description}">`,
    ...(inlineHeadScript === undefined ? [] : [`<script>${inlineHeadScript}</script>`]),
    `<link rel="canonical" href="${canonical}">`,
    ...LOCALES.map(
      (locale) =>
        `<link rel="alternate" hreflang="${locale}" href="${SITE_ORIGIN}${localePath(locale)}">`,
    ),
    `<link rel="alternate" hreflang="x-default" href="${SITE_ORIGIN}${sitePath('')}">`,
    '<meta property="og:type" content="website">',
    '<meta property="og:site_name" content="gashuu">',
    `<meta property="og:title" content="${title}">`,
    `<meta property="og:description" content="${description}">`,
    `<meta property="og:url" content="${canonical}">`,
    `<meta property="og:locale" content="${ogLocales[page.locale]}">`,
    ...LOCALES.filter((locale) => locale !== page.locale).map(
      (locale) => `<meta property="og:locale:alternate" content="${ogLocales[locale]}">`,
    ),
    `<meta property="og:image" content="${SITE_ORIGIN}${sitePath('assets/share.jpg')}">`,
    '<meta property="og:image:width" content="995">',
    '<meta property="og:image:height" content="521">',
    '<meta name="twitter:card" content="summary_large_image">',
    `<link rel="icon" type="image/svg+xml" href="${sitePath('assets/logo-mark.svg')}">`,
    `<link rel="icon" type="image/svg+xml" href="${sitePath('assets/logo-mark-light.svg')}" media="(prefers-color-scheme: light)">`,
    '<link rel="preconnect" href="https://fonts.googleapis.com">',
    '<link rel="preconnect" href="https://fonts.gstatic.com" crossorigin>',
    '<link rel="stylesheet" href="https://fonts.googleapis.com/css2?family=Inter:wght@400;500;700&amp;family=Noto+Sans+JP:wght@400;700&amp;display=swap">',
    ...assets.styles.map((href) => `<link rel="stylesheet" href="${escapeHtml(href)}">`),
    ...assets.scripts.map((src) => `<script type="module" src="${escapeHtml(src)}"></script>`),
  ];

  return `<!doctype html>
<html lang="${page.locale}">
  <head>
    ${head.join('\n    ')}
  </head>
  <body>${body}</body>
</html>`;
}
