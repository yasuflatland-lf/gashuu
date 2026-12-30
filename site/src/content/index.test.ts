import { expect, test } from 'vitest';
import { COPY } from './index.ts';

test('both languages cover the same three FAQs', () => {
  expect(COPY.ja.faq.items).toHaveLength(3);
  expect(COPY.en.faq.items).toHaveLength(COPY.ja.faq.items.length);
});

test.each(['ja', 'en'] as const)('%s keeps the reading columns in order', (locale) => {
  expect(COPY[locale].reading.columns.map(({ id }) => id)).toEqual(['pageTurns', 'zoom', 'resume']);
});

test.each(['ja', 'en'] as const)('%s uses the hero lead as the description', (locale) => {
  expect(COPY[locale].meta.description).toBe(COPY[locale].hero.lead);
});
