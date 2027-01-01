import { expect, test } from 'vitest';
import { DEMO_MEDIA } from '../../content/landing/media.ts';
import { FEATURE_IDS } from '../../domain/demo.ts';
import { sitePath } from '../../domain/site.ts';
import { renderAstro } from '../../testing/renderAstro.ts';
import { sampleFeaturesCopy } from '../../testing/sampleLandingCopy.ts';
import Features from './Features.astro';

for (const locale of ['ja', 'en'] as const) {
  test(`all three features are usable without JavaScript in ${locale}`, async () => {
    const html = await renderAstro(Features, { props: { locale } });
    const copy = sampleFeaturesCopy[locale];
    expect(html.match(/<section\b[^>]*>/)?.[0]).toContain('id="reading"');
    const heading = html.match(/<h2\b[^>]*>.*?<\/h2>/s)?.[0];
    expect(heading).toContain('id="reading-title"');
    expect(heading).toContain(copy.heading);
    const grid = html.split('data-features')[1];
    const players = grid
      .split('<ol')[0]
      .split(/(?=<div\b[^>]*data-feature-media=)/)
      .slice(1);
    const items = grid.match(/<li\b[^>]*>.*?<\/li>/gs) ?? [];
    expect(items).toHaveLength(3);
    expect(players).toHaveLength(3);
    const ids = Array.from(grid.matchAll(/\sid="([^"]+)"/g), (m) => m[1]);
    expect(new Set(ids).size).toBe(ids.length);

    FEATURE_IDS.forEach((id, index) => {
      const entry = copy.entries[index];
      const item = items[index];
      const button = item.match(/<h3\b[^>]*>\s*(<button\b.*?<\/button>)/s)?.[1];
      expect(button).toContain('type="button"');
      expect(button).toContain(`data-feature-trigger="${id}"`);
      expect(button).toContain('aria-expanded="true"');
      expect(button).toContain('aria-disabled="true"');
      expect(button).toContain(`aria-controls="feature-${id}-text feature-${id}-media"`);
      expect(button).toContain(entry.title);
      expect(button).toContain(`0${index + 1}</span>`);
      const text = item.match(/<div\b[^>]*data-feature-text[^>]*>/)?.[0];
      expect(text).toContain(`id="feature-${id}-text"`);
      expect(text).toContain(`data-feature-text="${id}"`);
      expect(text).not.toMatch(/\shidden\b/);
      expect(item).toContain(entry.body);
      expect(Array.from(item.matchAll(/<kbd[^>]*>(.*?)<\/kbd>/gs), (m) => m[1].trim())).toEqual(
        entry.shortcuts.keys,
      );
      expect(item).toContain(entry.shortcuts.action);

      const player = players[index];
      const wrapper = player.split('>')[0];
      expect(wrapper).toContain(`data-feature-media="${id}"`);
      expect(wrapper).toContain(`id="feature-${id}-media"`);
      expect(wrapper).not.toMatch(/\shidden\b/);
      const media = DEMO_MEDIA[id];
      expect(player).toContain('data-presentation="feature"');
      expect(player).toContain(`datetime="PT${[5, 4, 8][index]}S"`);
      expect(player).toContain(entry.demo.description);
      const poster = player.match(/<img\b[^>]*>/)?.[0];
      expect(poster).toContain(`src="${sitePath(media.poster)}"`);
      expect(poster).toContain(`alt="${entry.demo.label}"`);
      const link = player.match(/<a\b[^>]*data-demo-fallback[^>]*>/)?.[0];
      expect(link).toContain(`href="${sitePath(media.mp4)}"`);
      expect(link).not.toMatch(/\shidden\b/);
      const video = player.match(/<video\b[^>]*>/)?.[0];
      expect(video).toContain('preload="none"');
      expect(video).not.toMatch(/\ssrc=/);
    });
  });
}
