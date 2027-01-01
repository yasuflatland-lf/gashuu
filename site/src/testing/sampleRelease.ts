import type { Release } from '../domain/release.ts';
import { REPOSITORY_URL } from '../domain/site.ts';

const tag = 'v1.5.0';
const base = `${REPOSITORY_URL}/releases/download/${tag}`;
const asset = `${base}/gashuu-${tag}`;

export const sampleRelease: Release = {
  tag,
  detailsUrl: `${REPOSITORY_URL}/releases/tag/${tag}`,
  sizes: { macos: 28_351_120, windows: 14_602_485, linux: 42_190_848, deb: 11_205_372 },
  checksumsUrl: `${base}/SHA256SUMS`,
  publishedOn: '2026-12-06',
  downloads: {
    macos: `${asset}-macos-universal.zip`,
    windows: `${asset}-windows-x64.zip`,
    linux: `${asset}-x86_64.AppImage`,
    deb: `${asset}-amd64.deb`,
  },
};
