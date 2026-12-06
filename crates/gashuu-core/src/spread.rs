//! Pure page-pairing for two-page spread display. Slint/tracing-free and
//! reading-direction-agnostic: this module decides WHICH pages form a spread
//! (in reading order), never how they are placed left/right. Placement (RTL/LTR)
//! and input (which arrow advances) live in the presentation layer.
//!
//! Pairing receives an already-resolved `SpreadLayout` (never `Auto`).
//! `SpreadNavigation` owns `SpreadMode::Auto` resolution from the viewport
//! aspect ratio and supplies that resolved layout to the pairing functions.
//!
//! `scrub_fraction_to_page` uses `ReadingDirection` to map a knob position to a
//! raw page index. Pairing and `SpreadNavigation` are independent of direction.

use crate::view_modes::{CoverMode, ReadingDirection, SpreadLayout, SpreadMode};
use crate::PageCount;

/// One displayed unit: 1–2 page indices in reading order (`leading` first).
///
/// Invariant: `trailing == Some(leading + 1)` when present. Only this module
/// constructs a `Spread`, so the invariant holds everywhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spread {
    leading: usize,
    trailing: Option<usize>,
}

impl Spread {
    pub fn leading(self) -> usize {
        self.leading
    }

    pub fn trailing(self) -> Option<usize> {
        self.trailing
    }

    /// Whether the spread shows two pages.
    pub fn is_double(self) -> bool {
        self.trailing.is_some()
    }

    /// Whether `page` is one of the pages this spread shows.
    pub fn contains(self, page: usize) -> bool {
        page == self.leading || Some(page) == self.trailing
    }
}

/// Clamp a page/leading index into `[0, total - 1]` (the shared defensive guard
/// every entry point applies; callers guarantee `total > 0`). Returns 0 when
/// `total == 0`.
fn clamp_index(total: usize, index: usize) -> usize {
    index.min(total.saturating_sub(1))
}

/// Leading index of the first Standalone pair: page 1 ({1,2}), or 0 (the cover)
/// when there is no second page to pair with.
fn first_pair_start(total: usize) -> usize {
    if total > 1 {
        1
    } else {
        0
    }
}

/// Largest even page index `< total` (start of the final even-aligned pair).
/// Used by Double/Paired. Returns 0 when `total <= 1` (callers guard `total == 0`).
fn last_even(total: usize) -> usize {
    // (total - 1) rounded down to an even number; `& !1` clears the low bit.
    total.saturating_sub(1) & !1
}

/// Largest valid leading index for Double/Standalone: 0 or the largest odd
/// index `<= total - 1`. Returns 0 when `total <= 1`.
fn last_start_standalone(total: usize) -> usize {
    if total <= 1 {
        0
    } else if (total - 1) % 2 == 1 {
        // total - 1 is already odd: it is its own spread start.
        total - 1
    } else {
        // total - 1 is even (> 0): the largest odd index is one below it.
        total - 2
    }
}

/// The spread (1–2 reading-order page indices) whose leading page is `leading`.
///
/// `leading` is clamped into `[0, total - 1]` defensively; callers guarantee
/// `total > 0`. The returned `trailing` is present only when a partner page
/// actually exists within `total`.
pub(crate) fn spread_at(
    total: usize,
    layout: SpreadLayout,
    cover: CoverMode,
    leading: usize,
) -> Spread {
    let lead = clamp_index(total, leading);

    match layout {
        SpreadLayout::Single => Spread {
            leading: lead,
            trailing: None,
        },
        SpreadLayout::Double => match cover {
            // Pairs start even: {0,1}{2,3}… The cover is paired with page 1.
            CoverMode::Paired => Spread {
                leading: lead,
                trailing: pair_trailing(total, lead),
            },
            // Cover stands alone, then {1,2}{3,4}…
            CoverMode::Standalone => {
                if lead == 0 {
                    Spread {
                        leading: 0,
                        trailing: None,
                    }
                } else {
                    Spread {
                        leading: lead,
                        trailing: pair_trailing(total, lead),
                    }
                }
            }
        },
    }
}

