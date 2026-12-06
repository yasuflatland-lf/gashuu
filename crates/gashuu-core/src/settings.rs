//! Persistent user settings domain model and JSON representation.

use crate::archive_loader::ArchivePolicy;
use crate::cache::{DEFAULT_CAPACITY, DEFAULT_PREFETCH_RADIUS};
use crate::cache_config::CacheConfig;
use crate::error::CoreError;
use crate::locale::Language;
use crate::persist;
use crate::view_modes::KeyBindings;
use crate::view_override::ResolvedView;
use crate::window_geometry::WindowGeometry;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::PathBuf;

/// On-disk schema version. Bump for incompatible changes and add a migration step.
pub const SETTINGS_VERSION: u32 = 1;
/// Maximum number of recently opened sources (files or folders) retained.
pub const MAX_RECENT_SOURCES: usize = 10;

/// Persistent user settings. Fields are `#[serde(default)]` so older/partial
/// documents load without error (forward/backward field-add resilience).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default = "default_version")]
    version: u32,
    #[serde(flatten)]
    view: ResolvedView,
    #[serde(default = "default_cache_capacity", rename = "cache_size")]
    cache_capacity: usize,
    #[serde(default = "default_prefetch_radius", rename = "preload_pages")]
    prefetch_radius: usize,
    #[serde(default)]
    key_bindings: KeyBindings,
    /// Record recently opened sources (files or folders). Off by default
    /// (privacy); `recent_sources` is only updated when this is true. The on-disk
    /// key stays `track_recent_files` for byte-compatibility (`serde(rename)`).
    #[serde(default, rename = "track_recent_files")]
    track_recent_sources: bool,
    /// Recently opened sources (files or folders), most-recent first. Capped at
    /// `MAX_RECENT_SOURCES`. The on-disk key stays `recent_files` for
    /// byte-compatibility (`serde(rename)`).
    #[serde(default, rename = "recent_files")]
    recent_sources: Vec<PathBuf>,
    /// UI display language. `#[serde(default)]` so settings.json files written
    /// before this field existed load as `Language::En` (English).
    #[serde(default)]
    language: Language,
    /// When `true` (the default), RAR/CBR archives are opened directly; set to
    /// `false` to reject them at open time. `#[serde(default = "default_allow_rar")]`
    /// ensures both fresh installs and settings files written before this field
    /// existed load as `true`, while a user's explicit `false` is preserved.
    #[serde(default = "default_allow_rar")]
    allow_rar_archives: bool,
    /// Last window geometry (size + position, physical pixels). `None` on a fresh
    /// install → the Slint `preferred-*` boot size applies. `skip_serializing_if`
    /// keeps a `None` out of the document, so the default snapshot is unchanged.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::window_geometry::deserialize_validated"
    )]
    window: Option<WindowGeometry>,
    /// When `true` (the default), check GitHub Releases for a newer version on
    /// startup (throttled to once per 24h). `default_true` so files written
    /// before this field existed adopt the enabled default.
    #[serde(default = "default_true")]
    auto_update_check: bool,
    /// A version the user chose to skip; that version is never re-notified.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    skipped_version: Option<String>,
    /// UNIX seconds of the last automatic update check (for the 24h throttle).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_update_check: Option<i64>,
    /// Browser storage guidance kinds dismissed by the user.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    web_guidance_dismissed: BTreeSet<String>,
}

fn default_version() -> u32 {
    SETTINGS_VERSION
}
fn default_cache_capacity() -> usize {
    DEFAULT_CAPACITY
}
fn default_prefetch_radius() -> usize {
    DEFAULT_PREFETCH_RADIUS
}
fn default_allow_rar() -> bool {
    true
}
fn default_true() -> bool {
    true
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: SETTINGS_VERSION,
            view: ResolvedView::default(),
            cache_capacity: DEFAULT_CAPACITY,
            prefetch_radius: DEFAULT_PREFETCH_RADIUS,
            key_bindings: KeyBindings::default(),
            track_recent_sources: false,
            recent_sources: Vec::new(),
            language: Language::default(),
            allow_rar_archives: true,
            window: None,
            auto_update_check: true,
            skipped_version: None,
            last_update_check: None,
            web_guidance_dismissed: BTreeSet::new(),
        }
    }
}

impl Settings {
    /// The global view-mode defaults a per-book `ViewOverride` inherits from.
    pub fn view_defaults(&self) -> ResolvedView {
        self.view
    }

    /// Replace all four global view defaults with a resolved view.
    pub fn set_view_defaults(&mut self, view: ResolvedView) {
        self.view = view;
    }

    /// Derive the archive-open policy from these settings.
    pub fn archive_policy(&self) -> ArchivePolicy {
        ArchivePolicy {
            allow_rar: self.allow_rar_archives,
        }
    }

    pub fn set_allow_rar_archives(&mut self, allow: bool) {
        self.allow_rar_archives = allow;
    }

    pub fn language(&self) -> Language {
        self.language
    }

