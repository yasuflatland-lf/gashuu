import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { runInNewContext } from 'node:vm';
import { expect, test, vi } from 'vitest';
import { bundleInlineScript } from './inlineScript.ts';

test('inline code preserves strings without closing the script element', async () => {
  const dir = await mkdtemp(join(tmpdir(), 'gashuu-inline-'));
  try {
    const entry = join(dir, 'entry.js');
    await writeFile(entry, 'record("</ScRiPt></script>")');
    const { script } = await bundleInlineScript(entry);
    expect(script).not.toMatch(/<\/script/i);
    const record = vi.fn();
    runInNewContext(script, { record });
    expect(record).toHaveBeenCalledWith('</ScRiPt></script>');
  } finally {
    await rm(dir, { recursive: true });
  }
});

test('the root redirect runs as a classic script and replaces only for English', async () => {
  const { script } = await bundleInlineScript('src/browser/rootRedirect.ts');
  expect(script).not.toMatch(/\b(import|export)\b/);

  function run(languages: string[] | undefined, language: string, saved: string | null = null) {
    const replace = vi.fn();
    const window = {
      navigator: { languages, language },
      location: { search: '?from=home', hash: '#questions', replace },
      get localStorage() {
        if (saved === null) throw new Error('Storage blocked');
        return { getItem: () => saved };
      },
    };
    runInNewContext(script, { window, navigator: window.navigator, location: window.location });
    return replace.mock.calls;
  }

  const english = [['/gashuu/en/?from=home#questions']];
  expect(run(['en-US', 'ja'], 'ja')).toEqual(english);
  expect(run(['ja-JP'], 'en')).toEqual([]);
  expect(run([], 'ja')).toEqual([]);
  expect(run(undefined, 'ja')).toEqual([]);
  expect(run(['ja'], 'ja', 'en')).toEqual(english);
  expect(run(['en'], 'en', 'ja')).toEqual([]);
});

test('redirect watch files include the entry and direct and transitive imports', async () => {
  const { watchFiles } = await bundleInlineScript('src/browser/rootRedirect.ts');
  expect(watchFiles).toEqual(
    expect.arrayContaining([
      resolve('src/browser/rootRedirect.ts'),
      resolve('src/browser/savedLocale.ts'),
      resolve('src/browser/redirectTarget.ts'),
      resolve('src/domain/locale.ts'),
      resolve('src/domain/site.ts'),
    ]),
  );
});
