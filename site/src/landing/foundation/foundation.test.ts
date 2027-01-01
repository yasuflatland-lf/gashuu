import { expect, it } from 'vitest';
import { renderAstro } from '@/testing/renderAstro.ts';
import Action from './Action.astro';
import { actionClass } from './actions.ts';
import BrandMark from './BrandMark.astro';
import Container from './Container.astro';
import PageShell from './PageShell.astro';
import SectionHeading from './SectionHeading.astro';

const slots = { default: 'Read more' };

it('places one decorative sheen before all slotted content', async () => {
  const html = await renderAstro(PageShell, { props: { class: 'extra' }, slots });
  expect(html).toMatch(/<div id="top" class="midnight extra">[\s\S]*<\/svg>\s*Read more/);
  expect(html.match(/<svg /g)).toHaveLength(1);
  for (const attribute of [
    'viewBox="0 0 1440 3750"',
    'preserveAspectRatio="none"',
    'aria-hidden="true"',
    'focusable="false"',
  ])
    expect(html).toContain(attribute);
  expect(html.match(/<path /g)).toHaveLength(19);
  expect(html.match(/<g /g)).toHaveLength(2);
  expect(html.match(/<stop /g)).toHaveLength(18);
  const ids = [...html.matchAll(/<linearGradient id="([^"]+)"/g)].map((match) => match[1]);
  expect(ids).toHaveLength(2);
  const fills = [...html.matchAll(/fill="url\(#([^)]+)\)"/g)].map((match) => match[1]);
  expect(fills).toHaveLength(19);
  expect(new Set(fills)).toEqual(new Set(ids));
  expect(html).not.toMatch(/#[a-f\d]{6}/i);
});

it('provides a rail and an overridable section heading', async () => {
  expect(await renderAstro(Container)).toContain('<div class="rail"');
  expect(
    await renderAstro(Container, { props: { as: 'nav', id: 'links', class: 'flex' }, slots }),
  ).toMatch(/<nav .*class="rail flex".*Read more/);
  const flush = await renderAstro(Container, { props: { class: 'py-section py-0' } });
  expect(flush).toContain('class="rail py-0"');
  const heading = await renderAstro(SectionHeading, {
    props: { id: 'title', class: 'mb-0' },
    slots,
  });
  expect(heading).toMatch(/<h2 .*id="title".*Read more/);
  expect(heading).toContain('text-heading');
  expect(heading).toContain('mb-0');
  expect(heading).not.toContain('mb-group');
});

it('uses the base-aware decorative Silver mark', async () => {
  const html = await renderAstro(BrandMark);
  for (const attr of ['src="/gashuu/assets/logo-mark.svg"', 'alt=""', 'width="40"', 'height="40"'])
    expect(html).toContain(attr);
});

it('forwards native attributes and defaults to a non-submitting primary button', async () => {
  const button = await renderAstro(Action, {
    props: { disabled: true, 'data-os': 'linux' },
    slots,
  });
  for (const part of [
    '<button',
    'type="button"',
    'disabled',
    'data-os="linux"',
    'bg-primary',
    'Read more',
  ])
    expect(button).toContain(part);
  const link = await renderAstro(Action, {
    props: {
      href: '#faq',
      target: '_blank',
      rel: 'noopener',
      variant: 'outline',
      'aria-label': 'FAQ',
    },
    slots,
  });
  for (const part of [
    '<a ',
    'href="#faq"',
    'target="_blank"',
    'rel="noopener"',
    'aria-label="FAQ"',
    'border-link',
  ])
    expect(link).toContain(part);
});

it('shares variant styles and accepts utility overrides', () => {
  expect(actionClass('underline')).toContain('border-underline');
  expect(actionClass('text')).toContain('hover:underline');
  expect(actionClass('primary', 'px-0')).not.toContain('px-fib-21');
});
