import { readFileSync } from 'node:fs';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { fetchReleaseCandidates, loadRelease } from './githubReleases.ts';

const release = {
  tag_name: 'v1.2.3',
  draft: false,
  prerelease: false,
  published_at: '2026-12-06T12:00:00Z',
  assets: ['macos-universal.zip', 'windows-x64.zip', 'x86_64.AppImage', 'amd64.deb'].map(
    (suffix) => ({
      name: `gashuu-v1.2.3-${suffix}`,
      browser_download_url: `https://example.org/${suffix}`,
      state: 'uploaded',
    }),
  ),
};

const checksum = {
  name: 'SHA256SUMS',
  browser_download_url: 'https://example.org/sums',
  state: 'uploaded',
};

it('matches the packages and checksum upload in the release workflow', () => {
  const path = new URL('../../.github/workflows/release.yml', import.meta.url);
  const workflow = readFileSync(path, 'utf8').replace(
    /\$\{TAG\}|\$env:TAG|\$\{\{ env\.TAG \}\}/g,
    release.tag_name,
  );
  for (const asset of release.assets) expect(workflow).toContain(asset.name);
  expect(workflow).toContain('gh release upload "$TAG" SHA256SUMS ');
});

describe('fetchReleaseCandidates', () => {
  it.each([undefined, '', ' \n', 'secret', ' secret\n'])('sets headers for %j', async (token) => {
    const fetch = vi.fn<typeof globalThis.fetch>().mockResolvedValue(Response.json([]));
    await fetchReleaseCandidates({ token, fetch });
    const [url, init] = fetch.mock.calls[0];
    const request = new Request(url, init);
    expect(request.method).toBe('GET');
    expect(request.url).toBe(
      'https://api.github.com/repos/yasuflatland-lf/gashuu/releases?per_page=100',
    );
    expect(request.headers.get('Accept')).toBe('application/vnd.github+json');
    expect(request.headers.get('X-GitHub-Api-Version')).toBe('2022-11-28');
    expect(request.headers.get('Authorization')).toBe(token?.trim() ? 'Bearer secret' : null);
  });

  it('redacts the token when Headers trims trailing whitespace before validation', async () => {
    const token = 'aaa\nbbb\n';
    const fetch: typeof globalThis.fetch = async (_, init) => {
      new Headers(init?.headers);
      return Response.json([]);
    };
    const result = fetchReleaseCandidates({ token, fetch });
    await expect(result).rejects.toThrow(/invalid header value/i);
    await expect(result).rejects.not.toThrow(token.trim());
  });

  it('keeps files without state and omits pending uploads', async () => {
    const assets = [
      { name: 'file', browser_download_url: 'https://example.org/file' },
      { ...release.assets[0], state: 'starter' },
    ];
    const fetch = async () => Response.json([{ ...release, published_at: null, assets }]);
    expect(await fetchReleaseCandidates({ fetch })).toEqual([
      {
        tag: 'v1.2.3',
        draft: false,
        prerelease: false,
        publishedAt: null,
        assets: [{ name: 'file', url: 'https://example.org/file' }],
      },
    ]);
  });

  it.each([
    { tag_name: 1 },
    { draft: 0 },
    { prerelease: 'false' },
    { published_at: 42 },
    { assets: null },
    { assets: [null] },
    ...[{ name: 1 }, { browser_download_url: false }, { state: null }].map((fields) => ({
      assets: [{ ...release.assets[0], ...fields }],
    })),
  ])('rejects malformed fields %j', async (fields) => {
    const fetch = async () => Response.json([{ ...release, ...fields }]);
    await expect(fetchReleaseCandidates({ fetch })).rejects.toThrow(/unexpected JSON/i);
  });
});

afterEach(() => {
  vi.restoreAllMocks();
});

