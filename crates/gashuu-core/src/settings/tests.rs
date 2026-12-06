use super::*;
use crate::persist::tests::migrate_document;
use crate::window_geometry::{Rect, WindowGeometry};
use crate::{
    CoverMode, FitMode, ReadingDirection, SpreadMode, MAX_CACHE_CAPACITY, MAX_PREFETCH_RADIUS,
};
use proptest::prelude::*;

fn settings() -> impl Strategy<Value = Settings> {
    let view = (
        prop::sample::select(vec![ReadingDirection::Ltr, ReadingDirection::Rtl]),
        prop::sample::select(vec![
            SpreadMode::Auto,
            SpreadMode::Single,
            SpreadMode::Double,
        ]),
        prop::sample::select(vec![CoverMode::Standalone, CoverMode::Paired]),
        prop::sample::select(vec![FitMode::Whole, FitMode::Width, FitMode::Actual]),
    );
    let window = prop::option::of(
        (0u32..40_000, 0u32..40_000, any::<i32>(), any::<i32>()).prop_map(
            |(width, height, x, y)| Rect {
                width,
                height,
                x,
                y,
            },
        ),
    )
    .prop_map(|frame| frame.and_then(WindowGeometry::new));
    let reading = (
        any::<bool>(),
        // Unique recents keep the generated value at the normalization fixpoint.
        prop::collection::vec("[a-z]{1,8}", 0..=MAX_RECENT_SOURCES + 2),
        prop::sample::select(vec![Language::En, Language::Ja]),
        any::<bool>(),
    );
    let updates = (
        any::<bool>(),
        prop::option::of("v[0-9]\\.[0-9]\\.[0-9]"),
        prop::option::of(any::<i64>()),
    );
    (
        any::<u32>(),
        view,
        (
            0usize..MAX_CACHE_CAPACITY * 2,
            0usize..MAX_PREFETCH_RADIUS * 2,
        ),
        reading,
        window,
        updates,
        prop::collection::btree_set("[a-z]{1,8}", 0..4),
    )
        .prop_map(
            |(
                version,
                (reading_direction, spread_mode, cover_mode, fit_mode),
                (cache_capacity, prefetch_radius),
                (track_recent_sources, recent_sources, language, allow_rar_archives),
                window,
                (auto_update_check, skipped_version, last_update_check),
                web_guidance_dismissed,
            )| Settings {
                version,
                view: ResolvedView {
                    reading_direction,
                    spread_mode,
                    cover_mode,
                    fit_mode,
                },
                cache_capacity,
                prefetch_radius,
                track_recent_sources,
                recent_sources: recent_sources
                    .into_iter()
                    .enumerate()
                    .map(|(index, name)| PathBuf::from(format!("/{name}/{index}")))
                    .collect(),
                language,
                allow_rar_archives,
                window,
                auto_update_check,
                skipped_version,
                last_update_check,
                web_guidance_dismissed,
            },
        )
}

#[test]
fn view_defaults_copies_the_four_global_modes() {
    let mut settings = Settings::default();
    settings.set_view_defaults(ResolvedView {
        reading_direction: ReadingDirection::Ltr,
        spread_mode: SpreadMode::Double,
        cover_mode: CoverMode::Paired,
        fit_mode: FitMode::Actual,
    });
    assert_eq!(
        settings.view_defaults(),
        ResolvedView {
            reading_direction: ReadingDirection::Ltr,
            spread_mode: SpreadMode::Double,
            cover_mode: CoverMode::Paired,
            fit_mode: FitMode::Actual,
        }
    );
}

