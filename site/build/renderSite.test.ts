import { expect, it } from 'vitest';
import { renderBody } from '../src/entry-server.tsx';
import { sampleRelease } from '../src/testing/sampleRelease.ts';
import { renderSite } from './renderSite.ts';

const input = {
  renderBody,
  assets: { styles: ['/style.css'], scripts: ['/main.js'] },
  redirectScript: 'redirect()',
};

it('renders three localized pages with downloads and only redirects at the root', () => {
  const files = renderSite({ ...input, release: sampleRelease });
  expect([...files.keys()].sort()).toEqual(['en/index.html', 'index.html', 'ja/index.html']);

  for (const [path, html] of files) {
    const english = path === 'en/index.html';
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
    expect(html.includes(input.redirectScript)).toBe(path === 'index.html');
  }
});

it('omits the version, publication date and Debian package without a release', () => {
  const files = renderSite({ ...input, release: null });
  expect(files.size).toBe(3);
  for (const html of files.values()) {
    expect(html).not.toContain(sampleRelease.tag);
    expect(html).not.toMatch(/2026年12月6日|December 6, 2026|\.deb/);
  }
});
