import { expect, it } from 'vitest';
import { FEATURE_IDS } from '../domain/demo.ts';
import { LOCALES } from '../domain/locale.ts';
import { COPY } from './index.ts';
import { LEGACY_FEATURE_IDS } from './legacyFeatureId.ts';

it.each(LOCALES)('preserves feature order in the %s reading columns', (locale) => {
  expect(COPY[locale].reading.columns.map(({ id }) => LEGACY_FEATURE_IDS[id])).toEqual(FEATURE_IDS);
});
