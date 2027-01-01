import type {
  CreditsCopy,
  DownloadsCopy,
  FaqCopy,
  FeaturesCopy,
  HeroCopy,
  Localized,
  NavigationCopy,
  PlayerCopy,
} from '../content/landing/types.ts';

export const sampleNavigationCopy: Localized<NavigationCopy> = {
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

export const sampleHeroCopy: Localized<HeroCopy> = {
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

export const sampleFeaturesCopy: Localized<FeaturesCopy> = {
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

export const sampleDownloadsCopy: Localized<DownloadsCopy> = {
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

export const sampleFaqCopy: Localized<FaqCopy> = {
  ja: {
    heading: 'よくあるご質問',
    entries: [
      {
        id: 'formats',
        question: 'どのファイルを開けますか？',
        answer:
          'デスクトップ版は、PNG・JPEG・AVIFの画像フォルダと、CBZ・ZIP・CBR・RARのアーカイブを開けます。ブラウザ版は、PNGまたはJPEGを収めたCBZとZIPに対応しています。',
      },
      {
        id: 'browser',
        question: 'ブラウザ版とデスクトップ版の違いは？',
        answer:
          'ブラウザ版は選んだ本のコピーをブラウザ内に保存します。空き容量が少ないと削除されることがあるため、元のファイルは残してください。画像フォルダの読み込みや前後のページの先読みはデスクトップ版で使えます。',
      },
      {
        id: 'direction',
        question: '右綴じと左綴じを切り替えられますか？',
        answer:
          '初期設定は右綴じです。読書中に R キーを押すと、開いている本の綴じ方向が切り替わります。次に開いたときにもその設定が残ります。',
      },
      {
        id: 'macos',
        question: 'macOSで最初に警告が出るのはなぜ？',
        answer:
          '現在のmacOS版はAppleの公証を受けていません。ダウンロード元と配布ファイルを確認し、インストール手順をお読みください。',
        linkLabel: 'macOS版の手順',
      },
    ],
  },
  en: {
    heading: 'Frequently asked questions',
    entries: [
      {
        id: 'formats',
        question: 'Which files can I open?',
        answer:
          'On desktop, open folders of PNG, JPEG, or AVIF images and CBZ, ZIP, CBR, or RAR archives. In the browser, use CBZ or ZIP files containing PNG or JPEG images.',
      },
      {
        id: 'browser',
        question: 'How does the browser version differ?',
        answer:
          'The browser keeps a local copy of each book. It may remove that copy when storage runs low, so keep your originals. The desktop app also opens folders and preloads nearby pages.',
      },
      {
        id: 'direction',
        question: 'Can I change the reading direction?',
        answer:
          'Books open right to left by default. Press R while reading to switch direction for the current book. Your choice is saved for next time.',
      },
      {
        id: 'macos',
        question: 'Why might macOS show a warning on first launch?',
        answer:
          'The macOS build is not notarized by Apple. Check the source and release file, then review the installation instructions.',
        linkLabel: 'See macOS instructions',
      },
    ],
  },
};

export const sampleCreditsCopy: Localized<CreditsCopy> = {
  ja: {
    releaseHistory: '過去のリリース',
    copyright: '© SENN Project 2027',
    modificationNotice: 'デモ用に作品の一部を抜粋し、表紙・ページ順・表示範囲を調整しています。',
  },
  en: {
    releaseHistory: 'Previous releases',
    copyright: '© SENN Project 2027',
    modificationNotice: 'Demo excerpts use selected covers, reordered pages and cropped views.',
  },
};

export const samplePlayerCopy: Localized<PlayerCopy> = {
  ja: {
    play: '操作を見る',
    loading: '読み込み中…',
    error: '動画を再生できませんでした。もう一度お試しください。',
    retry: '再試行',
    openVideo: '動画を開く',
  },
  en: {
    play: 'Watch demo',
    loading: 'Loading…',
    error: 'The video could not play. Please try again.',
    retry: 'Retry',
    openVideo: 'Open video',
  },
};
