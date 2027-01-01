type DemoPlayerController = { reset(): void; destroy(): void };
const controllers = new WeakMap<Element, DemoPlayerController>();
const active = new WeakMap<Document, () => void>();

export function resetDemoPlayer(host: Element): void {
  controllers.get(host)?.reset();
}

export function setUpDemoPlayers(root: ParentNode): () => void {
  const players = Array.from(
    root.querySelectorAll<HTMLElement>('[data-demo-player]'),
    setUpDemoPlayer,
  );
  return () => {
    for (const player of players) player.destroy();
  };
}

const unavailable = { reset() {}, destroy() {} };

export function setUpDemoPlayer(host: HTMLElement): DemoPlayerController {
  const existing = controllers.get(host);
  if (existing) return existing;

  const video = host.querySelector('video');
  const play = host.querySelector<HTMLButtonElement>('[data-demo-play]');
  const action = host.querySelector<HTMLElement>('[data-demo-action]');
  const retry = host.querySelector<HTMLButtonElement>('[data-demo-retry]');
  const error = host.querySelector<HTMLElement>('[data-demo-error]');
  const fallback = host.querySelector<HTMLElement>('[data-demo-fallback]');
  const { mp4, webm, loading } = host.dataset;
  if (
    !video ||
    !play ||
    !action ||
    !retry ||
    !error ||
    !fallback ||
    !mp4 ||
    !webm ||
    !loading ||
    typeof IntersectionObserver !== 'function'
  )
    return unavailable;

  const doc = host.ownerDocument;
  const label = action.textContent;
  const hidden = () => host.closest('[hidden]') !== null;
  let state: 'idle' | 'loading' | 'video' | 'error' = 'idle';
  let spaceIntent: 'play' | 'pause' | undefined;
  let generation = 0;
  let destroyed = false;
  let onscreen = true;
  let interrupted = false;
  let sources: string[] = [];

  const render = (next: typeof state) => {
    const focused = host.contains(doc.activeElement) && !hidden();
    state = next;
    play.hidden = next === 'video' || next === 'error';
    video.hidden = next !== 'video';
    error.hidden = next !== 'error';
    action.textContent = next === 'loading' ? loading : label;
    if (next === 'loading') play.setAttribute('aria-disabled', 'true');
    else play.removeAttribute('aria-disabled');
    if (focused && !destroyed) {
      const target = next === 'video' ? video : next === 'error' ? retry : play;
      if (target !== doc.activeElement) target.focus({ preventScroll: true });
    }
  };

  const stop = (next: 'idle' | 'error') => {
    if (doc.fullscreenElement === video) void doc.exitFullscreen?.().catch(() => {});
    spaceIntent = undefined;
    generation++;
    if (active.get(doc) === yieldPlayback) active.delete(doc);
    video.pause();
    video.currentTime = 0;
    if (video.src) {
      video.removeAttribute('src');
      video.load();
    }
    render(next);
  };

  const reset = () => {
    if (!destroyed) stop('idle');
  };
  const yieldPlayback = () => {
    if (state === 'loading') reset();
    else video.pause();
  };
  const claimPlayback = () => {
    const previous = active.get(doc);
    if (previous !== yieldPlayback) previous?.();
    active.set(doc, yieldPlayback);
  };

  const checkVisibility = () => {
    if (hidden()) reset();
    else if (doc.visibilityState === 'hidden' || (!onscreen && doc.fullscreenElement !== video)) {
      if (state === 'loading') interrupted = true;
      video.pause();
    }
  };

  const attempt = async () => {
    if (hidden() || interrupted) return reset();
    if (active.get(doc) !== yieldPlayback) return stop('error');
    const src = sources.shift();
    if (!src) return stop('error');
    const token = ++generation;
    render('loading');
    video.muted = true;
    video.src = src;
    try {
      await video.play();
    } catch (reason) {
      if (generation !== token) return;
      if (reason instanceof Error && reason.name === 'AbortError') reset();
      else if (reason instanceof Error && reason.name === 'NotAllowedError') stop('error');
      else void attempt();
      return;
    }
    if (generation !== token) {
      if (destroyed && controllers.has(host)) return;
      if (state === 'idle' || state === 'error') video.pause();
      return;
    }
    if (hidden()) return reset();
    if (interrupted) video.pause();
    render('video');
    checkVisibility();
  };

  const start = function (this: HTMLElement) {
    if (state === 'loading' || state === 'video' || hidden()) return;
    // Some browsers leave focus outside the player on a mouse click.
    if (doc.activeElement !== this) this.focus({ preventScroll: true });
    claimPlayback();
    interrupted = false;
    sources = [];
    if (video.canPlayType('video/mp4; codecs="avc1.42E01E"') !== '') sources.push(mp4);
    if (video.canPlayType('video/webm; codecs="vp9"') !== '') sources.push(webm);
    void attempt();
  };

  const onError = () => {
    // Selecting another source clears MediaError before a queued old event can run.
    if (video.error !== null && (state === 'loading' || state === 'video')) void attempt();
  };
  const onPlay = () => {
    if (state === 'video' && !video.paused) {
      interrupted = false;
      claimPlayback();
      checkVisibility();
    }
  };

  // Native controls retarget key events to the video. Tab may have moved focus inside.
  let tabbedIntoControls = false;
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.defaultPrevented || event.ctrlKey || event.metaKey || event.altKey) return;
    if (event.key === 'Tab') tabbedIntoControls = true;
    if (event.key !== ' ' || tabbedIntoControls || state !== 'video') return;
    event.preventDefault();
    if (!event.repeat) spaceIntent = video.paused ? 'play' : 'pause';
  };
  const onKeyUp = (event: KeyboardEvent) => {
    if (event.key !== ' ' || !spaceIntent) return;
    event.preventDefault();
    const intent = spaceIntent;
    spaceIntent = undefined;
    const token = generation;
    // Chrome toggles on keyup even when prevented. Apply the intended state afterward.
    setTimeout(() => {
      if (generation !== token || state !== 'video') return;
      if (intent === 'play') void video.play().catch(() => {});
      else video.pause();
    }, 0);
  };
  const onFocusOut = () => {
    spaceIntent = undefined;
    tabbedIntoControls = false;
  };

  let observer: IntersectionObserver | undefined;
  try {
    observer = new IntersectionObserver((entries) => {
      if (destroyed) return;
      for (const entry of entries) {
        onscreen = entry.isIntersecting;
        if (!onscreen) checkVisibility();
      }
    });
    observer.observe(host);
  } catch {
    observer?.disconnect();
    return unavailable;
  }
  const listeners = new AbortController();
  const options = { signal: listeners.signal };
  play.addEventListener('click', start, options);
  retry.addEventListener('click', start, options);
  video.addEventListener('play', onPlay, options);
  video.addEventListener('keydown', onKeyDown, options);
  video.addEventListener('keyup', onKeyUp, options);
  video.addEventListener('focusout', onFocusOut, options);
  video.addEventListener('error', onError, options);
  video.addEventListener('ended', reset, options);
  doc.addEventListener('visibilitychange', checkVisibility, options);
  fallback.hidden = true;
  play.hidden = false;

  const destroy = () => {
    if (destroyed) return;
    destroyed = true;
    listeners.abort();
    observer?.disconnect();
    stop('idle');
    controllers.delete(host);
    play.hidden = true;
    fallback.hidden = false;
  };
  const controller = { reset, destroy };
  controllers.set(host, controller);
  return controller;
}
