import { expect, test } from 'vitest';
import { LOCALES } from '@/domain/locale.ts';
import { LATEST_RELEASE_URL } from '@/domain/site.ts';
import { renderAstro } from '@/testing/renderAstro.ts';
import { sampleDownloadsCopy } from '@/testing/sampleLandingCopy.ts';
import { sampleRelease } from '@/testing/sampleRelease.ts';
import { buildTailwindCss } from '../../../build/buildTailwindCss.ts';
import Download from './Download.astro';

const release = {
  ...sampleRelease,
  sizes: { macos: 26411164, windows: 12682374, linux: 16255480, deb: 11525636 },
};

function hrefs(html: string) {
  return Array.from(html.matchAll(/<a\b[^>]* href="([^"]+)"/g), (match) => match[1]);
}

function content(html: string) {
  return html
    .replace(/<[^>]+>/g, '')
    .replaceAll('&amp;', '&')
    .trim();
}

test('generates theme rules for every spacing utility rendered by Download in both locales', async () => {
  const spacing = new Set<string>();
  for (const locale of LOCALES) {
    for (const snapshot of [release, null]) {
      const html = await renderAstro(Download, { props: { locale, release: snapshot } });
      for (const [, classes] of html.matchAll(/\sclass="([^"]*)"/g)) {
        for (const token of classes.split(/\s+/)) {
          if (/(^|:)!?-?(?:[pm][xytrblse]?|gap)-/.test(token)) spacing.add(token);
        }
      }
    }
  }

  expect(spacing.size).toBeGreaterThan(0);
  const css = await buildTailwindCss('src/landing/foundation/theme.css', {
    'src/landing/download/Download.astro': [...spacing].join(' '),
  });
  const selectors = new Set(
    [...css.matchAll(/\.((?:\\.|[\w-])+)(?=[\s,{:])/g)].map(([, name]) =>
      name.replace(/\\(.)/g, '$1'),
    ),
  );
  const missing = [...spacing].filter((token) => !selectors.has(token));
  expect(missing, 'Download spacing utilities without CSS rules').toEqual([]);
});

test('renders the platform selector hook and its module script', async () => {
  const html = await renderAstro(Download, { props: { locale: 'en', release } });
  expect(html).toMatch(/<div\b[^>]*\sdata-platform-selector(?=[\s=>])/);
  const script = html.match(/<script\b[^>]*\bsrc="[^"]*Download\.astro\?[^"]*"[^>]*>/)?.[0];
  expect(script ?? '').toContain('type="module"');
});

