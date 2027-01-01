import { expect, it } from 'vitest';
import { sampleDownloadsCopy } from '../../testing/sampleLandingCopy.ts';
import { DOWNLOADS_COPY } from './downloads.ts';

it('matches the approved download copy in both languages', () => {
  expect(DOWNLOADS_COPY).toEqual(sampleDownloadsCopy);
});
