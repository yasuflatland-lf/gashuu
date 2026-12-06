use super::*;
use crate::dialog_session::{DialogScope, DialogSession};
use crate::viewport::ViewportState;
use gashuu_core::{CoverMode, FitMode, ReadingDirection, SpreadMode};
use std::path::Path;

fn leave_point_service(
    state: &Rc<RefCell<ViewerState>>,
    runtime: &RuntimeView,
    dialog_session: &Rc<RefCell<DialogSession>>,
    settings: &Rc<RefCell<Settings>>,
    library: &Rc<RefCell<Library>>,
) -> LeavePointService {
    LeavePointService::new(
        Rc::clone(state),
        runtime.clone(),
        Rc::clone(dialog_session),
        Rc::clone(settings),
        Rc::clone(library),
        Rc::new(None),
    )
}

struct SuspendFixture {
    _dir: tempfile::TempDir,
    book_id: BookId,
    state: Rc<RefCell<ViewerState>>,
    runtime: RuntimeView,
    session: Rc<RefCell<DialogSession>>,
    settings: Rc<RefCell<Settings>>,
    library: Rc<RefCell<Library>>,
}

impl SuspendFixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        for page in 0..10 {
            std::fs::write(dir.path().join(format!("{page}.png")), []).unwrap();
        }
        let settings = Rc::new(RefCell::new(Settings::default()));
        let state = Rc::new(RefCell::new(ViewerState::from_settings(&settings.borrow())));
        state.borrow_mut().open_path(dir.path()).unwrap();
        assert!(state.borrow_mut().jump_to(7));
        state
            .borrow_mut()
            .set_reading_direction(ReadingDirection::Ltr);
        let book_id = state.borrow().open_book().unwrap().clone();
        let viewport = Rc::new(RefCell::new(ViewportState::from_settings(
            &settings.borrow(),
        )));
        let runtime = RuntimeView::new(Rc::clone(&state), Rc::clone(&viewport));
        let session = Rc::new(RefCell::new(DialogSession::new()));
        let mut value = Library::new();
        assert!(value.add(book_id.clone(), "book".into()).is_some());
        value.set_overrides(
            &book_id,
            ViewOverride::differences_from(runtime.current(), settings.borrow().view_defaults()),
        );
        Self {
            _dir: dir,
            book_id,
            state,
            runtime,
            session,
            settings,
            library: Rc::new(RefCell::new(value)),
        }
    }
    fn persist(&self, route: ViewModeRoute) -> String {
        let mut saved = String::new();
        leave_point_service(
            &self.state,
            &self.runtime,
            &self.session,
            &self.settings,
            &self.library,
        )
        .persist_with(route, |library| {
            saved = library.to_json().unwrap();
            Ok(())
        })
        .unwrap();
        saved
    }
    fn open_dialog(&self, scope: DialogScope) {
        self.session
            .borrow_mut()
            .open(scope, &self.runtime, &self.settings);
    }
}

#[test]
fn suspend_without_dialog_matches_app_exit() {
    let f = SuspendFixture::new();
    f.state.borrow_mut().set_spread_mode(SpreadMode::Single);
    let before = f.library.borrow().to_json().unwrap();
    let suspend = f.persist(ViewModeRoute::Suspend);
    let settings = f.settings.borrow().view_defaults();
    *f.library.borrow_mut() = Library::from_json(&before).unwrap();
    assert_eq!(suspend, f.persist(ViewModeRoute::AppExit));
    assert_eq!(settings, f.settings.borrow().view_defaults());
    assert_eq!(stored_resume(&f.library.borrow(), &f.book_id), 7);
}

fn assert_suspend_dialog(scope: DialogScope) {
    let f = SuspendFixture::new();
    let overrides = f.library.borrow().overrides_for(&f.book_id);
    let settings = f.settings.borrow().view_defaults();
    f.open_dialog(scope);
    if scope == DialogScope::Viewer {
        f.state.borrow_mut().set_spread_mode(SpreadMode::Single);
    }
    let runtime = f.runtime.current();
    let saved = f.persist(ViewModeRoute::Suspend);
    let saved = Library::from_json(&saved).unwrap();
    assert_eq!(stored_resume(&saved, &f.book_id), 7);
    assert_eq!(saved.overrides_for(&f.book_id), overrides);
    assert_eq!(f.settings.borrow().view_defaults(), settings);
    assert_eq!(f.session.borrow().scope(), Some(scope));
    assert_eq!(f.runtime.current(), runtime);
    if scope == DialogScope::Library {
        assert_eq!(runtime, settings);
    }
}

