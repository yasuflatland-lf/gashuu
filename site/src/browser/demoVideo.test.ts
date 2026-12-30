import { afterEach, expect, test, vi } from 'vitest';
import { setUpDemoVideo } from './demoVideo.ts';

afterEach(() => {
  vi.unstubAllGlobals();
});

function setup(reducedMotion = false) {
  const video = {
    muted: false,
    controls: false,
    play: vi.fn().mockResolvedValue(undefined),
    pause: vi.fn(),
  };
  const root = {
    querySelector: (selector: string) => (selector === '[data-demo-video]' ? video : null),
  } as unknown as ParentNode;
  vi.stubGlobal('matchMedia', (query: string) => ({
    matches: reducedMotion && query === '(prefers-reduced-motion: reduce)',
  }));

  const observe = vi.fn();
  let notify: IntersectionObserverCallback;
  let threshold: IntersectionObserverInit['threshold'];
  vi.stubGlobal(
    'IntersectionObserver',
    class {
      observe = observe;
      constructor(callback: IntersectionObserverCallback, options: IntersectionObserverInit) {
        notify = callback;
        threshold = options.threshold;
      }
    },
  );
  setUpDemoVideo(root);
  function visibility(intersectionRatio: number, isIntersecting = intersectionRatio > 0) {
    const entry = { isIntersecting, intersectionRatio } as IntersectionObserverEntry;
    notify([entry], {} as IntersectionObserver);
  }
  return { video, visibility, observe, threshold };
}

test('observes the muted video and plays at exactly one quarter visibility', () => {
  const { video, visibility, observe, threshold } = setup();
  expect(video.muted).toBe(true);
  expect(observe).toHaveBeenCalledWith(video);
  expect(threshold).toBe(0.25);
  expect(video.play).not.toHaveBeenCalled();
  visibility(0.25);
  expect(video.play).toHaveBeenCalledOnce();
});

test.each([0, 0.24])('pauses at visibility %s even on the initial observation', (ratio) => {
  const { video, visibility } = setup();
  visibility(ratio);
  expect(video.play).not.toHaveBeenCalled();
  expect(video.pause).toHaveBeenCalledOnce();
});

test('ignores blocked playback and retries when visible again', async () => {
  const { video, visibility } = setup();
  const blocked = Promise.reject(new Error('Blocked'));
  const handled = vi.spyOn(blocked, 'catch');
  video.play.mockReturnValueOnce(blocked);
  visibility(1);
  await expect(handled.mock.results[0]?.value).resolves.toBeUndefined();
  visibility(0);
  visibility(1);
  expect(video.play).toHaveBeenCalledTimes(2);
});

test('provides manual controls without automatic playback for reduced motion', () => {
  const { video, observe } = setup(true);
  expect(video.controls).toBe(true);
  expect(video.muted).toBe(true);
  expect(observe).not.toHaveBeenCalled();
  expect(video.play).not.toHaveBeenCalled();
});

test('returns before checking motion preferences when there is no demo', () => {
  const querySelector = vi.fn().mockReturnValue(null);
  setUpDemoVideo({ querySelector } as unknown as ParentNode);
  expect(querySelector).toHaveBeenCalledWith('[data-demo-video]');
});
