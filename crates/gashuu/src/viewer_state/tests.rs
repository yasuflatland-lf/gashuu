use super::*;
use proptest::prelude::*;

/// Build a Double-mode state (Standalone cover, Ltr) via `from_settings`,
/// since the mode fields are private.
fn double_state() -> ViewerState {
    ViewerState::from_settings(&Settings {
        spread_mode: SpreadMode::Double,
        cover_mode: CoverMode::Standalone,
        reading_direction: ReadingDirection::Ltr,
        ..Default::default()
    })
}

#[test]
fn empty_state_shows_nothing() {
    let state = ViewerState::new();
    assert_eq!(state.page_count(), 0);
    assert_eq!(state.index(), 0);
    assert!(state.current_spread().is_none());
    assert_eq!(state.status_content().kind, StatusKind::NoFolder);
}

#[test]
fn status_content_no_folder_iff_no_session() {
    let mut state = ViewerState::new();
    state.install_test_book(0);
    assert_eq!(state.status_content().kind, StatusKind::NoImages);
    assert!(state.current_spread().is_none());
}

#[test]
fn install_test_book_resets_index_to_zero() {
    let mut state = ViewerState::new();
    state.install_test_book(5);
    state.apply(NavAction::Next);
    state.apply(NavAction::Next);
    assert_eq!(state.index(), 2);
    state.install_test_book(3);
    assert_eq!(state.index(), 0);
    assert_eq!(state.page_count(), 3);
}

#[test]
fn status_text_is_one_based() {
    let mut state = ViewerState::new();
    state.install_test_book(100);
    let c = state.status_content();
    assert_eq!(c.kind, StatusKind::Pages);
    assert_eq!(c.pages, "1 / 100");
    assert_eq!(c.spread, SpreadMode::Single);
    assert_eq!(c.direction, ReadingDirection::Ltr);
    state.apply(NavAction::Next);
    assert_eq!(state.status_content().pages, "2 / 100");
}

#[test]
fn status_text_at_last_page() {
    let mut state = ViewerState::new();
    state.install_test_book(3);
    state.apply(NavAction::Next);
    state.apply(NavAction::Next);
    let c = state.status_content();
    assert_eq!(c.pages, "3 / 3");
    assert_eq!(c.spread, SpreadMode::Single);
}

#[test]
fn with_cache_config_stores_values() {
    let state = ViewerState::with_cache_config(CacheConfig::new(7, 1));
    assert_eq!(state.cache_config().capacity(), 7);
    assert_eq!(state.cache_config().radius(), 1);
}

#[test]
fn platform_cache_config_caps_web_capacity_and_disables_prefetch() {
    let requested = CacheConfig::new(50, 3);
    let web = platform_cache_config(requested, true);
    assert_eq!(web.capacity(), 6);
    assert_eq!(web.radius(), 0);
    assert_eq!(web.max_bytes(), WEB_MAX_CACHE_BYTES);
    assert_eq!(
        platform_cache_config(CacheConfig::new(2, 5), true),
        CacheConfig::new(6, 0).with_max_bytes(WEB_MAX_CACHE_BYTES)
    );
    assert_eq!(platform_cache_config(requested, false), requested);
}

#[test]
fn platform_cache_config_caps_web_bytes_at_128_mib() {
    assert_eq!(
        platform_cache_config(CacheConfig::default(), true).max_bytes(),
        128 * 1024 * 1024
    );
}

#[test]
fn platform_cache_config_keeps_a_smaller_web_byte_budget() {
    let requested = CacheConfig::default().with_max_bytes(96 * 1024 * 1024);
    assert_eq!(
        platform_cache_config(requested, true).max_bytes(),
        96 * 1024 * 1024
    );
}

#[test]
fn platform_cache_config_leaves_desktop_bytes_unchanged() {
    assert_eq!(
        platform_cache_config(CacheConfig::default(), false).max_bytes(),
        gashuu_core::cache_config::DEFAULT_MAX_BYTES
    );
}

#[test]
fn with_cache_config_defaults_to_single_standalone_ltr() {
    let state = ViewerState::with_cache_config(CacheConfig::new(7, 1));
    assert_eq!(state.spread_mode(), SpreadMode::Single);
    assert_eq!(state.cover_mode(), CoverMode::Standalone);
    assert_eq!(state.reading_direction(), ReadingDirection::Ltr);
}