#[test]
fn suspend_with_library_dialog_writes_position_only() {
    assert_suspend_dialog(DialogScope::Library);
}
#[test]
fn suspend_with_viewer_dialog_writes_position_only() {
    assert_suspend_dialog(DialogScope::Viewer);
}

#[test]
fn suspend_then_dialog_close_equals_dialog_close_alone() {
    let f = SuspendFixture::new();
    let initial = f.library.borrow().to_json().unwrap();
    f.open_dialog(DialogScope::Library);
    f.state.borrow_mut().set_spread_mode(SpreadMode::Single);
    f.persist(ViewModeRoute::Suspend);
    f.session.borrow_mut().end(&f.runtime, &f.settings);
    f.persist(ViewModeRoute::DialogClosedOnLibrary);
    let overrides = f.library.borrow().overrides_for(&f.book_id);
    let settings = f.settings.borrow().view_defaults();
    assert_eq!(stored_resume(&f.library.borrow(), &f.book_id), 7);
    *f.library.borrow_mut() = Library::from_json(&initial).unwrap();
    *f.settings.borrow_mut() = Settings::default();
    f.open_dialog(DialogScope::Library);
    f.state.borrow_mut().set_spread_mode(SpreadMode::Single);
    f.session.borrow_mut().end(&f.runtime, &f.settings);
    f.persist(ViewModeRoute::DialogClosedOnLibrary);
    assert_eq!(f.library.borrow().overrides_for(&f.book_id), overrides);
    assert_eq!(f.settings.borrow().view_defaults(), settings);
    assert_eq!(stored_resume(&f.library.borrow(), &f.book_id), 0);
}

#[test]
fn suspend_is_idempotent() {
    let f = SuspendFixture::new();
    assert_eq!(
        f.persist(ViewModeRoute::Suspend),
        f.persist(ViewModeRoute::Suspend)
    );
}

#[test]
fn reconcile_writes_runtime_modes_into_settings() {
    // Runtime state is the single source of truth: set the three ViewerState
    // modes and the viewport's fit to NON-default values...
    let mut state = ViewerState::new();
    let _ = state.set_reading_direction(ReadingDirection::Ltr);
    let _ = state.set_spread_mode(SpreadMode::Double);
    let _ = state.set_cover_mode(CoverMode::Paired);
    let mut viewport = ViewportState::from_settings(&Settings::default());
    viewport.set_fit(FitMode::Actual);

    // NON-mirrored fields set to NON-default via setters to prove reconcile
    // touches only the four.
    let mut settings = Settings::default();
    settings.set_prefetch_radius(4);
    settings.set_cache_capacity(99);
    settings.set_track_recent_sources(true);
    settings.set_allow_rar_archives(false);
    let runtime = RuntimeView::new(
        Rc::new(RefCell::new(state)),
        Rc::new(RefCell::new(viewport)),
    );
    runtime.store_as_global(&mut settings);

    // The four mirrored fields now match the runtime; defaults (Rtl/Auto/Standalone/
    // Width) all differ from the values set above, so this can't pass vacuously.
    assert_eq!(
        settings.view_defaults().reading_direction,
        ReadingDirection::Ltr
    );
    assert_eq!(settings.view_defaults().spread_mode, SpreadMode::Double);
    assert_eq!(settings.view_defaults().cover_mode, CoverMode::Paired);
    assert_eq!(settings.view_defaults().fit_mode, FitMode::Actual);
    // ...and the unrelated persisted fields are left untouched.
    assert_eq!(settings.cache_config().capacity(), 99);
    assert_eq!(settings.cache_config().radius(), 4);
    assert!(settings.track_recent_sources());
    assert!(!settings.archive_policy().allow_rar);
}

// ---- current_book_name (#71 title-bar) -------------------------------

#[test]
fn current_book_name_empty_after_failed_open() {
    // Bug guard: a FAILED open must leave the title-bar name empty. `current_book_name`
    // reads authoritative `open_book()` (None after a failed open), never the dialog path.
    let state = Rc::new(RefCell::new(ViewerState::new()));
    // Sanity: blank before any open.
    assert_eq!(current_book_name(&state), "");
    // A nonexistent path makes `open_path` return Err before `set_source`,
    // so `open_book()` stays None and the derived name stays empty.
    let _ = state
        .borrow_mut()
        .open_path(Path::new("/nonexistent_gashuu_title_guard"));
    assert_eq!(
        current_book_name(&state),
        "",
        "a failed open must not set a title-bar name"
    );
}

