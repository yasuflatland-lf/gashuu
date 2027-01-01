import { readFileSync } from 'node:fs';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { resetDemoPlayer, setUpDemoPlayer, setUpDemoPlayers } from './demoPlayer.ts';

class Page extends EventTarget {
  fullscreenElement: EventTarget | null = null;
  exitFullscreen = vi.fn(async () => {
    this.fullscreenElement = null;
  });
  activeElement: EventTarget | null = null;
  visibilityState = 'visible';
  visibility(state: string) {
    this.visibilityState = state;
    this.dispatchEvent(new Event('visibilitychange'));
  }
}

let page: Page;
const observers = new Map<Element, Observer>();
class Observer {
  notify: IntersectionObserverCallback;
  constructor(callback: IntersectionObserverCallback) {
    this.notify = callback;
  }
  observe(host: Element) {
    observers.set(host, this);
  }
  disconnect = vi.fn();
  show(isIntersecting: boolean) {
    this.notify(
      [{ isIntersecting } as IntersectionObserverEntry],
      this as unknown as IntersectionObserver,
    );
  }
}

class Control extends EventTarget {
  hidden = true;
  textContent = 'Watch demo';
  attributes = new Map<string, string>();
  setAttribute(name: string, value: string) {
    this.attributes.set(name, value);
  }
  removeAttribute(name: string) {
    this.attributes.delete(name);
  }
  focus = vi.fn((_options: FocusOptions) => {
    page.activeElement = this;
  });
  fire(name: string) {
    this.dispatchEvent(new Event(name));
  }
  click() {
    page.activeElement = this;
    this.fire('click');
  }
}

class Video extends Control {
  keydown(key: string, options: KeyboardEventInit = {}, prevented = false) {
    const event = Object.assign(new Event('keydown', { cancelable: true }), { key, ...options });
    if (prevented) event.preventDefault();
    this.dispatchEvent(event);
    return event.defaultPrevented;
  }
  keyup(key: string) {
    const event = Object.assign(new Event('keyup', { cancelable: true }), { key });
    this.dispatchEvent(event);
    return event.defaultPrevented;
  }
  muted = false;
  error: Error | null = null;
  private source = '';
  get src() {
    return this.source;
  }
  set src(value: string) {
    this.source = value;
    this.error = null;
  }
  fail() {
    this.error = new Error();
    this.fire('error');
  }
  currentTime = 0;
  paused = true;
  canPlayType = vi.fn((_type: string) => 'probably');
  pause = vi.fn(() => {
    this.paused = true;
  });
  play = vi.fn(() => {
    this.paused = false;
    this.fire('play');
    return Promise.resolve();
  });
  load = vi.fn();
  override removeAttribute(name: string) {
    if (name === 'src') this.src = '';
    super.removeAttribute(name);
  }
}

function pendingPlay() {
  let resolve!: () => void;
  let reject!: (reason: Error) => void;
  const promise = new Promise<void>((success, failure) => {
    resolve = success;
    reject = failure;
  });
  return { promise, resolve, reject };
}

function fixture() {
  const video = new Video();
  const play = new Control();
  const action = new Control();
  const retry = new Control();
  const error = new Control();
  const fallback = new Control();
  fallback.hidden = false;
  const nodes: Record<string, Control> = {
    video,
    '[data-demo-play]': play,
    '[data-demo-action]': action,
    '[data-demo-retry]': retry,
    '[data-demo-error]': error,
    '[data-demo-fallback]': fallback,
  };
  const host = {
    ownerDocument: page,
    hidden: false,
    dataset: { mp4: 'one.mp4', webm: 'two.webm', loading: 'Loading' },
    querySelector: (key: string) => nodes[key] ?? null,
    contains: (el: Control) => Object.values(nodes).includes(el),
    closest: (key: string) => (key === '[hidden]' && host.hidden ? host : null),
  } as unknown as HTMLElement;
  return { video, play, retry, action, error, fallback, host, nodes };
}

function setup() {
  const f = fixture();
  const controller = setUpDemoPlayer(f.host);
  return { ...f, controller, observer: observers.get(f.host) as Observer };
}

