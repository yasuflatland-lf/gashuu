import { describe, expect, it } from 'vitest';
import type { ReleaseCandidate } from './release.ts';
import { RELEASE_HISTORY_URL, selectRelease } from './release.ts';
import { REPOSITORY_URL } from './site.ts';

function candidate(tag: string): ReleaseCandidate {
  return {
    tag,
    draft: false,
    prerelease: false,
    publishedAt: '2026-12-06T12:00:00Z',
    assets: [
      { name: `gashuu-${tag}-amd64.deb`, url: 'https://example.org/deb' },
      { name: `gashuu-${tag}-macos-universal.zip`, url: 'https://example.org/mac' },
      { name: `gashuu-${tag}-x86_64.AppImage`, url: 'https://example.org/linux' },
      { name: `gashuu-${tag}-windows-x64.zip`, url: 'https://example.org/win' },
    ],
  };
}

describe('selectRelease', () => {
  const previous = candidate('v1.9.0');
  const latest = candidate('v1.10.0');

  function withMetadata(release: ReleaseCandidate, bytes: number) {
    const base = `https://example.org/${release.tag}`;
    return {
      ...release,
      assets: [
        ...release.assets.map(({ name }, index) => ({
          name,
          url: `${base}/${name}`,
          size: bytes + index,
        })),
        { name: 'SHA256SUMS', url: `${base}/sums` },
      ],
    };
  }

  it('takes all metadata from the highest version in an unordered list', () => {
    const base = 'https://example.org/v1.10.0';
    expect(RELEASE_HISTORY_URL).toBe(`${REPOSITORY_URL}/releases`);
    expect(
      selectRelease([
        withMetadata(previous, 10),
        withMetadata(latest, 20),
        withMetadata(candidate('v1.8.0'), 30),
      ]),
    ).toEqual({
      tag: 'v1.10.0',
      detailsUrl: `${REPOSITORY_URL}/releases/tag/v1.10.0`,
      publishedOn: '2026-12-06',
      downloads: {
        macos: `${base}/gashuu-v1.10.0-macos-universal.zip`,
        windows: `${base}/gashuu-v1.10.0-windows-x64.zip`,
        linux: `${base}/gashuu-v1.10.0-x86_64.AppImage`,
        deb: `${base}/gashuu-v1.10.0-amd64.deb`,
      },
      sizes: { macos: 21, windows: 23, linux: 22, deb: 20 },
      checksumsUrl: `${base}/sums`,
    });
  });

  it('never fills missing metadata from an older release or a similarly named file', () => {
    const lookalikes = ['SHA256SUMS.txt', 'sha256sums', 'SHA256SUMS.sig'].map((name) => ({
      name,
      url: `https://example.org/${name}`,
    }));
    const assets = [...latest.assets, ...lookalikes];
    const result = selectRelease([withMetadata(previous, 10), { ...latest, assets }]);
    expect(result?.tag).toBe(latest.tag);
    expect(result?.detailsUrl).toBe(`${REPOSITORY_URL}/releases/tag/${latest.tag}`);
    expect(result?.sizes).toStrictEqual({});
    expect(result?.checksumsUrl).toBeNull();
  });

  it('keeps the latest release and treats an empty SHA256SUMS URL as missing', () => {
    const assets = [...latest.assets, { name: 'SHA256SUMS', url: '' }];
    const result = selectRelease([{ ...latest, assets }, previous]);
    expect(result?.tag).toBe(latest.tag);
    expect(result?.checksumsUrl).toBeNull();
  });

  it.each(['', 'invalid', '2026-13-01T12:00:00Z'])('falls back for date %j', (publishedAt) => {
    expect(selectRelease([{ ...latest, publishedAt }, previous])?.tag).toBe(previous.tag);
  });

  it.each([0, 1, 2, 3])('falls back when file %i belongs to another tag', (index) => {
    const assets = [...latest.assets];
    assets[index] = previous.assets[index];
    expect(selectRelease([{ ...latest, assets }, previous])).toEqual({
      tag: 'v1.9.0',
      detailsUrl: `${REPOSITORY_URL}/releases/tag/v1.9.0`,
      sizes: {},
      checksumsUrl: null,
      publishedOn: '2026-12-06',
      downloads: {
        macos: 'https://example.org/mac',
        windows: 'https://example.org/win',
        linux: 'https://example.org/linux',
        deb: 'https://example.org/deb',
      },
    });
  });

  it.each([
    { draft: true },
    { prerelease: true },
    { publishedAt: null },
    { publishedAt: 'invalid' },
  ])('rejects an unusable release with %j', (fields) => {
    expect(selectRelease([{ ...latest, ...fields }])).toBeNull();
  });

  it.each(['1.2.3', 'v1.2', 'v1x2x3', 'v1.2.3-beta', ' v1.2.3', 'v1.2.3\n'])(
    'rejects malformed tag %j',
    (tag) => {
      expect(selectRelease([candidate(tag)])).toBeNull();
    },
  );

  it.each([
    ['v1.9.0', 'v1.10.0'],
    ['v9.99.99', 'v10.0.0'],
    ['v1.1.9', 'v1.1.10'],
  ])('orders %s below %s numerically regardless of input order', (low, high) => {
    const releases = [candidate(low), candidate(high)];
    expect(selectRelease(releases)?.tag).toBe(high);
    expect(selectRelease([...releases].reverse())?.tag).toBe(high);
  });

  it.each([
    ['2026-12-06T23:30:00-05:00', '2026-12-07'],
    ['2026-12-06T00:30:00+05:00', '2026-12-05'],
  ])('converts %s to UTC date %s', (publishedAt, date) => {
    expect(selectRelease([{ ...latest, publishedAt }])?.publishedOn).toBe(date);
  });
});
