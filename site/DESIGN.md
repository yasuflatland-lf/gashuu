# Midnight landing page

The Slint app theme and root DESIGN.md are separate. The web source of truth
is [theme.css](src/landing/foundation/theme.css). PageShell loads Tailwind
and its base reset for the whole document. Each route uses one PageShell.
The full-width Header sits outside the rail. The main landmark contains
Hero, Features, Download and Faq in order. An empty block before Faq
preserves the preview's `#questions` link. Footer follows main inside
the same shell so the background spans the credits.
Layout sets the document language and requests variable weights 400–700
for Inter and Noto Sans JP, including 550 for the hero and primary action.

## Foundation

Import individual files from `@/landing/foundation/`. For Midnight, Tailwind scans
`src/landing/`, `src/browser/`, `src/pages/` and `src/layouts/`,
excluding `*.test.ts` and `*.test.tsx` files. Use complete
utility names and merge overrides with `cn` from `@/lib/utils`.

```astro
---
import Action from '@/landing/foundation/Action.astro';
import BrandMark from '@/landing/foundation/BrandMark.astro';
import Container from '@/landing/foundation/Container.astro';
import PageShell from '@/landing/foundation/PageShell.astro';
import SectionHeading from '@/landing/foundation/SectionHeading.astro';
import { actionClass } from '@/landing/foundation/actions.ts';
---
<PageShell>
  <header><a href="#top"><BrandMark class="@max-wide:size-fib-34" />gashuu</a></header>
  <main>
    <Container as="section" id="reading" class="py-section">
      <SectionHeading id="reading-title">Reading</SectionHeading>
      <Action href="#download">Download</Action>
      <Action variant="outline" data-demo="spread">Play demo</Action>
    </Container>
    <Container as="section" id="download" class="pt-section">
      <SectionHeading class="mb-0">Download</SectionHeading>
    </Container>
  </main>
  <footer><a class={actionClass('text', 'min-h-[44px]')} href="#top">Top</a></footer>
</PageShell>
```

| Component      | Contract                                                                                                                                                      |
| -------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| PageShell      | Optional `class`. The `#top` div contains Sheen followed by the default slot. The caller supplies landmarks.                                                  |
| Sheen          | Internal SVG without props. PageShell renders it once.                                                                                                        |
| Container      | Centered `rail` with optional `id`, `class` and `as` (div by default, section, header, footer or nav).                                                        |
| SectionHeading | Slotted h2 with optional `id` and `class`. Centered, `text-heading`, weight 500, tracking .02em (English −.025em), `mb-group`.                                |
| BrandMark      | Decorative Silver mark on dark, 40 × 40. Override with `class` and supply an accessible name on the parent link.                                              |
| Action         | Optional `variant`, `class` and native attributes. With `href` it renders an anchor. Otherwise it defaults to a button of type button. Sections own behavior. |
| actionClass    | Use `actionClass(variant, className)` for another interactive element. Both arguments are optional.                                                           |

Actions center content with a 13px gap, body size, weight 500, line height
1.5 and motion-safe color transitions. Dimensions below are CSS pixels.

| Variant           | Minimum height | Vertical / horizontal padding | Appearance                                                                    |
| ----------------- | -------------: | ----------------------------- | ----------------------------------------------------------------------------- |
| primary (default) |             55 | 13 / 21                       | Filled, weight 550, rounded-action, primary-hover on hover                    |
| outline           |             44 | 8 / 21                        | 1px link border, rounded-action, primary fill and primary-foreground on hover |
| underline         |        Content | 8 / 0                         | Inherited ink, 1px bottom rule, link-hover on hover                           |
| text              |             32 | 0 / 0                         | Link color, hover underline offset 4                                          |

## Tokens

Use semantic utilities. Keep color literals in the theme. The font stack
starts with Inter, Hiragino Sans, Hiragino Kaku Gothic ProN and Noto Sans JP,
then system UI and sans-serif.

