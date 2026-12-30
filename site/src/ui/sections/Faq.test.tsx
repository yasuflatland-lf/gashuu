import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { COPY } from '../../content/index.ts';
import { Faq } from './Faq.tsx';

describe.each(['ja', 'en'] as const)('Faq (%s)', (locale) => {
  const copy = COPY[locale].faq;
  const html = renderToStaticMarkup(<Faq copy={copy} />);

  it('renders an alternate cream FAQ section with one level-two heading', () => {
    expect(html).toMatch(/<section id="faq" class="bg-cream-alt /);
    expect(html.match(/<h2\b/g)).toHaveLength(1);
    expect(html).toContain(`>${copy.heading}</h2>`);
  });

  it('opens only the first disclosure and hides the signs from assistive technology', () => {
    const items = html.match(/<details\b.*?<\/details>/gs) ?? [];
    expect(items).toHaveLength(3);
    for (const [index, item] of copy.items.entries()) {
      const markup = items[index];
      expect(markup?.match(/^<details[^>]*\sopen\b/) != null).toBe(index === 0);
      const summary = markup?.match(/<summary\b.*?<\/summary>/s)?.[0];
      expect(summary).toContain(renderToStaticMarkup(item.question));
      expect(summary).toMatch(/<span[^>]*aria-hidden="true"[^>]*>\+<\/span>/);
      expect(summary).toMatch(/<span[^>]*aria-hidden="true"[^>]*>−<\/span>/);
      expect(markup).toContain(renderToStaticMarkup(item.answer));
    }
  });
});