#[test]
fn from_settings_copies_all_modes_and_cache_config() {
    let state = ViewerState::from_settings(&Settings {
        cache_capacity: 11,
        prefetch_radius: 2,
        spread_mode: SpreadMode::Double,
        cover_mode: CoverMode::Paired,
        reading_direction: ReadingDirection::Rtl,
        ..Default::default()
    });
    assert_eq!(state.cache_config().capacity(), 11);
    assert_eq!(state.cache_config().radius(), 2);
    assert_eq!(state.spread_mode(), SpreadMode::Double);
    assert_eq!(state.cover_mode(), CoverMode::Paired);
    assert_eq!(state.reading_direction(), ReadingDirection::Rtl);
}

// ---- Double-mode (Standalone cover) navigation -------------------------

#[test]
fn double_standalone_spread_has_trailing_for_pairs_only() {
    // 6 pages, Standalone cover: cover (0) and last odd (5) stand alone;
    // {1,2} and {3,4} have trailing pages.
    let mut state = double_state();
    state.install_test_book(6);

    // Cover page 0: no trailing.
    let cover = state.current_spread().unwrap();
    assert!(cover.trailing().is_none());

    // {1,2}: trailing present.
    state.apply(NavAction::Next);
    assert_eq!(state.index(), 1);
    assert!(state.current_spread().unwrap().trailing().is_some());

    // {3,4}: trailing present.
    state.apply(NavAction::Next);
    assert_eq!(state.index(), 3);
    assert!(state.current_spread().unwrap().trailing().is_some());

    // {5}: last odd page stands alone, no trailing.
    state.apply(NavAction::Next);
    assert_eq!(state.index(), 5);
    assert!(state.current_spread().unwrap().trailing().is_none());
}

// ---- Delegation seam ---------------------------------------------------

#[test]
fn preview_is_double_delegates_to_the_navigation_value_object() {
    // The pairing table itself lives in `gashuu_core::spread`
    // (`navigation_preview_is_double_cases`); this test pins only the
    // `ViewerState` -> `SpreadNavigation` seam, which no other UI test crosses:
    // the scrubber preview (`main.rs`) reads `preview_is_double` and nothing
    // else would go red if the delegation were replaced by a constant.
    //
    // 6 pages, Double / Standalone: {0}{1,2}{3,4}{5}. Both a `true` and a
    // `false` row are asserted so neither constant survives.
    let mut state = double_state();
    state.install_test_book(6);
    assert!(!state.preview_is_double(0), "cover stands alone");
    assert!(state.preview_is_double(1), "{{1,2}} is a double spread");
    assert!(!state.preview_is_double(5), "last odd page stands alone");
    assert_eq!(state.index(), 0, "preview must not move the index");

    // No source: the seam must report `false` rather than panic.
    assert!(!ViewerState::new().preview_is_double(0));
}

// ---- Toggles -----------------------------------------------------------

proptest::proptest! {
    #[test]
    fn changing_reading_direction_preserves_the_viewer_index(total in 1usize..40) {
        for spread_mode in [SpreadMode::Single, SpreadMode::Double, SpreadMode::Auto] {
            for cover_mode in [CoverMode::Standalone, CoverMode::Paired] {
                for (direction, opposite) in [
                    (ReadingDirection::Ltr, ReadingDirection::Rtl),
                    (ReadingDirection::Rtl, ReadingDirection::Ltr),
                ] {
                    let mut viewer = ViewerState::from_settings(&Settings {
                        spread_mode,
                        cover_mode,
                        reading_direction: direction,
                        ..Settings::default()
                    });
                    if spread_mode == SpreadMode::Auto {
                        viewer.set_viewport_size(1.0, 2.0);
                    }
                    viewer.install_test_book(total);
                    for page in 0..total {
                        viewer.jump_to(page);
                        let index = viewer.index();
                        proptest::prop_assert!(viewer.toggle_reading_direction());
                        proptest::prop_assert_eq!(viewer.reading_direction(), opposite);
                        proptest::prop_assert_eq!(viewer.index(), index);

                        proptest::prop_assert!(!viewer.set_reading_direction(opposite));
                        proptest::prop_assert_eq!(viewer.reading_direction(), opposite);
                        proptest::prop_assert_eq!(viewer.index(), index);

                        proptest::prop_assert!(viewer.set_reading_direction(direction));
                        proptest::prop_assert_eq!(viewer.reading_direction(), direction);
                        proptest::prop_assert_eq!(viewer.index(), index);
                    }
                }
            }
        }
    }
}

