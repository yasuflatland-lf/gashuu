import { expect, it } from 'vitest';
import { NAV_SECTION_IDS, SECTION_ALIASES, SECTION_IDS } from './section.ts';

it('keeps public anchors in page order and the prototype FAQ alias out of navigation', () => {
  expect(SECTION_IDS).toEqual(['top', 'reading', 'download', 'faq', 'credits']);
  expect(NAV_SECTION_IDS).toEqual(SECTION_IDS.slice(1, -1));
  expect(SECTION_ALIASES.questions).toBe('faq');
});
