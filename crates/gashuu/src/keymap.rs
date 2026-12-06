//! Maps UI key tokens to UI commands. The `.slint` FocusScope decodes the
//! physical key against Slint's `Key.*` constants and forwards a stable token
//! string; this keeps the mapping pure and testable.
//!
//! ## Direction-aware arrows
//! Arrow keys depend on the active `ReadingDirection`:
//! - **LTR** (left-to-right): RightArrow → Next, LeftArrow → Prev.
//! - **RTL** (right-to-left): LeftArrow → Next, RightArrow → Prev.
//!
//! ## Reading-order keys
//! Space and Backspace are fixed in reading order regardless of direction:
//! Space → Next, Backspace → Prev.
//!
//! ## Mode-toggle keys
//! `d` emits `ToggleSpread` (the configured spread mode then cycles single →
//! double → auto in `ViewerState::toggle_spread`), `r` toggles reading direction
//! (Ltr <-> Rtl), `c` toggles cover page.
//!
//! ## Chrome reveal (PR-S)
//! Page turns deliberately do NOT reveal the auto-hiding chrome (the menu and
//! scrubber stay hidden while turning pages); chrome reveal is a UI side effect
//! handled in `handlers/viewer.rs` only for pointer movement and scrubber drags —
//! NOT here, and NOT on page-turn keys. `map_key` stays a pure token ->
//! `KeyCommand` function with no UI awareness, so do not add a reveal command or
//! side effect to this module.
//!
//! ## Screen-navigation keys
//! `Up` and `Escape` both emit `GoToLibrary` (direction-independent like the
//! zoom/fit keys); they return the app to the Library screen and are only acted
//! on in the Viewer.

use gashuu_core::ReadingDirection;

/// A page-turn direction in reading order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavAction {
    /// Advance to the next page (forward in reading order).
    Next,
    /// Return to the previous page (backward in reading order).
    Prev,
}

/// A decoded UI command: a page turn (in reading order), a mode toggle, or a
/// zoom/fit action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyCommand {
    Turn(NavAction),
    ToggleSpread,
    ToggleReadingDirection,
    ToggleCover,
    ToggleThumbnails,
    ZoomIn,
    ZoomOut,
    /// Reset zoom to 1.0 and center the pan position.
    ResetView,
    /// Set fit mode to Actual (1:1 pixel mapping).
    FitActual,
    /// Cycle fit mode: Whole -> Width -> Actual -> Whole.
    CycleFit,
    /// Return to the Library screen. Only meaningful in the Viewer screen
    /// (the screen gate lives in `handlers/viewer.rs`); direction-independent like the
    /// zoom/fit keys (Up and Escape have no reading-order meaning).
    GoToLibrary,
}

/// Map a UI key token to a command. Arrow keys depend on `reading_direction`
/// (RTL: Left advances/forward, Right goes back; LTR: the reverse). Space/Backspace
/// are reading-order (Next/Prev) regardless of direction. d/r/c toggle modes.
pub fn map_key(token: &str, dir: ReadingDirection) -> Option<KeyCommand> {
    match token {
        "right" => match dir {
            ReadingDirection::Ltr => Some(KeyCommand::Turn(NavAction::Next)),
            ReadingDirection::Rtl => Some(KeyCommand::Turn(NavAction::Prev)),
        },
        "left" => match dir {
            ReadingDirection::Ltr => Some(KeyCommand::Turn(NavAction::Prev)),
            ReadingDirection::Rtl => Some(KeyCommand::Turn(NavAction::Next)),
        },
        "space" => Some(KeyCommand::Turn(NavAction::Next)),
        "backspace" => Some(KeyCommand::Turn(NavAction::Prev)),
        "d" => Some(KeyCommand::ToggleSpread),
        "r" => Some(KeyCommand::ToggleReadingDirection),
        "c" => Some(KeyCommand::ToggleCover),
        "t" => Some(KeyCommand::ToggleThumbnails),
        "+" | "=" => Some(KeyCommand::ZoomIn),
        "-" => Some(KeyCommand::ZoomOut),
        "0" => Some(KeyCommand::ResetView),
        "1" => Some(KeyCommand::FitActual),
        "f" => Some(KeyCommand::CycleFit),
        "up" | "escape" => Some(KeyCommand::GoToLibrary),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gashuu_core::ReadingDirection;

    use KeyCommand::*;
    use NavAction::{Next, Prev};

    const BINDINGS: &[(&str, Option<KeyCommand>, Option<KeyCommand>)] = &[
        ("right", Some(Turn(Next)), Some(Turn(Prev))),
        ("left", Some(Turn(Prev)), Some(Turn(Next))),
        ("space", Some(Turn(Next)), Some(Turn(Next))),
        ("backspace", Some(Turn(Prev)), Some(Turn(Prev))),
        ("d", Some(ToggleSpread), Some(ToggleSpread)),
        (
            "r",
            Some(ToggleReadingDirection),
            Some(ToggleReadingDirection),
        ),
        ("c", Some(ToggleCover), Some(ToggleCover)),
        ("t", Some(ToggleThumbnails), Some(ToggleThumbnails)),
        ("+", Some(ZoomIn), Some(ZoomIn)),
        ("=", Some(ZoomIn), Some(ZoomIn)),
        ("-", Some(ZoomOut), Some(ZoomOut)),
        ("0", Some(ResetView), Some(ResetView)),
        ("1", Some(FitActual), Some(FitActual)),
        ("f", Some(CycleFit), Some(CycleFit)),
        ("up", Some(GoToLibrary), Some(GoToLibrary)),
        ("escape", Some(GoToLibrary), Some(GoToLibrary)),
        ("enter", None, None),
        ("", None, None),
    ];

    #[test]
    fn every_key_token_maps_to_its_command_in_both_directions() {
        for &(token, ltr, rtl) in BINDINGS {
            assert_eq!(map_key(token, ReadingDirection::Ltr), ltr, "{token:?} LTR");
            assert_eq!(map_key(token, ReadingDirection::Rtl), rtl, "{token:?} RTL");
        }
    }

    mod props {
        use super::*;
        use proptest::prelude::*;

        fn vocabulary() -> impl Iterator<Item = &'static str> {
            BINDINGS
                .iter()
                .filter(|(_, ltr, _)| ltr.is_some())
                .map(|row| row.0)
        }

        proptest! {
            /// Unbound tokens have no effect in either reading direction.
            #[test]
            fn prop_tokens_outside_the_vocabulary_map_to_none(token in ".{0,12}") {
                prop_assume!(!vocabulary().any(|bound| bound == token));
                prop_assert_eq!(map_key(&token, ReadingDirection::Ltr), None);
                prop_assert_eq!(map_key(&token, ReadingDirection::Rtl), None);
            }

            /// Reversing reading direction reverses arrow turns and preserves all other commands.
            #[test]
            fn prop_direction_mirrors_only_the_arrow_keys(token in proptest::sample::select(vocabulary().collect::<Vec<_>>())) {
                let ltr = map_key(token, ReadingDirection::Ltr);
                let expected = match (token, ltr) {
                    ("right" | "left", Some(Turn(Next))) => Some(Turn(Prev)),
                    ("right" | "left", Some(Turn(Prev))) => Some(Turn(Next)),
                    ("right" | "left", _) => return Err(TestCaseError::fail("arrows must turn pages")),
                    _ => ltr,
                };
                prop_assert_eq!(map_key(token, ReadingDirection::Rtl), expected);
            }
        }
    }
}
