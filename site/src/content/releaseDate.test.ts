import { afterEach, expect, test, vi } from 'vitest';
import { formatReleaseDate } from './releaseDate.ts';

afterEach(() => {
  vi.unstubAllEnvs();
});

test.each(['America/Los_Angeles', 'Asia/Tokyo'])('formats the UTC release date in %s', (zone) => {
  vi.stubEnv('TZ', zone);
  expect(formatReleaseDate('2026-12-06', 'ja')).toBe('2026年12月6日');
  expect(formatReleaseDate('2026-12-06', 'en')).toBe('December 6, 2026');
});
