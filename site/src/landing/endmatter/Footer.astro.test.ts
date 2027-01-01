import { expect, test } from 'vitest';
import { RELEASE_HISTORY_URL } from '../../domain/release.ts';
import { renderAstro } from '../../testing/renderAstro.ts';
import { sampleCreditsCopy } from '../../testing/sampleLandingCopy.ts';
import { sampleRelease } from '../../testing/sampleRelease.ts';
import Footer from './Footer.astro';

for (const locale of ['ja', 'en'] as const) {
  test.each([
    [
      'with checksums',
      { ...sampleRelease, checksumsUrl: `${sampleRelease.checksumsUrl}?download=1` },
    ],
    ['without checksums', { ...sampleRelease, checksumsUrl: null }],
    ['without a release', null],
  ] as const)(`renders ordered links and attribution in ${locale} %s`, async (_, release) => {
    const copy = sampleCreditsCopy[locale];
    const html = await renderAstro(Footer, { props: { locale, release } });
    expect(html).toMatch(/<footer\b[^>]* id="credits"/);
    const links = [...html.matchAll(/<a\b[^>]* href="([^"]+)"[^>]*>(.*?)<\/a>/gs)];
    expect(links.map(([, href]) => href)).toEqual([
      RELEASE_HISTORY_URL,
      ...(release?.checksumsUrl ? [release.checksumsUrl] : []),
      'https://www.peppercarrot.com/',
      'https://creativecommons.org/licenses/by/4.0/',
    ]);
    expect(links[0][2]).toContain(copy.releaseHistory);
    if (release?.checksumsUrl) expect(links[1][2]).toContain('SHA256SUMS');
    expect(links.at(-2)?.[2]).toContain('Pepper&amp;Carrot');
    expect(links.at(-1)?.[2]).toContain('CC BY 4.0');
    expect(html).toMatch(/<span\b[^>]*>\s*© SENN Project 2027\s*<\/span>/);
    const text = html
      .replace(/<[^>]+>/g, ' ')
      .replace(/\s+/g, ' ')
      .trim();
    expect(text).toBe(
      [
        copy.releaseHistory,
        ...(release?.checksumsUrl ? ['SHA256SUMS'] : []),
        copy.copyright,
        'Pepper&amp;Carrot / David Revoy · CC BY 4.0',
        copy.modificationNotice,
      ].join(' '),
    );
  });
}
