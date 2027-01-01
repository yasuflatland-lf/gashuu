import { expect, test } from 'vitest';
import { REPOSITORY_URL } from '../../domain/site.ts';
import { renderAstro } from '../../testing/renderAstro.ts';
import { sampleFaqCopy } from '../../testing/sampleLandingCopy.ts';
import Faq from './Faq.astro';

for (const locale of ['ja', 'en'] as const) {
  test(`renders four collapsed native disclosures in order in ${locale}`, async () => {
    const { heading, entries } = sampleFaqCopy[locale];
    const html = await renderAstro(Faq, { props: { locale } });
    const section = html.match(/<section\b[^>]*>/)?.[0];
    expect(section).toContain('id="faq"');
    const title = html.match(/<h2\b[^>]* id="([^"]+)"[^>]*>(.*?)<\/h2>/s);
    expect(title?.[2].trim()).toBe(heading);
    expect(section).toContain(`aria-labelledby="${title?.[1]}"`);

    const rows = [...html.matchAll(/<details\b([^>]*)>(.*?)<\/details>/gs)];
    expect(rows).toHaveLength(4);
    for (const [index, [, attributes, body]] of rows.entries()) {
      const entry = entries[index];
      expect(attributes).not.toMatch(/\sopen(?:\s|=|$)/);
      expect(body.match(/<summary\b/g)).toHaveLength(1);
      expect(body).toMatch(/^\s*<summary\b/);
      expect(body.match(/<summary\b[^>]*>(.*?)<\/summary>/s)?.[1]).toContain(entry.question);
      const answer = body.match(/<p\b[^>]*>(.*?)<\/p>/s)?.[1];
      expect(answer).toContain(entry.answer);
      if (entry.id === 'macos') {
        expect(answer).toContain(`${entry.answer} <a`);
        const link = answer?.match(/<a\b[^>]*>.*?<\/a>/s)?.[0];
        expect(link).toContain(`href="${REPOSITORY_URL}#macos-release-install"`);
        expect(link).toContain('target="_blank"');
        expect(link).toContain('rel="noopener noreferrer"');
        expect(link).toContain(entry.linkLabel);
      }
    }
    expect(html.match(/<a\b/g)).toHaveLength(1);
  });
}
