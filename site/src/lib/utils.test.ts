import { expect, it } from 'vitest';
import { cn } from './utils.ts';

it('combines conditional classes and resolves Tailwind conflicts', () => {
  expect(cn('p-2', { hidden: false, flex: true }, ['p-4'])).toBe('flex p-4');
});

it('merges Midnight sizes independently of color and resolves custom spacing', () => {
  expect(cn('text-body', 'text-foreground')).toBe('text-body text-foreground');
  expect(cn('text-display text-heading text-subhead text-note text-nav')).toBe('text-nav');
  expect(cn('py-section py-fib-21 mb-block mb-fib-34 gap-label gap-fib-13')).toBe(
    'py-fib-21 mb-fib-34 gap-fib-13',
  );
});
