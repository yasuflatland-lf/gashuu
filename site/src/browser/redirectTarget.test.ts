import { expect, test } from 'vitest';
import { redirectTarget } from './redirectTarget.ts';

const url = { search: '?q=a%20b', hash: '#faq' };

test('English keeps the query and fragment on the localized path', () => {
  expect(redirectTarget('en', url)).toBe('/gashuu/en/?q=a%20b#faq');
});

test('Japanese stays on the root page', () => {
  expect(redirectTarget('ja', url)).toBeNull();
});
