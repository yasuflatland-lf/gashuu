import { expect, test, vi } from 'vitest';
import { readSavedLocale, saveLocale } from './savedLocale.ts';

function unavailable(): never {
  throw new Error('Storage blocked');
}

function storage(overrides: Partial<Storage>): Storage {
  return {
    length: 0,
    clear: vi.fn(),
    key: vi.fn(),
    removeItem: vi.fn(),
    getItem: vi.fn(),
    setItem: vi.fn(),
    ...overrides,
  };
}

test.each([
  ['ja', 'ja'],
  ['en', 'en'],
  ['fr', null],
  [null, null],
])('reads %s from the site language key as %s', (value, expected) => {
  const getItem = vi.fn(() => value);
  expect(readSavedLocale(() => storage({ getItem }))).toBe(expected);
  expect(getItem).toHaveBeenCalledWith('gashuu-site.lang');
});

test('storage access and read failures count as no choice', () => {
  expect(readSavedLocale(unavailable)).toBeNull();
  expect(readSavedLocale(() => storage({ getItem: unavailable }))).toBeNull();
});

test('writes only the site language key', () => {
  const setItem = vi.fn();
  saveLocale(() => storage({ setItem }), 'en');
  expect(setItem.mock.calls).toEqual([['gashuu-site.lang', 'en']]);
});

test('storage access and write failures are harmless', () => {
  expect(() => saveLocale(unavailable, 'ja')).not.toThrow();
  expect(() => saveLocale(() => storage({ setItem: unavailable }), 'ja')).not.toThrow();
});
