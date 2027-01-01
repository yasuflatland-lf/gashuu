import type { FeatureId } from '../../domain/demo.ts';
import type { Locale } from '../../domain/locale.ts';
import type { Platform } from '../../domain/platform.ts';
import type { NavSectionId } from '../../domain/section.ts';

export type Localized<T> = Readonly<Record<Locale, T>>;

export type MetaCopy = Readonly<{ title: string; description: string }>;

export type NavigationCopy = Readonly<{
  /** Accessible name of the navigation landmark. */
  navLabel: string;
  links: Readonly<Record<NavSectionId, string>>;
  /** Accessible name of the language switch group. */
  languageLabel: string;
  /** Accessible name of the GitHub icon link. */
  githubLabel: string;
}>;

export type DemoCopy = Readonly<{
  /** Poster alt text and accessible name of the demo. */
  label: string;
  /** Accessible description of what the video shows. */
  description: string;
}>;

export type HeroCopy = Readonly<{
  heading: string;
  /** Join verbatim across the line break. The second English phrase includes its leading space. */
  lead: readonly [string, string];
  downloadAction: string;
  browserAction: string;
  demo: DemoCopy;
}>;

export type FeatureEntry<Id extends FeatureId = FeatureId> = Readonly<{
  id: Id;
  title: string;
  body: string;
  shortcuts: Readonly<{ keys: readonly string[]; action: string }>;
  demo: DemoCopy;
}>;

export type FeaturesCopy = Readonly<{
  heading: string;
  entries: readonly [FeatureEntry<'spread'>, FeatureEntry<'zoom'>, FeatureEntry<'resume'>];
}>;

export type PlatformCopy = Readonly<{
  name: string;
  architecture: string;
  format: string;
  action: string;
}>;

export type DownloadsCopy = Readonly<{
  heading: string;
  /** Accessible text for the release tag link. */
  releaseDetails: string;
  platformSelectorLabel: string;
  platforms: Readonly<Record<Platform, PlatformCopy>>;
  debLink: string;
  /** Fallback label when release data is unavailable. */
  latestRelease: string;
  browserTrial: Readonly<{ heading: string; body: string; action: string }>;
}>;

export type FaqId = 'formats' | 'browser' | 'direction' | 'macos';
export type FaqEntry<Id extends FaqId = FaqId> = Readonly<{
  id: Id;
  question: string;
  answer: string;
}>;

export type FaqCopy = Readonly<{
  heading: string;
  entries: readonly [
    FaqEntry<'formats'>,
    FaqEntry<'browser'>,
    FaqEntry<'direction'>,
    /** The final answer links to the macOS installation instructions. */
    FaqEntry<'macos'> & Readonly<{ linkLabel: string }>,
  ];
}>;

export type CreditsCopy = Readonly<{
  releaseHistory: string;
  copyright: string;
  /** How the demo excerpts change covers, page order and cropping. */
  modificationNotice: string;
}>;

export type PlayerCopy = Readonly<{
  play: string;
  loading: string;
  error: string;
  retry: string;
  /** Fallback link to the video file. */
  openVideo: string;
}>;
