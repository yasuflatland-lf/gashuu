import { expect, it } from 'vitest';
import { COPY } from '../src/content/index.ts';
import { LOCALES } from '../src/domain/locale.ts';
import { localePath, SITE_ORIGIN, sitePath } from '../src/domain/site.ts';
import { renderDocument } from './document.ts';
import { PAGES } from './pages.ts';

const body = '<main>$&</main>';
const assets = { styles: ['a.css?v=1&b=2'], scripts: ['a".js', 'b.js'] };
const inlineHeadScript = 'chooseLanguage();';

it('only redirects from the root and gives it the Japanese canonical URL', () => {
  expect(PAGES).toEqual([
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
  ]);
});

it.each(PAGES)('renders localized metadata and ordered scripts for $outputFile', (page) => {
  const copy = COPY[page.locale];
  const html = renderDocument({
    page,
    copy,
    body,
    assets,
    inlineHeadScript: page.choosesLanguage ? inlineHeadScript : undefined,
  });
  const canonical = SITE_ORIGIN + localePath(page.locale);
  const redirect = `<script>${inlineHeadScript}</script>`;
  expect(html).toContain(`<html lang="${page.locale}">`);
  expect(html).toContain(`<body>${body}</body>`);
  expect(html.includes(redirect)).toBe(page.choosesLanguage);
  const tags = [
    '<meta charset="UTF-8">',
    '<meta name="viewport" content="width=device-width, initial-scale=1.0">',
    `<title>${copy.meta.title}</title>`,
    `<meta name="description" content="${copy.meta.description}">`,
    ...(page.choosesLanguage ? [redirect] : []),
    `<link rel="canonical" href="${canonical}">`,
    ...LOCALES.map(
      (locale) =>
        `<link rel="alternate" hreflang="${locale}" href="${SITE_ORIGIN}${localePath(locale)}">`,
    ),
    `<link rel="alternate" hreflang="x-default" href="${SITE_ORIGIN}${sitePath('')}">`,
    '<meta property="og:type" content="website">',
    '<meta property="og:site_name" content="gashuu">',
    `<meta property="og:title" content="${copy.meta.title}">`,
    `<meta property="og:description" content="${copy.meta.description}">`,
    `<meta property="og:url" content="${canonical}">`,
    `<meta property="og:locale" content="${page.locale === 'ja' ? 'ja_JP' : 'en_US'}">`,
    `<meta property="og:locale:alternate" content="${page.locale === 'ja' ? 'en_US' : 'ja_JP'}">`,
    `<meta property="og:image" content="${SITE_ORIGIN}${sitePath('assets/share.jpg')}">`,
    '<meta property="og:image:width" content="995">',
    '<meta property="og:image:height" content="521">',
    '<meta name="twitter:card" content="summary_large_image">',
    '<link rel="icon" type="image/svg+xml" href="/gashuu/assets/logo-mark.svg">',
    '<link rel="icon" type="image/svg+xml" href="/gashuu/assets/logo-mark-light.svg" media="(prefers-color-scheme: light)">',
    '<link rel="preconnect" href="https://fonts.googleapis.com">',
    '<link rel="preconnect" href="https://fonts.gstatic.com" crossorigin>',
    'family=Inter:wght@400;500;700&amp;family=Noto+Sans+JP:wght@400;700&amp;display=swap',
    '<link rel="stylesheet" href="a.css?v=1&amp;b=2">',
    '<script type="module" src="a&quot;.js"></script>',
    '<script type="module" src="b.js"></script>',
    '</head>',
  ];
  let previous = -1;
  for (const tag of tags) {
    const position = html.indexOf(tag);
    expect(position, tag).toBeGreaterThan(previous);
    previous = position;
  }
});

it('escapes copy in text and attributes while preserving dollar sequences', () => {
  const meta = { title: 'T&<"$&', description: 'D&<"$&' };
  const html = renderDocument({ page: PAGES[1], copy: { ...COPY.ja, meta }, body, assets });
  expect(html).toContain('<title>T&amp;&lt;&quot;$&amp;</title>');
  expect(html).toContain('name="description" content="D&amp;&lt;&quot;$&amp;"');
  expect(html).toContain('property="og:title" content="T&amp;&lt;&quot;$&amp;"');
  expect(html).toContain('property="og:description" content="D&amp;&lt;&quot;$&amp;"');
});

it('requires the redirect on the root page', () => {
  expect(() => renderDocument({ page: PAGES[0], copy: COPY.ja, body, assets })).toThrow();
});

it('rejects a redirect on a localized page', () => {
  expect(() =>
    renderDocument({ page: PAGES[1], copy: COPY.ja, body, assets, inlineHeadScript }),
  ).toThrow();
});