beforeEach(() => {
  page = new Page();
  vi.stubGlobal('IntersectionObserver', Observer);
});
afterEach(() => {
  for (const host of observers.keys()) setUpDemoPlayer(host as HTMLElement).destroy();
  observers.clear();
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

const focusOptions = { preventScroll: true };

test('reduced motion disables the pill transition', () => {
  const source = readFileSync(new URL('./DemoPlayer.astro', import.meta.url), 'utf8');
  expect(source).toMatch(
    /@media\s*\(prefers-reduced-motion:\s*reduce\)\s*\{\s*\.pill\s*\{\s*transition:\s*none;/,
  );
});

test('only activation loads media even on screen, and ended restores focus', async () => {
  const { observer, video, play, action, fallback } = setup();
  expect(video.src).toBe('');
  expect(video.play).not.toHaveBeenCalled();
  observer.show(true);
  expect(fallback.hidden).toBe(true);
  expect(video.src).toBe('');
  expect(video.play).not.toHaveBeenCalled();
  play.click();
  play.click();
  expect(video.play).toHaveBeenCalledOnce();
  expect(video.muted).toBe(true);
  expect(video.hidden).toBe(true);
  expect(play.attributes.get('aria-disabled')).toBe('true');
  expect(action.textContent).toBe('Loading');
  await Promise.resolve();
  expect(video.hidden).toBe(false);
  expect(video.focus).toHaveBeenCalledWith(focusOptions);
  video.currentTime = 12;
  video.fire('ended');
  expect(video.currentTime).toBe(0);
  expect(video.hidden).toBe(true);
  expect(play.hidden).toBe(false);
  expect(action.textContent).toBe('Watch demo');
  expect(play.focus).toHaveBeenCalledWith(focusOptions);
});

test.each(['play', 'retry'] as const)(
  'focuses the video when the browser leaves focus outside on a %s click',
  async (button) => {
    const player = setup();
    if (button === 'retry') {
      player.video.play.mockRejectedValueOnce(new DOMException('', 'NotAllowedError'));
      player.play.click();
      await Promise.resolve();
    }
    page.activeElement = page;
    player[button].fire('click');
    await Promise.resolve();
    expect(player.video.focus).toHaveBeenCalledWith(focusOptions);
    expect(page.activeElement).toBe(player.video);
  },
);

test('Space ends paused when Chrome also toggles on keyup', async () => {
  vi.useFakeTimers();
  const { play, video } = setup();
  play.click();
  await Promise.resolve();
  video.keydown(' ');
  video.keyup(' ');
  video.paused = !video.paused;
  vi.runAllTimers();
  expect(video.paused).toBe(true);
});

test.each(['focusout', 'reset'] as const)('%s clears a held Space', async (reason) => {
  const { play, video, controller } = setup();
  play.click();
  await Promise.resolve();
  video.keydown(' ');
  if (reason === 'reset') controller.reset();
  else video.fire('focusout');
  expect(video.keyup(' ')).toBe(false);
});

test.each(['reset', 'destroy'] as const)('%s invalidates a queued Space', async (reason) => {
  vi.useFakeTimers();
  const { play, video, controller } = setup();
  play.click();
  await Promise.resolve();
  video.keydown(' ');
  video.keyup(' ');
  controller[reason]();
  if (reason === 'reset') {
    play.click();
    await Promise.resolve();
  }
  video.pause.mockClear();
  vi.runAllTimers();
  expect(video.pause).not.toHaveBeenCalled();
});

test('Space prevents scrolling and toggles playback once per press', async () => {
  vi.useFakeTimers();
  const { play, video, observer } = setup();
  play.click();
  await Promise.resolve();
  expect(page.activeElement).toBe(video);
  expect(video.keydown(' ')).toBe(true);
  expect(video.keydown(' ', { repeat: true })).toBe(true);
  expect(video.keyup(' ')).toBe(true);
  expect(video.paused).toBe(false);
  vi.runAllTimers();
  expect(video.paused).toBe(true);
  expect(video.play).toHaveBeenCalledOnce();
  expect(video.keydown(' ')).toBe(true);
  expect(video.keyup(' ')).toBe(true);
  vi.runAllTimers();
  expect(video.paused).toBe(false);
  observer.show(false);
  video.keydown(' ');
  video.keyup(' ');
  vi.runAllTimers();
  expect(video.play).toHaveBeenCalledTimes(3);
  expect(video.paused).toBe(true);
});

test('a rejected Space resume leaves the peer playing', async () => {
  vi.useFakeTimers();
  const a = setup();
  const b = setup();
  a.play.click();
  await Promise.resolve();
  b.play.click();
  await Promise.resolve();
  a.video.focus(focusOptions);
  a.video.play.mockRejectedValueOnce(new Error());
  a.video.keydown(' ');
  a.video.keyup(' ');
  vi.runAllTimers();
  await Promise.resolve();
  expect(a.video.play).toHaveBeenCalledTimes(2);
  expect(b.video.paused).toBe(false);
  a.video.keydown(' ');
  a.video.keyup(' ');
  vi.runAllTimers();
  expect(b.video.paused).toBe(true);
});

test('Space respects shortcuts, handled events and Tab into native controls', async () => {
  vi.useFakeTimers();
  const { play, video } = setup();
  play.click();
  await Promise.resolve();
  for (const modifier of [{ ctrlKey: true }, { metaKey: true }, { altKey: true }]) {
    expect(video.keydown(' ', modifier)).toBe(false);
  }
  video.keydown(' ', {}, true);
  expect(video.keydown('Tab')).toBe(false);
  expect(video.keydown(' ')).toBe(false);
  expect(video.keyup(' ')).toBe(false);
  expect(video.pause).not.toHaveBeenCalled();
  video.fire('focusout');
  video.focus(focusOptions);
  expect(video.keydown(' ')).toBe(true);
  expect(video.keyup(' ')).toBe(true);
  vi.runAllTimers();
  expect(video.paused).toBe(true);
});

test.each(['ended', 'reset', 'error', 'destroy'] as const)(
  '%s requests fullscreen exit before hiding the video',
  async (reason) => {
    const { video, play, controller, error } = setup();
    video.canPlayType.mockReturnValueOnce('probably').mockReturnValueOnce('');
    play.click();
    await Promise.resolve();
    page.fullscreenElement = video;
    page.exitFullscreen.mockImplementationOnce(async () => {
      if (!video.hidden) page.fullscreenElement = null;
    });
    if (reason === 'ended') video.fire('ended');
    else if (reason === 'error') video.fail();
    else controller[reason]();
    expect(page.fullscreenElement).toBeNull();
    expect(video.hidden).toBe(true);
    expect(error.hidden).toBe(reason !== 'error');
  },
);

test('fullscreen ignores viewport changes but respects tab and panel visibility', async () => {
  const { video, play, host, observer } = setup();
  play.click();
  await Promise.resolve();
  page.fullscreenElement = video;
  observer.show(false);
  expect(video.paused).toBe(false);
  page.visibility('hidden');
  expect(video.paused).toBe(true);
  page.visibility('visible');
  await video.play();
  expect(video.paused).toBe(false);
  host.hidden = true;
  observer.show(false);
  expect(video.hidden).toBe(true);
  expect(page.fullscreenElement).toBeNull();
});

test('another fullscreen element does not prevent pausing or lose fullscreen on reset', async () => {
  const { video, play, observer, controller } = setup();
  play.click();
  await Promise.resolve();
  page.fullscreenElement = play;
  observer.show(false);
  expect(video.paused).toBe(true);
  controller.reset();
  expect(page.fullscreenElement).toBe(play);
});

test.each(['missing', 'rejected'])('reset tolerates %s fullscreen exit', async (reason) => {
  const { video, play, controller } = setup();
  play.click();
  await Promise.resolve();
  page.fullscreenElement = video;
  if (reason === 'missing') Object.assign(page, { exitFullscreen: undefined });
  else page.exitFullscreen.mockRejectedValueOnce(new Error());
  controller.reset();
  expect(play.hidden).toBe(false);
  expect(video.hidden).toBe(true);
});

test('button and native play exclude peers without rewinding started playback', async () => {
  const a = setup();
  const b = setup();
  a.play.click();
  await Promise.resolve();
  a.video.currentTime = 4;
  b.play.click();
  await Promise.resolve();
  expect(a.video.paused).toBe(true);
  expect(a.video.currentTime).toBe(4);
  expect(b.video.paused).toBe(false);
  await a.video.play();
  expect(b.video.paused).toBe(true);
});

test('skips unsupported MP4 and reports no playable codecs', async () => {
  const { video, play, error } = setup();
  video.canPlayType.mockImplementation((type) =>
    type === 'video/webm; codecs="vp9"' ? 'maybe' : '',
  );
  play.click();
  expect(video.canPlayType).toHaveBeenCalledWith('video/mp4; codecs="avc1.42E01E"');
  expect(video.src).toBe('two.webm');
  await Promise.resolve();
  video.fire('ended');
  video.canPlayType.mockReturnValue('');
  play.click();
  expect(error.hidden).toBe(false);
  expect(video.play).toHaveBeenCalledOnce();
});

test('a media error and rejection for the same attempt advance only once', async () => {
  const { video, play, error } = setup();
  video.play.mockRejectedValueOnce(new Error());
  play.click();
  expect(video.src).toBe('one.mp4');
  video.fail();
  await Promise.resolve();
  expect(video.src).toBe('two.webm');
  expect(video.hidden).toBe(false);
  expect(error.hidden).toBe(true);
  video.fail();
  expect(error.hidden).toBe(false);
});

test('source rejection tries WebM while blocked playback offers immediate retry', async () => {
  const { video, play, retry, error } = setup();
  video.play.mockRejectedValueOnce(new DOMException('', 'NotAllowedError'));
  play.click();
  await Promise.resolve();
  expect(video.play).toHaveBeenCalledOnce();
  expect(error.hidden).toBe(false);
  expect(retry.focus).toHaveBeenCalledWith(focusOptions);
  video.play.mockRejectedValueOnce(new Error());
  retry.click();
  await Promise.resolve();
  expect(video.src).toBe('two.webm');
  await Promise.resolve();
  expect(video.hidden).toBe(false);
  expect(error.hidden).toBe(true);
  expect(video.focus).toHaveBeenCalledWith(focusOptions);
});

test('an abort restores idle without trying another codec', async () => {
  const { video, play, error } = setup();
  video.play.mockRejectedValueOnce(new DOMException('', 'AbortError'));
  play.click();
  await Promise.resolve();
  expect(play.hidden).toBe(false);
  expect(error.hidden).toBe(true);
  expect(video.play).toHaveBeenCalledOnce();
});

test('rapid resets and peer activation invalidate pending successes and failures', async () => {
  const a = setup();
  const b = setup();
  const first = pendingPlay();
  const second = pendingPlay();
  a.video.play.mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise);
  a.play.click();
  resetDemoPlayer(a.host);
  a.play.click();
  b.play.click();
  expect(a.action.textContent).toBe('Watch demo');
  first.reject(new Error());
  a.video.paused = false;
  second.resolve();
  await Promise.resolve();
  expect(a.video.paused).toBe(true);
  expect(a.error.hidden).toBe(true);
  expect(a.video.hidden).toBe(true);
  expect(b.video.paused).toBe(false);
  expect(page.activeElement).toBe(b.video);
});

test('a stale resolution leaves a newer playback alone and never steals focus', async () => {
  const { video, play, controller } = setup();
  const first = pendingPlay();
  video.play.mockReturnValueOnce(first.promise);
  play.click();
  controller.reset();
  play.click();
  page.activeElement = page;
  await Promise.resolve();
  first.resolve();
  await Promise.resolve();
  expect(video.paused).toBe(false);
  video.fire('ended');
  expect(page.activeElement).toBe(page);
});

test.each(['offscreen', 'tab', 'panel'])(
  'pending playback stops when hidden by %s',
  async (reason) => {
    const { host, observer, video, play } = setup();
    play.click();
    play.focus.mockClear();
    if (reason === 'panel') host.hidden = true;
    if (reason === 'tab') page.visibility('hidden');
    if (reason === 'offscreen') observer.show(false);
    video.paused = false;
    await Promise.resolve();
    expect(video.paused).toBe(true);
    expect(video.hidden).toBe(reason === 'panel');
    expect(play.focus).not.toHaveBeenCalled();
  },
);

test('viewport and tab pause without resuming, hidden panel rewinds', async () => {
  const { host, observer, video, play } = setup();
  play.click();
  await Promise.resolve();
  video.currentTime = 3;
  observer.show(false);
  observer.show(true);
  expect(video.paused).toBe(true);
  await video.play();
  page.visibility('hidden');
  page.visibility('visible');
  expect(video.paused).toBe(true);
  expect(video.currentTime).toBe(3);
  expect(video.play).toHaveBeenCalledTimes(2);
  host.hidden = true;
  observer.show(false);
  expect(video.currentTime).toBe(0);
  expect(play.hidden).toBe(false);
});

test('bulk setup skips incomplete hosts and cleans up once, allowing re-setup', async () => {
  const bad = fixture();
  delete bad.nodes.video;
  const f = fixture();
  const root = {
    querySelectorAll: (key: string) => (key === '[data-demo-player]' ? [bad.host, f.host] : []),
  } as unknown as ParentNode;
  resetDemoPlayer(f.host);
  vi.stubGlobal('IntersectionObserver', undefined);
  setUpDemoPlayers(root)();
  expect(f.fallback.hidden).toBe(false);
  vi.stubGlobal('IntersectionObserver', Observer);
  const cleanup = setUpDemoPlayers(root);
  expect(bad.fallback.hidden).toBe(false);
  expect(f.fallback.hidden).toBe(true);
  const controller = setUpDemoPlayer(f.host);
  expect(setUpDemoPlayer(f.host)).toBe(controller);
  const observer = observers.get(f.host);
  f.play.click();
  cleanup();
  cleanup();
  await Promise.resolve();
  expect(observer?.disconnect).toHaveBeenCalledOnce();
  expect(f.play.hidden).toBe(true);
  expect(f.video.hidden).toBe(true);
  expect(f.video.src).toBe('');
  expect(f.fallback.hidden).toBe(false);
  f.video.pause.mockClear();
  f.play.click();
  f.retry.click();
  f.video.fire('ended');
  page.visibility('hidden');
  expect(f.video.pause).not.toHaveBeenCalled();
  expect(f.video.play).toHaveBeenCalledOnce();
  expect(setUpDemoPlayer(f.host)).not.toBe(controller);
  expect(f.play.hidden).toBe(false);
});

test('a queued error after rejection cannot skip the new source', async () => {
  const { video, play, error } = setup();
  video.play.mockRejectedValueOnce(new Error());
  play.click();
  await Promise.resolve();
  video.fire('error');
  await Promise.resolve();
  expect(video.hidden).toBe(false);
  expect(error.hidden).toBe(true);
});

test('a paused peer cannot restart on a late decode error', async () => {
  const a = setup();
  const b = setup();
  a.play.click();
  await Promise.resolve();
  b.play.click();
  await Promise.resolve();
  a.video.fail();
  await Promise.resolve();
  expect(a.video.paused).toBe(true);
  expect(a.error.hidden).toBe(false);
  expect(b.video.paused).toBe(false);
});

test('returning to the tab before a pending play settles does not resume it', async () => {
  const { video, play } = setup();
  play.click();
  page.visibility('hidden');
  page.visibility('visible');
  video.paused = false;
  await Promise.resolve();
  expect(video.paused).toBe(true);
});

test('observer failure preserves the link and does not block the next host', () => {
  const a = fixture();
  const b = fixture();
  vi.stubGlobal(
    'IntersectionObserver',
    class extends Observer {
      override observe(host: Element) {
        if (host === a.host) throw new Error('Observation unavailable');
        super.observe(host);
      }
    },
  );
  const root = { querySelectorAll: () => [a.host, b.host] } as unknown as ParentNode;
  const cleanup = setUpDemoPlayers(root);
  expect(a.fallback.hidden).toBe(false);
  expect(a.play.hidden).toBe(true);
  expect(b.play.hidden).toBe(false);
  cleanup();
});
