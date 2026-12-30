import type { SiteCopy } from '../../content/copy.ts';
import { formatReleaseDate } from '../../content/releaseDate.ts';
import type { Locale } from '../../domain/locale.ts';
import type { Release } from '../../domain/release.ts';
import { LATEST_RELEASE_URL, sitePath } from '../../domain/site.ts';
import { ActionLink } from '../primitives/ActionLink.tsx';
import { Surface } from '../primitives/Surface.tsx';
import { TextLink } from '../primitives/TextLink.tsx';

const platforms = [
  ['macos', 'macOS'],
  ['windows', 'Windows'],
  ['linux', 'Linux'],
] as const;

export function Hero(props: { copy: SiteCopy['hero']; locale: Locale; release: Release | null }) {
  const { copy, locale, release } = props;
  const separator = locale === 'ja' ? '\u3000' : ', ';
  return (
    <Surface
      as="section"
      tone="dark"
      className="grid grid-cols-1 items-center gap-y-fib-55 pt-fib-34 wide:grid-cols-[minmax(290px,377px)_1fr] wide:gap-x-column wide:pt-0 wide:pb-fib-89 wide:pl-page"
    >
      <div className="min-w-0 px-page wide:px-0">
        <h1 className="text-heading font-normal">
          {copy.headingLines[0]}
          <br />
          {copy.headingLines[1]}
        </h1>
        <p className="mt-fib-34 text-soft">{copy.lead}</p>
        <div className="mt-fib-55 grid grid-cols-3 gap-fib-13">
          {platforms.map(([key, label]) => (
            <ActionLink
              key={key}
              variant="filled"
              href={release?.downloads[key] ?? LATEST_RELEASE_URL}
              className="min-w-0"
            >
              {label}
            </ActionLink>
          ))}
          <ActionLink variant="outlined" href={sitePath('app/')} className="col-span-full">
            {copy.browserButton}
          </ActionLink>
        </div>
        <div className="mt-fib-34 text-note text-soft">
          {release && (
            <p>
              {release.tag}
              {separator}
              {formatReleaseDate(release.publishedOn, locale)}
              {separator}
              <TextLink href={release.downloads.deb}>{copy.debLink}</TextLink>
            </p>
          )}
          <p>{copy.licenseLine}</p>
        </div>
      </div>
      <video
        className="h-auto w-full min-w-0 max-w-[990px] justify-self-end"
        data-demo-video=""
        muted
        loop
        playsInline
        preload="metadata"
        width={900}
        height={634}
        poster={sitePath('assets/view_demo-poster.jpg')}
        aria-label={copy.videoLabel}
      >
        <source src={sitePath('assets/view_demo.mp4')} type="video/mp4" />
      </video>
    </Surface>
  );
}