test.each(LOCALES)(
  'renders localized release and accessible static downloads in %s',
  async (locale) => {
    const copy = sampleDownloadsCopy[locale];
    const html = await renderAstro(Download, { props: { locale, release } });
    expect(html).toContain('id="download"');
    expect(content(html)).toContain(copy.heading);
    const anchors: string[] = html.match(/<a\b[^>]*>.*?<\/a>/gs) ?? [];
    expect(hrefs(html)).toEqual([
      release.detailsUrl,
      ...Object.values(release.downloads),
      '/gashuu/app/',
    ]);
    const releaseRow = html.match(/<div[^>]*>\s*<a\b/)?.[0];
    expect(releaseRow).toContain('text-[0.8125rem]');
    expect(releaseRow).toContain('@max-wide:text-[0.75rem]');
    expect(anchors[4]).toContain('text-[0.8125rem]');
    expect(content(anchors[0])).toContain(release.tag);
    expect(content(anchors[0])).toContain(copy.releaseDetails);
    expect(html).toContain('datetime="2026-12-06"');
    expect(content(html)).toContain(locale === 'ja' ? '2026年12月6日' : 'December 6, 2026');
    const group = html.match(/<div[^>]+role="group"[^>]*>/)?.[0];
    expect(group).toContain(' hidden');
    expect(group).toContain('flex flex-wrap');
    expect(group).toContain(`aria-label="${copy.platformSelectorLabel}"`);
    const buttons = html.match(/<button\b[^>]*>.*?<\/button>/gs) ?? [];
    expect(buttons).toHaveLength(3);
    const panels = html.match(/<div[^>]+data-panel[^>]*>.*?<\/div>/gs) ?? [];
    expect(panels).toHaveLength(3);
    for (const [index, platform] of (['macos', 'windows', 'linux'] as const).entries()) {
      const label = copy.platforms[platform];
      const button = buttons[index];
      expect(button).toContain('flex-1');
      expect(button).toContain('type="button"');
      expect(button).toContain(`aria-pressed="${index === 0}"`);
      expect(content(button)).toBe(label.name);
      expect(button).toContain(`aria-controls="download-${platform}"`);
      const panel = panels[index];
      expect(panel.split('>')[0]).toContain(`id="download-${platform}"`);
      expect(panel.split('>')[0]).not.toContain(' hidden');
      expect(content(panel.match(/<h3[^>]*>.*?<\/h3>/s)?.[0] ?? '')).toBe(label.name);
      expect(hrefs(panel)).toEqual(
        platform === 'linux'
          ? [release.downloads.linux, release.downloads.deb]
          : [release.downloads[platform]],
      );
      const size = ['26.4\u00a0MB', '12.7\u00a0MB', '16.3\u00a0MB'][index];
      expect(content(panel)).toContain(
        `${label.architecture}\u3000 /\u3000 ${label.format}\u3000 /\u3000 ${size}`,
      );
      const link = anchors[index + 1];
      expect(content(link)).toBe(label.action);
      expect(link).not.toContain('aria-label=');
      expect(link).toContain(`aria-describedby="download-${platform}-meta"`);
      expect(panel).toContain(`id="download-${platform}-meta"`);
      for (const conflict of [
        'hover:bg-primary-hover',
        'font-[550]',
        'gap-fib-13',
        'leading-normal',
      ]) {
        expect(link).not.toContain(conflict);
      }
    }
    expect(content(anchors[4])).toBe(
      locale === 'ja'
        ? 'Debian・Ubuntu 用 .deb\u300011.5\u00a0MB'
        : '.deb for Debian / Ubuntu \u00b7 11.5\u00a0MB',
    );
    expect(anchors[5]).not.toContain('target=');
    for (const text of Object.values(copy.browserTrial)) expect(content(html)).toContain(text);
  },
);

test.each(LOCALES)('keeps the browser trial and latest release fallback in %s', async (locale) => {
  const html = await renderAstro(Download, { props: { locale, release: null } });
  const copy = sampleDownloadsCopy[locale];
  expect(hrefs(html)).toEqual([LATEST_RELEASE_URL, '/gashuu/app/']);
  expect(html).not.toMatch(/<button\b|<time\b|role="group"/);
  expect(content(html)).not.toMatch(/v\d+\.|\d\sMB/);
  expect(content(html)).toContain(copy.latestRelease);
  for (const text of Object.values(copy.browserTrial)) expect(content(html)).toContain(text);
});

test.each([{}, { windows: 12000000, deb: 0 }])(
  'omits unknown sizes and separators for %j',
  async (sizes) => {
    const html = await renderAstro(Download, {
      props: { locale: 'en', release: { ...release, sizes } },
    });
    const paragraphs = html.match(/<p\b[^>]*>.*?<\/p>/gs) ?? [];
    expect(paragraphs.slice(0, 3).map(content)).toEqual([
      'Apple silicon & Intel\u3000 /\u3000 ZIP',
      'windows' in sizes
        ? 'x64\u3000 /\u3000 ZIP\u3000 /\u3000 12.0\u00a0MB'
        : 'x64\u3000 /\u3000 ZIP',
      'x86_64\u3000 /\u3000 AppImage',
    ]);
    expect(content((html.match(/<a\b[^>]*>.*?<\/a>/gs) ?? [])[4])).toBe('.deb for Debian / Ubuntu');
  },
);