    /// Returns true when the language changed.
    pub fn set_language(&mut self, language: Language) -> bool {
        std::mem::replace(&mut self.language, language) != language
    }

    pub fn track_recent_sources(&self) -> bool {
        self.track_recent_sources
    }

    pub fn set_track_recent_sources(&mut self, on: bool) {
        self.track_recent_sources = on;
    }

    pub fn recent_sources(&self) -> &[PathBuf] {
        &self.recent_sources
    }

    pub fn clear_recent_sources(&mut self) {
        self.recent_sources.clear();
    }

    pub fn window(&self) -> Option<WindowGeometry> {
        self.window
    }

    pub fn set_window(&mut self, window: Option<WindowGeometry>) {
        self.window = window;
    }

    pub fn auto_update_check(&self) -> bool {
        self.auto_update_check
    }

    pub fn set_auto_update_check(&mut self, on: bool) {
        self.auto_update_check = on;
    }

    pub fn last_update_check(&self) -> Option<i64> {
        self.last_update_check
    }

    pub fn record_update_check(&mut self, now_secs: i64) {
        self.last_update_check = Some(now_secs);
    }

    pub fn skipped_version(&self) -> Option<&str> {
        self.skipped_version.as_deref()
    }

    pub fn skip_version(&mut self, version: String) {
        self.skipped_version = Some(version);
    }

    pub fn web_guidance_dismissed(&self) -> &BTreeSet<String> {
        &self.web_guidance_dismissed
    }

    pub fn set_web_guidance_dismissed(&mut self, kinds: BTreeSet<String>) {
        self.web_guidance_dismissed = kinds;
    }

    /// Serialize to pretty JSON (also used by the snapshot test).
    pub fn to_json(&self) -> Result<String, CoreError> {
        persist::encode(self)
    }

    /// Parse JSON, migrating older schema versions to the current shape.
    pub fn from_json(json: &str) -> Result<Self, CoreError> {
        persist::decode(json)
    }

    /// Re-establish domain invariants on a freshly built or loaded `Settings`,
    /// so that a value constructed any way other than the normal write path
    /// (a hand-edited file, a future loader, an in-memory value) still obeys
    /// the same bounds. Mirrors `Library::normalize`. Idempotent.
    ///
    /// Persist the cache capacity and radius after applying the bounds defined
    /// by [`CacheConfig::new`].
    pub(crate) fn normalize(&mut self) {
        // The `version` field is a SCHEMA LABEL owned by the binary, not user data: a value
        // loaded from disk is never echoed back on save (F-C6 / CORE-S-16). Loads can only
        // reach here with a version <= SETTINGS_VERSION (a higher one is now a hard error),
        // and migration already stamps the older ones, so this is the belt-and-braces guard
        // for in-memory values built outside the load path. Idempotent.
        self.version = SETTINGS_VERSION;
        self.store_cache_config(self.cache_config());
        // push_recent caps recent_sources on write, but a hand-edited file could exceed
        // MAX_RECENT_SOURCES and persist forever (exit-save writes in-memory state); cap here.
        self.recent_sources.truncate(MAX_RECENT_SOURCES);
    }

    /// Record `path` as most-recently-opened when tracking is enabled. Dedups
    /// (moves an existing entry to the front), caps at `MAX_RECENT_SOURCES`. No-op
    /// when `track_recent_sources` is false.
    pub fn push_recent(&mut self, path: PathBuf) {
        if !self.track_recent_sources {
            return;
        }
        self.recent_sources.retain(|p| p != &path);
        self.recent_sources.insert(0, path);
        self.recent_sources.truncate(MAX_RECENT_SOURCES);
    }

    /// The canonical conversion from persisted cache settings to a validated
    /// configuration. [`CacheConfig::new`] defines the bounds and capacity floor.
    pub fn cache_config(&self) -> CacheConfig {
        CacheConfig::new(self.cache_capacity, self.prefetch_radius)
    }

    /// Validate the requested capacity with the stored radius and persist both values.
    pub fn set_cache_capacity(&mut self, capacity: usize) -> CacheConfig {
        self.store_cache_config(CacheConfig::new(capacity, self.prefetch_radius))
    }

    /// Validate the requested radius and persist both values, raising the stored
    /// capacity when needed to fit the prefetch window.
    pub fn set_prefetch_radius(&mut self, radius: usize) -> CacheConfig {
        self.store_cache_config(CacheConfig::new(self.cache_capacity, radius))
    }

    fn store_cache_config(&mut self, cfg: CacheConfig) -> CacheConfig {
        self.cache_capacity = cfg.capacity();
        self.prefetch_radius = cfg.radius();
        cfg
    }
}

/// Version 0 predates `preload_pages`.
pub(crate) fn migrate_v0_to_v1(value: &mut serde_json::Value) {
    if value.get("preload_pages").is_none() {
        value["preload_pages"] = serde_json::json!(DEFAULT_PREFETCH_RADIUS);
    }
}

#[cfg(test)]
#[path = "settings/tests.rs"]
mod tests;
