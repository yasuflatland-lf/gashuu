import type { JSX } from 'react';
import { COPY } from '../content/index.ts';
import type { Locale } from '../domain/locale.ts';
import type { Release } from '../domain/release.ts';
import { Faq } from './sections/Faq.tsx';
import { Footer } from './sections/Footer.tsx';
import { Header } from './sections/Header.tsx';
import { Hero } from './sections/Hero.tsx';
import { Reading } from './sections/Reading.tsx';

export function LandingPage(props: { locale: Locale; release: Release | null }): JSX.Element {
  const { locale, release } = props;
  const copy = COPY[locale];
  return (
    <>
      <Header copy={copy.nav} locale={locale} />
      <main>
        <Hero copy={copy.hero} locale={locale} release={release} />
        <Reading copy={copy.reading} />
        <Faq copy={copy.faq} />
      </main>
      <Footer copy={copy.footer} />
    </>
  );
}