/// `Some(leading + 1)` when that partner page exists within `total`, else `None`.
fn pair_trailing(total: usize, leading: usize) -> Option<usize> {
    let trailing = leading.saturating_add(1);
    if trailing < total {
        Some(trailing)
    } else {
        None
    }
}

/// Leading index of the next spread in reading order, clamped at the final
/// spread so repeated "next" at the end is a no-op.
pub(crate) fn next_leading(
    total: usize,
    layout: SpreadLayout,
    cover: CoverMode,
    leading: usize,
) -> usize {
    let lead = clamp_index(total, leading);

    match layout {
        SpreadLayout::Single => lead.saturating_add(1).min(total.saturating_sub(1)),
        SpreadLayout::Double => match cover {
            CoverMode::Paired => {
                // Even (>0) pair starts are the valid convention; be defensive
                // against an odd (invalid) leading — normalize onto the even
                // start first, then advance (symmetric with Standalone below).
                let start = normalize_leading(total, layout, cover, lead);
                start.saturating_add(2).min(last_even(total))
            }
            CoverMode::Standalone => {
                let last = last_start_standalone(total);
                if lead == 0 {
                    // Cover → first pair (or stay put when there is no second page).
                    first_pair_start(total)
                } else if lead % 2 == 1 {
                    // Odd leading is a valid pair start: advance by two, clamp.
                    lead.saturating_add(2).min(last)
                } else {
                    // Even (>0) leading shouldn't occur for a valid spread; be
                    // defensive — normalize onto a valid start, then advance.
                    let norm = normalize_leading(total, layout, cover, lead);
                    if norm == 0 {
                        first_pair_start(total)
                    } else {
                        norm.saturating_add(2).min(last)
                    }
                }
            }
        },
    }
}

/// Leading index of the previous spread in reading order, clamped at 0 so
/// repeated "prev" at the start is a no-op.
pub(crate) fn prev_leading(
    total: usize,
    layout: SpreadLayout,
    cover: CoverMode,
    leading: usize,
) -> usize {
    let lead = clamp_index(total, leading);

    match layout {
        SpreadLayout::Single => lead.saturating_sub(1),
        SpreadLayout::Double => match cover {
            CoverMode::Paired => {
                // Defend against an odd (invalid) leading: normalize onto the
                // even start first, then step back (symmetric with Standalone).
                let start = normalize_leading(total, layout, cover, lead);
                start.saturating_sub(2)
            }
            CoverMode::Standalone => {
                if lead <= 1 {
                    // From the first pair (1) or the cover (0), back to the cover.
                    0
                } else if lead % 2 == 1 {
                    // Odd > 1: previous pair start is two below.
                    lead - 2
                } else {
                    // Even (>0) shouldn't occur; normalize, then step back.
                    let norm = normalize_leading(total, layout, cover, lead);
                    if norm <= 1 {
                        0
                    } else {
                        norm - 2
                    }
                }
            }
        },
    }
}

/// Leading index of the spread that CONTAINS `page`. `page` is clamped into
/// `[0, total - 1]`. Callers guarantee `total > 0`.
pub(crate) fn normalize_leading(
    total: usize,
    layout: SpreadLayout,
    cover: CoverMode,
    page: usize,
) -> usize {
    let idx = clamp_index(total, page);

    match layout {
        SpreadLayout::Single => idx,
        SpreadLayout::Double => match cover {
            // Round down to the even pair start, clamp to the final even start.
            CoverMode::Paired => (idx & !1).min(last_even(total)),
            CoverMode::Standalone => {
                let last = last_start_standalone(total);
                let start = if idx == 0 {
                    0
                } else if idx % 2 == 1 {
                    // Odd index is itself a pair start.
                    idx
                } else {
                    // Even (>0): the pair start is the odd index just below it.
                    idx - 1
                };
                start.min(last)
            }
        },
    }
}

