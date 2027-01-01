import { expect, it } from 'vitest';
import { PLATFORM_DOWNLOADS, PLATFORMS } from './platform.ts';

it('offers each download once, with deb secondary to the Linux AppImage', () => {
  expect(PLATFORMS).toEqual(['macos', 'windows', 'linux']);
  expect(PLATFORMS.flatMap((platform) => PLATFORM_DOWNLOADS[platform])).toEqual([
    'macos',
    'windows',
    'linux',
    'deb',
  ]);
  for (const platform of PLATFORMS) expect(PLATFORM_DOWNLOADS[platform][0]).toBe(platform);
});
