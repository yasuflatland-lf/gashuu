import { expect, test, vi } from 'vitest';
import { realignAnchor } from './realignAnchor.ts';

function setup(hash: string, type?: string) {
  const scrollIntoView = vi.fn();
  const document = Object.assign(new EventTarget(), {
    getElementById: (id: string) => (id === 'download' ? { scrollIntoView } : null),
  });
  realignAnchor({
    document,
    location: { hash },
    performance: {
      getEntriesByType: (name: string) => (name === 'navigation' && type ? [{ type }] : []),
    },
  } as unknown as Window);
  return { scrollIntoView, ready: () => document.dispatchEvent(new Event('DOMContentLoaded')) };
}

test('realigns the fragment after enhancements on fresh navigation', () => {
  const { scrollIntoView, ready } = setup('#down%6Coad', 'navigate');
  expect(scrollIntoView).not.toHaveBeenCalled();
  ready();
  expect(scrollIntoView).toHaveBeenCalledOnce();
});

test.each(['reload', 'back_forward', undefined])('leaves scroll alone for %s', (type) => {
  const { scrollIntoView, ready } = setup('#download', type);
  ready();
  expect(scrollIntoView).not.toHaveBeenCalled();
});

test.each(['', '#', '#unknown', '#%zz', '#['])('ignores invalid target %s', (hash) => {
  const { scrollIntoView, ready } = setup(hash, 'navigate');
  ready();
  expect(scrollIntoView).not.toHaveBeenCalled();
});
