import { renderToStaticMarkup } from 'react-dom/server';
import { expect, it } from 'vitest';
import { LOCALES } from './domain/locale.ts';
import { renderBody } from './entry-server.tsx';
import { sampleRelease } from './testing/sampleRelease.ts';
import { LandingPage } from './ui/LandingPage.tsx';

it.each(LOCALES)('renders the landing page for %s with and without a release', (locale) => {
  for (const release of [sampleRelease, null]) {
    const props = { locale, release };
    expect(renderBody(props)).toBe(renderToStaticMarkup(<LandingPage {...props} />));
  }
});
