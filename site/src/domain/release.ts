/** @public */
export const DOWNLOAD_KINDS = ['macos', 'windows', 'linux', 'deb'] as const;
/** @public */
export type DownloadKind = (typeof DOWNLOAD_KINDS)[number];
export type Release = Readonly<{
  tag: string; // "v1.5.0"
  publishedOn: string; // UTC date, "2026-12-06"
  downloads: Readonly<Record<DownloadKind, string>>; // absolute URLs
}>;
