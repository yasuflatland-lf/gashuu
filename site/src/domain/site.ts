import type { Locale } from './locale.ts';

/** @public */
export const SITE_ORIGIN = 'https://yasuflatland-lf.github.io';
export const SITE_BASE = '/gashuu/';
export const REPOSITORY_URL = 'https://github.com/yasuflatland-lf/gashuu';
/** @public */
export const LATEST_RELEASE_URL = `${REPOSITORY_URL}/releases/latest`;

export function sitePath(path: string): string {
  return SITE_BASE + path;
}

export function localePath(locale: Locale): string {
  return sitePath(`${locale}/`);
}
