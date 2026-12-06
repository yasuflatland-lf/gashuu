use super::*;
use crate::open_book::opened;
use crate::viewport::ViewportState;
use gashuu_core::{
    CoverMode, FitMode, Library, ReadingDirection, ResolvedView, SpreadMode, ViewOverride,
};
use std::{cell::Cell, sync::Arc};

fn make_book_dir(parent: &std::path::Path, name: &str, pages: usize) -> std::path::PathBuf {
    let source = parent.join(name);
    std::fs::create_dir(&source).expect("create fixture book");
    for page in 0..pages {
        std::fs::write(source.join(format!("page{page:03}.png")), []).expect("write fixture page");
    }
    source
}

#[test]
fn dialog_must_close_before_open_only_with_an_active_session() {
    for (show_settings, scope, expected) in [
        (true, Some(DialogScope::Library), true),
        (true, Some(DialogScope::Viewer), true),
        (true, None, false),
        (false, Some(DialogScope::Library), false),
        (false, None, false),
    ] {
        assert_eq!(
            dialog_must_close_before_open(show_settings, scope),
            expected,
            "show_settings={show_settings}, scope={scope:?}"
        );
    }
}

#[test]
fn close_settings_dialog_if_active_invokes_the_close_handler_once() {
    let ui = crate::cover_loader::test_window();
    ui.set_show_settings(true);
    let settings = RefCell::new(Settings::default());
    let state = Rc::new(RefCell::new(ViewerState::new()));
    let viewport = Rc::new(RefCell::new(ViewportState::from_settings(
        &settings.borrow(),
    )));
    let runtime = RuntimeView::new(Rc::clone(&state), viewport);
    let dialog_session = Rc::new(RefCell::new(DialogSession::new()));
    dialog_session
        .borrow_mut()
        .open(DialogScope::Library, &runtime, &settings);
    let calls = Rc::new(Cell::new(0));
    ui.on_close_settings({
        let calls = Rc::clone(&calls);
        let dialog_session = Rc::clone(&dialog_session);
        move || {
            calls.set(calls.get() + 1);
            dialog_session.borrow_mut().end(&runtime, &settings);
        }
    });

    assert!(close_settings_dialog_if_active(&ui, &dialog_session));
    assert_eq!(calls.get(), 1);
    // The stub leaves the dialog visible to exercise the inactive-session guard.
    assert!(!close_settings_dialog_if_active(&ui, &dialog_session));
    assert_eq!(calls.get(), 1);
}

#[test]
fn closing_a_library_dialog_before_an_open_commits_globals_only() {
    use crate::view_sync::ViewModeRoute;

    let root = tempfile::tempdir().expect("tempdir");
    let first = make_book_dir(root.path(), "first", 3);
    let second = make_book_dir(root.path(), "second", 3);
    let (first_id, first_title) = crate::book_path::identify(&first, true).unwrap();
    let (second_id, second_title) = crate::book_path::identify(&second, true).unwrap();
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
    let incoming_override = ViewOverride {
        reading_direction: Some(ReadingDirection::Ltr),
        spread_mode: Some(SpreadMode::Double),
        cover_mode: Some(CoverMode::Paired),
        fit_mode: Some(FitMode::Actual),
    };
    let incoming_view = incoming_override.resolve(edited_global);
    let state = Rc::new(RefCell::new(ViewerState::new()));
    state.borrow_mut().open_path(&first).expect("open first");
    let viewport = Rc::new(RefCell::new(ViewportState::from_settings(
        &settings.borrow(),
    )));
    let runtime = RuntimeView::new(Rc::clone(&state), viewport);
    runtime.apply(book_view);
    let mut library_value = Library::new();
    assert!(library_value.add(first_id.clone(), first_title).is_some());
    assert!(library_value.add(second_id.clone(), second_title).is_some());
    assert!(library_value.set_overrides(&second_id, incoming_override));
    let library = Rc::new(RefCell::new(library_value));
    let dialog_session = Rc::new(RefCell::new(DialogSession::new()));
    let leave_point = Rc::new(crate::LeavePointService::new(
        Rc::clone(&state),
        runtime.clone(),
        Rc::clone(&dialog_session),
        Rc::clone(&settings),
        Rc::clone(&library),
        Rc::new(None),
    ));
    let open_book = open_book::OpenBookUseCase::new(
        Rc::clone(&state),
        Rc::clone(&settings),
        runtime.clone(),
        Rc::clone(&dialog_session),
        Rc::clone(&library),
        Rc::clone(&leave_point),
        Box::new(|_| Ok(())),
        Box::new(|_| Ok(())),
        crate::backend::fake::FakeBackend::new(),
        None,
        Arc::new(gashuu_core::NullThumbStore),
    );

    dialog_session
        .borrow_mut()
        .open(DialogScope::Library, &runtime, &settings);
    runtime.apply(edited_global);
    leave_point
        .persist_with(ViewModeRoute::DialogClosedOnLibrary, |_| Ok(()))
        .expect("persist Library dialog close");
    dialog_session.borrow_mut().end(&runtime, &settings);

    let (request, probe) = opened(&second);
    let outcome = end_session_and_apply_opened(
        &dialog_session,
        &runtime,
        &settings,
        &open_book,
        &request,
        probe,
    );

    assert!(matches!(outcome, open_book::OpenOutcome::Success { .. }));
    assert_eq!(settings.borrow().view_defaults(), edited_global);
    assert_eq!(
        library.borrow().overrides_for(&first_id),
        ViewOverride::differences_from(book_view, edited_global)
    );
    assert_eq!(runtime.current(), incoming_view);
    assert_eq!(
        library.borrow().overrides_for(&second_id),
        incoming_override
    );
    assert_eq!(dialog_session.borrow().scope(), None);
}

