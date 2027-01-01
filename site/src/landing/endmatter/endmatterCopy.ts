import type { CreditsCopy, FaqCopy, Localized } from '../../content/landing/types.ts';

export const FAQ_COPY: Localized<FaqCopy> = {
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

export const CREDITS_COPY: Localized<CreditsCopy> = {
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
