import { expect, it } from 'vitest';
import { sampleFeaturesCopy } from '../../testing/sampleLandingCopy.ts';
import { FEATURES_COPY } from './features.ts';

it('matches the approved feature copy in both languages', () => {
  expect(FEATURES_COPY).toEqual(sampleFeaturesCopy);
});
