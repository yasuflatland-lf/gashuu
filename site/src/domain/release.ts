import { REPOSITORY_URL } from './site.ts';

export const RELEASE_HISTORY_URL = `${REPOSITORY_URL}/releases`;

const DOWNLOAD_KINDS = ['macos', 'windows', 'linux', 'deb'] as const;
export type DownloadKind = (typeof DOWNLOAD_KINDS)[number];
export type Release = Readonly<{
  tag: string; // "v1.5.0"
  detailsUrl: string;
  publishedOn: string; // UTC date, "2026-12-06"
  downloads: Readonly<Record<DownloadKind, string>>; // absolute URLs
  sizes: Readonly<Partial<Record<DownloadKind, number>>>;
  checksumsUrl: string | null;
}>;

export type ReleaseCandidate = Readonly<{
  tag: string;
  draft: boolean;
  prerelease: boolean;
  publishedAt: string | null;
  assets: readonly Readonly<{ name: string; url: string; size?: number }>[];
}>;

class Version {
  private readonly parts: readonly bigint[];

  private constructor(parts: readonly bigint[]) {
    this.parts = parts;
  }

  static parse(tag: string): Version | null {
    const match = /^v(\d+)\.(\d+)\.(\d+)$/.exec(tag);
    return match ? new Version(match.slice(1).map(BigInt)) : null;
  }

  isHigherThan(other: Version): boolean {
    for (const [index, part] of this.parts.entries()) {
      if (part !== other.parts[index]) return part > other.parts[index];
    }
    return false;
  }
}

export function selectRelease(candidates: readonly ReleaseCandidate[]): Release | null {
  let best: { version: Version; release: Release } | null = null;
  for (const { tag, draft, prerelease, publishedAt, assets } of candidates) {
    if (draft || prerelease || !publishedAt) continue;
    const version = Version.parse(tag);
    if (!version || (best && !version.isHigherThan(best.version))) continue;

    const date = new Date(publishedAt);
    if (Number.isNaN(date.getTime())) continue;

    const files = new Map(assets.map((asset) => [asset.name, asset]));
    const macos = files.get(`gashuu-${tag}-macos-universal.zip`);
    const windows = files.get(`gashuu-${tag}-windows-x64.zip`);
    const linux = files.get(`gashuu-${tag}-x86_64.AppImage`);
    const deb = files.get(`gashuu-${tag}-amd64.deb`);
    if (!macos?.url || !windows?.url || !linux?.url || !deb?.url) continue;

    const packages = { macos, windows, linux, deb };
    const sizes: Partial<Record<DownloadKind, number>> = {};
    for (const kind of DOWNLOAD_KINDS) {
      const { size } = packages[kind];
      if (size !== undefined) sizes[kind] = size;
    }

    best = {
      version,
      release: {
        tag,
        detailsUrl: `${RELEASE_HISTORY_URL}/tag/${tag}`,
        publishedOn: date.toISOString().slice(0, 10),
        downloads: { macos: macos.url, windows: windows.url, linux: linux.url, deb: deb.url },
        sizes,
        checksumsUrl: files.get('SHA256SUMS')?.url || null,
      },
    };
  }
  return best?.release ?? null;
}