#[test]
fn toggles_are_noop_safe_with_no_folder() {
    // Toggling with no source must not panic and must leave index at 0.
    let mut state = ViewerState::new();
    assert!(state.toggle_spread());
    assert_eq!(state.index(), 0);
    assert!(state.toggle_cover());
    assert_eq!(state.index(), 0);
    assert!(state.toggle_reading_direction());
    assert_eq!(state.index(), 0);
}

#[test]
fn toggle_cover_twice_returns_to_the_same_spread() {
    let mut state = ViewerState::from_settings(&Settings {
        spread_mode: SpreadMode::Double,
        cover_mode: CoverMode::Paired,
        ..Default::default()
    });
    state.install_test_book(8);
    assert!(state.jump_to(6));

    assert!(state.toggle_cover());
    assert!(state.toggle_cover());
    assert_eq!(state.index(), 6);
}

// ---- status_text double form -------------------------------------------

#[test]
fn status_text_double_form_shows_range_and_label() {
    // Double / Standalone at index 1 of 6: {1,2} -> "2-3 / 6".
    let mut state = double_state();
    state.install_test_book(6);
    state.apply(NavAction::Next);
    assert_eq!(state.index(), 1);
    let c = state.status_content();
    assert_eq!(c.kind, StatusKind::Pages);
    assert_eq!(c.pages, "2\u{2013}3 / 6");
    assert_eq!(c.spread, SpreadMode::Double);
    assert_eq!(c.direction, ReadingDirection::Ltr);
}

#[test]
fn status_text_double_standalone_cover_is_single_form() {
    // Cover page in Double mode renders as a single page number.
    let mut state = double_state();
    state.install_test_book(6);
    let c = state.status_content();
    assert_eq!(c.pages, "1 / 6");
    assert_eq!(c.spread, SpreadMode::Double);
}

#[test]
fn status_text_reflects_rtl_label() {
    let mut state = ViewerState::from_settings(&Settings {
        spread_mode: SpreadMode::Double,
        cover_mode: CoverMode::Standalone,
        reading_direction: ReadingDirection::Rtl,
        ..Default::default()
    });
    state.install_test_book(6);
    state.apply(NavAction::Next);
    let c = state.status_content();
    assert_eq!(c.pages, "2\u{2013}3 / 6");
    assert_eq!(c.direction, ReadingDirection::Rtl);
}

// ---- Trailing-page decode failure fallback (FIX 4/5) --------------------

// ---- Double/Paired navigation honors stored cover_mode (FIX 6) ---------
// ---- toggle_spread from Double/Paired preserves the visible page (FIX 7)
// ---- Auto spread mode (PR4a): resolved from viewport aspect -------------

/// Build an Auto-mode state (Standalone cover, Ltr) via `from_settings`.
fn auto_state() -> ViewerState {
    ViewerState::from_settings(&Settings {
        spread_mode: SpreadMode::Auto,
        cover_mode: CoverMode::Standalone,
        reading_direction: ReadingDirection::Ltr,
        ..Default::default()
    })
}
#[test]
fn toggle_spread_cycles_single_double_auto() {
    // Single -> Double -> Auto -> Single, each transition keeps the visible
    // page on screen (index normalized). Default viewport 1.0 => Auto=Single.
    let mut state = ViewerState::new();
    state.install_test_book(6);
    assert_eq!(state.spread_mode(), SpreadMode::Single);

    assert!(state.toggle_spread());
    assert_eq!(state.spread_mode(), SpreadMode::Double);

    assert!(state.toggle_spread());
    assert_eq!(state.spread_mode(), SpreadMode::Auto);

    assert!(state.toggle_spread());
    assert_eq!(state.spread_mode(), SpreadMode::Single);
}
#[test]
fn status_text_auto_label() {
    // Auto + portrait => "auto" label and a page RANGE (resolved Double).
    let mut state = auto_state();
    state.set_viewport_size(900.0, 1200.0);
    state.install_test_book(6);
    state.apply(NavAction::Next);
    assert_eq!(state.index(), 1);
    let c = state.status_content();
    assert_eq!(c.pages, "2\u{2013}3 / 6");
    assert_eq!(c.spread, SpreadMode::Auto);

    // Auto + landscape => "auto" label and a single page number (Single).
    let mut state = auto_state();
    state.set_viewport_size(1600.0, 900.0);
    state.install_test_book(6);
    state.apply(NavAction::Next);
    assert_eq!(state.index(), 1);
    assert_eq!(state.status_content().pages, "2 / 6");
}
// ---- open_path dispatch (PR6) -------------------------------------------

