import { renderToStaticMarkup } from 'react-dom/server';
import { expect, test } from 'vitest';
import { Surface } from './Surface.tsx';

test.each([
  ['dark', 'bg-ink', 'text-cream', 'cream'],
  ['cream', 'bg-cream', 'text-ink', 'focus'],
  ['alt', 'bg-cream-alt', 'text-ink', 'focus'],
] as const)('sets background, text and focus colors for %s', (tone, background, text, ring) => {
  const markup = renderToStaticMarkup(<Surface tone={tone}>Content</Surface>);
  expect(markup).toMatch(/^<div .*?>Content<\/div>$/);
  const classes = markup.match(/class="([^"]+)"/)?.[1].split(' ');
  expect(classes).toEqual(
    expect.arrayContaining([background, text, `[--focus-ring:var(--color-${ring})]`]),
  );
});

test('renders the requested element with its id and extra class', () => {
  const markup = renderToStaticMarkup(
    <Surface tone="dark" as="section" id="intro" className="flex">
      Content
    </Surface>,
  );
  expect(markup).toMatch(/^<section .*?>Content<\/section>$/);
  expect(markup).toContain('id="intro"');
  expect(markup).toContain('flex');
  expect(markup).toContain('bg-ink');
});
