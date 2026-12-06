//! Per-book view preference overrides and their resolution against global settings.
//!
//! `ViewOverride` is the PERSISTED, partial form: each field is `Some(v)` when the
//! user has set that preference for one book, or `None` to inherit the global
//! `Settings` default. `None` here means "inherit the global default" — an active
//! choice, NOT "unknown" (contrast `ReadingProgress::total`). `Settings` persists
//! the four global defaults as a `ResolvedView`. Applying `ViewOverride::resolve`
//! to those defaults produces a transient per-book `ResolvedView`. The merge rule and its
//! inverse live together in exactly one place (`resolve` and `differences_from`) so
//! the per-field fallback and minimal write-back are each unit-tested once.
//!
//! Headless: no `slint`, no `tracing`.

use crate::view_modes::{CoverMode, FitMode, ReadingDirection, SpreadMode};
use serde::{Deserialize, Serialize};

/// Per-book overrides for the four view preferences. Each `None` field inherits
/// the global `Settings` default. Stored as one nested field on `Book`; an
/// all-`None` override serializes to nothing (see the `skip_serializing_if` on
/// each field and on `Book::overrides`), keeping `library.json` byte-compatible
/// with files written before this feature existed. Immutable `Copy` value object.
///
/// The leave-point write-back records only fields that differ from the global
/// settings, so matching fields remain `None` and continue to inherit later global
/// changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ViewOverride {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reading_direction: Option<ReadingDirection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spread_mode: Option<SpreadMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_mode: Option<CoverMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fit_mode: Option<FitMode>,
}

impl ViewOverride {
    /// An all-`None` override (inherit every preference from global). Same as
    /// `Default`, named for intent at call sites that clear a book's overrides.
    pub fn none() -> Self {
        Self::default()
    }

    /// True when every field is `None` (the book inherits all global defaults).
    /// Used as the `skip_serializing_if` predicate on `Book::overrides`.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Merge this override with the global `ResolvedView`: a `Some` field wins, a `None` field
    /// falls back to the matching global value. The SINGLE definition of the
    /// per-field fallback rule.
    pub fn resolve(&self, global: ResolvedView) -> ResolvedView {
        ResolvedView {
            reading_direction: self.reading_direction.unwrap_or(global.reading_direction),
            spread_mode: self.spread_mode.unwrap_or(global.spread_mode),
            cover_mode: self.cover_mode.unwrap_or(global.cover_mode),
            fit_mode: self.fit_mode.unwrap_or(global.fit_mode),
        }
    }

    /// The minimal override that resolves back to `view` against the global `ResolvedView`:
    /// a field equal to its global counterpart is left `None` (inherit).
    /// Invariant: `differences_from(view, global).resolve(global) == view`.
    pub fn differences_from(view: ResolvedView, global: ResolvedView) -> ViewOverride {
        ViewOverride {
            reading_direction: (view.reading_direction != global.reading_direction)
                .then_some(view.reading_direction),
            spread_mode: (view.spread_mode != global.spread_mode).then_some(view.spread_mode),
            cover_mode: (view.cover_mode != global.cover_mode).then_some(view.cover_mode),
            fit_mode: (view.fit_mode != global.fit_mode).then_some(view.fit_mode),
        }
    }
}

