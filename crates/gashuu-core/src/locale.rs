//! UI display language.

use serde::{Deserialize, Serialize};

/// UI display language. Global-only (never per-book overridden, so it is NOT
/// part of `ViewOverride`). The snake_case serde tags double as IETF language
/// tags ("en" / "ja"), so the persisted value maps 1:1 onto the locale names
/// the presentation layer's Fluent localizer (`langid_for`) consumes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    #[default]
    En,
    Ja,
}
