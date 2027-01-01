import { expect, it } from 'vitest';
import { sampleNavigationCopy } from '../../testing/sampleLandingCopy.ts';
import { NAVIGATION_COPY } from './navigation.ts';

it('matches the approved navigation labels in both languages', () => {
  expect(NAVIGATION_COPY).toEqual(sampleNavigationCopy);
});
