import { renderToStaticMarkup } from 'react-dom/server';
import { expect, test } from 'vitest';
import { COPY } from '../../content/index.ts';
import { Footer } from './Footer.tsx';

test.each([
  ['en', 'Artwork: Pepper&Carrot by David Revoy (CC BY 4.0)'],
  ['ja', '画面の作品：Pepper&Carrot / David Revoy（CC BY 4.0）'],
] as const)('renders the exact %s attribution and license links', (locale, expected) => {
  const copy = COPY[locale].footer;
  const markup = renderToStaticMarkup(<Footer copy={copy} />);
  const paragraphs = markup.match(/<p\b[^>]*>.*?<\/p>/g) ?? [];
  expect(paragraphs).toHaveLength(2);
  expect(paragraphs[0]).toContain(copy.copyright);
  const credit = paragraphs[1];
  expect(credit.replace(/<[^>]+>/g, '').replaceAll('&amp;', '&')).toBe(expected);
  expect(credit).toMatch(
    /<a [^>]*href="https:\/\/www\.peppercarrot\.com"[^>]*>Pepper&amp;Carrot<\/a>/,
  );
  expect(credit).toMatch(
    /<a [^>]*href="https:\/\/creativecommons\.org\/licenses\/by\/4\.0\/"[^>]*>CC BY 4\.0<\/a>/,
  );
});

test('wraps the dark footer with responsive padding and separate row and column gaps', () => {
  const markup = renderToStaticMarkup(<Footer copy={COPY.en.footer} />);
  const classes = markup.match(/<footer [^>]*class="([^"]+)"/)?.[1].split(' ');
  expect(classes).toEqual(
    expect.arrayContaining([
      'bg-ink',
      'text-note',
      'px-page',
      'py-fib-55',
      'wide:py-fib-89',
      'flex',
      'flex-wrap',
      'justify-between',
      'gap-y-fib-21',
      'gap-x-fib-55',
    ]),
  );
});