#[test]
fn open_path_nonexistent_returns_err() {
    // open must return Err for a missing path (dispatch + error propagation). No
    // tempfile/zip dev-deps here; ZipSource correctness lives in gashuu-core tests.
    let mut state = ViewerState::new();
    let result = state.open_path(std::path::Path::new("/nonexistent_path_pr6_test"));
    assert!(
        result.is_err(),
        "open_path must return Err for a missing path"
    );
    // State must stay clean (no source installed) when open_path errors.
    assert_eq!(state.page_count(), 0);
    assert_eq!(state.index(), 0);
    assert!(state.current_spread().is_none());
}

#[test]
fn last_open_skipped_is_zero_on_fresh_state() {
    // A freshly constructed ViewerState has no open in progress, so
    // last_open_skipped must start at zero.
    assert_eq!(ViewerState::new().last_open_skipped(), 0);
    assert_eq!(
        ViewerState::with_cache_config(CacheConfig::new(10, 2)).last_open_skipped(),
        0
    );
    assert_eq!(
        ViewerState::from_settings(&Settings::default()).last_open_skipped(),
        0
    );
}

#[test]
fn last_open_skipped_stays_zero_on_open_error() {
    // An open_path error must not update last_open_skipped; it stays 0.
    let mut state = ViewerState::new();
    let _ = state.open_path(std::path::Path::new("/nonexistent_path_pr6_skip"));
    assert_eq!(state.last_open_skipped(), 0);
}

// ---- open_path CBR/RAR dispatch (PR7) -----------------------------------

#[test]
fn open_path_nonexistent_cbr_returns_err_and_leaves_clean_state() {
    // A missing .cbr must error and leave a clean no-source state, proving .cbr
    // routes like .cbz/.zip. RarSource correctness lives in gashuu-core (no dev-dep).
    let mut state = ViewerState::new();
    let result = state.open_path(std::path::Path::new("/nonexistent_path_pr7_cbr_test.cbr"));
    assert!(
        result.is_err(),
        "open_path must return Err for a missing .cbr path"
    );
    assert_eq!(state.page_count(), 0, "page_count must stay 0 after error");
    assert_eq!(state.index(), 0, "index must stay 0 after error");
    assert!(
        state.current_spread().is_none(),
        "current_spread must be None after error"
    );
    assert_eq!(
        state.last_open_skipped(),
        0,
        "last_open_skipped must not update on error"
    );
}

// ---- session() (PR8a) ---------------------------------------------

#[test]
fn session_is_none_before_open() {
    // A freshly constructed ViewerState has no source installed yet.
    let state = ViewerState::new();
    assert!(
        state.session().is_none(),
        "session must be None before any open"
    );
}

#[test]
fn session_is_some_after_install_test_book() {
    let mut state = ViewerState::new();
    state.install_test_book(3);
    assert!(
        state.session().is_some(),
        "session must be Some after install_test_book"
    );
}

// ---- open_book() (PR-R) --------------------------------------------------

#[test]
fn open_book_is_none_before_open() {
    let state = ViewerState::new();
    assert!(
        state.open_book().is_none(),
        "open_book must be None before any open"
    );
}

