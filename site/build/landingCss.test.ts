import { expect, test } from 'vitest';
import { buildTailwindCss } from './buildTailwindCss.ts';

test('legacy CSS scans Astro and TSX but skips Midnight, docs, tests and fixtures', async () => {
  const css = await buildTailwindCss('src/styles/landing.css', {
    'src/pages/index.astro': 'p-1',
    'src/ui/Button.tsx': 'p-2',
    'src/ui/Button.test.tsx': 'p-3',
    'src/testing/Fixture.tsx': 'p-4',
    'src/utils.test.ts': 'p-5',
    'README.md': 'p-6',
    'src/landing/foundation/Button.tsx': 'p-7',
  });
  expect(css.match(/\.p-\d+/g)).toEqual(['.p-1', '.p-2']);
});