#[test]
fn current_book_name_is_folder_name_after_successful_open() {
    // A SUCCESSFUL folder open derives the directory name from canonical `open_book()`.
    // Uses a real temp dir (an empty folder opens fine as a FolderSource).
    let dir = std::env::temp_dir().join(format!("gashuu_title_ok_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let leaf = dir
        .file_name()
        .expect("temp dir has a name")
        .to_string_lossy()
        .into_owned();

    let state = Rc::new(RefCell::new(ViewerState::new()));
    state
        .borrow_mut()
        .open_path(&dir)
        .expect("open_path on a real directory must succeed");
    assert_eq!(
        current_book_name(&state),
        leaf,
        "a successful folder open shows the folder's directory name"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

// ---- position_to_write_back (PR-R) ------------------------------------

#[test]
fn position_write_back_preserves_the_book_and_page() {
    let book = BookId::new("/manga/book.cbz");
    for open in [None, Some(&book)] {
        for page in [0, 7, usize::MAX] {
            assert_eq!(
                position_to_write_back(open, page),
                open.cloned().map(|id| (id, page))
            );
        }
    }
}

#[test]
fn staged_write_back_persists_finished_index_for_final_double_paired_spread() {
    let root = tempfile::tempdir().expect("tempdir");
    let book = root.path().join("book");
    std::fs::create_dir(&book).expect("create book");
    for page in 0..10 {
        std::fs::write(book.join(format!("{page}.png")), []).expect("write page");
    }

    let mut settings = Settings::default();
    settings.set_view_defaults(ResolvedView {
        spread_mode: SpreadMode::Double,
        cover_mode: CoverMode::Paired,
        ..Default::default()
    });
    let mut runtime = ViewerState::from_settings(&settings);
    runtime.open_path(&book).expect("open test book");
    assert!(runtime.jump_to(8));
    assert_eq!(runtime.index(), 8);
    let canonical = runtime
        .open_book()
        .expect("open file after successful open")
        .clone();

    let mut library_value = Library::new();
    assert!(library_value
        .add(canonical.clone(), "book".into())
        .is_some());
    let state = Rc::new(RefCell::new(runtime));
    let library = Rc::new(RefCell::new(library_value));

    stage_position_write_back(&state, &library);

    assert_eq!(stored_resume(&library.borrow(), &canonical), 9);
}

// ---- view_override_to_write_back (per-book overrides) ------------------

#[test]
fn leaving_a_book_at_the_global_defaults_writes_no_override() {
    let root = tempfile::tempdir().expect("tempdir");
    let book = root.path().join("book");
    std::fs::create_dir(&book).expect("create book");

    let mut global = Settings::default();
    global.set_view_defaults(ResolvedView {
        reading_direction: ReadingDirection::Ltr,
        spread_mode: SpreadMode::Double,
        cover_mode: CoverMode::Paired,
        fit_mode: FitMode::Actual,
    });
    let mut runtime = ViewerState::from_settings(&global);
    runtime.open_path(&book).expect("open test book");
    let canonical = runtime
        .open_book()
        .expect("open file after successful open")
        .clone();
    let state = Rc::new(RefCell::new(runtime));
    let viewport = Rc::new(RefCell::new(ViewportState::from_settings(&global)));
    let runtime = RuntimeView::new(Rc::clone(&state), Rc::clone(&viewport));
    let settings = Rc::new(RefCell::new(global));
    let mut library_value = Library::new();
    assert!(library_value
        .add(canonical.clone(), "book".into())
        .is_some());
    let library = Rc::new(RefCell::new(library_value));
    let dialog_session = Rc::new(RefCell::new(DialogSession::new()));

    leave_point_service(&state, &runtime, &dialog_session, &settings, &library)
        .persist_with(ViewModeRoute::LeaveViewer, |_| Ok(()))
        .expect("persist leave point");

    let staged = library.borrow().overrides_for(&canonical);
    assert!(
        staged.is_empty(),
        "leaving without changing the global-seeded runtime must keep every field inherited; \
             got {staged:?}"
    );
    let json = library.borrow().to_json().expect("serialize library");
    assert!(
        !json.contains("\"overrides\""),
        "an empty override must not emit an overrides key: {json}"
    );
}

#[test]
fn a_book_at_the_global_value_follows_a_later_global_change() {
    let root = tempfile::tempdir().expect("tempdir");
    let book = root.path().join("book");
    std::fs::create_dir(&book).expect("create book");

    let mut initial_global = Settings::default();
    initial_global.set_view_defaults(ResolvedView {
        reading_direction: ReadingDirection::Rtl,
        spread_mode: SpreadMode::Double,
        cover_mode: CoverMode::Paired,
        fit_mode: FitMode::Actual,
    });
    let mut runtime = ViewerState::from_settings(&initial_global);
    runtime.open_path(&book).expect("open test book");
    let canonical = runtime
        .open_book()
        .expect("open file after successful open")
        .clone();
    let state = Rc::new(RefCell::new(runtime));
    let viewport = Rc::new(RefCell::new(ViewportState::from_settings(&initial_global)));
    let runtime = RuntimeView::new(Rc::clone(&state), Rc::clone(&viewport));
    let settings = Rc::new(RefCell::new(initial_global));
    let mut library_value = Library::new();
    assert!(library_value
        .add(canonical.clone(), "book".into())
        .is_some());
    let library = Rc::new(RefCell::new(library_value));
    let dialog_session = Rc::new(RefCell::new(DialogSession::new()));

    leave_point_service(&state, &runtime, &dialog_session, &settings, &library)
        .persist_with(ViewModeRoute::LeaveViewer, |_| Ok(()))
        .expect("persist leave point");
    assert!(library.borrow().overrides_for(&canonical).is_empty());

    settings.borrow_mut().set_view_defaults(ResolvedView {
        reading_direction: ReadingDirection::Ltr,
        spread_mode: SpreadMode::Single,
        cover_mode: CoverMode::Standalone,
        fit_mode: FitMode::Whole,
    });
    // Opening a book resolves its stored override against the settings in
    // force at that time; exercise that same reopen boundary directly.
    let reopened = library
        .borrow()
        .overrides_for(&canonical)
        .resolve(settings.borrow().view_defaults());

    assert_eq!(
        reopened,
        ResolvedView {
            reading_direction: ReadingDirection::Ltr,
            spread_mode: SpreadMode::Single,
            cover_mode: CoverMode::Standalone,
            fit_mode: FitMode::Whole,
        }
    );
}

#[test]
fn an_explicitly_different_mode_survives_a_global_change() {
    let root = tempfile::tempdir().expect("tempdir");
    let book = root.path().join("book");
    std::fs::create_dir(&book).expect("create book");

    let mut initial_global = Settings::default();
    initial_global.set_view_defaults(ResolvedView {
        reading_direction: ReadingDirection::Rtl,
        spread_mode: SpreadMode::Double,
        cover_mode: CoverMode::Paired,
        fit_mode: FitMode::Actual,
    });
    let mut runtime = ViewerState::from_settings(&initial_global);
    runtime.set_spread_mode(SpreadMode::Single);
    runtime.open_path(&book).expect("open test book");
    let canonical = runtime
        .open_book()
        .expect("open file after successful open")
        .clone();
    let state = Rc::new(RefCell::new(runtime));
    let viewport = Rc::new(RefCell::new(ViewportState::from_settings(&initial_global)));
    let runtime = RuntimeView::new(Rc::clone(&state), Rc::clone(&viewport));
    let settings = Rc::new(RefCell::new(initial_global));
    let mut library_value = Library::new();
    assert!(library_value
        .add(canonical.clone(), "book".into())
        .is_some());
    let library = Rc::new(RefCell::new(library_value));
    let dialog_session = Rc::new(RefCell::new(DialogSession::new()));

    leave_point_service(&state, &runtime, &dialog_session, &settings, &library)
        .persist_with(ViewModeRoute::LeaveViewer, |_| Ok(()))
        .expect("persist leave point");
    assert_eq!(
        library.borrow().overrides_for(&canonical),
        ViewOverride {
            reading_direction: None,
            spread_mode: Some(SpreadMode::Single),
            cover_mode: None,
            fit_mode: None,
        }
    );

    settings.borrow_mut().set_view_defaults(ResolvedView {
        reading_direction: ReadingDirection::Ltr,
        spread_mode: SpreadMode::Auto,
        cover_mode: CoverMode::Standalone,
        fit_mode: FitMode::Whole,
    });
    let reopened = library
        .borrow()
        .overrides_for(&canonical)
        .resolve(settings.borrow().view_defaults());

    assert_eq!(
        reopened,
        ResolvedView {
            reading_direction: ReadingDirection::Ltr,
            spread_mode: SpreadMode::Single,
            cover_mode: CoverMode::Standalone,
            fit_mode: FitMode::Whole,
        },
        "the explicit spread survives while inherited fields follow the new global"
    );
}

#[test]
fn view_write_back_sets_exactly_the_non_inherited_fields() {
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

    let book = BookId::new("/manga/book.cbz");
    for &view in &views {
        for &global in &views {
            for inherit in [false, true] {
                assert_eq!(
                    view_override_to_write_back(None, view, global, inherit),
                    None
                );
                let (id, actual) =
                    view_override_to_write_back(Some(&book), view, global, inherit).unwrap();
                let expected = ViewOverride {
                    reading_direction: (!inherit
                        && view.reading_direction != global.reading_direction)
                        .then_some(view.reading_direction),
                    spread_mode: (!inherit && view.spread_mode != global.spread_mode)
                        .then_some(view.spread_mode),
                    cover_mode: (!inherit && view.cover_mode != global.cover_mode)
                        .then_some(view.cover_mode),
                    fit_mode: (!inherit && view.fit_mode != global.fit_mode)
                        .then_some(view.fit_mode),
                };
                assert_eq!(id, book);
                assert_eq!(
                    actual, expected,
                    "view={view:?}, global={global:?}, inherit={inherit}"
                );
                assert_eq!(actual.resolve(global), if inherit { global } else { view });
            }
        }
    }
}

// ---- inherit-pending guard (#415: reset-to-global undone on close) -----

#[test]
fn view_override_write_back_returns_empty_while_inherit_pending_even_when_view_differs() {
    // CX repro: a book is open AND was just "reset to global" (inherit_pending),
    // so the write-back on dialog close must keep the override EMPTY (inherit),
    // even though every current runtime mode differs from global.
    let path = BookId::new("/manga/book.cbz");
    let mut global = Settings::default();
    global.set_view_defaults(ResolvedView {
        reading_direction: ReadingDirection::Ltr,
        spread_mode: SpreadMode::Single,
        cover_mode: CoverMode::Standalone,
        fit_mode: FitMode::Whole,
    });
    let view = ResolvedView {
        reading_direction: ReadingDirection::Rtl,
        spread_mode: SpreadMode::Double,
        cover_mode: CoverMode::Paired,
        fit_mode: FitMode::Actual,
    };
    let global = global.view_defaults();
    assert_eq!(
        view_override_to_write_back(Some(&path), view, global, true),
        Some((path.clone(), ViewOverride::none()))
    );
    assert_eq!(
        view_override_to_write_back(Some(&path), view, global, false),
        Some((
            path,
            ViewOverride {
                reading_direction: Some(ReadingDirection::Rtl),
                spread_mode: Some(SpreadMode::Double),
                cover_mode: Some(CoverMode::Paired),
                fit_mode: Some(FitMode::Actual),
            }
        ))
    );
}

#[test]
fn view_override_to_write_back_pins_when_flag_cleared_after_reset() {
    // Regression case: after reset the user changes a mode again, which clears
    // inherit_pending; the write-back must then re-create the differing field
    // (the guard does not block re-selection).
    let path = BookId::new("/manga/book.cbz");
    let mut global = Settings::default();
    global.set_view_defaults(ResolvedView {
        reading_direction: ReadingDirection::Rtl,
        spread_mode: SpreadMode::Single,
        cover_mode: CoverMode::Standalone,
        fit_mode: FitMode::Whole,
    });
    let (_, ov) = view_override_to_write_back(
        Some(&path),
        ResolvedView {
            reading_direction: ReadingDirection::Ltr,
            spread_mode: SpreadMode::Single,
            cover_mode: CoverMode::Standalone,
            fit_mode: FitMode::Whole,
        },
        global.view_defaults(),
        false,
    )
    .expect("open file => write-back tuple");
    assert!(!ov.is_empty(), "a cleared flag must pin the runtime modes");
    assert_eq!(ov.reading_direction, Some(ReadingDirection::Ltr));
    assert_eq!(ov.spread_mode, None);
    assert_eq!(ov.cover_mode, None);
    assert_eq!(ov.fit_mode, None);
}

#[test]
fn write_back_after_reset_then_fit_change_pins_the_runtime() {
    let root = tempfile::tempdir().expect("tempdir");
    let book = root.path().join("book");
    std::fs::create_dir(&book).expect("create book");

    let mut settings = Settings::default();
    settings.set_view_defaults(ResolvedView {
        reading_direction: ReadingDirection::Rtl,
        spread_mode: SpreadMode::Double,
        cover_mode: CoverMode::Paired,
        fit_mode: FitMode::Actual,
    });
    let settings = Rc::new(RefCell::new(settings));
    let state = Rc::new(RefCell::new(ViewerState::new()));
    state.borrow_mut().open_path(&book).expect("open test book");
    let canonical = state
        .borrow()
        .open_book()
        .expect("open file after successful open")
        .clone();
    let viewport = Rc::new(RefCell::new(ViewportState::from_settings(
        &settings.borrow(),
    )));
    let runtime = RuntimeView::new(Rc::clone(&state), Rc::clone(&viewport));
    let mut library_value = Library::new();
    assert!(library_value
        .add(canonical.clone(), "book".into())
        .is_some());
    let library = Rc::new(RefCell::new(library_value));
    let dialog_session = Rc::new(RefCell::new(DialogSession::new()));

    dialog_session
        .borrow_mut()
        .reset_to_global(&runtime, &settings);
    viewport.borrow_mut().set_fit(FitMode::Whole);
    leave_point_service(&state, &runtime, &dialog_session, &settings, &library)
        .persist_with(ViewModeRoute::LeaveViewer, |_| Ok(()))
        .expect("persist leave point");

    assert_eq!(
        library.borrow().overrides_for(&canonical),
        ViewOverride {
            // Reset installed the globals and the fit change disarmed its
            // guard, so only that choice is persisted and survives reopen.
            reading_direction: None,
            spread_mode: None,
            cover_mode: None,
            fit_mode: Some(FitMode::Whole),
        }
    );
}

#[test]
fn write_back_right_after_reset_is_empty() {
    let root = tempfile::tempdir().expect("tempdir");
    let book = root.path().join("book");
    std::fs::create_dir(&book).expect("create book");

    let mut settings = Settings::default();
    settings.set_view_defaults(ResolvedView {
        reading_direction: ReadingDirection::Rtl,
        spread_mode: SpreadMode::Double,
        cover_mode: CoverMode::Paired,
        fit_mode: FitMode::Actual,
    });
    let settings = Rc::new(RefCell::new(settings));
    let state = Rc::new(RefCell::new(ViewerState::new()));
    state.borrow_mut().open_path(&book).expect("open test book");
    let canonical = state
        .borrow()
        .open_book()
        .expect("open file after successful open")
        .clone();
    let viewport = Rc::new(RefCell::new(ViewportState::from_settings(
        &settings.borrow(),
    )));
    let runtime = RuntimeView::new(Rc::clone(&state), Rc::clone(&viewport));
    let mut library_value = Library::new();
    assert!(library_value
        .add(canonical.clone(), "book".into())
        .is_some());
    let library = Rc::new(RefCell::new(library_value));
    let dialog_session = Rc::new(RefCell::new(DialogSession::new()));

    dialog_session
        .borrow_mut()
        .reset_to_global(&runtime, &settings);
    leave_point_service(&state, &runtime, &dialog_session, &settings, &library)
        .persist_with(ViewModeRoute::LeaveViewer, |_| Ok(()))
        .expect("persist leave point");

    // Pins the observable outcome; the helper unit test pins the guard itself.
    assert_eq!(
        library.borrow().overrides_for(&canonical),
        ViewOverride::none()
    );
}

#[test]
fn library_dialog_global_edit_after_reset_keeps_override_empty_on_leave() {
    // #414/#415 end-to-end: after a reset, editing a GLOBAL default from the
    // Library-screen dialog must not re-pin the book. The session snapshot
    // restores the reset-installed runtime at `end()`, so the derived
    // predicate still matches and the override stays EMPTY.
    let root = tempfile::tempdir().expect("tempdir");
    let book = root.path().join("book");
    std::fs::create_dir(&book).expect("create book");

    let mut settings = Settings::default();
    settings.set_view_defaults(ResolvedView {
        reading_direction: ReadingDirection::Rtl,
        spread_mode: SpreadMode::Double,
        cover_mode: CoverMode::Paired,
        fit_mode: FitMode::Actual,
    });
    let settings = Rc::new(RefCell::new(settings));
    let state = Rc::new(RefCell::new(ViewerState::new()));
    state.borrow_mut().open_path(&book).expect("open test book");
    let canonical = state
        .borrow()
        .open_book()
        .expect("open file after successful open")
        .clone();
    let viewport = Rc::new(RefCell::new(ViewportState::from_settings(
        &settings.borrow(),
    )));
    let runtime = RuntimeView::new(Rc::clone(&state), Rc::clone(&viewport));
    let mut library_value = Library::new();
    assert!(library_value
        .add(canonical.clone(), "book".into())
        .is_some());
    let library = Rc::new(RefCell::new(library_value));
    let dialog_session = Rc::new(RefCell::new(DialogSession::new()));

    dialog_session
        .borrow_mut()
        .reset_to_global(&runtime, &settings);
    dialog_session
        .borrow_mut()
        .open(DialogScope::Library, &runtime, &settings);
    state.borrow_mut().set_spread_mode(SpreadMode::Single);
    dialog_session.borrow_mut().end(&runtime, &settings);
    leave_point_service(&state, &runtime, &dialog_session, &settings, &library)
        .persist_with(ViewModeRoute::LeaveViewer, |_| Ok(()))
        .expect("persist leave point");

    assert_eq!(
        library.borrow().overrides_for(&canonical),
        ViewOverride::none()
    );
}

#[test]
fn library_close_writes_global_once_and_idempotently() {
    let root = tempfile::tempdir().expect("tempdir");
    let book = root.path().join("book");
    std::fs::create_dir(&book).expect("create book");
    let mut settings = Settings::default();
    settings.set_view_defaults(ResolvedView {
        reading_direction: ReadingDirection::Rtl,
        spread_mode: SpreadMode::Double,
        cover_mode: CoverMode::Paired,
        fit_mode: FitMode::Actual,
    });
    let settings = Rc::new(RefCell::new(settings));
    let book_view = ResolvedView {
        reading_direction: ReadingDirection::Ltr,
        spread_mode: SpreadMode::Single,
        cover_mode: CoverMode::Standalone,
        fit_mode: FitMode::Whole,
    };
    let edited_global = ResolvedView {
        reading_direction: ReadingDirection::Rtl,
        spread_mode: SpreadMode::Auto,
        cover_mode: CoverMode::Paired,
        fit_mode: FitMode::Width,
    };
    let state = Rc::new(RefCell::new(ViewerState::new()));
    state.borrow_mut().open_path(&book).expect("open test book");
    let viewport = Rc::new(RefCell::new(ViewportState::from_settings(
        &settings.borrow(),
    )));
    let runtime = RuntimeView::new(Rc::clone(&state), Rc::clone(&viewport));
    runtime.apply(book_view);
    let mut library_value = Library::new();
    let canonical = state
        .borrow()
        .open_book()
        .expect("open file after successful open")
        .clone();
    assert!(library_value.add(canonical, "book".into()).is_some());
    let library = Rc::new(RefCell::new(library_value));
    let dialog_session = Rc::new(RefCell::new(DialogSession::new()));

    dialog_session
        .borrow_mut()
        .open(DialogScope::Library, &runtime, &settings);
    runtime.apply(edited_global);
    leave_point_service(&state, &runtime, &dialog_session, &settings, &library)
        .persist_with(ViewModeRoute::DialogClosedOnLibrary, |_| Ok(()))
        .expect("persist library dialog close");
    dialog_session.borrow_mut().end(&runtime, &settings);

    let settings = settings.borrow();
    assert_eq!(
        settings.view_defaults().reading_direction,
        edited_global.reading_direction
    );
    assert_eq!(
        settings.view_defaults().spread_mode,
        edited_global.spread_mode
    );
    assert_eq!(
        settings.view_defaults().cover_mode,
        edited_global.cover_mode
    );
    assert_eq!(settings.view_defaults().fit_mode, edited_global.fit_mode);
    assert_eq!(runtime.current(), book_view);
}

#[test]
fn exit_with_library_dialog_open_persists_the_books_own_modes() {
    let root = tempfile::tempdir().expect("tempdir");
    let book = root.path().join("book");
    std::fs::create_dir(&book).expect("create book");

    let mut settings = Settings::default();
    settings.set_view_defaults(ResolvedView {
        reading_direction: ReadingDirection::Rtl,
        spread_mode: SpreadMode::Double,
        cover_mode: CoverMode::Paired,
        fit_mode: FitMode::Actual,
    });
    let settings = Rc::new(RefCell::new(settings));
    let state = Rc::new(RefCell::new(ViewerState::new()));
    state.borrow_mut().open_path(&book).expect("open test book");
    let canonical = state
        .borrow()
        .open_book()
        .expect("open file after successful open")
        .clone();
    let viewport = Rc::new(RefCell::new(ViewportState::from_settings(
        &settings.borrow(),
    )));
    let runtime = RuntimeView::new(Rc::clone(&state), Rc::clone(&viewport));
    runtime.apply(ResolvedView {
        reading_direction: ReadingDirection::Ltr,
        spread_mode: SpreadMode::Single,
        cover_mode: CoverMode::Standalone,
        fit_mode: FitMode::Whole,
    });
    let mut library_value = Library::new();
    assert!(library_value
        .add(canonical.clone(), "book".into())
        .is_some());
    let library = Rc::new(RefCell::new(library_value));
    let dialog_session = Rc::new(RefCell::new(DialogSession::new()));

    dialog_session
        .borrow_mut()
        .open(DialogScope::Library, &runtime, &settings);
    dialog_session.borrow_mut().end(&runtime, &settings);
    leave_point_service(&state, &runtime, &dialog_session, &settings, &library)
        .persist_with(ViewModeRoute::AppExit, |_| Ok(()))
        .expect("persist leave point");

    assert_eq!(
        library.borrow().overrides_for(&canonical),
        ViewOverride {
            reading_direction: Some(ReadingDirection::Ltr),
            spread_mode: Some(SpreadMode::Single),
            cover_mode: Some(CoverMode::Standalone),
            fit_mode: Some(FitMode::Whole),
        }
    );
}

#[test]
fn leave_point_service_saves_once_and_preserves_route_matrix() {
    let routes = [
        ViewModeRoute::DialogClosedOnLibrary,
        ViewModeRoute::DialogClosedOnViewer,
        ViewModeRoute::LeaveViewer,
        ViewModeRoute::OpenDifferentBook,
        ViewModeRoute::AppExit,
    ];

    for route in routes {
        for book_open in [false, true] {
            let root = tempfile::tempdir().expect("tempdir");
            let book = root.path().join("book");
            std::fs::create_dir(&book).expect("create book");
            for page in 0..3 {
                std::fs::write(book.join(format!("{page}.png")), []).expect("write page");
            }

            let mut runtime = ViewerState::new();
            let mut library_value = Library::new();
            let canonical = if book_open {
                runtime.open_path(&book).expect("open test book");
                runtime.jump_to(2);
                let canonical = runtime
                    .open_book()
                    .expect("open file after successful open")
                    .clone();
                assert!(library_value
                    .add(canonical.clone(), "book".into())
                    .is_some());
                Some(canonical)
            } else {
                None
            };
            runtime.set_reading_direction(ReadingDirection::Ltr);
            runtime.set_spread_mode(SpreadMode::Single);
            runtime.set_cover_mode(CoverMode::Standalone);

            let mut initial_settings = Settings::default();
            initial_settings.set_view_defaults(ResolvedView {
                reading_direction: ReadingDirection::Rtl,
                spread_mode: SpreadMode::Double,
                cover_mode: CoverMode::Paired,
                fit_mode: FitMode::Actual,
            });
            let state = Rc::new(RefCell::new(runtime));
            let settings = Rc::new(RefCell::new(initial_settings));
            let viewport = Rc::new(RefCell::new(ViewportState::from_settings(
                &settings.borrow(),
            )));
            let runtime = RuntimeView::new(Rc::clone(&state), Rc::clone(&viewport));
            viewport.borrow_mut().set_fit(FitMode::Whole);
            let library = Rc::new(RefCell::new(library_value));
            let dialog_session = Rc::new(RefCell::new(DialogSession::new()));
            let save_count = std::cell::Cell::new(0);

            let result =
                leave_point_service(&state, &runtime, &dialog_session, &settings, &library)
                    .persist_with(route, |_| {
                        save_count.set(save_count.get() + 1);
                        Ok(())
                    });

            assert!(result.is_ok());
            assert_eq!(
                save_count.get(),
                1,
                "{route:?}, book_open={book_open}: exactly one save"
            );

            let writes_global = matches!(route, ViewModeRoute::DialogClosedOnLibrary)
                || matches!(route, ViewModeRoute::AppExit) && !book_open;
            let settings = settings.borrow();
            assert_eq!(
                settings.view_defaults().reading_direction,
                if writes_global {
                    ReadingDirection::Ltr
                } else {
                    ReadingDirection::Rtl
                },
                "{route:?}, book_open={book_open}: global direction"
            );
            assert_eq!(
                settings.view_defaults().spread_mode,
                if writes_global {
                    SpreadMode::Single
                } else {
                    SpreadMode::Double
                },
                "{route:?}, book_open={book_open}: global spread"
            );
            assert_eq!(
                settings.view_defaults().cover_mode,
                if writes_global {
                    CoverMode::Standalone
                } else {
                    CoverMode::Paired
                },
                "{route:?}, book_open={book_open}: global cover"
            );
            assert_eq!(
                settings.view_defaults().fit_mode,
                if writes_global {
                    FitMode::Whole
                } else {
                    FitMode::Actual
                },
                "{route:?}, book_open={book_open}: global fit"
            );
            drop(settings);

            if let Some(canonical) = canonical {
                let library = library.borrow();
                let writes_position = matches!(
                    route,
                    ViewModeRoute::LeaveViewer
                        | ViewModeRoute::OpenDifferentBook
                        | ViewModeRoute::AppExit
                );
                assert_eq!(
                    stored_resume(&library, &canonical),
                    if writes_position { 2 } else { 0 },
                    "{route:?}: position sink"
                );

                let writes_override = !matches!(route, ViewModeRoute::DialogClosedOnLibrary);
                let overrides = library.overrides_for(&canonical);
                assert_eq!(
                    overrides.reading_direction,
                    writes_override.then_some(ReadingDirection::Ltr),
                    "{route:?}: per-book direction"
                );
                assert_eq!(
                    overrides.spread_mode,
                    writes_override.then_some(SpreadMode::Single),
                    "{route:?}: per-book spread"
                );
                assert_eq!(
                    overrides.cover_mode,
                    writes_override.then_some(CoverMode::Standalone),
                    "{route:?}: per-book cover"
                );
                assert_eq!(
                    overrides.fit_mode,
                    writes_override.then_some(FitMode::Whole),
                    "{route:?}: per-book fit"
                );
            }
        }
    }
}
