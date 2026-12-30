import { renderToStaticMarkup } from 'react-dom/server';
import { expect, test } from 'vitest';
import { ActionLink } from './ActionLink.tsx';

test.each([
  ['filled', ['bg-cream', 'text-ink', 'hover:bg-cream-alt']],
  ['outlined', ['bg-transparent', 'border', 'border-cream', 'text-cream', 'hover:bg-ink-hover']],
] as const)('renders a %s action with its destination', (variant, styles) => {
  const markup = renderToStaticMarkup(
    <ActionLink href="/example" variant={variant} className="w-full">
      Example
    </ActionLink>,
  );
  expect(markup).toMatch(/^<a .*?>Example<\/a>$/);
  expect(markup).toContain('href="/example"');
  const classes = markup.match(/class="([^"]+)"/)?.[1].split(' ');
  expect(classes).toEqual(
    expect.arrayContaining(['h-fib-55', 'px-fib-21', 'text-note', 'w-full', ...styles]),
  );
});