#[test]
fn failed_open_keeps_the_previously_displayed_book() {
    let root = tempfile::tempdir().unwrap();
    let missing = root.path().join("missing.cbz");
    let mut viewer = ViewerState::new();
    let opened = OpenedBook {
        session: SessionId::for_test(1),
        id: BookId::new("/manga/already-open.cbz"),
        page_count: 6,
        skipped: 2,
        listing_truncated: true,
        is_dir: false,
    };
    assert_eq!(viewer.install_opened(&opened), None);
    assert!(viewer.jump_to(3));
    let spread = viewer
        .current_spread()
        .expect("an open book has a visible spread");
    let index = viewer.index();

    assert!(viewer.open_path(&missing).is_err());

    assert_eq!(viewer.session(), Some(opened.session));
    assert_eq!(viewer.open_book(), Some(&opened.id));
    assert_eq!(viewer.page_count(), opened.page_count);
    assert_eq!(viewer.index(), index);
    assert_eq!(viewer.current_spread(), Some(spread));
    assert_eq!(viewer.last_open_skipped(), opened.skipped);
    assert!(viewer.last_open_truncated());
}

#[test]
fn open_book_stays_none_after_direct_install_test_book() {
    // install_test_book has no path; open_book tracks the path given to open_path, so
    // after a direct install_test_book it stays None.
    let mut state = ViewerState::new();
    state.install_test_book(3);
    assert!(
        state.open_book().is_none(),
        "install_test_book without a path must leave open_book as None"
    );
}

