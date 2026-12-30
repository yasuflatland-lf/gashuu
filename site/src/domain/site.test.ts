import { expect, test } from 'vitest';
import { localePath, sitePath } from './site.ts';

test('site paths preserve the Pages subpath and trailing slash', () => {
  expect(sitePath('')).toBe('/gashuu/');
  expect(sitePath('app/')).toBe('/gashuu/app/');
  expect(sitePath('assets/logo.svg')).toBe('/gashuu/assets/logo.svg');
});

test('each locale has its own directory under the site base', () => {
  expect(localePath('ja')).toBe('/gashuu/ja/');
  expect(localePath('en')).toBe('/gashuu/en/');
});
