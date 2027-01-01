import { expect, it } from 'vitest';
import { cn } from './utils.ts';

it('combines conditional classes and resolves Tailwind conflicts', () => {
  expect(cn('p-2', { hidden: false, flex: true }, ['p-4'])).toBe('flex p-4');
});