#[cfg(unix)]
#[test]
fn open_and_enter_non_utf8_path_does_not_dispatch() {
    use std::os::unix::ffi::OsStrExt;
    let backend = crate::backend::fake::FakeBackend::new();
    let ctrl = OpenController::new(backend.clone());
    let path = std::path::Path::new(std::ffi::OsStr::from_bytes(b"book\xff"));
    assert!(start_open(
        Default::default(),
        &ctrl,
        path,
        Default::default(),
        Default::default()
    )
    .is_err());
    assert!(backend.calls().is_empty());
}

/// Issue #535, path (b), pinned at the PRODUCTION call site: an open that lands
/// while a settings dialog opened on the Library screen is still up must persist
/// the OUTGOING book's own view modes, not the global-seeded scratchpad the
/// dialog installed. Deleting the `end()` call from `end_session_and_apply_opened`
/// stages the globals onto the outgoing book instead.
#[test]
fn open_finalize_with_a_library_dialog_open_persists_the_outgoing_books_own_modes() {
    let root = tempfile::tempdir().expect("tempdir");
    let first = make_book_dir(root.path(), "first", 3);
    let second = make_book_dir(root.path(), "second", 3);

    // Globals (G) and the outgoing book's own modes (B) differ in all four axes.
    let mut settings = Settings::default();
    settings.set_view_defaults(ResolvedView {
        reading_direction: ReadingDirection::Rtl,
        spread_mode: SpreadMode::Double,
        cover_mode: CoverMode::Paired,
        fit_mode: FitMode::Actual,
    });
    let settings = Rc::new(RefCell::new(settings));
    let state = Rc::new(RefCell::new(ViewerState::new()));
    state.borrow_mut().open_path(&first).expect("open first");
    let canonical = state
        .borrow()
        .open_book()
        .expect("open file after successful open")
        .clone();
    let viewport = Rc::new(RefCell::new(ViewportState::from_settings(
        &settings.borrow(),
    )));
    let runtime = RuntimeView::new(Rc::clone(&state), viewport);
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
    let leave_point = Rc::new(crate::LeavePointService::new(
        Rc::clone(&state),
        runtime.clone(),
        Rc::clone(&dialog_session),
        Rc::clone(&settings),
        Rc::clone(&library),
        Rc::new(None),
    ));
    // Hermetic: both persistence effects are injected no-ops, so nothing reaches
    // the process data directory.
    let open_book = open_book::OpenBookUseCase::new(
        Rc::clone(&state),
        Rc::clone(&settings),
        runtime.clone(),
        Rc::clone(&dialog_session),
        Rc::clone(&library),
        leave_point,
        Box::new(|_| Ok(())),
        Box::new(|_| Ok(())),
        crate::backend::fake::FakeBackend::new(),
        None,
        Arc::new(gashuu_core::NullThumbStore),
    );
    // The Library-screen dialog seeds the runtime with G, then the in-flight
    // open of the SECOND book lands.
    dialog_session
        .borrow_mut()
        .open(DialogScope::Library, &runtime, &settings);
    let (request, probe) = opened(&second);
    let outcome = end_session_and_apply_opened(
        &dialog_session,
        &runtime,
        &settings,
        &open_book,
        &request,
        probe,
    );

    assert!(matches!(outcome, open_book::OpenOutcome::Success { .. }));
    assert_eq!(
        library.borrow().overrides_for(&canonical),
        ViewOverride {
            reading_direction: Some(ReadingDirection::Ltr),
            spread_mode: Some(SpreadMode::Single),
            cover_mode: Some(CoverMode::Standalone),
            fit_mode: Some(FitMode::Whole),
        },
        "the outgoing book keeps its own modes, not the dialog's global scratchpad"
    );
    assert!(
        dialog_session.borrow().scope().is_none(),
        "the open-finalize path ends the session"
    );
}

