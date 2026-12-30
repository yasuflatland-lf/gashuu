import { renderToStaticMarkup } from 'react-dom/server';
import { expect, test } from 'vitest';
import { LandingPage } from './LandingPage.tsx';

test.each(['ja', 'en'] as const)('%s renders a main landmark without release data', (locale) => {
  const markup = renderToStaticMarkup(<LandingPage locale={locale} release={null} />);
  expect(markup).toMatch(/<main>.*<\/main>/s);
});