/// Bundles the three values that always travel together when querying spreads —
/// total page count, resolved layout, and cover mode — and owns the pairing
/// queries so call sites read as intent rather than positional-arg plumbing.
///
/// `SpreadNavigation` resolves the layout before constructing this context.
/// The free functions implement the pairing rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SpreadContext {
    total: usize,
    layout: SpreadLayout,
    cover: CoverMode,
}

impl SpreadContext {
    pub(crate) fn new(total: usize, layout: SpreadLayout, cover: CoverMode) -> Self {
        Self {
            total,
            layout,
            cover,
        }
    }

    pub(crate) fn spread_at(&self, leading: usize) -> Spread {
        spread_at(self.total, self.layout, self.cover, leading)
    }

    pub(crate) fn normalize(&self, index: usize) -> usize {
        normalize_leading(self.total, self.layout, self.cover, index)
    }

    pub(crate) fn next(&self, index: usize) -> usize {
        next_leading(self.total, self.layout, self.cover, index)
    }

    pub(crate) fn prev(&self, index: usize) -> usize {
        prev_leading(self.total, self.layout, self.cover, index)
    }
}

/// The reader's anchor page and the inputs that determine page pairing.
///
/// The visible spread always contains the anchor when the book has pages.
/// Changing the layout or cover mode preserves the anchor.
#[derive(Debug, Clone)]
pub struct SpreadNavigation {
    total: Option<PageCount>,
    spread_mode: SpreadMode,
    cover_mode: CoverMode,
    viewport_aspect: f32,
    /// The leading page in reading order of the spread selected by navigation.
    anchor: usize,
}

impl SpreadNavigation {
    /// Construct empty navigation with the requested display modes.
    pub fn new(spread_mode: SpreadMode, cover_mode: CoverMode) -> Self {
        Self {
            total: None,
            spread_mode,
            cover_mode,
            viewport_aspect: 1.0,
            anchor: 0,
        }
    }

    /// Install a book of `total` pages (or none) and reset to the first page.
    pub fn set_page_count(&mut self, total: Option<PageCount>) {
        self.total = total;
        self.anchor = 0;
    }

    pub fn total(&self) -> usize {
        self.total.map_or(0, PageCount::get)
    }

    pub fn page_count(&self) -> Option<PageCount> {
        self.total
    }

    /// Leading page of the spread containing the anchor, or 0 for an empty book.
    pub fn index(&self) -> usize {
        self.context()
            .map_or(0, |context| context.normalize(self.anchor))
    }

    /// The pairing context, or `None` when there are no pages.
    pub(crate) fn context(&self) -> Option<SpreadContext> {
        self.total.map(|count| self.context_for(count))
    }

    fn context_for(&self, total: PageCount) -> SpreadContext {
        SpreadContext::new(
            total.get(),
            self.spread_mode.resolve(self.viewport_aspect),
            self.cover_mode,
        )
    }

    /// Return the current spread, or `None` when there are no pages.
    pub fn spread(&self) -> Option<Spread> {
        self.context()
            .map(|context| context.spread_at(self.index()))
    }

    /// Anchor to the leading page of the spread containing `page`.
    ///
    /// Returns whether the visible spread changed.
    pub fn jump_to(&mut self, page: usize) -> bool {
        let Some(context) = self.context() else {
            return false;
        };
        let target = context.normalize(page);
        let moved = target != self.index();
        self.anchor = target;
        moved
    }

    /// Advance one spread, returning whether the index moved.
    #[allow(clippy::should_implement_trait)] // Domain navigation, not iterator consumption.
    pub fn next(&mut self) -> bool {
        self.step_by(SpreadContext::next)
    }

    /// Retreat one spread, returning whether the index moved.
    pub fn prev(&mut self) -> bool {
        self.step_by(SpreadContext::prev)
    }

    /// Move the anchor to the target leading page when the spread changes.
    fn step_by(&mut self, step: fn(&SpreadContext, usize) -> usize) -> bool {
        let Some(context) = self.context() else {
            return false;
        };
        let current = context.normalize(self.anchor);
        let target = step(&context, current);
        if target == current {
            return false;
        }
        self.anchor = target;
        true
    }

