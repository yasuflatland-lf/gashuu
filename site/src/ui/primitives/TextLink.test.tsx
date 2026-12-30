import { renderToStaticMarkup } from 'react-dom/server';
import { expect, test } from 'vitest';
import { TextLink } from './TextLink.tsx';

test('renders an inline link with the shared underline offset', () => {
  const markup = renderToStaticMarkup(<TextLink href="/example">Example</TextLink>);
  expect(markup).toMatch(/^<a .*?>Example<\/a>$/);
  expect(markup).toContain('href="/example"');
  expect(markup).toMatch(/\bunderline\s/);
  expect(markup).toContain('decoration-1');
  expect(markup).toContain('underline-offset-(--link-underline-offset)');
});
