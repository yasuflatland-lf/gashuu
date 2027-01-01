import { copyFile, mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { dirname, resolve } from 'node:path';
import tailwindcss from '@tailwindcss/vite';
import { build } from 'vite';

export async function buildTailwindCss(stylesheet: string, fixtures: Record<string, string>) {
  const root = await mkdtemp(resolve('landing-css-'));
  try {
    const input = resolve(root, stylesheet);
    await mkdir(dirname(input), { recursive: true });
    await copyFile(stylesheet, input);
    for (const [file, utility] of Object.entries(fixtures)) {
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
          input,
          output: { assetFileNames: 'output.css' },
        },
      },
    });
    return await readFile(resolve(root, 'dist/output.css'), 'utf8');
  } finally {
    await rm(root, { recursive: true });
  }
}
