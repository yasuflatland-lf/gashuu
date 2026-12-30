import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { dirname, join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import type { Manifest } from 'vite';
import { build } from 'vite';
import { sitePath } from '../src/domain/site.ts';
import { loadRelease } from './githubReleases.ts';
import { bundleInlineScript } from './inlineScript.ts';
import { renderSite } from './renderSite.ts';

const root = resolve(import.meta.dirname, '..');
const dist = join(root, 'dist');

async function buildBrowser() {
  const entry = 'src/browser/main.ts';
  await build({
    root,
    build: { manifest: true, rolldownOptions: { input: join(root, entry) } },
  });
  const metadata = join(dist, '.vite');
  const manifest: Manifest = JSON.parse(await readFile(join(metadata, 'manifest.json'), 'utf8'));
  await rm(metadata, { recursive: true });
  const main = manifest[entry];
  return { styles: (main.css ?? []).map(sitePath), scripts: [sitePath(main.file)] };
}

async function buildRenderer() {
  const temp = join(root, 'node_modules/.tmp');
  await mkdir(temp, { recursive: true });
  const outDir = await mkdtemp(join(temp, 'site-'));
  try {
    await build({
      root,
      build: { ssr: 'src/entry-server.tsx', outDir, copyPublicDir: false },
    });
    const entry: typeof import('../src/entry-server.tsx') = await import(
      pathToFileURL(join(outDir, 'entry-server.js')).href
    );
    return entry.renderBody;
  } finally {
    await rm(outDir, { recursive: true });
  }
}

const release = await loadRelease({
  required: process.env.SITE_REQUIRE_RELEASE === '1',
  token: process.env.GITHUB_TOKEN,
}).catch((error) => {
  console.error(`SITE_REQUIRE_RELEASE=1 but no release could be loaded: ${error}`);
  process.exit(1);
});

const assets = await buildBrowser();
const renderBody = await buildRenderer();
const redirectScript = await bundleInlineScript(join(root, 'src/browser/rootRedirect.ts'));
for (const [file, html] of renderSite({ release, renderBody, assets, redirectScript })) {
  const path = join(dist, file);
  await mkdir(dirname(path), { recursive: true });
  await writeFile(path, html);
}
