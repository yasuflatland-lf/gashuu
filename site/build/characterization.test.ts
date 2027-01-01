import { statSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { COPY } from '../src/content/index.ts';
import { LEGACY_FEATURE_IDS } from '../src/content/legacyFeatureId.ts';
import { FEATURE_IDS } from '../src/domain/demo.ts';
import { LATEST_RELEASE_URL } from '../src/domain/site.ts';
import { renderBody } from '../src/entry-server.tsx';
import { renderSite } from './renderSite.ts';

// Root locale choice is characterized in inlineScript.test.ts.
const pages = renderSite({
  renderBody,
  assets: { styles: [], scripts: [] },
  redirectScript: 'redirect()',
  release: null,
});

it('prerenders exactly the root and both language routes', () => {
  expect([...pages.keys()].sort()).toEqual(['en/index.html', 'index.html', 'ja/index.html']);
});

describe.each([...pages])('%s', (file, html) => {
  const locale = file === 'en/index.html' ? 'en' : 'ja';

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
});
