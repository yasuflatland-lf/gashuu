import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, test } from 'vitest';
import { COPY } from '../../content/index.ts';
import { LATEST_RELEASE_URL } from '../../domain/site.ts';
import { sampleRelease } from '../../testing/sampleRelease.ts';
import { Hero } from './Hero.tsx';

describe.each([
  ['ja', 'v1.5.0　2026年12月6日　'],
  ['en', 'v1.5.0, December 6, 2026, '],
] as const)('%s hero', (locale, releaseLine) => {
  const copy = COPY[locale].hero;

  test.each([
    ['with release', sampleRelease],
    ['without release', null],
  ] as const)('%s', (_, release) => {
    const markup = renderToStaticMarkup(<Hero copy={copy} locale={locale} release={release} />);
    expect(markup.match(/<h1[^>]*>(.*?)<\/h1>/)?.[1]).toBe(copy.headingLines.join('<br/>'));
    expect(markup).toContain(copy.lead);
    expect(markup).toContain(`<p>${copy.licenseLine}</p>`);

    const links = Array.from(markup.matchAll(/<a [^>]*href="([^"]+)"[^>]*>(.*?)<\/a>/g));
    const { macos, windows, linux, deb } = sampleRelease.downloads;
    expect(links.map((match) => [match[2], match[1]])).toEqual([
      ['macOS', release ? macos : LATEST_RELEASE_URL],
      ['Windows', release ? windows : LATEST_RELEASE_URL],
      ['Linux', release ? linux : LATEST_RELEASE_URL],
      [copy.browserButton, '/gashuu/app/'],
      ...(release ? [[copy.debLink, deb]] : []),
    ]);
    const classes = links.map(([link]) =>
      link.match(/^<a[^>]*\sclass="([^"]*)"/)?.[1]?.split(/\s+/),
    );
    for (const platform of classes.slice(0, 3)) {
      expect(platform).toContain('bg-cream');
    }
    expect(classes[3]).toContain('bg-transparent');
    expect(classes[3]).toContain('col-span-full');

    if (release) {
      expect(markup).toContain(`<p>${releaseLine}<a `);
    } else {
      expect(markup).not.toContain(sampleRelease.tag);
      expect(markup).not.toMatch(/2026年12月6日|December 6, 2026/);
      expect(markup).not.toContain(copy.debLink);
    }

    const video = markup.match(/<video [^>]*>/)?.[0];
    for (const attribute of ['muted', 'loop', 'playsinline', 'data-demo-video']) {
      expect(video?.toLowerCase()).toContain(` ${attribute}=""`);
    }
    expect(video).not.toMatch(/autoplay/i);
    expect(video).toContain('preload="metadata"');
    expect(video).toContain('width="900"');
    expect(video).toContain('height="634"');
    expect(video).toContain('poster="/gashuu/assets/view_demo-poster.jpg"');
    expect(video).toContain(`aria-label="${copy.videoLabel}"`);
    expect(markup).toContain('<source src="/gashuu/assets/view_demo.mp4" type="video/mp4"/>');
  });
});
