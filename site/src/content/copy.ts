export type SiteCopy = Readonly<{
  meta: { title: string; description: string };
  nav: { reading: string; faq: string };
  hero: {
    headingLines: readonly [string, string];
    lead: string;
    browserButton: string;
    debLink: string;
    licenseLine: string;
    videoLabel: string;
  };
  reading: {
    heading: string;
    columns: readonly { id: 'pageTurns' | 'zoom' | 'resume'; title: string; text: string }[];
  };
  faq: { heading: string; items: readonly { question: string; answer: string }[] };
  footer: {
    copyright: string;
    credit: { before: string; between: string; after: string }; // text around the two links
  };
}>;
