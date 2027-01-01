import { globSync, readFileSync } from 'node:fs';
import { expect, it } from 'vitest';
import { buildTailwindCss } from '../../../build/buildTailwindCss.ts';

const literal = /(['"`])([\s\S]*?)\1/g;

function astroClassValues(source: string) {
  const attributes = [...source.matchAll(/\sclass(?::list)?\s*=\s*("[^"]*"|'[^']*'|\{[^}]*\})/g)];
  const values = attributes.map(([, value]) => value);

  // Include frontmatter constants referenced by class expressions.
  const identifiers = new Set(values.join(' ').replace(literal, '').match(/\w+/g));
  for (const [, name, value] of source.matchAll(/^const\s+(\w+)\s*=\s*([^;]+);/gm)) {
    if (identifiers.has(name)) values.push(value);
  }

  return values;
}

function* spacingUtilities(values: string[]) {
  for (const value of values) {
    for (const [, , classes] of value.matchAll(literal)) {
      for (const token of classes.split(/\s+/)) {
        if (/^(?:\S+:)?!?-?(?:[pm][trblxyse]?|gap)-/.test(token)) yield token;
      }
    }
  }
}

it('generates CSS for every landing component padding, margin and gap utility', async () => {
  const fixtures: Record<string, string> = {};
  const utilities = new Set<string>();
  const files = globSync('src/landing/**/*.{astro,ts}', {
    exclude: ['**/*.test.ts', '**/*[Cc]opy.ts'],
  });
  for (const file of files) {
    const source = readFileSync(file, 'utf8');
    fixtures[file] = source;
    const values = file.endsWith('.astro') ? astroClassValues(source) : [source];
    for (const token of spacingUtilities(values)) utilities.add(token);
  }
  expect(utilities.size).toBeGreaterThan(0);

  const css = await buildTailwindCss('src/landing/foundation/theme.css', fixtures);
  const selectors = new Set([...css.matchAll(/\.((?:[\w-]|\\.)+)/g)].map(([, name]) => name));
  const missing = [...utilities].filter(
    (token) => !selectors.has(token.replace(/[^\w-]/g, '\\$&')),
  );
  expect(missing).toEqual([]);
});
