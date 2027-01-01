import { expect, test } from 'vitest';
import { DEMO_IDS } from '../../domain/demo.ts';
import { renderAstro } from '../../testing/renderAstro.ts';
import { sampleDemoMedia } from '../../testing/sampleDemoMedia.ts';
import DemoPlayer from './DemoPlayer.astro';
import { PLAYER_COPY } from './playerCopy.ts';

for (const locale of ['ja', 'en'] as const) {
  test(`renders four distinct on-demand demos in ${locale}`, async () => {
    const playerCopy = PLAYER_COPY[locale];
    const copy =
      locale === 'ja'
        ? { label: '見開き', description: '左右のページを表示します。' }
        : { label: 'Spread', description: 'Show both pages.' };
    const ids = new Set<string>();
    for (const id of DEMO_IDS) {
      const media = sampleDemoMedia[id];
      const presentation = id === 'hero' ? 'hero' : 'feature';
      const html = await renderAstro(DemoPlayer, {
        props: { media, presentation, copy, playerCopy },
      });
      expect(html).not.toMatch(/data-demo-video|<source|autoplay/i);
      // Astro's dev script src includes the absolute checkout path.
      const tags = html.match(/<(?!script\b)[a-z][^>]*>/gi) ?? [];
      const urlAttrs = /\s(?:src|href|poster|data-mp4|data-webm)="([^"]*)"/gi;
      for (const tag of tags) {
        for (const [, url] of tag.matchAll(urlAttrs)) {
          expect(url).not.toMatch(/gashuu\/gashuu/i);
        }
      }
      expect(html).toContain(`data-presentation="${presentation}"`);
      expect(html).toContain(`aspect-ratio: ${media.width} / ${media.height}`);
      for (const hook of ['player', 'play', 'action', 'error', 'retry', 'fallback']) {
        expect(html).toContain(`data-demo-${hook}`);
      }
      for (const format of ['mp4', 'webm'] as const) {
        expect(html).toContain(`data-${format}="/gashuu/${media[format]}"`);
      }
      const img = html.match(/<img[^>]*>/)?.[0];
      const video = html.match(/<video[^>]*>/)?.[0];
      const play = html.match(/<button[^>]*data-demo-play\b[^>]*>.*?<\/button>/s)?.[0];
      const descriptionId = html.match(/<p[^>]* id="([^"]+)"/)?.[1];
      expect(descriptionId).toContain(id);
      ids.add(String(descriptionId));
      expect(html).toContain(copy.description);
      for (const tag of [img, video]) {
        expect(tag).toContain(`width="${media.width}"`);
        expect(tag).toContain(`height="${media.height}"`);
      }
      expect(img).toContain(`src="/gashuu/${media.poster}"`);
      expect(img).toContain(`alt="${copy.label}"`);
      expect(video).not.toMatch(/\bsrc=/);
      for (const attr of [
        'muted',
        'playsinline',
        'controls',
        'preload="none"',
        `aria-label="${copy.label}"`,
      ]) {
        expect(video).toContain(attr);
      }
      for (const tag of [video, play]) {
        expect(tag).toContain('hidden');
        expect(tag).toContain(`aria-describedby="${descriptionId}"`);
      }
      expect(play).toContain(copy.label);
      expect(play).toMatch(/<svg[^>]*aria-hidden="true"[^>]*>\s*<path\b/);
      expect(play).not.toContain('▶');
      expect(play).toContain(`datetime="PT${media.seconds}S"`);
      expect(play).toContain(id === 'hero' ? '0:12' : `0:0${media.seconds}`);
      expect(html).toMatch(/<[^>]*role="alert"[^>]*hidden/);
      for (const text of Object.values(playerCopy)) expect(html).toContain(text);
      const link = html.match(/<a[^>]*data-demo-fallback[^>]*>.*?<\/a>/s)?.[0];
      expect(link).not.toContain('hidden');
      expect(link).toContain(playerCopy.openVideo);
      expect(html.split(`href="/gashuu/${media.mp4}"`)).toHaveLength(3);
    }
    expect(ids.size).toBe(4);
  });
}
