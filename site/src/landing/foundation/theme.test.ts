import { readFileSync } from 'node:fs';
import { expect, it } from 'vitest';
import { buildTailwindCss } from '../../../build/buildTailwindCss.ts';

const css = readFileSync(new URL('./theme.css', import.meta.url), 'utf8');

it('scans Midnight sources but skips TS and TSX tests in each directory', async () => {
  const fixtures: Record<string, string> = {
    'src/landing/foundation/Button.tsx': 'p-1',
    'src/browser/menu.ts': 'p-2',
    'src/pages/index.astro': 'p-3',
    'src/layouts/Layout.astro': 'p-4',
  };
  for (const file of Object.keys(fixtures)) {
    const stem = file.slice(0, file.lastIndexOf('.'));
    fixtures[`${stem}.test.ts`] = 'p-5';
    fixtures[`${stem}.test.tsx`] = 'p-6';
  }
  const output = await buildTailwindCss('src/landing/foundation/theme.css', fixtures);
  expect(output.match(/\.p-\d+/g)).toEqual(['.p-1', '.p-2', '.p-3', '.p-4']);
});

it('keeps inline-block limited to the display property', async () => {
  const output = await buildTailwindCss('src/landing/foundation/theme.css', {
    'src/landing/Hero.astro': '<span class="inline-block"></span>',
  });
  const rules = [...output.matchAll(/\.inline-block\s*\{([^}]+)\}/g)];
  expect(rules).toHaveLength(1);
  expect(rules[0][1]).toMatch(/^\s*display:\s*inline-block;?\s*$/);
});

it('sets the ring color before focus in the overridable base layer', () => {
  const base = css.split('@layer base {')[1]?.split('\n}')[0];
  const resting = base?.match(/\.midnight \*\s*\{([^}]+)\}/)?.[1] ?? '';
  expect(resting).toContain('outline-color: var(--color-ring);');
});

const colors = Object.fromEntries(
  [...css.matchAll(/--color-([\w-]+):\s*#([\da-f]+);/gi)].map(([, name, value]) => [name, value]),
);

it('defines the Midnight palette and focus alias', () => {
  expect(colors).toMatchObject({
    background: '181f2c',
    foreground: 'f2f6ff',
    'muted-foreground': 'acbdd4',
    brand: '5b8cff',
    primary: '94bbff',
    'primary-hover': 'b2ceff',
    'primary-foreground': '0a1528',
    link: '95baff',
    'link-hover': 'b5d0ff',
    copy: 'c0cee2',
    subtle: 'b6c7df',
    'footer-foreground': 'dbe6f5',
    border: 'a7c5ed33',
    'header-border': 'acbdd424',
    underline: 'aecbfb66',
    'media-outline': 'b1ccf12e',
    key: 'cadaf2',
    'key-surface': 'bedaff0d',
  });
  expect(css).toContain('--color-ring: var(--color-brand)');
});

function luminance(name: string) {
  const channels = [0, 2, 4].map((start) => {
    const n = Number.parseInt(colors[name].slice(start, start + 2), 16) / 255;
    return n <= 0.04045 ? n / 12.92 : ((n + 0.055) / 1.055) ** 2.4;
  });
  return channels[0] * 0.2126 + channels[1] * 0.7152 + channels[2] * 0.0722;
}

it('meets WCAG text and focus contrast on the base surfaces', () => {
  const ratio = (light: string, dark: string) =>
    (luminance(light) + 0.05) / (luminance(dark) + 0.05);
  for (const text of [
    'foreground',
    'muted-foreground',
    'copy',
    'subtle',
    'footer-foreground',
    'link',
    'link-hover',
    'key',
  ])
    expect(ratio(text, 'background'), text).toBeGreaterThanOrEqual(4.5);
  for (const fill of ['primary', 'primary-hover'])
    expect(ratio(fill, 'primary-foreground')).toBeGreaterThanOrEqual(4.5);
  expect(ratio('brand', 'background')).toBeGreaterThanOrEqual(3);
});

it('defines the type and spacing scales', () => {
  for (const size of [5, 8, 13, 21, 26, 34, 42, 55, 68, 89, 110]) {
    expect(css).toContain(`--spacing-fib-${size}: ${size}px;`);
  }
  for (const [name, size, leading] of [
    ['display', 3.4375, 1.3],
    ['subhead', 1.3125, 1.5],
    ['body', 1, 1.75],
    ['note', 0.875, 1.75],
    ['nav', 1, 1.5],
  ]) {
    expect(css).toContain(`--text-${name}: ${size}rem;`);
    expect(css).toContain(`--text-${name}--line-height: ${leading};`);
  }
  expect(css).toContain('--text-heading: var(--heading-size)');
  expect(css).toContain('--text-heading--line-height: 1.5');
});

it('switches inherited spacing, type and sheen at the rail breakpoint', () => {
  expect(css.match(/radial-gradient\(/g)).toHaveLength(9);
  expect(css).toContain('--container-wide: 901px');
  expect(css).toContain('min(87.64%, 1188px)');
  expect(css).toContain('min(calc(100% - 42px), 650px)');
  const [wide, compact] = css.split(/@container\s*\(max-width: 900px\)\s*\{\s*\.midnight > \*/);
  for (const [name, desktop, small] of [
    ['--section-space', '110px', '68px'],
    ['--group-space', '68px', '42px'],
    ['--label-space', '26px', '21px'],
    ['--heading-size', '2.125rem', '1.625rem'],
    ['filter', 'blur(34px)', 'blur(17px)'],
    ['filter', 'blur(13px)', 'blur(8px)'],
    ['opacity', '0.96', '0.8'],
  ]) {
    expect(wide).toContain(`${name}: ${desktop};`);
    expect(compact).toContain(`${name}: ${small};`);
  }
});

it('keeps the full-height sheen behind interactive content', () => {
  const rule = css.match(/\.midnight > \.sheen\s*\{([^}]+)\}/)?.[1];
  for (const declaration of [
    'position: absolute',
    'inset: 0',
    'width: 100%',
    'height: 100%',
    'z-index: -1',
    'pointer-events: none',
  ]) {
    expect(rule).toContain(declaration);
  }
  expect(css).toContain('outline: 2px solid var(--color-ring)');
  expect(css).toContain('outline-offset: 4px');
  expect(css).toMatch(/forced-colors: active[^}]+display: none/);
  expect(css).toMatch(/prefers-reduced-motion: reduce[^}]+transition: none/);
});
