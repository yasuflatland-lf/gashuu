import { afterEach, expect, it, vi } from 'vitest';
import { loadRelease } from './githubReleases.ts';

vi.mock('./githubReleases.ts', () => ({ loadRelease: vi.fn(async () => null) }));

afterEach(() => vi.unstubAllEnvs());

it('loads once on demand and keeps development optional even with the Pages flag', async () => {
  vi.stubEnv('SITE_REQUIRE_RELEASE', '1');
  vi.stubEnv('GITHUB_TOKEN', 'development-token');
  const { releaseSnapshot } = await import('./releaseSnapshot.ts');
  expect(loadRelease).not.toHaveBeenCalled();
  const snapshot = releaseSnapshot();
  expect(releaseSnapshot()).toBe(snapshot);
  expect(await snapshot).toBeNull();
  expect(loadRelease).toHaveBeenCalledExactlyOnceWith({
    required: false,
    token: 'development-token',
  });
});
