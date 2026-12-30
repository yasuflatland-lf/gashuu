import type { Release } from '../domain/release.ts';
import { REPOSITORY_URL } from '../domain/site.ts';

const tag = 'v1.5.0';
const asset = `${REPOSITORY_URL}/releases/download/${tag}/gashuu-${tag}`;

export const sampleRelease: Release = {
  tag,
  publishedOn: '2026-12-06',
  downloads: {
    macos: `${asset}-macos-universal.zip`,
    windows: `${asset}-windows-x64.zip`,
    linux: `${asset}-x86_64.AppImage`,
    deb: `${asset}-amd64.deb`,
  },
};
