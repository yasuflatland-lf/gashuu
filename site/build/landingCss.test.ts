import { copyFile, mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { dirname, resolve } from 'node:path';
import tailwindcss from '@tailwindcss/vite';
import { build } from 'vite';
import { expect, test } from 'vitest';

test('landing CSS scans Astro and TSX components but skips docs, tests and fixtures', async () => {
  const root = await mkdtemp(resolve('landing-css-'));
  try {
    await mkdir(`${root}/src/styles`, { recursive: true });
    await copyFile('src/styles/landing.css', `${root}/src/styles/landing.css`);
    for (const [file, utility] of Object.entries({
      'src/pages/index.astro': 'p-1',
      'src/landing/foundation/Button.tsx': 'p-2',
      'src/landing/foundation/Button.test.tsx': 'p-3',
      'src/testing/Fixture.tsx': 'p-4',
      'src/utils.test.ts': 'p-5',
      'README.md': 'p-6',
    })) {
      await mkdir(dirname(resolve(root, file)), { recursive: true });
      await writeFile(resolve(root, file), utility);
    }
    await build({
      root,
      configFile: false,
      logLevel: 'silent',
      plugins: [tailwindcss()],
      build: {
        rolldownOptions: {
          input: resolve(root, 'src/styles/landing.css'),
          output: { assetFileNames: '[name][extname]' },
        },
      },
    });
    const css = await readFile(resolve(root, 'dist/landing.css'), 'utf8');
    expect(css.match(/\.p-\d+/g)).toEqual(['.p-1', '.p-2']);
  } finally {
    await rm(root, { recursive: true });
  }
});