    /// Set the spread mode, returning whether it changed.
    pub fn set_spread_mode(&mut self, mode: SpreadMode) -> bool {
        self.set_modes(mode, self.cover_mode)
    }

    /// Set the cover mode, returning whether it changed.
    pub fn set_cover_mode(&mut self, mode: CoverMode) -> bool {
        self.set_modes(self.spread_mode, mode)
    }

    /// Set both modes while preserving the anchor. Returns whether either changed.
    pub fn set_modes(&mut self, spread: SpreadMode, cover: CoverMode) -> bool {
        let changed = self.spread_mode != spread || self.cover_mode != cover;
        self.spread_mode = spread;
        self.cover_mode = cover;
        changed
    }

    /// Update the viewport aspect ratio used to resolve `SpreadMode::Auto`.
    ///
    /// Returns `true` only when the effective layout changes. A non-finite or
    /// non-positive ratio is stored as `1.0`.
    pub fn set_viewport_size(&mut self, width: f32, height: f32) -> bool {
        let before = self.spread_mode.resolve(self.viewport_aspect);
        let aspect = width / height;
        self.viewport_aspect = if aspect.is_finite() && aspect > 0.0 {
            aspect
        } else {
            1.0
        };
        let after = self.spread_mode.resolve(self.viewport_aspect);
        before != after
    }

    /// Return the spread a jump to `page` would select without moving.
    pub fn preview_spread(&self, page: usize) -> Option<Spread> {
        self.context()
            .map(|context| context.spread_at(context.normalize(page)))
    }

    /// Return whether a jump to `page` would select a two-page spread.
    pub fn preview_is_double(&self, page: usize) -> bool {
        self.preview_spread(page).is_some_and(Spread::is_double)
    }

    /// Return the page index that should be persisted as the resume position.
    ///
    /// When the current spread contains the final page, persist that final page
    /// so a finished book reaches 100%; otherwise persist the spread leading.
    pub fn resume_index_to_persist(&self) -> usize {
        let Some(count) = self.total else {
            return 0;
        };
        let context = self.context_for(count);
        let index = context.normalize(self.anchor);
        let final_index = count.last_index();
        let spread = context.spread_at(index);
        if spread.contains(final_index) {
            final_index
        } else {
            index
        }
    }

    pub fn spread_mode(&self) -> SpreadMode {
        self.spread_mode
    }

    pub fn cover_mode(&self) -> CoverMode {
        self.cover_mode
    }
}

/// Map a scrub fraction (knob position along the track, 0.0 = screen-left edge,
/// 1.0 = screen-right edge) to a 0-based RAW page index. Pure and total: clamps
/// the fraction to `[0, 1]` (a non-finite input clamps to 0), guards
/// `page_count == 0` (returns 0), and rounds to the nearest page using the last
/// index (`page_count - 1`) as the span. The RTL result is the last index minus
/// the rounded LTR index, so ties go to the screen-right page in both directions.
///
/// With `ReadingDirection::Rtl`, the screen-left edge maps to the last page
/// and the screen-right edge to the first. With `ReadingDirection::Ltr`, the
/// screen-left edge maps to the first page. The caller passes the raw index
/// to `SpreadNavigation` to select the spread containing that page.
// Single source of rounding (#71 Part D): the Slint scrubber passes the RAW clamped
// fraction via preview/commit; `handlers/viewer.rs` resolves the page through this helper.
pub fn scrub_fraction_to_page(
    fraction: f32,
    page_count: usize,
    direction: ReadingDirection,
) -> usize {
    if page_count == 0 {
        return 0;
    }
    // Clamp; a non-finite fraction (NaN/inf) collapses to 0 first.
    let f = if fraction.is_finite() {
        fraction.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let last = page_count - 1;
    let ltr = ((f * last as f32 + 0.5) as usize).min(last);
    match direction {
        ReadingDirection::Ltr => ltr,
        ReadingDirection::Rtl => last - ltr,
    }
}

#[cfg(test)]
#[path = "spread/tests.rs"]
mod tests;
