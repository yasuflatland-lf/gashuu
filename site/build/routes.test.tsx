import { spawnSync } from 'node:child_process';
import { mkdtempSync, readdirSync, readFileSync, rmSync, statSync } from 'node:fs';
import { join } from 'node:path';
import { renderToStaticMarkup } from 'react-dom/server';
import { beforeAll, describe, expect, it } from 'vitest';
import { COPY } from '../src/content/index.ts';
import { LEGACY_FEATURE_IDS } from '../src/content/legacyFeatureId.ts';
import { FEATURE_IDS } from '../src/domain/demo.ts';
import { LOCALES } from '../src/domain/locale.ts';
import {
  LATEST_RELEASE_URL,
  localePath,
  SITE_BASE,
  SITE_ORIGIN,
  sitePath,
} from '../src/domain/site.ts';
import { sampleRelease } from '../src/testing/sampleRelease.ts';
import { LandingPage } from '../src/ui/LandingPage.tsx';
import { verifyOutput } from './verifyOutput.ts';

const files = ['en/index.html', 'index.html', 'ja/index.html'];
function build(mode: 'required' | 'optional', response: 'release' | 'offline') {
  const required = mode === 'required';
  const failure = response === 'offline';
  const dir = mkdtempSync('node_modules/routes-');
  const token = 'private-fixture-value';
  try {
    const result = spawnSync(
      process.execPath,
      [
        '--import',
        new URL('../src/testing/fixtureFetch.ts', import.meta.url).href,
        'node_modules/astro/bin/astro.mjs',
        'build',
        '--outDir',
        dir,
      ],
      {
        env: {
          ...process.env,
          GITHUB_TOKEN: token,
          SITE_REQUIRE_RELEASE: required ? '1' : '0',
          FIXTURE_FAILURE: failure ? '1' : '',
          ASTRO_TELEMETRY_DISABLED: '1',
        },
        encoding: 'utf8',
        timeout: 90000,
      },
    );
    const log = result.stdout + result.stderr;
    expect(log).not.toContain(token);
    expect(result.status, log).toBe(required && failure ? 1 : 0);
    expect(log.match(/fixture release request/g), log).toHaveLength(1);
    if (required && failure) {
      expect(log).toMatch(/SITE_REQUIRE_RELEASE=1 but no release could be loaded: .*offline/);
      return new Map<string, string>();
    }
    verifyOutput(dir, token);
    const paths = readdirSync(dir, { recursive: true, encoding: 'utf8' })
      .filter((path) => path.endsWith('.html'))
      .sort();
    expect(paths).toEqual(files);
    const pages = new Map(paths.map((path) => [path, readFileSync(join(dir, path), 'utf8')]));
    for (const html of pages.values()) {
      expect(html).not.toContain('<astro-island');
      for (const [, attrs, inline] of html.matchAll(/<script\b([^>]*)>(.*?)<\/script>/gis)) {
        expect(inline).not.toContain('react.transitional.element');
        const src = attrs.match(/\bsrc="([^"]+)"/)?.[1];
        if (!src) continue;
        expect(src.startsWith(SITE_BASE)).toBe(true);
        const script = readFileSync(join(dir, src.slice(SITE_BASE.length)), 'utf8');
        expect(script).not.toContain('react.transitional.element');
      }
    }
    return pages;
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}
it('fails safely when a required release is unavailable', () => {
  build('required', 'offline');
}, 100000);
let fallback: Map<string, string>;
let success: Map<string, string>;
beforeAll(() => {
  success = build('required', 'release');
  fallback = build('optional', 'offline');
}, 200000);

