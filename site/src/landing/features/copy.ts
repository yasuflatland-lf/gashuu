import type { FeaturesCopy, Localized } from '../../content/landing/types.ts';

export const FEATURES_COPY: Localized<FeaturesCopy> = {
  ja: {
    heading: '主な機能',
    entries: [
      {
        id: 'spread',
        title: '見開きで読む',
        body: 'Dキーで単ページと見開きを切り替えられます。自動表示では、ウィンドウの縦横比に合わせて表示が変わります。',
        shortcuts: { keys: ['D'], action: '単ページ・見開き・自動を切り替え' },
        demo: {
          label: '漫画の見開き',
          description: 'ウィンドウを広げ、Dキーで単ページから見開きに切り替えます。',
        },
      },
      {
        id: 'zoom',
        title: '気になるコマに寄る',
        body: '見たいところにカーソルを置き、ホイールで最大8倍まで拡大。ドラッグすれば、絵の端までたどれます。',
        shortcuts: { keys: ['+', '−'], action: '拡大・縮小' },
        demo: {
          label: '森の中の家と窓の光を拡大したコマ',
          description: '右ページの窓を拡大し、左へドラッグして木の枝をたどります。',
        },
      },
      {
        id: 'resume',
        title: '前の続きから開く',
        body: '右綴じの漫画と左綴じのコミックを交互に読んでも、開いた本に合わせて綴じ方向が切り替わり、前回のページに戻ります。',
        shortcuts: { keys: ['Enter'], action: '本棚で選んだ本を開く' },
        demo: {
          label: '本棚で読みかけの一冊を選ぶ画面',
          description: '別の本を読んだあと、元のページと右綴じの見開きに戻ります。',
        },
      },
    ],
  },
  en: {
    heading: 'Features',
    entries: [
      {
        id: 'spread',
        title: 'Read across two pages',
        body: 'Press D to switch between one page and a two-page spread. Auto adjusts the layout to the window’s aspect ratio.',
        shortcuts: { keys: ['D'], action: 'Cycle through single, spread, and auto' },
        demo: {
          label: 'Two pages of a comic side by side',
          description: 'Widen the window, then press D to switch from one page to two.',
        },
      },
      {
        id: 'zoom',
        title: 'Look closer',
        body: 'Point at a detail and scroll to zoom in up to 8×. Drag to explore the rest of the page.',
        shortcuts: { keys: ['+', '−'], action: 'Zoom in and out' },
        demo: {
          label: 'A close-up of a lit window in the forest',
          description: 'Zoom in on the lit window, then drag left to follow the branches.',
        },
      },
      {
        id: 'resume',
        title: 'Pick up where you left off',
        body: 'Switch between right-to-left manga and left-to-right comics. Reopen a book and it returns to your last page with its own reading direction and layout.',
        shortcuts: { keys: ['Enter'], action: 'Open the selected book in the library' },
        demo: {
          label: 'Picking a book from the library',
          description: 'Open another book, then return to the same page and right-to-left spread.',
        },
      },
    ],
  },
};