/// Fully resolved view preferences for one open book: every field concrete (no
/// `Option`). Derived via `ViewOverride::resolve`. Also stores the global view
/// defaults in `Settings`, where serde flattens it into the top-level keys.
/// The UI installs all four modes via `RuntimeView::apply`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ResolvedView {
    pub reading_direction: ReadingDirection,
    pub spread_mode: SpreadMode,
    pub cover_mode: CoverMode,
    pub fit_mode: FitMode,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_views() -> Vec<ResolvedView> {
        let mut views = Vec::new();
        for reading_direction in [ReadingDirection::Ltr, ReadingDirection::Rtl] {
            for spread_mode in [SpreadMode::Single, SpreadMode::Double, SpreadMode::Auto] {
                for cover_mode in [CoverMode::Standalone, CoverMode::Paired] {
                    for fit_mode in [FitMode::Whole, FitMode::Width, FitMode::Actual] {
                        views.push(ResolvedView {
                            reading_direction,
                            spread_mode,
                            cover_mode,
                            fit_mode,
                        });
                    }
                }
            }
        }
        views
    }

    fn masked_overrides(view: ResolvedView) -> impl Iterator<Item = ViewOverride> {
        (0..16).map(move |mask| ViewOverride {
            reading_direction: (mask & 1 != 0).then_some(view.reading_direction),
            spread_mode: (mask & 2 != 0).then_some(view.spread_mode),
            cover_mode: (mask & 4 != 0).then_some(view.cover_mode),
            fit_mode: (mask & 8 != 0).then_some(view.fit_mode),
        })
    }

    #[track_caller]
    fn assert_minimal_field<T: Copy + Eq + std::fmt::Debug>(
        diff: Option<T>,
        original: Option<T>,
        resolved: T,
        global: T,
    ) {
        if let Some(value) = diff {
            assert_eq!(Some(value), original);
        }
        if resolved == global {
            assert_eq!(diff, None);
        }
    }

    #[test]
    fn differences_round_trip_and_store_only_what_the_reader_overrode() {
        let views = all_views();
        for overrides in views.iter().copied().flat_map(masked_overrides) {
            let json = serde_json::to_string(&overrides).unwrap();
            assert_eq!(
                serde_json::from_str::<ViewOverride>(&json).unwrap(),
                overrides
            );
            assert_eq!(json == "{}", overrides.is_empty());

            for &global in &views {
                let view = overrides.resolve(global);
                let diff = ViewOverride::differences_from(view, global);
                let resolved = diff.resolve(global);
                assert_eq!(resolved, view);
                assert_minimal_field(
                    diff.reading_direction,
                    overrides.reading_direction,
                    view.reading_direction,
                    global.reading_direction,
                );
                assert_minimal_field(
                    diff.spread_mode,
                    overrides.spread_mode,
                    view.spread_mode,
                    global.spread_mode,
                );
                assert_minimal_field(
                    diff.cover_mode,
                    overrides.cover_mode,
                    view.cover_mode,
                    global.cover_mode,
                );
                assert_minimal_field(
                    diff.fit_mode,
                    overrides.fit_mode,
                    view.fit_mode,
                    global.fit_mode,
                );
                assert_eq!(ViewOverride::differences_from(resolved, global), diff);
            }
        }
    }

    #[track_caller]
    fn assert_resolved_field<T: Copy + Eq + std::fmt::Debug>(
        preference: Option<T>,
        resolved: [T; 2],
        globals: [T; 2],
    ) {
        match preference {
            Some(value) => assert_eq!(resolved, [value; 2]),
            None => assert_eq!(resolved, globals),
        }
    }

    #[test]
    fn resolve_takes_set_fields_from_the_override_and_the_rest_from_the_global() {
        let views = all_views();
        for overrides in views.iter().copied().flat_map(masked_overrides) {
            assert_eq!(
                overrides.is_empty(),
                overrides.reading_direction.is_none()
                    && overrides.spread_mode.is_none()
                    && overrides.cover_mode.is_none()
                    && overrides.fit_mode.is_none()
            );
            for &first in &views {
                for &second in views.iter().filter(|other| {
                    other.reading_direction != first.reading_direction
                        && other.spread_mode != first.spread_mode
                        && other.cover_mode != first.cover_mode
                        && other.fit_mode != first.fit_mode
                }) {
                    let globals = [first, second];
                    let resolved = globals.map(|global| overrides.resolve(global));
                    assert_resolved_field(
                        overrides.reading_direction,
                        resolved.map(|v| v.reading_direction),
                        globals.map(|v| v.reading_direction),
                    );
                    assert_resolved_field(
                        overrides.spread_mode,
                        resolved.map(|v| v.spread_mode),
                        globals.map(|v| v.spread_mode),
                    );
                    assert_resolved_field(
                        overrides.cover_mode,
                        resolved.map(|v| v.cover_mode),
                        globals.map(|v| v.cover_mode),
                    );
                    assert_resolved_field(
                        overrides.fit_mode,
                        resolved.map(|v| v.fit_mode),
                        globals.map(|v| v.fit_mode),
                    );
                }
            }
        }
    }

    #[test]
    fn empty_override_serializes_to_empty_object() {
        // All-None must emit no keys (so the Book-level skip keeps the JSON shape).
        let json = serde_json::to_string(&ViewOverride::none()).unwrap();
        assert_eq!(json, "{}");
    }

    #[test]
    fn partial_override_round_trips_only_set_fields() {
        let ov = ViewOverride {
            reading_direction: Some(ReadingDirection::Rtl),
            ..ViewOverride::none()
        };
        let json = serde_json::to_string(&ov).unwrap();
        assert_eq!(json, r#"{"reading_direction":"rtl"}"#);
        let back: ViewOverride = serde_json::from_str(&json).unwrap();
        assert_eq!(back, ov);
    }

    #[test]
    fn deserializing_absent_fields_yields_none() {
        let ov: ViewOverride = serde_json::from_str("{}").unwrap();
        assert!(ov.is_empty());
    }
}