describe.each(files)('%s', (file) => {
  const locale = file === 'en/index.html' ? 'en' : 'ja';
  let html: string;
  beforeAll(() => {
    html = fallback.get(file) ?? '';
  });
  it('renders the existing React body with and without downloads', () => {
    for (const release of [sampleRelease, null]) {
      const output = (release ? success : fallback).get(file) ?? '';
      // React's streaming renderer separates adjacent text nodes with empty comments.
      const body = output
        .match(/<body>(.*?)<\/body>/s)?.[1]
        ?.trim()
        .replaceAll('<!-- -->', '');
      expect(body).toBe(renderToStaticMarkup(<LandingPage locale={locale} release={release} />));
    }
  });
  it('includes the localized heading, credit and all downloads', () => {
    const html = success.get(file) ?? '';
    expect(html.includes('gashuu-site.lang')).toBe(file === 'index.html');
    const english = locale === 'en';
    expect(html.match(/<h1[^>]*>(.*?)<\/h1>/)?.[1]).toBe(
      english ? 'A viewer made for<br/>immersive reading' : '没入感を優先した<br/>ビューアー',
    );
    expect(html.replace(/<[^>]+>/g, '').replaceAll('&amp;', '&')).toContain(
      english
        ? 'Artwork: Pepper&Carrot by David Revoy (CC BY 4.0)'
        : '画面の作品：Pepper&Carrot / David Revoy（CC BY 4.0）',
    );
    for (const url of Object.values(sampleRelease.downloads)) {
      expect(html).toContain(`href="${url}"`);
    }
  });
  it('omits release details on fallback', () => {
    expect(html).not.toContain(sampleRelease.tag);
    expect(html).not.toMatch(/2026年12月6日|December 6, 2026|\.deb/);
  });
  it('serves localized content and stable deep links', () => {
    expect(html).toContain(`<html lang="${locale}"`);
    expect(html).toMatch(/<h1\b/);
    expect(html).toContain('id="reading"');
    expect(html).toContain('id="faq"');
    expect(html).toContain('href="#faq"');
  });

  it('links to the app, both languages and existing public assets under one base', () => {
    for (const route of ['app', 'ja', 'en']) {
      expect(html).toMatch(new RegExp(`<a [^>]*href="/gashuu/${route}/"`));
    }
    expect(html).not.toContain('/gashuu/gashuu/');
    const assets = html.match(/\/gashuu\/assets\/[\w./-]+/g) ?? [];
    expect(assets.length).toBeGreaterThan(0);
    for (const url of new Set(assets)) {
      const path = new URL(url.replace('/gashuu/', '../public/'), import.meta.url);
      expect(statSync(path).isFile()).toBe(true);
    }
  });

  it('sends all three platform links to the latest release when data is missing', () => {
    const links = [...html.matchAll(/<a [^>]*href="([^"]+)"[^>]*>(macOS|Windows|Linux)<\/a>/g)];
    expect(links.map(([, href, name]) => [name, href])).toEqual([
      ['macOS', LATEST_RELEASE_URL],
      ['Windows', LATEST_RELEASE_URL],
      ['Linux', LATEST_RELEASE_URL],
    ]);
    expect(html).not.toContain('/releases/download/');
  });

  it('renders the reading titles in feature order', () => {
    const reading = html.match(/<section id="reading".*?<\/section>/s)?.[0] ?? '';
    const titles = [...reading.matchAll(/<h3\b[^>]*>(.*?)<\/h3>/g)].map((match) => match[1]);
    const columns = COPY[locale].reading.columns;
    expect(titles).toEqual(
      FEATURE_IDS.map(
        (id) => columns.find((column) => LEGACY_FEATURE_IDS[column.id] === id)?.title,
      ),
    );
  });
  it('orders localized metadata, the root-only redirect and browser assets', () => {
    const page = { locale, choosesLanguage: file === 'index.html' };
    const copy = COPY[locale];
    const canonical = SITE_ORIGIN + localePath(locale);
    const redirect = html.match(/<script>.*?<\/script>/s)?.[0] ?? '';
    expect(Boolean(redirect)).toBe(page.choosesLanguage);
    if (redirect) expect(redirect).toContain('gashuu-site.lang');
    expect(html).toContain(`<html lang="${locale}">`);
    const style = html.match(/<link rel="stylesheet" href="\/gashuu\/_astro\/[^"]+\.css">/)?.[0];
    const script = html.match(
      /<script type="module" src="\/gashuu\/_astro\/[^"]+\.js"><\/script>/,
    )?.[0];
    expect(style).toBeDefined();
    expect(script).toBeDefined();
    expect(html).not.toContain('<style');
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
      '</head>',
    ];
    let previous = -1;
    for (const tag of tags) {
      const position = html.indexOf(tag);
      expect(position, tag).toBeGreaterThan(previous);
      previous = position;
    }
  });
});
