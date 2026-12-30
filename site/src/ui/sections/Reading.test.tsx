import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { COPY } from '../../content/index.ts';
import { Reading } from './Reading.tsx';

const images = {
  pageTurns: ['reading-page-turns.jpg', 990, 612],
  zoom: ['reading-zoom.jpg', 472, 292],
  resume: ['reading-resume.jpg', 647, 400],
} as const;

describe.each(['ja', 'en'] as const)('Reading (%s)', (locale) => {
  const copy = COPY[locale].reading;
  const html = renderToStaticMarkup(<Reading copy={copy} />);

  it('renders a cream reading section with one level-two heading', () => {
    expect(html).toMatch(/<section id="reading" class="bg-cream /);
    expect(html.match(/<h2\b/g)).toHaveLength(1);
    expect(html).toContain(`>${copy.heading}</h2>`);
  });

  it('pairs each column with its decorative image in copy order', () => {
    const columns = html.match(/<li\b.*?<\/li>/gs) ?? [];
    expect(columns).toHaveLength(3);
    expect(html.match(/<h3\b/g)).toHaveLength(3);
    for (const [index, column] of copy.columns.entries()) {
      const markup = columns[index];
      const [file, width, height] = images[column.id];
      const image = markup?.match(/<img\b[^>]*>/)?.[0];
      expect(image).toContain(`src="/gashuu/assets/${file}"`);
      expect(image).toContain('alt=""');
      expect(image).toContain('loading="lazy"');
      expect(image).toContain(`width="${width}"`);
      expect(image).toContain(`height="${height}"`);
      expect(markup).toContain(`>${column.title}</h3>`);
      expect(markup).toContain(renderToStaticMarkup(column.text));
    }
  });
});
