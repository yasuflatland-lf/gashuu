import type { FeatureId } from '../domain/demo.ts';
import type { SiteCopy } from './copy.ts';

type LegacyReadingId = SiteCopy['reading']['columns'][number]['id'];

export const LEGACY_FEATURE_IDS: Readonly<Record<LegacyReadingId, FeatureId>> = {
  pageTurns: 'spread',
  zoom: 'zoom',
  resume: 'resume',
};
