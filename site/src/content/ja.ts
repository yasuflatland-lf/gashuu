import type { SiteCopy } from './copy.ts';

const lead = 'シンプルで高速な漫画ビューアー。読んでいる間は作品だけに集中できます。';

export const ja: SiteCopy = {
  meta: {
    title: 'gashuu - 没入感を優先した漫画ビューアー',
    description: lead,
  },
  nav: {
    reading: '読み心地',
    faq: 'よくある質問',
  },
  hero: {
    headingLines: ['没入感を優先した', 'ビューアー'],
    lead,
    browserButton: 'ブラウザで試す',
    debLink: 'Linuxのdeb版',
    licenseLine: '無料・オープンソース（MITライセンス）',
    videoLabel: 'gashuuで漫画を読むデモ動画',
  },
  reading: {
    heading: '読み心地',
    columns: [
      {
        id: 'pageTurns',
        title: 'スムースなページ送り',
        text: '読んでいるページの前後を先読みするので、ラグがありません。',
      },
      {
        id: 'zoom',
        title: '細部まで見える',
        text: '原寸で表示でき、最大8倍まで拡大できます。',
      },
      {
        id: 'resume',
        title: '続きから読める',
        text: '最後のページと、見開きや綴じ方向の設定を作品ごとに記憶します。',
      },
    ],
  },
  faq: {
    heading: 'よくある質問',
    items: [
      {
        question: 'どのファイルを読めますか',
        answer:
          'PNG、JPEG、AVIFの画像フォルダと、CBZ、ZIP、CBR、RARに対応しています。ブラウザ版で読めるのはCBZとZIPです。',
      },
      {
        question: 'macOSで開けないときは',
        answer:
          '一度開いてエラーを閉じたあと、「システム設定」の「プライバシーとセキュリティ」で「このまま開く」を選んでください。Appleの公証を受けていないため、初回だけこの操作が必要です。',
      },
      {
        question: '右綴じの漫画に対応していますか',
        answer: 'はい。初期設定が右綴じです。左綴じにも切り替えられます。',
      },
    ],
  },
  footer: {
    copyright: '© 2026 Yasuyuki Takeo　MITライセンス',
    credit: {
      before: '画面の作品：',
      between: ' / David Revoy（',
      after: '）',
    },
  },
};
