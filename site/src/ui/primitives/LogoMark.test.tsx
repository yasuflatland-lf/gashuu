import { renderToStaticMarkup } from 'react-dom/server';
import { expect, test } from 'vitest';
import { LogoMark } from './LogoMark.tsx';

test('renders the decorative mark under the site base path', () => {
  const markup = renderToStaticMarkup(<LogoMark className="block" />);
  expect(markup).toMatch(/<img [^>]*src="\/gashuu\/assets\/logo-mark\.svg"/);
  expect(markup).toContain('alt=""');
  expect(markup).toContain('class="block"');
});
