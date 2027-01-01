import { expect, it } from 'vitest';
import { DEMO_IDS, FEATURE_IDS } from './demo.ts';

it('gives the hero and each ordered reading feature one demo', () => {
  expect(FEATURE_IDS).toEqual(['spread', 'zoom', 'resume']);
  expect(DEMO_IDS).toEqual(['hero', ...FEATURE_IDS]);
});
