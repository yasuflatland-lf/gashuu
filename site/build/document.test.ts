import { expect, it } from 'vitest';
import Layout from '@/layouts/Layout.astro';
import { renderAstro } from '@/testing/renderAstro.ts';

it('escapes metadata and preserves dollar sequences in the body and head', async () => {
  const meta = { title: 'T&<"$&', description: 'D&<"$&' };
  const html = await renderAstro(Layout, {
    props: { locale: 'ja', meta },
    slots: { default: '<main>$&</main>' },
    url: 'https://example.org/gashuu/ja/',
  });
  expect(html).toContain('<main>$&</main>');
  expect(html).toContain('<title>T&amp;&lt;&quot;$&amp;</title>');
  expect(html).toContain('name="description" content="D&amp;&lt;&quot;$&amp;"');
  expect(html).toContain('property="og:title" content="T&amp;&lt;&quot;$&amp;"');
  expect(html).toContain('property="og:description" content="D&amp;&lt;&quot;$&amp;"');
});

it.each([
  { path: '/gashuu/', chooseLanguage: undefined },
  { path: '/gashuu/ja/', chooseLanguage: true },
])('uses chooseLanguage=$chooseLanguage at $path', async ({ path, chooseLanguage }) => {
  const html = await renderAstro(Layout, {
    props: {
      locale: 'ja',
      meta: { title: 'Title', description: 'Description' },
      chooseLanguage,
    },
    url: new URL(path, 'https://example.org'),
  });
  expect(html.match(/<script>[^<]*gashuu-site\.lang[^<]*<\/script>/g) ?? []).toHaveLength(
    chooseLanguage ? 1 : 0,
  );
});
