# ADR-0017: Share the Silver logo across gashuu surfaces

- Status: Accepted
- Decided: 2027-01-01

## Context

The viewer puts the artwork first. The old red tiles and play triangle
suggest video playback. The app and landing page also keep separate drawings
with different padding, so a change to one can leave the other behind.

## Decision

Use **Silver** with the lowercase name **gashuu**. Three curved sheets fan
out like an opening art book (画集). The gap between the large sheets suggests
the binding. The small blue sheet echoes the reader's selection color.
Keeping the larger sheets neutral lets a nearby cover draw the eye.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../../assets/brand/gashuu-silver-dark.svg">
  <img src="../../assets/brand/gashuu-silver-light.svg" width="160" height="160" alt="Two silver pages opening above a small blue page">
</picture>

The two transparent SVGs for [dark backgrounds](../../assets/brand/gashuu-silver-dark.svg)
and [light backgrounds](../../assets/brand/gashuu-silver-light.svg) preserve the
exact paths, viewBox and gradient stops. Choose by the background behind the
mark. Keep the artwork independent of Rust, Slint and React.

### Construction

Use the Fibonacci number 34 as the base unit and φ = (1 + √5) / 2.
The measurements below are rounded. Use the SVG coordinates for export.

- The main golden rectangle starts at (0, 12.987) and measures
  89.013 × 55.013. A second one starts at (34, 0) and measures
  55.013 × 34. The blue sheet fits a smaller 30.469 × 18.831 golden rectangle.
- Six circular arcs use three radii, 34, 34φ and 34φ². A short arc of
  radius 34 joins the right inner edge to the upper sweep.
- Center the opening on the main rectangle at (44.507, 40.493).
  Its horizontal width is 34/φ³ ≈ 8.026. The two straight inner edges
  stay parallel down to the baseline.
- At y = 68 the three tips lie at x = 34, 42.026 and 55.013.
  The gaps measure 34/φ³ and 34/φ², or 8.026 and 12.987, in the ratio 1 to φ.
  The midpoint of the **outer tips** shares the opening's vertical axis.
  The middle tip sits to its left.

### Color

Use a subtle linear gradient on each sheet. For a flat rendering, use
each gradient's middle stop as the solid fill.

| Sheet | Middle stop | On dark | On light |
| --- | --- | --- | --- |
| Left | 55% | `#ACBDD4` | `#6D829B` |
| Right | 49% | `#DBE6F5` | `#32445C` |
| Small | 55% | `#5B8CFF` | `#3E74E9` |

## Alternatives

A literal book or a letter “g” makes the reference more explicit but
loses the sense of turning a page. The monochrome Mist treatment loses
the blue cue. Azure spreads blue across all three sheets and competes
with the artwork. Forcing the inner edge and blue sheet width to 34
changes the silhouette and gives the small sheet too much weight.

## Consequences

Keep the paths identical across backgrounds and scale them uniformly.
Platform padding belongs outside the mark. Verify that the gaps and
the small sheet remain visible at 16, 32 and 48 px on the target surfaces.
The app, packaging, website and README can adopt these assets independently.
Their release formats and the viewer's theme stay separate from this decision.
