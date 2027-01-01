# Features

Feature copy lives in `site/src/content/landing/features.ts`.

For #1006, render `<Features locale={locale} />` once inside the main element of PageShell.
Within `[data-features]`, match `data-feature-trigger`, `data-feature-text` and
`data-feature-media` by feature ID. Each media wrapper contains one `[data-demo-player]`.
Without JavaScript all descriptions, shortcuts, posters and MP4 links remain visible.
Setup selects spread. Switching entries resets the previous player before hiding it.