describe.each([true, false])('loadRelease required=%s', (required) => {
  it('returns the selected release without warning', async () => {
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});
    const assets = [...release.assets, checksum];
    const fetch = vi.fn(async () => Response.json([{ ...release, assets }]));
    const token = 'private-credential';
    const result = await loadRelease({ required, fetch, token });
    expect(fetch).toHaveBeenCalledTimes(1);
    expect(JSON.stringify(result)).not.toContain(token);
    expect(result?.tag).toBe('v1.2.3');
    expect(result?.downloads.deb).toBe('https://example.org/amd64.deb');
    expect(result?.checksumsUrl).toBe(checksum.browser_download_url);
    expect(warn).not.toHaveBeenCalled();
  });

  it.each([
    {
      name: 'HTTP error',
      fetch: async () => new Response(null, { status: 403 }),
      reason: /request failed.*403/i,
    },
    {
      name: 'network error',
      fetch: async () => {
        throw new TypeError('fetch failed', { cause: new Error('ECONNRESET') });
      },
      reason: /request failed.*fetch failed.*ECONNRESET/i,
    },
    {
      name: 'unexpected body',
      fetch: async () => Response.json({}),
      reason: /request failed.*unexpected JSON/i,
    },
    { name: 'invalid JSON', fetch: async () => new Response('{'), reason: /request failed.*JSON/i },
    {
      name: 'no usable release',
      fetch: async () => Response.json([]),
      reason: /no usable release/i,
    },
  ])('reports $name', async ({ fetch, reason }) => {
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});
    const token = 'private-credential';
    const result = loadRelease({ required, fetch, token });
    if (required) {
      await expect(result).rejects.toThrow(reason);
      await expect(result).rejects.not.toThrow(token);
      expect(warn).not.toHaveBeenCalled();
    } else {
      await expect(result).resolves.toBeNull();
      expect(warn).toHaveBeenCalledExactlyOnceWith(expect.stringMatching(reason));
      expect(warn).toHaveBeenCalledWith(expect.not.stringContaining(token));
    }
  });
});

it.each([undefined, null, '42', -1, 1.5, 0, Number.MAX_SAFE_INTEGER + 1])(
  'keeps the release and omits unusable size %j',
  async (size) => {
    const [macos, windows, linux, deb] = release.assets;
    const assets = [{ ...macos, size }, { ...windows, size: 42 }, linux, deb];
    const fetch = async () => Response.json([{ ...release, assets }]);
    const result = await loadRelease({ required: true, fetch });
    expect(result?.sizes).toStrictEqual({ windows: 42 });
    expect(result?.checksumsUrl).toBeNull();
  },
);

it('rejects a release with a pending package', async () => {
  const assets = [...release.assets];
  assets[0] = { ...assets[0], state: 'starter' };
  const fetch = async () => Response.json([{ ...release, assets }]);
  await expect(loadRelease({ required: true, fetch })).rejects.toThrow(/no usable release/i);
});

it('selects a release with a pending checksum without linking to it', async () => {
  const assets = [...release.assets, { ...checksum, state: 'starter' }];
  const fetch = async () => Response.json([{ ...release, assets }]);
  expect((await loadRelease({ required: true, fetch }))?.checksumsUrl).toBeNull();
});

it('redacts the token in errors, causes and warnings', async () => {
  const token = 'private\ncredential';
  const fetch = async () => {
    throw new TypeError(`Invalid header "Bearer ${token}"`, {
      cause: new Error(`Rejected ${token}`),
    });
  };
  const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});
  for (const result of [
    fetchReleaseCandidates({ fetch, token }),
    loadRelease({ fetch, token, required: true }),
  ]) {
    const error = await result.catch((error) => error);
    expect(error).toBeInstanceOf(Error);
    expect(error.message).toMatch(/Invalid header.*Rejected/);
    expect(error.message).not.toContain(token);
    expect(error.cause).toBeUndefined();
  }
  await loadRelease({ fetch, token, required: false });
  expect(warn).toHaveBeenCalledExactlyOnceWith(expect.not.stringContaining(token));
});
