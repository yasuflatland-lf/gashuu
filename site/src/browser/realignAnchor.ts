export function realignAnchor({ document, location, performance }: Window): void {
  document.addEventListener('DOMContentLoaded', () => {
    const [navigation] = performance.getEntriesByType(
      'navigation',
    ) as PerformanceNavigationTiming[];
    if (navigation?.type !== 'navigate' || !location.hash) return;

    let id: string;
    try {
      id = decodeURIComponent(location.hash.slice(1));
    } catch {
      return;
    }
    if (id) document.getElementById(id)?.scrollIntoView();
  });
}
