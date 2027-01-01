import { readFileSync } from 'node:fs';
import { expect, it } from 'vitest';

it.each([
  ['logo-mark.svg', 'gashuu-silver-dark.svg'],
  ['logo-mark-light.svg', 'gashuu-silver-light.svg'],
])('%s matches the shared %s byte for byte', (file, original) => {
  const copy = readFileSync(new URL(`../public/assets/${file}`, import.meta.url));
  const master = readFileSync(new URL(`../../assets/brand/${original}`, import.meta.url));
  expect(copy.equals(master)).toBe(true);
});
