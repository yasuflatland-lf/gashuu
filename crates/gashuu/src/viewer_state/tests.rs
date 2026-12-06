use super::*;
use gashuu_core::ResolvedView;

/// Build a Double-mode state (Standalone cover, Ltr) via `from_settings`,
/// since the mode fields are private.
fn double_state() -> ViewerState {
    let mut settings = Settings::default();
    settings.set_view_defaults(ResolvedView {
        reading_direction: ReadingDirection::Ltr,
        spread_mode: SpreadMode::Double,
        cover_mode: CoverMode::Standalone,
        ..Default::default()
    });
    ViewerState::from_settings(&settings)
}

#[test]
fn empty_state_shows_nothing() {
    let state = ViewerState::new();
    assert!(state.session().is_none());
    assert!(state.open_book().is_none());
    assert_eq!(state.page_count(), None);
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
    assert_eq!(state.page_count(), PageCount::new(3));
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

mod props {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        /// Web caches stay within the page and byte budgets with prefetch disabled, and desktop keeps the request.
        #[test]
        fn prop_web_cache_config_caps_capacity_disables_prefetch_and_caps_bytes(
            cap in 0usize..300,
            radius in 0usize..30,
            bytes in 0u64..=u64::MAX / 2,
        ) {
            let requested = CacheConfig::new(cap, radius).with_max_bytes(bytes);
            let web = platform_cache_config(requested, true);
            let expected = CacheConfig::new(requested.capacity().min(WEB_CACHE_CAPACITY), 0)
                .with_max_bytes(requested.max_bytes().min(WEB_MAX_CACHE_BYTES));
            prop_assert_eq!(web, expected);
            // Preserve the six-page limit pinned by the example this replaces.
            prop_assert_eq!(web.capacity(), requested.capacity().min(6));
            prop_assert_eq!(platform_cache_config(requested, false), requested);
        }
    }

    proptest::proptest! {
        /// Changing reading direction preserves the current page in every spread and cover mode.
        #[test]
        fn prop_changing_reading_direction_preserves_the_viewer_index(total in 1usize..40) {
            for spread_mode in [SpreadMode::Single, SpreadMode::Double, SpreadMode::Auto] {
                for cover_mode in [CoverMode::Standalone, CoverMode::Paired] {
                    for (direction, opposite) in [
                        (ReadingDirection::Ltr, ReadingDirection::Rtl),
                        (ReadingDirection::Rtl, ReadingDirection::Ltr),
                    ] {
                        let mut settings = Settings::default();
                        settings.set_view_defaults(ResolvedView {
                            reading_direction: direction,
                            spread_mode,
                            cover_mode,
                            ..Default::default()
                        });
                        let mut viewer = ViewerState::from_settings(&settings);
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
        /// The optional page count tracks the installed book through viewer operations.
        #[test]
        fn prop_page_count_matches_the_installed_book(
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
            let mut expected = None;
            prop_assert_eq!(viewer.page_count(), expected);
            for op in ops {
                match op {
                    ViewerOp::Open(count) => { viewer.install_test_book(count); expected = PageCount::new(count); }
                    ViewerOp::Close => { let _ = viewer.close(); expected = None; }
                    ViewerOp::Jump(page) => { viewer.jump_to(page); }
                    ViewerOp::Navigate(action) => { viewer.apply(action); }
                    ViewerOp::ToggleSpread => { viewer.toggle_spread(); }
                    ViewerOp::ToggleCover => { viewer.toggle_cover(); }
                    ViewerOp::ToggleDirection => { viewer.toggle_reading_direction(); }
                }
                prop_assert_eq!(viewer.page_count(), expected);
            }
        }
    }
}

#[test]
fn from_settings_copies_all_modes_and_cache_config() {
    let mut settings = Settings::default();
    settings.set_view_defaults(ResolvedView {
        reading_direction: ReadingDirection::Rtl,
        spread_mode: SpreadMode::Double,
        cover_mode: CoverMode::Paired,
        ..Default::default()
    });
    settings.set_prefetch_radius(2);
    settings.set_cache_capacity(11);
    let state = ViewerState::from_settings(&settings);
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
    // the scrubber chrome (`viewer_presenter.rs`) reads `preview_is_double` and nothing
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
    let mut settings = Settings::default();
    settings.set_view_defaults(ResolvedView {
        spread_mode: SpreadMode::Double,
        cover_mode: CoverMode::Paired,
        ..Default::default()
    });
    let mut state = ViewerState::from_settings(&settings);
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
    let mut settings = Settings::default();
    settings.set_view_defaults(ResolvedView {
        reading_direction: ReadingDirection::Rtl,
        spread_mode: SpreadMode::Double,
        cover_mode: CoverMode::Standalone,
        ..Default::default()
    });
    let mut state = ViewerState::from_settings(&settings);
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
    let mut settings = Settings::default();
    settings.set_view_defaults(ResolvedView {
        reading_direction: ReadingDirection::Ltr,
        spread_mode: SpreadMode::Auto,
        cover_mode: CoverMode::Standalone,
        ..Default::default()
    });
    ViewerState::from_settings(&settings)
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
fn close_returns_to_no_book_open_state() {
    // close() drops the source and reports the boot/no-folder shape (no source, zero
    // pages/index, open_book None, status NoFolder). Used by bulk-removal of the open book.
    let mut state = ViewerState::new();
    state.install_test_book(5);
    assert_eq!(state.page_count(), PageCount::new(5));
    assert!(state.session().is_some());

    let session = state.session();
    assert_eq!(state.close(), session);
    assert_eq!(state.page_count(), None, "page count zeroed on close");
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
    // so the NEXT open reuses them (RuntimeView::apply then overrides).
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
    assert_eq!(state.page_count(), None);
    assert!(state.open_book().is_none());
    assert_eq!(state.status_content().kind, StatusKind::NoFolder);
}

// ---- page_count() (DDD Wave 1) --------------------------------------

#[test]
fn install_opened_returns_superseded_session() {
    let mut state = ViewerState::new();
    let mut opened = OpenedBook {
        session: SessionId::for_test(1),
        id: BookId::new("first"),
        page_count: PageCount::new(3),
        skipped: 0,
        listing_truncated: false,
        is_dir: true,
    };
    assert_eq!(state.install_opened(&opened), None);
    assert!(state.jump_to(2));
    assert_eq!(state.index(), 2);
    let previous = opened.session;
    opened.session = SessionId::for_test(2);
    assert_eq!(state.install_opened(&opened), Some(previous));
    assert_eq!(state.index(), 0);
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
    assert!(slots.leading().1.is_none());
    assert!(slots.trailing().unwrap().1.is_none());
    let image = Arc::new(DecodedImage::new(vec![0; 4], 1, 1).unwrap());
    for page in 0..2 {
        backend.set_cached(session, page, image.clone());
    }
    let slots = state.classify_spread(backend.as_ref()).unwrap();
    assert!(Arc::ptr_eq(slots.leading().1.as_ref().unwrap(), &image));
    assert!(Arc::ptr_eq(
        slots.trailing().unwrap().1.as_ref().unwrap(),
        &image
    ));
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
