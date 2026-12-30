import { COPY } from '../src/content/index.ts';
import type { Locale } from '../src/domain/locale.ts';
import type { Release } from '../src/domain/release.ts';
import { renderDocument } from './document.ts';
import { PAGES } from './pages.ts';

export function renderSite(input: {
  release: Release | null;
  renderBody: (props: { locale: Locale; release: Release | null }) => string;
  assets: Readonly<{ styles: readonly string[]; scripts: readonly string[] }>;
  redirectScript: string;
}): ReadonlyMap<string, string> {
  const { release, renderBody, assets, redirectScript } = input;
  const files = new Map<string, string>();
  for (const page of PAGES) {
    const html = renderDocument({
      page,
      copy: COPY[page.locale],
      body: renderBody({ locale: page.locale, release }),
      assets,
      inlineHeadScript: page.choosesLanguage ? redirectScript : undefined,
    });
    files.set(page.outputFile, html);
  }
  return files;
}
