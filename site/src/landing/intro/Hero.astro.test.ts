import { expect, it } from 'vitest';
import { HERO_COPY } from '@/content/landing/hero.ts';
import { LOCALES } from '@/domain/locale.ts';
import { renderAstro } from '@/testing/renderAstro.ts';
import { buildTailwindCss } from '../../../build/buildTailwindCss.ts';
import { PLAYER_COPY } from '../media/playerCopy.ts';
import Hero from './Hero.astro';

it('generates theme rules for every spacing utility rendered by Hero in both locales', async () => {
  const spacing = new Set<string>();
  for (const locale of LOCALES) {
    const html = await renderAstro(Hero, { props: { locale, copy: HERO_COPY[locale] } });
    for (const [, classes] of html.matchAll(/\sclass="([^"]*)"/g)) {
      for (const token of classes.split(/\s+/)) {
        if (/(^|:)!?-?(?:[pm][xytrblse]?|gap)-/.test(token)) spacing.add(token);
      }
    }
  }

  expect(spacing.size).toBeGreaterThan(0);
  const css = await buildTailwindCss('src/landing/foundation/theme.css', {
    'src/landing/intro/Hero.astro': [...spacing].join(' '),
  });
  const selectors = new Set(
    [...css.matchAll(/\.((?:\\.|[\w-])+)(?=[\s,{:])/g)].map(([, name]) =>
      name.replace(/\\(.)/g, '$1'),
    ),
  );
  const missing = [...spacing].filter((token) => !selectors.has(token));
  expect(missing, 'Hero spacing utilities without CSS rules').toEqual([]);
});

for (const locale of LOCALES) {
  const copy = HERO_COPY[locale];

  it(`only stacks Japanese lead phrases at 540px and below in ${locale}`, async () => {
    const html = await renderAstro(Hero, { props: { locale, copy } });
    const lead = html.match(/<p\b[^>]*>(.*?)<\/p>/s)?.[1] ?? '';
    const spans = [...lead.matchAll(/<span\b[^>]*>/g)];
    expect(spans).toHaveLength(copy.lead.length);
    for (const [tag] of spans) {
      const classes = tag.match(/\sclass="([^"]*)"/)?.[1].split(/\s+/) ?? [];
      if (locale === 'ja') {
        expect(classes).not.toContain('whitespace-nowrap');
        expect(classes).toContain('inline-block');
        expect(classes).toContain('@max-[541px]:block');
      } else {
        for (const token of classes) {
          expect(token).not.toMatch(/(^|:)(block|\[display:block\])$/);
        }
      }
    }
  });

  it(`prerenders the heading, uninterrupted lead and actions in ${locale}`, async () => {
    const html = await renderAstro(Hero, { props: { locale, copy } });
    const headings = [...html.matchAll(/<h1\b[^>]*>(.*?)<\/h1>/gs)];
    expect(headings.map(([, text]) => text.trim())).toEqual([copy.heading]);
    const lead = html.match(/<p\b[^>]*>(.*?)<\/p>/s)?.[1]?.trim() ?? '';
    expect([...lead.matchAll(/<span[^>]*>(.*?)<\/span>/gs)].map((m) => m[1])).toEqual(copy.lead);
    expect(lead.replace(/<[^>]+>/g, '')).toBe(copy.lead.join(''));

    const download = html.match(/<a [^>]*href="#download"[^>]*>.*?<\/a>/s)?.[0];
    expect(download).toContain(copy.downloadAction);
    const trial = html.match(/<a [^>]*href="\/gashuu\/app\/"[^>]*>.*?<\/a>/s)?.[0];
    expect(trial).toContain(copy.browserAction);
    expect(trial).toContain('target="_blank"');
    expect(trial).toContain('rel="noopener noreferrer"');
    expect(html.replace(/<[^>]+>/g, '')).toContain('macOS / Windows / Linux');
  });

  it(`offers the labeled hero poster and direct video before scripts run in ${locale}`, async () => {
    const html = await renderAstro(Hero, { props: { locale, copy } });
    const figure = html.match(/<figure\b.*?<\/figure>/s)?.[0] ?? '';
    expect(figure).toContain('data-demo-player');
    expect(figure).toContain('data-presentation="hero"');
    expect(figure).toContain('data-mp4="/gashuu/assets/demos/hero.mp4"');
    expect(figure).toContain('datetime="PT12S"');
    const poster = figure.match(/<img[^>]*>/)?.[0];
    expect(poster).toContain('src="/gashuu/assets/demos/hero.png"');
    expect(poster).toContain(`alt="${copy.demo.label}"`);
    const video = figure.match(/<video[^>]*>/)?.[0];
    expect(video).toContain(`aria-label="${copy.demo.label}"`);
    expect(video).toContain('aria-describedby="demo-hero-description"');
    expect(video).not.toMatch(/\s(src=|autoplay\b)/);
    expect(figure).toContain('id="demo-hero-description"');
    expect(figure).toContain(copy.demo.description);
    const fallback = figure.match(/<a [^>]*data-demo-fallback.*?<\/a>/s)?.[0];
    expect(fallback).toContain('href="/gashuu/assets/demos/hero.mp4"');
    expect(fallback).toContain(PLAYER_COPY[locale].openVideo);
  });
}
