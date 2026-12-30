import { renderToStaticMarkup } from 'react-dom/server';
import { expect, test } from 'vitest';
import { SectionHeading } from './SectionHeading.tsx';

test('renders a normal-weight second-level heading', () => {
  const markup = renderToStaticMarkup(<SectionHeading>Title</SectionHeading>);
  expect(markup).toMatch(/^<h2 .*?>Title<\/h2>$/);
  expect(markup).toContain('text-heading');
  expect(markup).toContain('font-normal');
});