| Utilities                                                         | Role                                               |
| ----------------------------------------------------------------- | -------------------------------------------------- |
| `bg-background`, `text-foreground`, `text-muted-foreground`       | Midnight canvas, main ink and Silver notes         |
| `text-brand`, `outline-ring`                                      | Brand Blue and keyboard focus                      |
| `bg-primary`, `hover:bg-primary-hover`, `text-primary-foreground` | Filled action                                      |
| `text-link`, `hover:text-link-hover`, `border-underline`          | Links and secondary action rule                    |
| `text-copy`, `text-subtle`, `text-footer-foreground`              | Hero and feature copy, supporting copy, footer ink |
| `border-border`, `border-header-border`                           | Row and header rules                               |
| `outline-media-outline`, `shadow-media`, `shadow-plate`           | Hero outline and shadow, feature shadow            |
| `text-key`, `bg-key-surface`                                      | Keyboard chips                                     |
| `rounded-action`                                                  | 4px action radius                                  |

| Type utility | Size at a 16px root | Line height |
| ------------ | ------------------: | ----------: |
| text-display |                  55 |         1.3 |
| text-heading |      34, compact 26 |         1.5 |
| text-subhead |                  21 |         1.5 |
| text-body    |                  16 |        1.75 |
| text-note    |                  14 |        1.75 |
| text-nav     |                  16 |         1.5 |

| Spacing examples          | Wide                                              | Compact |
| ------------------------- | ------------------------------------------------- | ------- |
| `gap-fib-13`, `px-fib-21` | fib-5, 8, 13, 21, 34, 55, 89                      | Same    |
| `py-fib-26`, `mt-fib-42`  | fib-26 (21+5), 42 (34+8), 68 (55+13), 110 (89+21) | Same    |
| `py-section`              | 110                                               | 68      |
| `mb-group`, `gap-group`   | 68                                                | 42      |
| `mb-label`                | 26                                                | 21      |

## Layout by shell width

The shell is the inline-size container. Compact variables start on its direct
children and inherit through nested content. Use `@wide:` from 901px and
`@max-wide:` below 901px. For whole-pixel widths, translate reference
`max-width: Npx` to `@max-[N+1px]:`, for example `@max-[1101px]:gap-fib-34`.
Keep section overrides local. Avoid introducing a nearer query container
around elements that depend on page width.

The rail is the smaller of 87.64% and 1188px. At 900px and below it is the
smaller of 650px and the available width minus 42px. At 1366px and 390px
the measured rails are 1188px and 348px with 89px and 21px side margins.
The table uses those two widths as examples. Unspecified values carry over.
Player interiors and controls belong to #1001.