#[test]
fn set_view_defaults_is_the_inverse_of_view_defaults() {
    let mut settings = Settings::default();
    let view = ResolvedView {
        reading_direction: ReadingDirection::Ltr,
        spread_mode: SpreadMode::Double,
        cover_mode: CoverMode::Paired,
        fit_mode: FitMode::Actual,
    };

    settings.set_view_defaults(view);

    let actual = settings.view_defaults();
    assert_eq!(actual.reading_direction, view.reading_direction);
    assert_eq!(actual.spread_mode, view.spread_mode);
    assert_eq!(actual.cover_mode, view.cover_mode);
    assert_eq!(actual.fit_mode, view.fit_mode);
}

#[test]
fn default_settings_have_expected_values() {
    let s = Settings::default();
    assert_eq!(s.version, 1);
    assert_eq!(s.view_defaults().reading_direction, ReadingDirection::Rtl);
    assert_eq!(s.view_defaults().spread_mode, SpreadMode::Auto);
    assert_eq!(s.view_defaults().cover_mode, CoverMode::Standalone);
    assert_eq!(s.view_defaults().fit_mode, FitMode::Whole);
    assert_eq!(s.cache_capacity, 50);
    assert_eq!(s.prefetch_radius, 3);
    assert!(!s.track_recent_sources());
    assert!(s.recent_sources().is_empty());
    assert!(
        s.archive_policy().allow_rar,
        "allow_rar_archives must default to true"
    );
    assert_eq!(s.language(), Language::En);
    assert!(
        s.auto_update_check(),
        "auto_update_check must default to true"
    );
    assert_eq!(s.skipped_version(), None);
    assert_eq!(s.last_update_check(), None);
}

