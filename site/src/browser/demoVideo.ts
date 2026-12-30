export function setUpDemoVideo(root: ParentNode): void {
  const video = root.querySelector<HTMLVideoElement>('[data-demo-video]');
  if (!video) return;

  video.muted = true;
  if (matchMedia('(prefers-reduced-motion: reduce)').matches) {
    video.controls = true;
    video.pause();
    return;
  }

  const threshold = 0.25;
  const observer = new IntersectionObserver(
    (entries) => {
      for (const entry of entries) {
        if (entry.isIntersecting && entry.intersectionRatio >= threshold) {
          video.play().catch(() => undefined);
        } else {
          video.pause();
        }
      }
    },
    { threshold },
  );
  observer.observe(video);
}
