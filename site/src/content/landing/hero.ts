import type { HeroCopy, Localized } from './types.ts';

export const HERO_COPY: Localized<HeroCopy> = {
  ja: {
    heading: '没入感重視のビューアー',
    lead: ['無駄を一切排除したUIで、', '漫画の世界観に浸る'],
    downloadAction: 'ダウンロード',
    browserAction: 'ブラウザで試す',
    demo: {
      label: 'gashuuの見開きとページ一覧',
      description: 'サムネイルとスライダーからページを探し、見開きで読む操作のデモ',
    },
  },
  en: {
    heading: 'An immersive manga viewer',
    lead: ['Lose yourself in the story', ' with a distraction-free interface.'],
    downloadAction: 'Download',
    browserAction: 'Try in browser',
    demo: {
      label: 'A two-page spread with thumbnail previews in gashuu',
      description: 'Finding pages with thumbnails and the slider, then reading a two-page spread',
    },
  },
};