#[test]
fn open_finalize_during_a_library_dialog_keeps_the_global_edit() {
    let root = tempfile::tempdir().expect("tempdir");
    let first = make_book_dir(root.path(), "first", 3);
    let second = make_book_dir(root.path(), "second", 3);
    let (first_canonical, first_title) = crate::book_path::identify(&first, true).unwrap();
    let (second_canonical, second_title) = crate::book_path::identify(&second, true).unwrap();

    // G, G', and B differ wherever the enum cardinality permits; B and G'
    // differ in all four axes so reconcile/restore order cannot pass by chance.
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
    let incoming_view = ResolvedView {
        reading_direction: ReadingDirection::Ltr,
        spread_mode: SpreadMode::Double,
        cover_mode: CoverMode::Paired,
        fit_mode: FitMode::Actual,
    };
    let state = Rc::new(RefCell::new(ViewerState::new()));
    state.borrow_mut().open_path(&first).expect("open first");
    let viewport = Rc::new(RefCell::new(ViewportState::from_settings(
        &settings.borrow(),
    )));
    let runtime = RuntimeView::new(Rc::clone(&state), viewport);
    runtime.apply(book_view);
    let mut library_value = Library::new();
    assert!(library_value
        .add(first_canonical.clone(), first_title)
        .is_some());
    assert!(library_value
        .add(second_canonical.clone(), second_title)
        .is_some());
    assert!(library_value.set_overrides(
        &second_canonical,
        ViewOverride {
            reading_direction: Some(incoming_view.reading_direction),
            spread_mode: Some(incoming_view.spread_mode),
            cover_mode: Some(incoming_view.cover_mode),
            fit_mode: Some(incoming_view.fit_mode),
        }
    ));
    let library = Rc::new(RefCell::new(library_value));
    let dialog_session = Rc::new(RefCell::new(DialogSession::new()));
    let leave_point = Rc::new(crate::LeavePointService::new(
        Rc::clone(&state),
        runtime.clone(),
        Rc::clone(&dialog_session),
        Rc::clone(&settings),
        Rc::clone(&library),
        Rc::new(None),
    ));
    let open_book = open_book::OpenBookUseCase::new(
        Rc::clone(&state),
        Rc::clone(&settings),
        runtime.clone(),
        Rc::clone(&dialog_session),
        Rc::clone(&library),
        leave_point,
        Box::new(|_| Ok(())),
        Box::new(|_| Ok(())),
        crate::backend::fake::FakeBackend::new(),
        None,
        Arc::new(gashuu_core::NullThumbStore),
    );

    dialog_session
        .borrow_mut()
        .open(DialogScope::Library, &runtime, &settings);
    runtime.apply(edited_global);
    let (request, probe) = opened(&second);
    let outcome = end_session_and_apply_opened(
        &dialog_session,
        &runtime,
        &settings,
        &open_book,
        &request,
        probe,
    );

    assert!(matches!(outcome, open_book::OpenOutcome::Success { .. }));
    assert_eq!(
        library.borrow().overrides_for(&first_canonical),
        ViewOverride {
            reading_direction: Some(book_view.reading_direction),
            spread_mode: Some(book_view.spread_mode),
            cover_mode: Some(book_view.cover_mode),
            fit_mode: Some(book_view.fit_mode),
        },
        "the outgoing book keeps its own view"
    );
    assert_eq!(
        runtime.current(),
        incoming_view,
        "the incoming book resolves its own override"
    );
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
}
