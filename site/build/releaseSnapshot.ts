import type { Release } from '../src/domain/release.ts';
import { loadRelease } from './githubReleases.ts';

let snapshot: Promise<Release | null> | undefined;

export function releaseSnapshot(): Promise<Release | null> {
  const required = __SITE_BUILD__ && process.env.SITE_REQUIRE_RELEASE === '1';
  snapshot ??= loadRelease({ required, token: process.env.GITHUB_TOKEN }).catch((error) => {
    throw new Error(`SITE_REQUIRE_RELEASE=1 but no release could be loaded: ${error}`);
  });
  return snapshot;
}
