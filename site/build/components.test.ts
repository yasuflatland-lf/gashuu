import { readFileSync } from 'node:fs';
import { rawConfigSchema } from 'shadcn/schema';
import { expect, it } from 'vitest';

it('configures the installed shadcn CLI for the shared class utility', () => {
  const config = rawConfigSchema.parse(JSON.parse(readFileSync('components.json', 'utf8')));
  expect(config.aliases.utils).toBe('@/lib/utils');
});
