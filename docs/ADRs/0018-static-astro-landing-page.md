# ADR-0018: Static Astro landing page

- Status: Accepted
- Decided: 2027-01-02

## Context

The redesign adds four on-demand demos, selectable reading features and
an OS selector. Most of the page still consists of static content. Section
owners need to develop these sections against the same release, media and
language contracts while the current page stays live.

## Decision

Replace custom React prerendering with static Astro routes. Use stable
Astro, Tailwind CSS and shadcn/ui. Astro hosted the React page during steps
2–10. Step 11 completed the migration and retired the UI layers from
[ADR-0016](0016-prerendered-landing-page.md). The site has no islands.
Reintroduce `@astrojs/react` and React dependencies with the first island
that needs them, including any interactive React component from shadcn/ui.

Prerender Japanese and English at build time. Serve Japanese at the root
and honor a saved locale before the browser language. Preserve the query
and fragment on the English redirect. Apply the base `/gashuu/` exactly
once. Publish `/gashuu/`, `/gashuu/ja/`, `/gashuu/en/` and the separately
assembled viewer at `/gashuu/app/` in one GitHub Pages deployment.

Rebuild after each release. The build adapter alone handles the GitHub
token and loads one release snapshot shared by all three pages. Keep
`Release` nullable and link to the latest release when data is unavailable.
With `SITE_REQUIRE_RELEASE=1`, missing data fails the build so the live
site stays in place.

### Contracts

- In `site/src/domain/`, `locale.ts` owns `Locale` and language selection,
  `release.ts` owns version comparison, `Release` and `DownloadKind`, and
  `site.ts` owns URL policy. Keep framework imports, fetch, storage, DOM
  and filesystem access outside the domain.
- `platform.ts` defines `Platform` and primary downloads for macOS, Windows
  and Linux. The deb package is an additional Linux download.
- `demo.ts` defines `FeatureId` in reading order (spread, zoom, resume),
  `DemoId` (also hero) and `DemoMedia`. Resolve public-root-relative paths
  once with `sitePath()`.
- `section.ts` freezes `top`, `reading`, `download`, `faq` and `credits`.
  An empty block before `#faq` resolves `#questions` without JavaScript.
- `site/src/content/landing/types.ts` defines readonly section contracts.
  Each copy owner supplies a `Localized<T>` record keyed by `Locale`,
  including captions and alt text. Keep URLs, marks and artwork and license
  names independent of translation.
- Reserve `site/src/landing/` for components receiving typed props for
  locale, section copy and any required release or media. Keep section controllers
  alongside their components, locale scripts in `site/src/browser/` and
  external I/O in `site/build/`.

### Design sources

| Source | Accepted design |
| --- | --- |
| `.superpowers/gashuu-site-review/gashuu-preview.html` | Layout and interactions with review tools hidden, Midnight theme, B / OS selection, continuous background SVG, JA/EN copy, hero poster and embedded 12 s hero video. |
| Icon comments in the same HTML | Simple Icons (CC0 collection, Apple and Linux v13.21.0, Windows 11 v11.14.0). Preserve the MIT notice for Primer Octicons `mark-github-24.svg` (GitHub Inc., 2026). |
| `.superpowers/gashuu-site-review/gashuu-films.zip` | Finished spread, zoom and resume clips and posters take precedence over the HTML data URIs. |
| [ADR-0017](0017-silver-logo.md) | Keep the existing Silver mark from `assets/brand/gashuu-silver-{dark,light}.svg`. |
| GitHub release at build time | Version, date, sizes and URLs. The HTML contains examples only. |
| Issue texts | Explicit requirements override the prototype, including the Japanese heading and lead in #1002 and credits in #1005. |

Verify both local inputs before importing assets or signing off visual parity.
Keep the originals local and git-ignored. CI and production must work without them.

