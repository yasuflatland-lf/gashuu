import type { SiteCopy } from './copy.ts';

const lead =
  'gashuu is a simple, fast manga viewer. While you read, you can focus on the work alone.';

export const en: SiteCopy = {
  meta: {
    title: 'gashuu - A manga viewer made for immersive reading',
    description: lead,
  },
  nav: {
    reading: 'Reading',
    faq: 'FAQ',
  },
  hero: {
    headingLines: ['A viewer made for', 'immersive reading'],
    lead,
    browserButton: 'Try it in your browser',
    debLink: 'Linux .deb',
    licenseLine: 'Free and open source (MIT License)',
    videoLabel: 'Demo video of reading manga in gashuu',
  },
  reading: {
    heading: 'Reading in gashuu',
    columns: [
      {
        id: 'pageTurns',
        title: 'Smooth page turns',
        text: "gashuu loads the pages before and after the one you're reading, so there's no lag.",
      },
      {
        id: 'zoom',
        title: 'Zoom for detail',
        text: 'View a page at actual size, or enlarge it up to 8 times.',
      },
      {
        id: 'resume',
        title: 'Picks up where you stopped',
        text: 'It remembers your last page, spread, and reading direction for each book.',
      },
    ],
  },
  faq: {
    heading: 'FAQ',
    items: [
      {
        question: 'Which files can I open?',
        answer:
          'Folders of PNG, JPEG, or AVIF images, and CBZ, ZIP, CBR, or RAR files. The browser version opens CBZ and ZIP only.',
      },
      {
        question: "macOS won't open gashuu. What do I do?",
        answer:
          "Try to open it once and close the error. Then go to System Settings > Privacy & Security and click Open Anyway. You only need to do this the first time. macOS blocks the app because it isn't notarized by Apple.",
      },
      {
        question: 'Can I read right to left?',
        answer: "Yes, that's the default. You can also switch to left to right.",
      },
    ],
  },
  footer: {
    copyright: '© 2026 Yasuyuki Takeo, MIT License',
    credit: {
      before: 'Artwork: ',
      between: ' by David Revoy (',
      after: ')',
    },
  },
};
