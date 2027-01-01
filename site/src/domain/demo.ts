export const FEATURE_IDS = ['spread', 'zoom', 'resume'] as const;
export type FeatureId = (typeof FEATURE_IDS)[number];

export const DEMO_IDS = ['hero', ...FEATURE_IDS] as const;
export type DemoId = 'hero' | FeatureId;

/** Paths are relative to the site's public root, without a leading slash or base
 * (e.g. assets/demos/spread.mp4). Resolve once with sitePath(). */
export type DemoMedia = Readonly<{
  id: DemoId;
  poster: string;
  mp4: string;
  webm: string;
  width: number;
  height: number;
  seconds: number;
}>;

export type DemoMediaMap = Readonly<{
  [Id in DemoId]: DemoMedia & Readonly<{ id: Id }>;
}>;
