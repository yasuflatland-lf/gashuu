import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, test } from 'vitest';
import { COPY } from '../../content/index.ts';
import { LOCALES } from '../../domain/locale.ts';
import { REPOSITORY_URL } from '../../domain/site.ts';
import { Header } from './Header.tsx';

function classes(element: string) {
  return element.match(/class="([^"]+)"/)?.[1].split(' ') ?? [];
}

describe.each(LOCALES)('Header (%s)', (locale) => {
  const copy = COPY[locale].nav;
  const markup = renderToStaticMarkup(<Header copy={copy} locale={locale} />);
  const links = markup.match(/<a [^>]*>.*?<\/a>/g) ?? [];
  const [brand = '', reading, faq, github, ja, en] = links;

  test('links the brand, sections, repository and languages in order', () => {
    expect(links.map((link) => link.match(/href="([^"]+)"/)?.[1])).toEqual([
      `/gashuu/${locale}/`,
      '#reading',
      '#faq',
      REPOSITORY_URL,
      '/gashuu/ja/',
      '/gashuu/en/',
    ]);
    expect(brand).toMatch(/<img [^>]*logo-mark\.svg[^>]*>gashuu<\/a>/);
    expect(reading).toContain(`>${copy.reading}</a>`);
    expect(faq).toContain(`>${copy.faq}</a>`);
    expect(github).toContain('>GitHub</a>');
  });

  test('labels both language choices and marks only the current one', () => {
    expect(links.filter((link) => link.includes('aria-current'))).toEqual([
      locale === 'ja' ? ja : en,
    ]);
    for (const [link, code, name] of [
      [ja, 'ja', 'JA 日本語'],
      [en, 'en', 'EN English'],
    ]) {
      expect(link).toContain(`>${code.toUpperCase()}</a>`);
      expect(link).toContain(` lang="${code}"`);
      expect(link.toLowerCase()).toContain(` hreflang="${code}"`);
      expect(link).toContain(`data-locale-choice="${code}"`);
      expect(link).toContain(`aria-label="${name}"`);
      if (locale === code) {
        expect(link).toContain('aria-current="true"');
        expect(classes(link)).toEqual(expect.arrayContaining(['text-cream', 'underline']));
      } else {
        expect(classes(link)).toContain('text-soft');
        expect(classes(link)).not.toContain('underline');
      }
    }
    expect(markup).toMatch(/JA<\/a><span [^>]*aria-hidden="true"[^>]*>\/<\/span><a [^>]*>EN/);
  });

  test('keeps the dark header in flow and scales spacing and logo at wide widths', () => {
    const header = classes(markup.match(/<header [^>]*>/)?.[0] ?? '');
    expect(header).toEqual(
      expect.arrayContaining(['flex', 'flex-wrap', 'items-center', 'justify-between']),
    );
    expect(header).toEqual(
      expect.arrayContaining(['bg-ink', 'px-page', 'py-fib-21', 'wide:py-fib-34']),
    );
    expect(header).not.toContain('fixed');
    expect(header).not.toContain('sticky');
    expect(header).not.toContain('absolute');
    expect(classes(brand)).toEqual(expect.arrayContaining(['flex', 'items-center', 'gap-fib-13']));
    expect(classes(brand)).toContain('font-medium');
    expect(classes(brand.match(/<img [^>]*>/)?.[0] ?? '')).toEqual(
      expect.arrayContaining(['size-fib-34', 'wide:size-fib-55']),
    );
    expect(classes(markup.match(/<nav [^>]*>/)?.[0] ?? '')).toEqual(
      expect.arrayContaining(['text-note', 'gap-fib-21', 'wide:gap-fib-55']),
    );
  });

  test('hides only the section links below wide and pads all navigation links', () => {
    expect(links.filter((link) => classes(link).includes('hidden'))).toEqual([reading, faq]);
    for (const link of [reading, faq]) {
      expect(classes(link)).toContain('wide:inline');
    }
    for (const link of links.slice(1)) {
      expect(classes(link)).toEqual(expect.arrayContaining(['py-fib-13', 'hover:underline']));
    }
  });
});
