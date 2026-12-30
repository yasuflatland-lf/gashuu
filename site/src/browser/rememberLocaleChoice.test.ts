import { expect, test, vi } from 'vitest';
import { rememberLocaleChoice } from './rememberLocaleChoice.ts';

function link(value: string) {
  const element = new EventTarget();
  return Object.assign(element, {
    getAttribute: (name: string) => (name === 'data-locale-choice' ? value : null),
  });
}

function rootWith(...links: ReturnType<typeof link>[]): ParentNode {
  return {
    querySelectorAll: (selector: string) => (selector === '[data-locale-choice]' ? links : []),
  } as unknown as ParentNode;
}

test('clicks save only known choices without canceling navigation', () => {
  const links = [link('en'), link('fr'), link('ja')];
  const setItem = vi.fn();
  const storage: Storage = {
    length: 0,
    clear: vi.fn(),
    key: vi.fn(),
    removeItem: vi.fn(),
    getItem: vi.fn(),
    setItem,
  };
  rememberLocaleChoice(rootWith(...links), () => storage);
  expect(setItem).not.toHaveBeenCalled();
  for (const element of links) {
    const click = new Event('click', { cancelable: true });
    const preventDefault = vi.spyOn(click, 'preventDefault');
    element.dispatchEvent(click);
    expect(preventDefault).not.toHaveBeenCalled();
  }
  expect(setItem.mock.calls).toEqual([
    ['gashuu-site.lang', 'en'],
    ['gashuu-site.lang', 'ja'],
  ]);
});

test('blocked storage leaves the link usable', () => {
  const element = link('ja');
  rememberLocaleChoice(rootWith(element), () => {
    throw new Error('Storage blocked');
  });
  expect(element.dispatchEvent(new Event('click', { cancelable: true }))).toBe(true);
});
