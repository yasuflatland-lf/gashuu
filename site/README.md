# Landing site

Run these commands from `site/` with the Node and pnpm versions in `mise.toml`.

```sh
mise install
mise exec -- pnpm install --frozen-lockfile
mise run dev
```

Open [the root](http://localhost:4321/gashuu/), [Japanese](http://localhost:4321/gashuu/ja/)
or [English](http://localhost:4321/gashuu/en/). Run `mise run build` to generate
and verify `dist/`, then `mise run preview` to serve it at the same URLs.
Pages adds the separately built viewer under `dist/app/` after verification.

Astro renders the existing React page to static HTML. Only the root runs
the inline language redirect. Astro can emit a React client bundle in
`dist/_astro/` for hydration, but the current pages do not load it. Future
React islands can use Astro's `client:*` directives with the existing integration.
The browser module saves language choices and controls the demo video. The visual rebuild and final composition follow separately.

## Releases

The three pages share one GitHub release lookup per build. Set `GITHUB_TOKEN`
in the build environment for authenticated access. With no usable release,
local builds link to the latest release and omit version details. Run
`SITE_REQUIRE_RELEASE=1 mise run build` to require release data as Pages does.
Development loads the optional snapshot on first request. Restart the server
to refresh it.

## Checks

Run `mise run check` for the complete sequence. Run individual tasks with
`mise run lint`, `mise run typecheck`, `mise run test`, `mise run knip` and
`mise run build`. The sequence keeps Astro cache writes separate. Vitest
runs the Astro CLI against offline release fixtures in temporary output directories.

Biome checks TypeScript, TSX, CSS and JSON. Full Astro support in Biome 2.6
is experimental, so `astro check` checks the templates. TypeScript checks
source, tests, build tools and configs. TypeScript stays on `~6.0.3` because
`@astrojs/check` accepts TypeScript 5 or 6.

## Section tests

Place a Vitest test beside the section. The container supports static React
children, props, named or default slots and a request URL. No public route is needed.

```ts
import { expect, it } from 'vitest';
import { renderAstro } from '@/testing/renderAstro.ts';
import Section from './Section.astro';

it('renders the default slot', async () => {
  const html = await renderAstro(Section, {
    props: { locale: 'en' },
    slots: { default: 'Read more' },
    url: 'https://example.org/gashuu/en/',
  });
  expect(html).toContain('Read more');
});
```

## Components

Tailwind runs through its Vite plugin. The shadcn CLI reads `components.json`
and targets `@/landing/foundation`. Import `PageShell` to load
`src/landing/foundation/theme.css`. The legacy stylesheet scans Astro and TSX
files under `src/`, excluding `src/landing/`, `src/testing/` and `*.test.tsx`.
Keep the two stylesheets on separate pages until cutover.
See [Midnight](DESIGN.md) for utilities and components. Use `cn` from
`@/lib/utils` for conditional classes and Tailwind overrides. Register new
font sizes and spacing names there with `createCn`.
