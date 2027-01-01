import { expect, it } from 'vitest';
import Fixture from '@/testing/Fixture.astro';
import { renderAstro } from './renderAstro.ts';

it('renders props, slots, request URL and static React children', async () => {
  const html = await renderAstro(Fixture, {
    props: { label: 'Hello' },
    slots: { default: 'Details' },
    url: 'https://example.com/gashuu/en/',
  });
  expect(html).toContain('<strong>Hello</strong>');
  expect(html).toContain('Details');
  expect(html).toContain('/gashuu/en/');
  expect(html).not.toContain('<astro-island');
});
