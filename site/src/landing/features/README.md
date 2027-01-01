# Features

Feature copy lives in `site/src/content/landing/features.ts`.
`site/src/layouts/LandingPage.astro` renders Features between Hero and Download inside `main`.

Within `[data-features]`, match `data-feature-trigger`, `data-feature-text` and
`data-feature-media` by feature ID. Each media wrapper contains one `[data-demo-player]`.
Without JavaScript all descriptions, shortcuts, posters and MP4 links remain visible.
Setup selects spread. Switching entries resets the previous player before hiding it.