#[test]
fn open_book_is_some_canonical_after_successful_open_path() {
    // Linchpin of the write-back chain: a SUCCESSFUL open_path sets open_book to
    // Some(canonical). Exercised via a real on-disk directory (FolderSource).
    let dir = std::env::temp_dir().join(format!("gashuu_prR_openfile_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    // An empty directory opens successfully as a FolderSource (confirmed by
    // gashuu-core's archive_loader tests), so no image file is needed here.

    let mut state = ViewerState::new();
    state
        .open_path(&dir)
        .expect("open_path on a real directory must succeed");

    let stored = state
        .open_book()
        .expect("open_book must be Some after a successful open_path");
    assert_eq!(
        crate::book_path::locate(stored),
        dir.canonicalize().expect("canonicalize temp dir"),
        "open_book must hold the canonical path"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

// ---- jump_to() (PR8a) ---------------------------------------------------
// ---- jump_to resume behavior (PR-R) -----------------------------------
// ---- open → read → leave sequence (PR-R borrow regression) -------------

#[test]
fn open_read_leave_sequence_state_invariants() {
    // Pins the borrow-regression invariants stage_position_write_back relies on: open_book()
    // Some after open, index() tracks nav, and both read without a borrow conflict.

    let mut state = ViewerState::new();

    // install_test_book creates a session without a book ID (open_path sets the ID, tested
    // separately); here we assert only the fields we control in tests.
    state.install_test_book(10);
    // After a direct install_test_book, open_book is None (no path); the happy path is
    // covered elsewhere. Here we verify index tracking and the read-shape.
    assert_eq!(
        state.index(),
        0,
        "fresh after install_test_book: index is 0"
    );

    // Read two pages (two spreads in Single mode).
    assert!(state.apply(NavAction::Next));
    assert!(state.apply(NavAction::Next));
    assert_eq!(state.index(), 2, "after two nexts: index is 2");

    // jump_to can be used for a scrubber seek too.
    assert!(state.jump_to(7));
    assert_eq!(state.index(), 7, "after jump_to(7): index is 7");

    // The reads stage_position_write_back performs must not conflict in sequence
    // (distinct immutable borrows); this test pins the shape of those reads.
    let _page = state.resume_index_to_persist(); // what write-back calls
                                                 // open_book() is None here (install_test_book path), but the call must not panic.
    let _path = state.open_book(); // what stage_position_write_back calls
                                   // No panic reached: the sequence is safe.

    // Simulate opening a second book (write_back fires for the first, then
    // install_test_book resets the state).
    state.install_test_book(5);
    assert_eq!(state.index(), 0, "install_test_book resets index to 0");
    assert!(
        state.open_book().is_none(),
        "install_test_book without path leaves open_book None"
    );
}

#[test]
fn set_cache_config_updates_fields() {
    // set_cache_config updates the config supplied to the backend on the next open, so a
    // settings dialog's new cache/preload values apply to the next book, no relaunch.
    let mut state = ViewerState::new();
    // radius 7 exceeds MAX_PREFETCH_RADIUS (5) and is clamped by CacheConfig::new.
    state.set_cache_config(CacheConfig::new(99, 7));
    assert_eq!(state.cache_config().capacity(), 99);
    assert_eq!(state.cache_config().radius(), 5);
}

#[test]
fn apply_resolved_view_sets_direction_spread_cover() {
    // Defaults are Single/Standalone/Ltr; the resolved view differs on all three so
    // asserts aren't vacuous.
    let mut s = ViewerState::new();
    let mut viewport = ViewportState::from_settings(&Settings::default());
    s.apply_resolved_view(
        ResolvedView {
            reading_direction: ReadingDirection::Rtl,
            spread_mode: SpreadMode::Double,
            cover_mode: CoverMode::Paired,
            fit_mode: gashuu_core::FitMode::Actual,
        },
        &mut viewport,
    );
    assert_eq!(s.reading_direction(), ReadingDirection::Rtl);
    assert_eq!(s.spread_mode(), SpreadMode::Double);
    assert_eq!(s.cover_mode(), CoverMode::Paired);
}

#[test]
fn apply_resolved_view_keeps_the_reading_page() {
    let mut state = ViewerState::new();
    let mut viewport = ViewportState::from_settings(&Settings::default());
    state.install_test_book(10);
    assert!(state.jump_to(4));

    state.apply_resolved_view(
        ResolvedView {
            reading_direction: ReadingDirection::Ltr,
            spread_mode: SpreadMode::Double,
            cover_mode: CoverMode::Paired,
            fit_mode: gashuu_core::FitMode::Whole,
        },
        &mut viewport,
    );

    assert_eq!(state.index(), 4);
    assert!(state.current_spread().unwrap().contains(4));
}

#[test]
fn apply_resolved_view_sets_fit_and_resets_zoom() {
    let mut state = ViewerState::new();
    let mut viewport = ViewportState::from_settings(&Settings::default());
    viewport.resize(200.0, 200.0);
    viewport.set_content(200.0, 200.0);
    viewport.zoom_step(true);
    assert!(
        viewport.geometry().2 > 200.0 * gashuu_core::ZOOM_MIN,
        "test setup must start zoomed above ZOOM_MIN"
    );

    state.apply_resolved_view(
        ResolvedView {
            reading_direction: ReadingDirection::Ltr,
            spread_mode: SpreadMode::Single,
            cover_mode: CoverMode::Standalone,
            fit_mode: gashuu_core::FitMode::Actual,
        },
        &mut viewport,
    );

    assert_eq!(viewport.fit_mode(), gashuu_core::FitMode::Actual);
    assert_eq!(
        viewport.geometry().2,
        200.0 * gashuu_core::ZOOM_MIN,
        "applying the resolved fit must reset zoom to ZOOM_MIN"
    );
}

#[test]
fn close_returns_to_no_book_open_state() {
    // close() drops the source and reports the boot/no-folder shape (no source, zero
    // pages/index, open_book None, status NoFolder). Used by bulk-removal of the open book.
    let mut state = ViewerState::new();
    state.install_test_book(5);
    assert_eq!(state.page_count(), 5);
    assert!(state.session().is_some());

    let session = state.session();
    assert_eq!(state.close(), session);
    assert_eq!(state.page_count(), 0, "page count zeroed on close");
    assert_eq!(state.index(), 0, "index reset on close");
    assert!(state.session().is_none(), "source dropped on close");
    assert!(state.open_book().is_none(), "open_book cleared on close");
    assert!(state.current_spread().is_none(), "no spread after close");
    assert_eq!(
        state.status_content().kind,
        StatusKind::NoFolder,
        "status reverts to NoFolder after close"
    );
}

#[test]
fn close_returns_session_and_keeps_modes() {
    // Closing a book is not a settings reset: the runtime display modes survive
    // so the NEXT open reuses them (the apply_resolved_view path then overrides).
    let mut state = double_state();
    state.install_test_book(4);
    assert_eq!(state.spread_mode(), SpreadMode::Double);

    let session = state.session();
    assert_eq!(state.close(), session);
    assert_eq!(
        state.spread_mode(),
        SpreadMode::Double,
        "close must not reset the spread mode"
    );
}

#[test]
fn close_is_idempotent_from_boot_state() {
    // Closing when nothing is open must be a harmless no-op (no panic, stays empty).
    let mut state = ViewerState::new();
    let session = state.session();
    assert_eq!(state.close(), session);
    assert_eq!(state.page_count(), 0);
    assert!(state.open_book().is_none());
    assert_eq!(state.status_content().kind, StatusKind::NoFolder);
}

// ---- page_count_opt() (DDD Wave 1) --------------------------------------

#[derive(Clone, Debug)]
enum ViewerOp {
    Open(usize),
    Close,
    Jump(usize),
    Navigate(NavAction),
    ToggleSpread,
    ToggleCover,
    ToggleDirection,
}

proptest! {
    #[test]
    fn optional_page_count_tracks_the_raw_count_through_viewer_operations(
        ops in proptest::collection::vec(
            prop_oneof![
                (0usize..40).prop_map(ViewerOp::Open),
                Just(ViewerOp::Close),
                (0usize..60).prop_map(ViewerOp::Jump),
                Just(ViewerOp::Navigate(NavAction::Next)),
                Just(ViewerOp::Navigate(NavAction::Prev)),
                Just(ViewerOp::ToggleSpread),
                Just(ViewerOp::ToggleCover),
                Just(ViewerOp::ToggleDirection),
            ],
            0..=40,
        ),
    ) {
        let mut viewer = ViewerState::new();
        prop_assert_eq!(viewer.page_count_opt(), NonZeroUsize::new(viewer.page_count()));
        for op in ops {
            match op {
                ViewerOp::Open(count) => { viewer.install_test_book(count); }
                ViewerOp::Close => { let _ = viewer.close(); }
                ViewerOp::Jump(page) => { viewer.jump_to(page); }
                ViewerOp::Navigate(action) => { viewer.apply(action); }
                ViewerOp::ToggleSpread => { viewer.toggle_spread(); }
                ViewerOp::ToggleCover => { viewer.toggle_cover(); }
                ViewerOp::ToggleDirection => { viewer.toggle_reading_direction(); }
            }
            prop_assert_eq!(viewer.page_count_opt(), NonZeroUsize::new(viewer.page_count()));
        }
    }
}

#[test]
fn install_opened_returns_superseded_session() {
    let mut state = ViewerState::new();
    let mut opened = OpenedBook {
        session: SessionId::for_test(1),
        id: BookId::new("first"),
        page_count: 3,
        skipped: 0,
        listing_truncated: false,
        is_dir: true,
    };
    assert_eq!(state.install_opened(&opened), None);
    let previous = opened.session;
    opened.session = SessionId::for_test(2);
    assert_eq!(state.install_opened(&opened), Some(previous));
}

#[test]
fn classify_spread_reports_miss_then_hit() {
    use crate::backend::fake::{Call, FakeBackend};
    let backend = FakeBackend::new();
    let mut state = double_state();
    state.set_cover_mode(CoverMode::Paired);
    state.install_test_book(2);
    let session = state.session().unwrap();
    let slots = state.classify_spread(backend.as_ref()).unwrap();
    assert!(slots.leading.1.is_none());
    assert!(slots.trailing.unwrap().1.is_none());
    let image = Arc::new(DecodedImage::new(vec![0; 4], 1, 1).unwrap());
    for page in 0..2 {
        backend.set_cached(session, page, image.clone());
    }
    let slots = state.classify_spread(backend.as_ref()).unwrap();
    assert!(Arc::ptr_eq(&slots.leading.1.unwrap(), &image));
    assert!(Arc::ptr_eq(&slots.trailing.unwrap().1.unwrap(), &image));
    assert_eq!(
        backend.calls(),
        vec![
            Call::CachedPage(session, 0),
            Call::CachedPage(session, 1),
            Call::CachedPage(session, 0),
            Call::CachedPage(session, 1)
        ]
    );
}
