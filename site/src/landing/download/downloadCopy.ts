import type { DownloadsCopy, Localized } from '@/content/landing/types.ts';

export const DOWNLOAD_COPY: Localized<DownloadsCopy> = {
  ja: {
    heading: 'ダウンロード',
    releaseDetails: 'リリースの詳細',
    platformSelectorLabel: 'OSを選択',
    platforms: {
      macos: {
        name: 'macOS',
        architecture: 'Appleシリコン・Intel',
        format: 'ZIP',
        action: 'macOS 版をダウンロード',
      },
      windows: {
        name: 'Windows',
        architecture: 'x64',
        format: 'ZIP',
        action: 'Windows 版をダウンロード',
      },
      linux: {
        name: 'Linux',
        architecture: 'x86_64',
        format: 'AppImage',
        action: 'Linux 版をダウンロード',
      },
    },
    debLink: 'Debian・Ubuntu 用 .deb',
    latestRelease: '最新リリース',
    browserTrial: {
      heading: 'インストールせずに試す',
      body: 'ブラウザ版では、PNG・JPEGを収めたCBZとZIPを開けます。',
      action: 'ブラウザで試す',
    },
  },
  en: {
    heading: 'Download',
    releaseDetails: 'Release details',
    platformSelectorLabel: 'Select OS',
    platforms: {
      macos: {
        name: 'macOS',
        architecture: 'Apple silicon & Intel',
        format: 'ZIP',
        action: 'Download for macOS',
      },
      windows: {
        name: 'Windows',
        architecture: 'x64',
        format: 'ZIP',
        action: 'Download for Windows',
      },
      linux: {
        name: 'Linux',
        architecture: 'x86_64',
        format: 'AppImage',
        action: 'Download for Linux',
      },
    },
    debLink: '.deb for Debian / Ubuntu',
    latestRelease: 'Latest release',
    browserTrial: {
      heading: 'Try it without installing',
      body: 'Use CBZ or ZIP archives containing PNG or JPEG images.',
      action: 'Try in browser',
    },
  },
};
