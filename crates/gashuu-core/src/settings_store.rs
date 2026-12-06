//! Persistent settings storage.

use crate::settings::migrate_v0_to_v1;
use crate::{
    CoreError, DocumentStore, PersistedDocument, Settings, SETTINGS_KEY, SETTINGS_VERSION,
};
use serde_json::Value;
#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;

/// Repository for a settings document stored as a JSON blob.
pub type SettingsStore = DocumentStore<Settings>;

impl PersistedDocument for Settings {
    const KEY: &'static str = SETTINGS_KEY;
    const WHAT: &'static str = "settings";
    const VERSION: u32 = SETTINGS_VERSION;
    const MIGRATIONS: &'static [fn(&mut Value)] = &[migrate_v0_to_v1];

    fn absent() -> Self {
        Self::default()
    }

    fn json_error(error: serde_json::Error) -> CoreError {
        CoreError::Settings(error)
    }

    fn from_current(value: Value) -> Result<Self, serde_json::Error> {
        let mut settings: Self = serde_json::from_value(value)?;
        settings.normalize();
        Ok(settings)
    }

    fn to_pretty_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn default_dir() -> Result<PathBuf, CoreError> {
        crate::platform_dirs::config_dir()
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::window_geometry::{Rect, WindowGeometry};
    use crate::SETTINGS_VERSION;
    use crate::{CoverMode, FitMode, Language, ReadingDirection, ResolvedView, SpreadMode};

    fn non_default_settings() -> Settings {
        let mut settings =
            Settings::from_json(r#"{"version":1,"key_bindings":{"next":["down"],"prev":["up"]}}"#)
                .unwrap();
        settings.set_view_defaults(ResolvedView {
            reading_direction: ReadingDirection::Ltr,
            spread_mode: SpreadMode::Double,
            cover_mode: CoverMode::Paired,
            fit_mode: FitMode::Whole,
        });
        settings.set_prefetch_radius(4);
        settings.set_cache_capacity(99);
        settings.set_track_recent_sources(true);
        settings.push_recent("/b".into());
        settings.push_recent("/a".into());
        settings.set_language(Language::Ja);
        settings.set_allow_rar_archives(false);
        settings.set_window(WindowGeometry::new(Rect {
            width: 1024,
            height: 768,
            x: 120,
            y: -40,
        }));
        settings.set_auto_update_check(false);
        settings.skip_version("v9.9.9".into());
        settings.record_update_check(1_700_000_000);
        settings.set_web_guidance_dismissed(["evicted".to_owned()].into_iter().collect());
        settings
    }

    #[test]
    fn save_then_load_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        // Path under a non-existent subdir to verify parent auto-creation.
        let path = dir.path().join("nested").join("sub").join("settings.json");
        let store = SettingsStore::new(path);
        let original = non_default_settings();
        store.save(&original).unwrap();
        let loaded = store.load().unwrap();
        assert_eq!(original, loaded);
    }

    #[test]
    fn save_creates_missing_parent_directories() {
        // The atomic helper owns parent creation; saving under a non-existent
        // subtree must materialize the directories AND the file.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("deep").join("nest").join("settings.json");
        assert!(!path.parent().unwrap().exists());
        SettingsStore::new(path.clone())
            .save(&Settings::default())
            .unwrap();
        assert!(path.exists());
    }

    #[test]
    fn save_overwrites_existing_file_with_complete_json() {
        // Saving over an existing (longer) settings file must replace it wholesale
        // with the new document — no truncation, no leftover tail from the old one.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let store = SettingsStore::new(path.clone());

        // First save: a fully-populated (longer) document.
        store.save(&non_default_settings()).unwrap();

        // Second save: defaults (a shorter document on most fields).
        let replacement = Settings::default();
        store.save(&replacement).unwrap();

        // The bytes on disk must equal exactly the new serialization, and parse
        // back to the replacement value with no residue from the first write.
        let on_disk = std::fs::read_to_string(&path).unwrap();
        assert_eq!(on_disk, replacement.to_json().unwrap());
        assert_eq!(store.load().unwrap(), replacement);
    }

    #[test]
    fn missing_file_loads_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let store = SettingsStore::new(dir.path().join("does-not-exist.json"));
        let loaded = store.load().unwrap();
        assert_eq!(loaded, Settings::default());
    }

    #[test]
    fn corrupt_file_errors() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("corrupt.json");
        std::fs::write(&path, "not json").unwrap();
        let err = SettingsStore::new(path).load().unwrap_err();
        assert!(matches!(err, CoreError::Settings(_)));
    }

    #[test]
    fn load_normalizes_zero_cache_size_to_the_floor() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let json = serde_json::json!({
            "version": SETTINGS_VERSION,
            "cache_size": 0,
            "preload_pages": 0,
        })
        .to_string();
        std::fs::write(&path, json).unwrap();

        let s = SettingsStore::new(path).load().unwrap();

        assert_eq!(s.cache_config().capacity(), 2);
        assert_eq!(
            s.cache_config().radius(),
            0,
            "preload_pages=0 must NOT be clamped"
        );
    }
}
