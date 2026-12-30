import { renderToStaticMarkup } from 'react-dom/server';
import type { Locale } from './domain/locale.ts';
import type { Release } from './domain/release.ts';
import { LandingPage } from './ui/LandingPage.tsx';

export function renderBody(props: { locale: Locale; release: Release | null }): string {
  return renderToStaticMarkup(<LandingPage {...props} />);
}
