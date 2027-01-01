import type { Localized, NavigationCopy } from './types.ts';

export const NAVIGATION_COPY: Localized<NavigationCopy> = {
  ja: {
    navLabel: 'メインナビゲーション',
    links: { reading: '主な機能', download: 'ダウンロード', faq: 'よくある質問' },
    languageLabel: '言語',
    githubLabel: 'GitHub で gashuu を見る',
  },
  en: {
    navLabel: 'Main navigation',
    links: { reading: 'Features', download: 'Download', faq: 'FAQ' },
    languageLabel: 'Language',
    githubLabel: 'View gashuu on GitHub',
  },
};
