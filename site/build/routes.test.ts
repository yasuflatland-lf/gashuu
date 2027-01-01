import { spawnSync } from 'node:child_process';
import { mkdtempSync, readdirSync, readFileSync, rmSync, statSync } from 'node:fs';
import { join } from 'node:path';
import { beforeAll, describe, expect, it } from 'vitest';
import { HERO_COPY } from '../src/content/landing/hero.ts';
import { DEMO_MEDIA } from '../src/content/landing/media.ts';
import { META_COPY } from '../src/content/landing/meta.ts';
import { NAVIGATION_COPY } from '../src/content/landing/navigation.ts';
import { DEMO_IDS } from '../src/domain/demo.ts';
import { LOCALES } from '../src/domain/locale.ts';
import {
  LATEST_RELEASE_URL,
  localePath,
  SITE_BASE,
  SITE_ORIGIN,
  sitePath,
} from '../src/domain/site.ts';
import { sampleRelease } from '../src/testing/sampleRelease.ts';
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
  it('composes the localized landmarks and stable fragments in order', () => {
    for (const page of [html, success.get(file) ?? '']) {
      const ids = Array.from(page.matchAll(/\sid="([^"]+)"/g), (m) => m[1]);
      expect(new Set(ids).size).toBe(ids.length);
      expect(ids).toContain('top');
      expect(page.match(/<\/?(?:header|main|footer)\b/g)).toEqual([
        '<header',
        '</header',
        '<main',
        '</main',
        '<footer',
        '</footer',
      ]);
      const main = page.match(/<main>(.*?)<\/main>/s)?.[1] ?? '';
      expect(Array.from(main.matchAll(/<section\b[^>]*\sid="([^"]+)"/g), (m) => m[1])).toEqual([
        'reading',
        'download',
        'faq',
      ]);
      expect(main).toMatch(/<div id="questions"><\/div>\s*<section id="faq"/);
      expect(page).toContain('<footer id="credits"');
      expect(Array.from(page.matchAll(/<h1\b[^>]*>(.*?)<\/h1>/gs), (m) => m[1])).toEqual([
        HERO_COPY[locale].heading,
      ]);
      const nav = page.match(/<nav\b.*?<\/nav>/s)?.[0] ?? '';
      expect(nav).toContain(`aria-label="${NAVIGATION_COPY[locale].navLabel}"`);
      expect(
        Array.from(nav.matchAll(/href="#([^"]+)"[^>]*>(.*?)<\/a>/g), (m) => [m[1], m[2]]),
      ).toEqual(Object.entries(NAVIGATION_COPY[locale].links));
      expect(page.match(/href="\/gashuu\/app\/"/g)).toHaveLength(2);
      expect(page).toContain('Pepper&amp;Carrot');
      expect(page).toContain('CC BY 4.0');
      expect(Array.from(page.matchAll(/data-feature-trigger="([^"]+)"/g), (m) => m[1])).toEqual([
        'spread',
        'zoom',
        'resume',
      ]);
    }
  });

  it('keeps all four demos poster-only until activation', () => {
    const players = html.split(/<div\s+data-demo-player\b/).slice(1);
    expect(players).toHaveLength(4);
    expect(html.match(/<video\b/g)).toHaveLength(4);
    expect(html).not.toMatch(
      /<source\b|<video\b[^>]*\s(?:src|autoplay)\b|<link\b[^>]*\.(mp4|webm)/i,
    );
    for (const [i, id] of DEMO_IDS.entries()) {
      const player = players[i];
      const media = DEMO_MEDIA[id];
      expect(player).toContain(`data-mp4="${sitePath(media.mp4)}"`);
      expect(player).toContain(`data-webm="${sitePath(media.webm)}"`);
      expect(player).toContain(`src="${sitePath(media.poster)}"`);
      expect(player).toMatch(/<video\b[^>]* preload="none"/);
      expect(player).toContain(`datetime="PT${[12, 5, 4, 8][i]}S"`);
      expect(player).toMatch(/<a\b[^>]*data-demo-fallback[^>]*href="[^"]+\.mp4"/);
    }
  });

  it('uses one fixture release for visible static downloads and footer', () => {
    const page = success.get(file) ?? '';
    expect(page.match(/href="[^"]+\/releases\/tag\/[^"]+"[^>]*>\s*([^<]+)/)?.[1].trim()).toBe(
      sampleRelease.tag,
    );
    expect(page).toContain(`datetime="${sampleRelease.publishedOn}"`);
    expect(page.match(/<div\b[^>]*data-panel\b(?![^>]* hidden)[^>]*>/g)).toHaveLength(3);
    expect(
      Array.from(page.matchAll(/href="([^"]+\/releases\/(?:tag|download)\/[^"]+)"/g), (m) => m[1]),
    ).toEqual([
      sampleRelease.detailsUrl,
      ...Object.values(sampleRelease.downloads),
      sampleRelease.checksumsUrl,
    ]);
    expect(page.match(/\d+\.\d\sMB/g)).toEqual([
      '28.4\u00a0MB',
      '14.6\u00a0MB',
      '42.2\u00a0MB',
      '11.2\u00a0MB',
    ]);
  });

  it('falls back to latest without version, file or checksum links', () => {
    expect(html).toContain(`href="${LATEST_RELEASE_URL}"`);
    expect(html).not.toMatch(/\/releases\/(download|tag)\/|SHA256SUMS|\bv\d+\.\d+\.\d+|\d\sMB/);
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

  it('orders localized metadata, the root-only redirect and browser assets', () => {
    const page = { locale, choosesLanguage: file === 'index.html' };
    const copy = META_COPY[locale];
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
      `<title>${copy.title}</title>`,
      `<meta name="description" content="${copy.description}">`,
      ...(page.choosesLanguage ? [redirect] : []),
      `<link rel="canonical" href="${canonical}">`,
      ...LOCALES.map(
        (locale) =>
          `<link rel="alternate" hreflang="${locale}" href="${SITE_ORIGIN}${localePath(locale)}">`,
      ),
      `<link rel="alternate" hreflang="x-default" href="${SITE_ORIGIN}${sitePath('')}">`,
      '<meta property="og:type" content="website">',
      '<meta property="og:site_name" content="gashuu">',
      `<meta property="og:title" content="${copy.title}">`,
      `<meta property="og:description" content="${copy.description}">`,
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
      'family=Inter:wght@400..700&amp;family=Noto+Sans+JP:wght@400..700&amp;display=swap',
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