| Section                      | Wide                                                                                                                                                                                                                                               | Compact                                                                                                                        |
| ---------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------ |
| Header #1002                 | Full width, min height 89, inline padding clamp(21px, 2.5cqw, 55px). Logo 28 with gap 13. Nav text-nav, gap 55, targets 55 high. Right gap 34, language size/gap 13, height 42, GitHub 44 square.                                                  | Min height 68, hide nav. Logo 23, mark 34, gap 8. Right gap 21, language gap 8. At 440 and below use right gap 13 and size 12. |
| Hero #1002                   | Top clamp(68px, 5.65cqw, 89px), bottom section, figure gap group. Display weight 550, tracking −.02em (EN −.043em), mb-label. Copy max 58em. Figure min(100%, 61.8034cqw, 900px), measured 844 × 595.                                              | Top group, balanced 34px title, copy max 36em, full figure 348 × 245.                                                          |
| Hero actions #1002           | Top 42, gap 34, primary and underline. Note top 21.                                                                                                                                                                                                | Top 34, gap 21, size 14 with 1.5 leading. Primary min 47, padding 13. Note top 13. At 390 the secondary icon gap is 5.         |
| Reading #1003                | py-section, heading then group. Grid 1.618034fr / 1fr, gap group. Plate 692 × 428. Subhead buttons, py-fib-26, columns 34 / fluid / 21, gap 8. Body and keys indent 42, bottom 21 and 26 respectively. Key row gap 8, chips 12 with padding 4 / 9. | Stack plate 348 × 215 above entries, gap group. Button padding 21 vertically, indent 29.                                       |
| Download #1004               | pt-section, heading mb-0. Release row top 13, size/gap 13. Chooser max 720, my-group. Three equal tabs, text-subhead, gap 13, padding top 13 bottom 21, active rule 2. Panel top 42, paragraph bottom 21.                                          | Full rail chooser. Release size 12 gap 8. Stack tab icon and label, size 16, gap 8, padding top 8 bottom 13. Panel top 34.     |
| File and browser trial #1004 | File overrides primary with bg-link, weight 500, leading 1.75, gap 21, 1px border (56 high). Deb link top 13. Trial top rule, py-group, centered column gap 21. Subhead bottom 8. Outline action gap 8, leading 1.75 (46 high).                    | Keep these action sizes. Allow copy to wrap. Trial padding 42 vertically.                                                      |
| FAQ #1005                    | Inside rail, top rule, py-section, heading then group. List max 830. Body summaries weight 500, gap 21, vertical padding 26. Answers max 80ch, right padding 34, bottom margin 21.                                                                 | Summary vertical padding 21. Answer right padding 8.                                                                           |
| Footer #1005                 | Width min(87.64%, 1180px), top rule, padding top 42 bottom group, centered rows gap 13. Note text, links gap 34, min height 32, extra bottom 13. Credit columns gap 13.                                                                            | Compact rail, padding 42 vertically, links gap 21, credit columns gap 8.                                                       |

Additional section thresholds apply cumulatively.

- At 1100px and below, nav and reading gaps shrink to 34 and the hero title
  uses min(3.4375rem, 5cqw). Compact rules take precedence.
- At 1050px and below, cap the hero figure at 760px. Reading button columns
  become 21 / fluid / 18 with a 29px indent.
- At 540px and below, use min(2.125rem, 8.05cqw) and −.035em tracking for
  the Japanese title, stack lead phrases and balance the English title within 13em.
- At 380px and below, use action gap 13, icon gap 5 and 13px footer links and credits.
- At 355px and below, stack actions with gap 8 and min height 44, use a
  30px English title and 12px footer links and credits.

## Continuous background and accessibility

Keep sections transparent. Nine radial glows sit behind one noninteractive,
aria-hidden SVG stretched across the shell, including the footer. Its two
gradients follow 19 paths with a softened first turn, variable widths,
asymmetric Fibonacci intervals and golden divisions. The shell isolates the
negative stacking level. The SVG follows content height automatically as
answers open or language changes. Wide / compact opacity is 0.96 / 0.8.
Undertone uses 34 / 17px blur at 0.72 opacity and glint uses 13 / 8px at 0.28.

| Tested pair on solid tokens           |                Contrast |
| ------------------------------------- | ----------------------: |
| Foreground / background               |                 15.26:1 |
| Silver / background                   |                  8.64:1 |
| Copy, subtle, footer ink / background | 10.36, 9.62, 13.10 to 1 |
| Link, hover / background              |        8.45, 10.57 to 1 |
| Primary ink / primary, hover          |        9.39, 11.44 to 1 |
| Ring / background                     |                  5.22:1 |

In Chrome, the brightest pixel in the composited page background was
`rgb(47, 59, 83)` at 1366px and `rgb(46, 58, 79)` at 390px. Against the
brighter 1366px sample, foreground measured 10.37:1, Silver
(`muted-foreground`) 5.87:1, subtle 6.53:1, link 5.74:1 and the focus ring
3.55:1. All passed the 4.5:1 threshold for text and 3:1 for the ring.

Keep the 2px focus outline and 4px offset clear of clipping. Aim for
44px targets and leave space around smaller links. Use rem type and minimum
heights. Check wrapping at 200% text size in both languages. Reduced motion
disables animation, transitions and smooth scrolling. Forced colors hide
the sheen. Verify keyboard access and FAQ expansion at 320, 390, 901,
1366 and wide desktop widths. Include 768 and 900px when testing the compact layout.
