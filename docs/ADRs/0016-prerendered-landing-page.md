# ADR-0016: Prerendered landing page

- Status: Superseded by ADR-0018
- Decided: 2026-12-30

The layer table below describes the retired renderer. [ADR-0018](0018-static-astro-landing-page.md)
records the replacement Astro layouts, sections and build checks.

## Context

Visitors should see the Japanese or English introduction and download links
as soon as the page loads. GitHub Pages serves static files, and the latest
release can change independently of the site copy.

## Decision

Prerender both languages with React at build time. Rebuild the site after
each release so both pages use the same release data. Keep the release
nullable so the page can also render when download data is unavailable.

| Layer in `site/` | Responsibility | Allowed dependencies |
| --- | --- | --- |
| `src/domain/` | Locale, release data and URL rules independent of the DOM, React and Node | Domain only |
| `src/content/` | Typed Japanese and English copy | Domain |
| `src/ui/` | Render props to HTML without hooks or fetching | Domain, content and React |
| `src/browser/` | Small scripts that run in the visitor's browser | Domain |
| `build/` | Fetch GitHub release data, prepare the document head and write files in Node | All layers |

Biome enforces the source import boundaries. Browser scripts may also import
stylesheets from `src/styles/`, and UI tests may import shared fixtures from
`src/testing/`. Relative imports include file extensions so Node can run the
build code directly.

## Alternatives

Fetching the release in each visitor's browser delays the download links.
Unauthenticated GitHub API requests share a limit of 60 per hour per IP,
and a request during a release can find no files while uploads are pending.

Astro can prerender the page, but adopting it would replace the entire
React and Vite setup for one page.

## Consequences

Visitors receive the links in the initial HTML. If the post-release build
fails, the published links stay on the previous release until a build succeeds.
