import type { DownloadKind } from './release.ts';

export const PLATFORMS = ['macos', 'windows', 'linux'] as const satisfies readonly DownloadKind[];
export type Platform = (typeof PLATFORMS)[number];

/** The first download is primary. Debian packages are an additional Linux option. */
export const PLATFORM_DOWNLOADS = {
  macos: ['macos'],
  windows: ['windows'],
  linux: ['linux', 'deb'],
} as const satisfies Readonly<Record<Platform, readonly [DownloadKind, ...DownloadKind[]]>>;
