import { expect, it } from 'vitest';
import { sampleFaqCopy } from '../../testing/sampleLandingCopy.ts';
import { FAQ_COPY } from './faq.ts';

it('matches the approved FAQ copy in both languages', () => {
  expect(FAQ_COPY).toEqual(sampleFaqCopy);
});
