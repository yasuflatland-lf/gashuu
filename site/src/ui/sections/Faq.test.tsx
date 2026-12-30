import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { COPY } from '../../content/index.ts';
import { Faq } from './Faq.tsx';

function classes(tag: string | undefined) {
  return tag?.match(/\sclass="([^"]*)"/)?.[1]?.split(/\s+/);
}

describe.each(['ja', 'en'] as const)('Faq (%s)', (locale) => {
  const copy = COPY[locale].faq;
  const html = renderToStaticMarkup(<Faq copy={copy} />);

  it('renders an alternate cream FAQ section with one level-two heading', () => {
    expect(html).toMatch(/<section id="faq" class="bg-cream-alt /);
    expect(html.match(/<h2\b/g)).toHaveLength(1);
    expect(html).toContain(`>${copy.heading}</h2>`);
  });

  it('opens only the first disclosure and toggles the decorative signs with its state', () => {
    const items = html.match(/<details\b.*?<\/details>/gs) ?? [];
    expect(items).toHaveLength(3);
    for (const [index, item] of copy.items.entries()) {
      const markup = items[index];
      expect(classes(markup?.match(/^<details\b[^>]*>/)?.[0])).toContain('group');
      expect(markup?.match(/^<details[^>]*\sopen\b/) != null).toBe(index === 0);
      const summary = markup?.match(/<summary\b.*?<\/summary>/s)?.[0];
      expect(summary).toContain(renderToStaticMarkup(item.question));
      const plus = summary?.match(/<span\b[^>]*>\+<\/span>/)?.[0];
      const minus = summary?.match(/<span\b[^>]*>−<\/span>/)?.[0];
      expect(plus).toContain('aria-hidden="true"');
      expect(minus).toContain('aria-hidden="true"');
      expect(classes(plus)).toContain('group-open:hidden');
      expect(classes(minus)).toContain('hidden');
      expect(classes(minus)).toContain('group-open:inline');
      expect(markup).toContain(renderToStaticMarkup(item.answer));
    }
  });
});
