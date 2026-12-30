import { expect, test } from 'vitest';
import { chooseLocale, parseLocale } from './locale.ts';

test('only exact supported locale values are valid saved choices', () => {
  expect(parseLocale('ja')).toBe('ja');
  expect(parseLocale('en')).toBe('en');
  expect(parseLocale('JA')).toBeNull();
  expect(parseLocale('fr')).toBeNull();
  expect(parseLocale(null)).toBeNull();
});

test('a saved choice overrides the browser in either direction', () => {
  expect(chooseLocale({ saved: 'en', browserLanguage: 'ja' })).toBe('en');
  expect(chooseLocale({ saved: 'ja', browserLanguage: 'en-US' })).toBe('ja');
});

test.each([
  ['ja', 'ja'],
  ['ja-JP', 'ja'],
  ['JA', 'ja'],
  ['Ja-jp', 'ja'],
  ['en-US', 'en'],
  ['jav', 'en'],
  [undefined, 'en'],
])('without a choice, browser language %s selects %s', (browserLanguage, expected) => {
  expect(chooseLocale({ saved: null, browserLanguage })).toBe(expected);
});
