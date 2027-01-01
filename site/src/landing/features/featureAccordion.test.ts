import { afterEach, expect, test, vi } from 'vitest';
import { FEATURE_IDS, type FeatureId } from '../../domain/demo.ts';
import { setUpDemoPlayer } from '../media/demoPlayer.ts';
import { setUpFeatureAccordion } from './featureAccordion.ts';

class Control extends EventTarget {
  hidden = false;
  attributes = new Map<string, string>();
  setAttribute(key: string, value: string) {
    this.attributes.set(key, value);
  }
  removeAttribute(key: string) {
    this.attributes.delete(key);
  }
  click() {
    this.dispatchEvent(new Event('click'));
  }
}

afterEach(() => vi.unstubAllGlobals());

function fixture() {
  vi.stubGlobal(
    'IntersectionObserver',
    class {
      observe() {}
      disconnect() {}
    },
  );
  const page = Object.assign(new EventTarget(), { activeElement: null as object | null });
  const nodes = new Map<string, unknown>();
  const root = {
    ownerDocument: page,
    querySelector: (key: string) => nodes.get(key),
  } as unknown as HTMLElement;
  function focusableControl() {
    const control = Object.assign(new Control(), {
      focus: vi.fn(() => {
        page.activeElement = control;
      }),
    });
    return control;
  }
  function entry(id: FeatureId) {
    const trigger = focusableControl();
    const text = { hidden: false, contains: (target: unknown) => target === text };
    const play = focusableControl();
    const video = Object.assign(focusableControl(), {
      src: '',
      paused: true,
      currentTime: 0,
      hidden: true,
      canPlayType: () => 'probably',
      play: vi.fn(async () => {
        video.paused = false;
      }),
      pause: vi.fn(() => {
        video.paused = true;
      }),
      load: vi.fn(),
      removeAttribute(name: string) {
        if (name === 'src') video.src = '';
      },
    });
    const controls: Record<string, Control> = {
      video,
      '[data-demo-play]': play,
      '[data-demo-action]': new Control(),
      '[data-demo-error]': new Control(),
      '[data-demo-retry]': new Control(),
      '[data-demo-fallback]': new Control(),
    };
    const contains = (target: unknown) => target === video || target === play;
    const media = {
      hidden: false,
      contains,
      querySelector: (key: string) => (key === '[data-demo-player]' ? host : null),
    };
    const host = {
      ownerDocument: page,
      contains,
      closest: () => (media.hidden ? media : null),
      dataset: { mp4: `${id}.mp4`, webm: `${id}.webm`, loading: 'Loading' },
      querySelector: (key: string) => controls[key],
    } as unknown as HTMLElement;
    setUpDemoPlayer(host);
    nodes.set(`[data-feature-trigger="${id}"]`, trigger);
    nodes.set(`[data-feature-text="${id}"]`, text);
    nodes.set(`[data-feature-media="${id}"]`, media);
    return { id, trigger, text, media, play, video };
  }
  const entries = FEATURE_IDS.map(entry);
  function check(selected: FeatureId | 'all') {
    for (const { id, trigger, text, media } of entries) {
      const open = selected === 'all' || id === selected;
      expect(trigger.attributes.get('aria-expanded')).toBe(String(open));
      expect(trigger.attributes.get('aria-disabled')).toBe(open ? 'true' : undefined);
      expect(text.hidden).toBe(!open);
      expect(media.hidden).toBe(!open);
    }
  }
  const controller = setUpFeatureAccordion(root);
  const [spread, zoom, resume] = entries;
  return { root, page, controller, check, spread, zoom, resume, entries };
}

test('setup is idempotent, selection never loads clips and destroy restores all entries', () => {
  const { root, controller, check, zoom, resume, entries } = fixture();
  check('spread');
  zoom.trigger.click();
  expect(setUpFeatureAccordion(root)).toBe(controller);
  check('zoom');
  resume.trigger.click();
  check('resume');
  for (const { video } of entries) expect(video.play).not.toHaveBeenCalled();
  controller.destroy();
  zoom.trigger.click();
  check('all');
  expect(setUpFeatureAccordion(root)).not.toBe(controller);
  check('spread');
});

test.each(['video', 'text'] as const)(
  'moves focus from %s before resetting the still-visible player',
  async (target) => {
    const { page, spread, zoom, check } = fixture();
    spread.play.click();
    await Promise.resolve();
    spread.video.currentTime = 2;
    spread.trigger.click();
    expect(spread.video.paused).toBe(false);
    expect(spread.video.currentTime).toBe(2);
    page.activeElement = spread[target];
    spread.video.pause.mockImplementationOnce(() => {
      expect(page.activeElement).toBe(zoom.trigger);
      expect(spread.media.hidden).toBe(false);
      spread.video.paused = true;
    });
    zoom.trigger.click();
    check('zoom');
    expect(zoom.trigger.focus).toHaveBeenCalledWith({ preventScroll: true });
    expect(spread.video.currentTime).toBe(0);
    expect(spread.video.src).toBe('');
    expect(spread.video.hidden).toBe(true);
  },
);

test('rapid selection cancels pending playback and stops playing clips without stealing focus', async () => {
  const { page, spread, zoom, resume, check } = fixture();
  let finish!: () => void;
  spread.video.play.mockImplementationOnce(
    () =>
      new Promise<void>((resolve) => {
        finish = resolve;
      }),
  );
  spread.play.click();
  expect(spread.play.attributes.get('aria-disabled')).toBe('true');
  page.activeElement = page;
  zoom.trigger.click();
  expect(spread.video.src).toBe('');
  zoom.play.click();
  await Promise.resolve();
  expect(zoom.video.paused).toBe(false);
  page.activeElement = page;
  resume.trigger.click();
  expect(zoom.video.paused).toBe(true);
  resume.play.click();
  finish();
  await Promise.resolve();
  check('resume');
  for (const { video, play, trigger } of [spread, zoom]) {
    expect(video.paused).toBe(true);
    expect(video.src).toBe('');
    expect(video.hidden).toBe(true);
    expect(play.hidden).toBe(false);
    expect(play.attributes.has('aria-disabled')).toBe(false);
    expect(trigger.focus).not.toHaveBeenCalled();
  }
  expect(resume.video.paused).toBe(false);
  expect(resume.video.hidden).toBe(false);
  expect(resume.trigger.focus).not.toHaveBeenCalled();
});
