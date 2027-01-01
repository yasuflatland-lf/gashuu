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

Tailwind runs through its Vite plugin with `src/styles/landing.css` as the entry.
The installed shadcn CLI reads `components.json`. The `@/` alias resolves to
`src/`. Component and UI destinations live under `@/landing/foundation`.
Use `cn` from `@/lib/utils` for conditional classes and Tailwind overrides.

By default, `cn` treats an unknown font size like `text-note` as a text color,
so `text-cream` overrides it. It also leaves conflicting custom spacing classes
like `px-page px-column` intact. When adding theme tokens in #1000, register
their names in `src/lib/utils.ts` with `createCn`. For example:

```ts
import { createCn } from 'cn/config';

export const cn = createCn({
  extend: { theme: { text: ['note'], spacing: ['page', 'column'] } },
});
```
