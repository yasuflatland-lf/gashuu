import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, test, vi } from 'vitest';
import { COPY } from '../content/index.ts';
import { sampleRelease } from '../testing/sampleRelease.ts';
import { LandingPage } from './LandingPage.tsx';
import { Faq } from './sections/Faq.tsx';
import { Footer } from './sections/Footer.tsx';
import { Header } from './sections/Header.tsx';
import { Hero } from './sections/Hero.tsx';
import { Reading } from './sections/Reading.tsx';

vi.mock('./sections/Header.tsx', () => ({ Header: vi.fn(() => <header />) }));
vi.mock('./sections/Hero.tsx', () => ({ Hero: vi.fn(() => <section>Hero</section>) }));
vi.mock('./sections/Reading.tsx', () => ({ Reading: vi.fn(() => <section>Reading</section>) }));
vi.mock('./sections/Faq.tsx', () => ({ Faq: vi.fn(() => <section>Faq</section>) }));
vi.mock('./sections/Footer.tsx', () => ({ Footer: vi.fn(() => <footer />) }));

describe.each(['ja', 'en'] as const)('%s landing page', (locale) => {
  test.each([
    { state: 'without', release: null },
    { state: 'with', release: sampleRelease },
  ])('renders localized sections $state release data', ({ release }) => {
    const markup = renderToStaticMarkup(<LandingPage locale={locale} release={release} />);
    expect(markup).toBe(
      '<header></header><main><section>Hero</section><section>Reading</section>' +
        '<section>Faq</section></main><footer></footer>',
    );

    const copy = COPY[locale];
    expect(vi.mocked(Header).mock.lastCall?.[0]).toEqual({ copy: copy.nav, locale });
    expect(vi.mocked(Hero).mock.lastCall?.[0]).toEqual({ copy: copy.hero, locale, release });
    expect(vi.mocked(Reading).mock.lastCall?.[0]).toEqual({ copy: copy.reading });
    expect(vi.mocked(Faq).mock.lastCall?.[0]).toEqual({ copy: copy.faq });
    expect(vi.mocked(Footer).mock.lastCall?.[0]).toEqual({ copy: copy.footer });
  });
});
