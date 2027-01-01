/** Frozen public anchors in page order. */
export const SECTION_IDS = ['top', 'reading', 'download', 'faq', 'credits'] as const;
export type SectionId = (typeof SECTION_IDS)[number];

export const NAV_SECTION_IDS = [
  'reading',
  'download',
  'faq',
] as const satisfies readonly SectionId[];
export type NavSectionId = (typeof NAV_SECTION_IDS)[number];

/** Wire the prototype anchor to the public FAQ at integration (11/11). */
export const SECTION_ALIASES = { questions: 'faq' } as const satisfies Readonly<
  Record<string, SectionId>
>;
