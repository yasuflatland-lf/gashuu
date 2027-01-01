import { FEATURE_IDS, type FeatureId } from '../../domain/demo.ts';
import { resetDemoPlayer } from '../media/demoPlayer.ts';

type FeatureAccordion = { destroy(): void };
const controllers = new WeakMap<HTMLElement, FeatureAccordion>();

export function setUpFeatureAccordion(root: HTMLElement): FeatureAccordion {
  const existing = controllers.get(root);
  if (existing) return existing;

  const entries = FEATURE_IDS.map((id) => {
    const trigger = root.querySelector<HTMLButtonElement>(`[data-feature-trigger="${id}"]`);
    const text = root.querySelector<HTMLElement>(`[data-feature-text="${id}"]`);
    const media = root.querySelector<HTMLElement>(`[data-feature-media="${id}"]`);
    if (!trigger || !text || !media) throw new Error(`Incomplete feature: ${id}`);
    return { id, trigger, text, media };
  });
  const listeners = new AbortController();
  let selected: FeatureId = 'spread';

  function render(active?: FeatureId) {
    for (const { id, trigger, text, media } of entries) {
      const expanded = active === undefined || id === active;
      trigger.setAttribute('aria-expanded', String(expanded));
      if (expanded) trigger.setAttribute('aria-disabled', 'true');
      else trigger.removeAttribute('aria-disabled');
      text.hidden = !expanded;
      media.hidden = !expanded;
    }
  }

  for (const { id, trigger } of entries) {
    trigger.addEventListener(
      'click',
      () => {
        if (selected === id) return;
        const previous = entries.find((entry) => entry.id === selected);
        if (!previous) return;
        const focused = root.ownerDocument.activeElement;
        if (previous.media.contains(focused) || previous.text.contains(focused)) {
          trigger.focus({ preventScroll: true });
        }
        const host = previous.media.querySelector('[data-demo-player]');
        if (host) resetDemoPlayer(host);
        selected = id;
        render(selected);
      },
      { signal: listeners.signal },
    );
  }
  render(selected);
  const controller = {
    destroy() {
      if (listeners.signal.aborted) return;
      listeners.abort();
      render();
      controllers.delete(root);
    },
  };
  controllers.set(root, controller);
  return controller;
}
