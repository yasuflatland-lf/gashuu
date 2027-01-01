import { expect, it } from 'vitest';
import { sampleHeroCopy } from '../../testing/sampleLandingCopy.ts';
import { HERO_COPY } from './hero.ts';

it('matches the approved hero copy and phrase boundaries in both languages', () => {
  expect(HERO_COPY).toEqual(sampleHeroCopy);
});
