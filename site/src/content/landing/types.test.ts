import { expect, expectTypeOf, it } from 'vitest';
import { DEMO_IDS, type DemoId, type DemoMedia, FEATURE_IDS } from '../../domain/demo.ts';
import { LOCALES } from '../../domain/locale.ts';
import { PLATFORMS } from '../../domain/platform.ts';
import { NAV_SECTION_IDS } from '../../domain/section.ts';
import { sitePath } from '../../domain/site.ts';
import { sampleDemoMedia } from '../../testing/sampleDemoMedia.ts';
import {
  sampleCreditsCopy,
  sampleDownloadsCopy,
  sampleFaqCopy,
  sampleFeaturesCopy,
  sampleHeroCopy,
  sampleNavigationCopy,
  samplePlayerCopy,
} from '../../testing/sampleLandingCopy.ts';
import type { DemoCopy, FaqEntry, FaqId, FeatureEntry, PlatformCopy } from './types.ts';

it('keeps fixture entries usable as readonly section props', () => {
  expectTypeOf(sampleDemoMedia).toExtend<Readonly<Record<DemoId, DemoMedia>>>();
  expectTypeOf(sampleDemoMedia.zoom.id).toEqualTypeOf<'zoom'>();
  expectTypeOf(sampleHeroCopy.en.demo).toEqualTypeOf<DemoCopy>();
  const features = sampleFeaturesCopy.en.entries;
  expectTypeOf(features[0]).toEqualTypeOf<FeatureEntry<'spread'>>();
  expectTypeOf(features[1].demo).toEqualTypeOf<DemoCopy>();
  expectTypeOf(sampleDownloadsCopy.en.platforms.linux).toEqualTypeOf<PlatformCopy>();
  const faq = sampleFaqCopy.en.entries;
  expectTypeOf(faq).toExtend<readonly FaqEntry[]>();
  expectTypeOf<(typeof faq)[number]['id']>().toEqualTypeOf<FaqId>();
  expectTypeOf(faq[0]).not.toHaveProperty('linkLabel');
});

it.each(DEMO_IDS)('resolves %s media from the public root exactly once', (id) => {
  const media = sampleDemoMedia[id];
  expect(media.id).toBe(id);
  for (const path of [media.poster, media.mp4, media.webm]) {
    expect(path).toMatch(/^assets\/demos\/[\w.-]+$/);
    expect(sitePath(path)).toBe(`/gashuu/${path}`);
  }
});

it.each(LOCALES)('connects %s copy to the same sections, features and platforms', (locale) => {
  const nav = sampleNavigationCopy[locale];
  const downloads = sampleDownloadsCopy[locale];
  for (const id of NAV_SECTION_IDS) expect(nav.links[id]).toBeTruthy();
  expect(sampleFeaturesCopy[locale].entries.map((entry) => entry.id)).toEqual(FEATURE_IDS);
  for (const platform of PLATFORMS) {
    const { name, action } = downloads.platforms[platform];
    expect(action).toContain(name);
  }
  const faq = sampleFaqCopy[locale].entries;
  expect(faq.map((entry) => entry.id)).toEqual(['formats', 'browser', 'direction', 'macos']);
  expect(faq[3].linkLabel).toContain('macOS');
  expect(sampleCreditsCopy[locale].copyright).toBe('© SENN Project 2027');
  expect(samplePlayerCopy[locale].retry).not.toBe(samplePlayerCopy[locale].openVideo);
});

it('joins hero phrases without inserting or dropping spaces', () => {
  expect(sampleHeroCopy.en.lead.join('')).toBe(
    'Lose yourself in the story with a distraction-free interface.',
  );
  expect(sampleHeroCopy.ja.lead.join('')).toBe('無駄を一切排除したUIで、漫画の世界観に浸る');
});
