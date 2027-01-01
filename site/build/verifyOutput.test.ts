import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterEach, beforeEach, expect, it } from 'vitest';
import { LATEST_RELEASE_URL } from '../src/domain/site.ts';
import { verifyOutput } from './verifyOutput.ts';

let dir: string;
const page = `<h1>Viewer</h1><section id="reading"></section><section id="download"></section><section id="faq"></section><footer id="credits"></footer><a href="${LATEST_RELEASE_URL}">Download</a>`;
beforeEach(() => {
  dir = mkdtempSync('node_modules/output-');
  for (const route of ['', 'ja', 'en']) {
    mkdirSync(join(dir, route), { recursive: true });
    writeFileSync(join(dir, route, 'index.html'), page);
  }
});
afterEach(() => rmSync(dir, { recursive: true }));
it('accepts a static site', () => expect(() => verifyOutput(dir)).not.toThrow());
it('accepts GitHub URLs with a lowercase users path', () => {
  writeFileSync(join(dir, 'extra.js'), 'https://github.com/users/example');
  expect(() => verifyOutput(dir)).not.toThrow();
});
it('requires all routes', () => {
  rmSync(join(dir, 'ja/index.html'));
  expect(() => verifyOutput(dir)).toThrow();
});
it('reserves app for the viewer', () => {
  mkdirSync(join(dir, 'app'));
  expect(() => verifyOutput(dir)).toThrow();
});
it('rejects empty shells', () => {
  writeFileSync(join(dir, 'en/index.html'), '<script>render()</script>');
  expect(() => verifyOutput(dir)).toThrow();
});
it.each([
  'data:video/mp4;base64,abc',
  '.superpowers',
  '/Users/local',
  'file:///local',
  'private-value',
  'github_pat_abcdefghijk',
  'ghp_abcdefghijk',
  'Authorization: Bearer abc',
  '/gashuu/gashuu/',
  '<astro-island>',
])('rejects unsafe output %s', (value) => {
  writeFileSync(join(dir, 'extra.js'), value);
  expect(() => verifyOutput(dir, 'private-value')).toThrow();
});

it('requires real section and download elements outside scripts', () => {
  writeFileSync(join(dir, 'index.html'), page.replace('<a href=', '<div data-href='));
  expect(() => verifyOutput(dir)).toThrow();
});

it('accepts a heading with leading whitespace and nested text', () => {
  writeFileSync(join(dir, 'index.html'), page.replace('Viewer', ' \n<span>Viewer</span>'));
  expect(() => verifyOutput(dir)).not.toThrow();
});

it.each(['', '  ', '<span> </span><br>'])('rejects an empty heading with %j', (content) => {
  writeFileSync(join(dir, 'index.html'), page.replace('Viewer', content));
  expect(() => verifyOutput(dir)).toThrow('Incomplete static page');
});

it.each(['download', 'credits'])('requires the %s landmark', (id) => {
  writeFileSync(join(dir, 'index.html'), page.replace(id, 'other'));
  expect(() => verifyOutput(dir)).toThrow('Incomplete static page');
});
it.each(['ja/sample.html', 'preview.HTML', 'en/films.zip', '.superpowers'])(
  'rejects %s',
  (file) => {
    writeFileSync(join(dir, file), '');
    expect(() => verifyOutput(dir)).toThrow();
  },
);
