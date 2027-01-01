import type { Release, ReleaseCandidate } from '../src/domain/release.ts';
import { selectRelease } from '../src/domain/release.ts';

const releasesUrl = 'https://api.github.com/repos/yasuflatland-lf/gashuu/releases?per_page=100';

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function parseAsset(value: unknown) {
  if (
    !isRecord(value) ||
    typeof value.name !== 'string' ||
    typeof value.browser_download_url !== 'string' ||
    ('state' in value && typeof value.state !== 'string')
  ) {
    throw new Error('Unexpected JSON in release asset');
  }
  if ('state' in value && value.state !== 'uploaded') return [];
  const asset = { name: value.name, url: value.browser_download_url };
  const { size } = value;
  return typeof size === 'number' && Number.isSafeInteger(size) && size > 0
    ? [{ ...asset, size }]
    : [asset];
}

function parseCandidate(value: unknown): ReleaseCandidate {
  if (
    !isRecord(value) ||
    typeof value.tag_name !== 'string' ||
    typeof value.draft !== 'boolean' ||
    typeof value.prerelease !== 'boolean' ||
    (value.published_at !== null && typeof value.published_at !== 'string') ||
    !Array.isArray(value.assets)
  ) {
    throw new Error('Unexpected JSON in release');
  }
  return {
    tag: value.tag_name,
    draft: value.draft,
    prerelease: value.prerelease,
    publishedAt: value.published_at,
    assets: value.assets.flatMap(parseAsset),
  };
}

function requestError(error: unknown, token?: string): Error {
  const details = [String(error)];
  if (error instanceof Error && error.cause !== undefined) details.push(String(error.cause));
  const message = `GitHub releases request failed: ${details.join(': ')}`;
  return new Error(token ? message.replaceAll(token, '[redacted]') : message);
}

export async function fetchReleaseCandidates(options: {
  token?: string;
  fetch?: typeof globalThis.fetch;
}): Promise<ReleaseCandidate[]> {
  const { fetch = globalThis.fetch } = options;
  const token = options.token?.trim();
  const headers: Record<string, string> = {
    Accept: 'application/vnd.github+json',
    'X-GitHub-Api-Version': '2022-11-28',
  };
  if (token) headers.Authorization = `Bearer ${token}`;

  try {
    const response = await fetch(releasesUrl, { headers });
    if (!response.ok) throw new Error(`HTTP ${response.status}`);
    const body: unknown = await response.json();
    if (!Array.isArray(body)) throw new Error('Unexpected JSON: expected a release array');
    return body.map(parseCandidate);
  } catch (error) {
    throw requestError(error, token);
  }
}

export async function loadRelease(options: {
  required: boolean;
  token?: string;
  fetch?: typeof globalThis.fetch;
}): Promise<Release | null> {
  try {
    const release = selectRelease(await fetchReleaseCandidates(options));
    if (!release) throw new Error('No usable release found');
    return release;
  } catch (error) {
    if (options.required) throw error;
    console.warn(String(error));
    return null;
  }
}
