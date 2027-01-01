import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { REPOSITORY_URL, SITE_BASE } from '../src/domain/site.ts';

export function verifyOutput(dir: string, token?: string) {
  if (existsSync(join(dir, 'app'))) throw new Error('Site output collides with app/');
  const pages = ['', 'ja', 'en'].map((route) => join(dir, route, 'index.html'));
  for (const file of pages) {
    const html = readFileSync(file, 'utf8').replace(/<script\b[^>]*>.*?<\/script>/gis, '');
    const heading = html.match(/<h1\b[^>]*>(.*?)<\/h1>/is)?.[1];
    const downloads = [...html.matchAll(/<a\b[^>]*?\shref="([^"]+)"/g)];
    if (
      !heading?.replace(/<[^>]*>/g, '').trim() ||
      !/<section\b[^>]*\sid="reading"/.test(html) ||
      !/<section\b[^>]*\sid="faq"/.test(html) ||
      !/<section\b[^>]*\sid="download"/.test(html) ||
      !/<footer\b[^>]*\sid="credits"/.test(html) ||
      !downloads.some(([, href]) => href.startsWith(`${REPOSITORY_URL}/releases/`))
    ) {
      throw new Error(`Incomplete static page: ${file}`);
    }
  }
  for (const file of readdirSync(dir, { recursive: true, withFileTypes: true })) {
    const path = join(file.parentPath, file.name);
    if (
      file.name === '.superpowers' ||
      /\.zip$/i.test(path) ||
      (/\.html?$/i.test(path) && !pages.includes(path))
    ) {
      throw new Error(`Unexpected site artifact: ${path}`);
    }
    if (!file.isFile()) continue;
    const data = readFileSync(path, 'latin1');
    if (
      (token && data.includes(token)) ||
      /(?:github_pat_|gh[pousr]_)[a-z0-9_]{8,}|authorization["']?\s*[:=]/i.test(data)
    ) {
      throw new Error('Possible credential in site output');
    }
    if (
      data.includes(SITE_BASE + SITE_BASE.slice(1)) ||
      data.includes('/Users/') ||
      /<astro-island|data:video\/|\.superpowers|file:\/\//i.test(data)
    ) {
      throw new Error(`Unexpected site markup in ${file.name}`);
    }
  }
}

if (import.meta.main) verifyOutput('dist', process.env.GITHUB_TOKEN?.trim());
