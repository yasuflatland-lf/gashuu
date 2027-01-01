import { expect, test } from 'vitest';
import { setUpPlatformSelectors } from './platformSelector.ts';

class Button extends EventTarget {
  attributes = new Map<string, string>();
  setAttribute(name: string, value: string) {
    this.attributes.set(name, value);
  }
}

test('enhances the chooser and keeps one pressed button and visible panel on native clicks', () => {
  const buttons = [new Button(), new Button(), new Button()];
  const panels = buttons.map(() => ({ hidden: false }));
  const group = {
    hidden: true,
    querySelectorAll: (selector: string) => (selector === 'button' ? buttons : []),
  };
  const chooser = {
    dataset: {} as Record<string, string>,
    querySelector: (selector: string) => (selector === '[role="group"]' ? group : null),
    querySelectorAll: (selector: string) => (selector === '[data-panel]' ? panels : []),
  };
  const root = {
    querySelectorAll: (selector: string) =>
      selector === '[data-platform-selector]' ? [chooser] : [],
  };
  setUpPlatformSelectors(root as unknown as ParentNode);
  expect(group.hidden).toBe(false);
  expect(chooser.dataset.enhanced).toBeDefined();
  function check(selected: number) {
    expect(buttons.map((b) => b.attributes.get('aria-pressed'))).toEqual(
      buttons.map((_, i) => String(i === selected)),
    );
    expect(panels.map((p) => p.hidden)).toEqual(panels.map((_, i) => i !== selected));
  }
  check(0);
  for (const index of [1, 2, 2, 0]) {
    buttons[index].dispatchEvent(new Event('click'));
    check(index);
  }
});
