import { describe, expect, it } from 'vitest';
import type { ReleaseCandidate } from './release.ts';
import { selectRelease } from './release.ts';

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

  it.each([0, 1, 2, 3])('falls back when file %i belongs to another tag', (index) => {
    const assets = [...latest.assets];
    assets[index] = previous.assets[index];
    expect(selectRelease([{ ...latest, assets }, previous])).toEqual({
      tag: 'v1.9.0',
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