| Input | SHA-256 |
| --- | --- |
| `.superpowers/gashuu-site-review/gashuu-preview.html` | `66182a921fc9c2b94102d89e499df482e47eea662b239b996e4dbdc0f8c95271` |
| `.superpowers/gashuu-site-review/gashuu-films.zip` | `51e9ff9057e3fbaca378a9d5122d0a757c33ada38e0b04a47e94f0b710992767` |

### Original ownership plan

Paths are relative to `site/`. The last column lists modules under
`site/src/content/landing/`.

| Issue | Owned paths and responsibilities | Landing modules |
| --- | --- | --- |
| #996 | `src/domain/` contracts, `src/content/legacyFeatureId.ts`, `src/testing/` landing fixtures, characterization tests, `biome.json` boundaries and this ADR | `types.ts` |
| #997 | Astro, Tailwind CSS and shadcn/ui toolchain, static routes, package scripts, tool configuration and test support | — |
| #998 | `build/githubReleases.ts`, `src/domain/release.ts` extension and release fixtures | — |
| #999 | `public/assets/demos/`, provenance record and `DEMO_MEDIA` | `media.ts` |
| #1000 | `src/landing/foundation/`, theme CSS and `DESIGN.md` | — |
| #1001 | `src/landing/media/DemoPlayer.astro` and its controller in `src/browser/` | `player.ts` |
| #1002 | `src/landing/intro/` | `navigation.ts`, `hero.ts` |
| #1003 | `src/landing/features/` and selection controller in `src/browser/` | `features.ts` |
| #1004 | `src/landing/download/`, formatting and OS selection | `downloads.ts` |
| #1005 | `src/landing/endmatter/` | `faq.ts`, `credits.ts` |
| #1006 | Astro route composition, localized page title and description, anchor alias, legacy removal and CI/Pages | `meta.ts` |

### Migration history

The previous page stayed public through 10/11. The original plan follows.

1. **1/11** Define contracts and fixtures and characterize the current output.
2. **2/11** Host the React page on static Astro routes and retire the custom
   React entry, renderer and Vite build orchestration.
3. **3/11** Extend release data with details and checksum URLs and file sizes.
4. **4/11** Import the approved media and record provenance.
5. **5/11** Establish the Midnight theme and shared components.
6. **6/11** Build the player against typed demo fixtures.
7. **7/11** Build navigation and hero.
8. **8/11** Add the ordered reading features and selection behavior.
9. **9/11** Add OS selection, downloads and the browser trial.
10. **10/11** Add FAQ and credits.
11. **11/11** Compose and publish the new routes, wire the alias and
    update CI/Pages. Move the localized page title and description to
    `site/src/content/landing/meta.ts` before removing the old copy. Keep
    using the current `meta` until then. Preserve canonical, Open Graph and
    Twitter metadata. Once equivalent coverage is in place, remove legacy
    `src/ui/`, old copy, `legacyFeatureId` mapping, autoplay `demoVideo`,
    dead assets and stale tests.

### Prototype-only controls that must disappear

Remove the bottom review toolbar (`.controls`) with section jumps, the
A overview / B OS-selection switch, White / Midnight buttons, shot-notes toggle,
phone-width toggle and hide/show tools button. Drop the A all-platform grid
(`.osgrid`), `.shot` notes, golden-ratio guide lines and light surface and
paper variants hidden under Midnight. Remove the `window.brainstorm` hook.
Replace hash-based JA/EN switching and runtime dictionary translation with
locale links and prerendered copy. Replace `data:` URI media with public files.

## Alternatives

Extending the current Vite SSR pipeline would retain React but leave the
team maintaining separate browser and renderer builds and document assembly.
Client-side rendering would delay localized content and download links until
JavaScript runs.

## Consequences

Astro owns route generation. Visitors receive localized HTML and download
links immediately. `LandingPage.astro` composes one Midnight shell and
passes the same snapshot to Download and Footer. Route tests build with
offline fixtures for required success, required failure and optional fallback.
The build verifies the landing output before Pages merges the viewer.