fn non_default_settings() -> Settings {
    let mut settings = Settings::default();
    settings.set_view_defaults(ResolvedView {
        reading_direction: ReadingDirection::Ltr,
        spread_mode: SpreadMode::Double,
        cover_mode: CoverMode::Paired,
        fit_mode: FitMode::Width,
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
fn non_default_settings_differs_from_default_in_every_field() {
    let fixture = serde_json::to_value(non_default_settings()).unwrap();
    let defaults = serde_json::to_value(Settings::default()).unwrap();

    for (key, value) in fixture.as_object().unwrap() {
        if key != "version" {
            assert_ne!(
                defaults.get(key),
                Some(value),
                "field {key} matches its default"
            );
        }
    }
}

#[test]
fn from_json_future_version_errors() {
    let result = Settings::from_json(r#"{"version":99}"#);

    assert!(matches!(
        result,
        Err(CoreError::FutureSchema {
            what: "settings",
            found: 99,
            supported: 1,
        })
    ));
}

#[test]
fn normalize_stamps_the_current_schema_version() {
    let mut settings = non_default_settings();
    settings.version = 99;

    settings.normalize();

    assert_eq!(settings.version, SETTINGS_VERSION);
    let value: serde_json::Value = serde_json::from_str(&settings.to_json().unwrap()).unwrap();
    assert_eq!(value["version"].as_u64(), Some(u64::from(SETTINGS_VERSION)));
}

#[test]
fn migrate_v0_fills_preload_and_bumps_version() {
    let value = serde_json::json!({"version": 0, "cache_size": 7});
    let migrated = migrate_document::<Settings>(value, 0);
    assert_eq!(
        migrated["preload_pages"].as_u64().unwrap() as usize,
        DEFAULT_PREFETCH_RADIUS
    );
    assert_eq!(migrated["version"].as_u64().unwrap() as u32, 1);
}

#[test]
fn migrate_noop_for_current_version() {
    let value = serde_json::to_value(non_default_settings()).unwrap();
    let migrate = migrate_document::<Settings>;
    assert_eq!(migrate(value.clone(), SETTINGS_VERSION), value);
}

#[test]
fn from_json_defaults_missing_fields() {
    let s = Settings::from_json("{\"version\":1}").unwrap();
    assert_eq!(s, Settings::default());
}

#[test]
fn from_json_empty_document_uses_serde_defaults() {
    // A `{}` document exercises the `default_*` serde helpers (version absent
    // triggers migration to v1, while cache_capacity falls back to its default).
    let s = Settings::from_json("{}").unwrap();
    assert_eq!(s, Settings::default());
}

// ── fit_mode tests ──

#[test]
fn from_json_missing_fit_mode_defaults_to_whole() {
    // JSON without fit_mode must produce FitMode::Whole via #[serde(default)].
    let json = serde_json::json!({
        "version": SETTINGS_VERSION,
        "reading_direction": "ltr",
        "spread_mode": "single",
        "cover_mode": "standalone",
    })
    .to_string();
    let s = Settings::from_json(&json).unwrap();
    assert_eq!(s.view_defaults().fit_mode, FitMode::Whole);
    // The explicit keys must parse as written — "ltr"/"single" are NON-default
    // variants, so these also prove explicit values win over the defaults.
    assert_eq!(s.view_defaults().reading_direction, ReadingDirection::Ltr);
    assert_eq!(s.view_defaults().spread_mode, SpreadMode::Single);
    assert_eq!(s.view_defaults().cover_mode, CoverMode::Standalone);
}

#[test]
fn from_json_unknown_fit_mode_value_errors() {
    // An unknown fit_mode variant isn't covered by #[serde(default)] (which only fills an
    // ABSENT key); serde rejects it, so from_json returns Err(CoreError::Settings(_)).
    let json = serde_json::json!({
        "version": SETTINGS_VERSION,
        "fit_mode": "auto",
    })
    .to_string();
    let result = Settings::from_json(&json);
    assert!(
        matches!(result, Err(CoreError::Settings(_))),
        "expected Err(CoreError::Settings(_)) for unknown fit_mode value, got {:?}",
        result
    );
}

#[test]
fn default_settings_json_snapshot() {
    insta::assert_snapshot!(Settings::default().to_json().unwrap());
}

// ── FIX 1 regression: non-object JSON roots must return Err, never panic ──

#[test]
fn from_json_non_object_root_errors() {
    for input in &["5", "[]", "\"x\"", "true", "null"] {
        let result = Settings::from_json(input);
        assert!(
            matches!(result, Err(CoreError::Settings(_))),
            "expected Err(CoreError::Settings(_)) for input {:?}, got {:?}",
            input,
            result
        );
    }
}

// ── migrate guard: present preload_pages must not be overwritten ──

#[test]
fn migrate_preserves_existing_preload_pages() {
    let value = serde_json::json!({"version": 0, "preload_pages": 99});
    let migrated = migrate_document::<Settings>(value, 0);
    assert_eq!(
        migrated["preload_pages"].as_u64().unwrap(),
        99,
        "migrate must not overwrite a present preload_pages value"
    );
    assert_eq!(
        migrated["version"].as_u64().unwrap() as u32,
        1,
        "migrate must stamp version=1 after the v0→v1 step"
    );
}

// ── language tests ──

#[test]
fn language_serializes_as_ietf_tag() {
    // The snake_case serde tags must stay "en"/"ja" — the presentation layer's
    // Fluent localizer (`langid_for`) consumes them as locale identifiers.
    let mut settings = Settings::default();
    settings.set_language(Language::Ja);
    let json = settings.to_json().unwrap();
    assert!(json.contains("\"language\": \"ja\""), "json was {json}");
}

#[test]
fn from_json_unknown_language_value_errors() {
    // An unrecognised variant is rejected by serde (mirrors the fit_mode
    // unknown-value contract); #[serde(default)] only covers an ABSENT key.
    let json = serde_json::json!({
        "version": SETTINGS_VERSION,
        "language": "fr",
    })
    .to_string();
    let result = Settings::from_json(&json);
    assert!(
        matches!(result, Err(CoreError::Settings(_))),
        "expected Err(CoreError::Settings(_)) for unknown language value, got {:?}",
        result
    );
}

// ── window geometry tests ──

#[test]
fn normalize_stores_the_sanitized_window_geometry() {
    use crate::window_geometry::{MIN_WINDOW_HEIGHT, MIN_WINDOW_WIDTH};

    let small = Rect {
        width: 100,
        height: 50,
        x: 7,
        y: 9,
    };
    let inflated = Rect {
        width: 110592,
        height: 1982,
        x: 0,
        y: 66,
    };
    let sane = Rect {
        width: 1400,
        height: 900,
        x: 100,
        y: 100,
    };
    for (window, expected) in [
        (None, None),
        (
            Some(small),
            Some(Rect {
                width: MIN_WINDOW_WIDTH,
                height: MIN_WINDOW_HEIGHT,
                ..small
            }),
        ),
        (Some(inflated), None),
        (Some(sane), Some(sane)),
    ] {
        let mut document = serde_json::json!({"version": 1});
        if let Some(Rect {
            width,
            height,
            x,
            y,
        }) = window
        {
            document["window"] =
                serde_json::json!({"width": width, "height": height, "x": x, "y": y});
        }
        let settings = Settings::from_json(&document.to_string()).unwrap();
        assert_eq!(settings.window(), window.and_then(WindowGeometry::new));
        assert_eq!(settings.window().map(|geometry| geometry.frame()), expected);
    }
}

#[test]
fn window_json_shape_is_unchanged() {
    let mut settings = Settings::default();
    settings.set_window(WindowGeometry::new(Rect {
        width: 1024,
        height: 768,
        x: 120,
        y: -40,
    }));
    assert!(settings.to_json().unwrap().contains("\"window\": {\n    \"width\": 1024,\n    \"height\": 768,\n    \"x\": 120,\n    \"y\": -40\n  }"));
}

#[test]
fn from_json_preserves_preload_pages_zero() {
    let json = serde_json::json!({
        "version": SETTINGS_VERSION,
        "preload_pages": 0,
    })
    .to_string();
    let s = Settings::from_json(&json).unwrap();
    assert_eq!(s.prefetch_radius, 0, "preload_pages=0 must remain valid");
}

#[test]
fn settings_json_bytes_are_unchanged() {
    let settings = non_default_settings();
    assert_eq!(
        Settings::from_json(&settings.to_json().unwrap()).unwrap(),
        settings
    );
}

#[test]
fn view_defaults_are_stored_flat() {
    let settings =
        Settings::from_json(r#"{"version":1,"reading_direction":"ltr","fit_mode":"actual"}"#)
            .unwrap();
    assert_eq!(
        settings.view_defaults(),
        ResolvedView {
            reading_direction: ReadingDirection::Ltr,
            spread_mode: SpreadMode::Auto,
            cover_mode: CoverMode::Standalone,
            fit_mode: FitMode::Actual,
        }
    );
    assert!(settings.to_json().unwrap().starts_with(
        r#"{
  "version": 1,
  "reading_direction": "ltr",
  "spread_mode": "auto",
  "cover_mode": "standalone",
  "fit_mode": "actual","#
    ));
}

#[test]
fn unknown_keys_still_load() {
    assert_eq!(
        Settings::from_json(r#"{"version":1,"future_key":true}"#).unwrap(),
        Settings::default()
    );
}

#[test]
fn set_language_reports_a_change() {
    let mut settings = Settings::default();
    assert!(!settings.set_language(Language::En));
    assert!(settings.set_language(Language::Ja));
    assert_eq!(settings.language(), Language::Ja);
}

#[test]
fn record_update_check_and_skip_version() {
    let mut settings = Settings::default();
    settings.record_update_check(1_700_000_000);
    assert_eq!(settings.last_update_check(), Some(1_700_000_000));
    settings.skip_version("v9.9.9".into());
    assert_eq!(settings.skipped_version(), Some("v9.9.9"));
}

#[test]
fn clear_recent_sources_empties_the_list() {
    let mut settings = Settings::default();
    settings.set_track_recent_sources(true);
    settings.push_recent("/a".into());
    settings.push_recent("/b".into());
    assert_eq!(settings.recent_sources().len(), 2);
    settings.clear_recent_sources();
    assert!(settings.recent_sources().is_empty());
}

#[test]
fn old_settings_with_key_bindings_still_load() {
    let settings = Settings::from_json(
        r#"{"version":1,"key_bindings":{"next":["down"],"prev":["up"]},"cache_size":99}"#,
    )
    .unwrap();
    assert_eq!(settings.cache_config().capacity(), 99);
    assert!(!settings.to_json().unwrap().contains("key_bindings"));
}

mod props {
    use super::*;

    /// The raw cache fields a settings value stores.
    fn cache_fields(settings: &Settings) -> (usize, usize) {
        (settings.cache_capacity, settings.prefetch_radius)
    }

    proptest! {
        /// Tracking retains the most recently pushed distinct paths in order, up to the history limit.
        #[test]
        fn prop_push_recent_matches_mru_model(enabled in any::<bool>(), pushes in prop::collection::vec(0u8..15, 0..40)) {
            let mut settings = Settings::default();
            settings.set_track_recent_sources(enabled);
            let mut recent = Vec::new();
            for n in pushes {
                let path = PathBuf::from(format!("/r/{n}"));
                settings.push_recent(path.clone());
                if enabled {
                    recent.retain(|entry| entry != &path);
                    recent.insert(0, path);
                    recent.truncate(MAX_RECENT_SOURCES);
                }
                prop_assert_eq!(settings.recent_sources(), &recent);
            }
        }

        /// Older and current documents and both setters store the same validated cache fields.
        #[test]
        fn prop_cache_fields_load_and_set_through_cache_config(cap in 0usize..300, radius in 0usize..30) {
            let expected = CacheConfig::new(cap, radius);
            let expected_fields = (expected.capacity(), expected.radius());
            for version in [0, SETTINGS_VERSION] {
                let json = serde_json::json!({"version": version, "cache_size": cap, "preload_pages": radius});
                let loaded = Settings::from_json(&json.to_string()).unwrap();
                prop_assert_eq!(loaded.cache_config(), expected);
                prop_assert_eq!(cache_fields(&loaded), expected_fields);
            }
            // Each setter also validates the other field, even in a hand-built settings value.
            let mut settings = Settings { prefetch_radius: radius, ..Settings::default() };
            prop_assert_eq!(settings.set_cache_capacity(cap), expected);
            prop_assert_eq!(cache_fields(&settings), expected_fields);
            settings = Settings { cache_capacity: cap, ..Settings::default() };
            prop_assert_eq!(settings.set_prefetch_radius(radius), expected);
            prop_assert_eq!(cache_fields(&settings), expected_fields);
            prop_assert_eq!(settings.cache_config(), expected);
            prop_assert_eq!(Settings::from_json(&settings.to_json().unwrap()).unwrap(), settings);
        }

        /// Loading saved settings normalizes cache and recents, and normalization is idempotent for every version.
        #[test]
        fn prop_save_then_load_equals_normalize(mut raw in settings(), version in 0..=SETTINGS_VERSION) {
            let expected = CacheConfig::new(raw.cache_capacity, raw.prefetch_radius);
            let mut normalized = raw.clone();
            normalized.normalize();
            let once = normalized.clone();
            normalized.normalize();
            prop_assert_eq!(&normalized, &once);
            prop_assert_eq!(cache_fields(&normalized), (expected.capacity(), expected.radius()));
            let kept = raw.recent_sources.len().min(MAX_RECENT_SOURCES);
            prop_assert_eq!(normalized.recent_sources(), &raw.recent_sources[..kept]);
            raw.version = version;
            prop_assert_eq!(Settings::from_json(&raw.to_json().unwrap()).unwrap(), normalized);
        }
    }
}
