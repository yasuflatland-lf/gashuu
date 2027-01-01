import { expect, it } from 'vitest';
import { sampleCreditsCopy } from '../../testing/sampleLandingCopy.ts';
import { CREDITS_COPY } from './credits.ts';

it('matches the approved credits copy in both languages', () => {
  expect(CREDITS_COPY).toEqual(sampleCreditsCopy);
});
