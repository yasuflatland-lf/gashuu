use super::*;
use crate::{
    backend, dialog_session::DialogScope, viewer_state::ViewerState, viewport::ViewportState,
};
use gashuu_core::{
    CoverMode, FitMode, LibraryStore, ReadingDirection, ResolvedView, SpreadMode, ViewOverride,
};
#[test]
fn stage_suspend_state_writes_once_each_and_never_ends_dialog() {
    let settings = Rc::new(RefCell::new(Settings::default()));
    let state = Rc::new(RefCell::new(ViewerState::new()));
    let viewport = Rc::new(RefCell::new(ViewportState::from_settings(
        &settings.borrow(),
    )));
    let runtime = RuntimeView::new(Rc::clone(&state), viewport);
    let session = Rc::new(RefCell::new(DialogSession::new()));
    let library = Rc::new(RefCell::new(Library::new()));
    let store = Rc::new(None);
    let covers =
        cover_loader::CoverController::new(backend::fake::FakeBackend::new(), Rc::clone(&settings));
    let leave_point = LeavePointService::new(
        Rc::clone(&state),
        runtime.clone(),
        Rc::clone(&session),
        Rc::clone(&settings),
        Rc::clone(&library),
        Rc::clone(&store),
    );
    session
        .borrow_mut()
        .open(DialogScope::Library, &runtime, &settings);
    let mut library_saves = 0;
    let mut settings_saves = 0;
    stage_suspend_state(
        &covers,
        &library,
        &store,
        &leave_point,
        &settings,
        |_| {
            library_saves += 1;
            Ok(())
        },
        |_| {
            settings_saves += 1;
            Ok(())
        },
    );
    assert_eq!(library_saves, 1);
    assert_eq!(settings_saves, 1);
    assert_eq!(session.borrow().scope(), Some(DialogScope::Library));
}

/// Issue #535, path (a), pinned at the PRODUCTION call site: quitting while a
/// settings dialog opened on the Library screen is still up must persist the
/// open book's OWN view modes, not the global-seeded scratchpad the dialog
/// installed. Deleting the `end()` call from `stage_exit_state` stages the
/// globals here instead.
#[test]
fn exit_state_with_a_library_dialog_open_persists_the_books_own_modes() {
    let root = tempfile::tempdir().expect("tempdir");
    let book = root.path().join("book");
    std::fs::create_dir(&book).expect("create book");

    // Globals (G) and the book's own modes (B) differ in all four axes.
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
    let covers = Rc::new(cover_loader::CoverController::new(
        crate::backend::fake::FakeBackend::new(),
        Rc::clone(&settings),
    ));
    let library_store = Rc::new(Some(LibraryStore::new(root.path().join("library.json"))));
    let leave_point = Rc::new(LeavePointService::new(
        Rc::clone(&state),
        runtime.clone(),
        Rc::clone(&dialog_session),
        Rc::clone(&settings),
        Rc::clone(&library),
        Rc::clone(&library_store),
    ));

    // The Library-screen dialog seeds the runtime with G, then the user quits.
    dialog_session
        .borrow_mut()
        .open(DialogScope::Library, &runtime, &settings);
    stage_exit_state(
        &dialog_session,
        &covers,
        &runtime,
        &settings,
        &library,
        &library_store,
        &leave_point,
        |_| Ok(()),
    );

    assert_eq!(
        library.borrow().overrides_for(&canonical),
        ViewOverride {
            reading_direction: Some(ReadingDirection::Ltr),
            spread_mode: Some(SpreadMode::Single),
            cover_mode: Some(CoverMode::Standalone),
            fit_mode: Some(FitMode::Whole),
        },
        "exit must stage the book's own modes, not the dialog's global scratchpad"
    );
    assert!(
        dialog_session.borrow().scope().is_none(),
        "the exit path ends the session"
    );
}

/// Issue #556, exit half, pinned at the PRODUCTION call site: quitting while a
/// Library-scope settings dialog is still up must COMMIT the global edit the
/// user made in it. `LeavePointService::persist(AppExit)` cannot do it — a book
/// is open, so its global reconcile is gated off — which leaves `end()` as the
/// only path from the runtime scratchpad to `Settings`. Handing `end()` anything
/// other than the real settings handle (or reconciling AFTER the snapshot
/// restore) drops the edit or replaces it with the book's own view.
#[test]
fn exit_state_with_a_library_dialog_open_commits_the_global_edit() {
    let root = tempfile::tempdir().expect("tempdir");
    let book = root.path().join("book");
    std::fs::create_dir(&book).expect("create book");

    // Globals (G) and the book's own modes (B) differ in all four axes.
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
    let runtime = RuntimeView::new(Rc::clone(&state), viewport);
    let book_view = ResolvedView {
        reading_direction: ReadingDirection::Ltr,
        spread_mode: SpreadMode::Single,
        cover_mode: CoverMode::Standalone,
        fit_mode: FitMode::Whole,
    };
    runtime.apply(book_view);
    let mut library_value = Library::new();
    assert!(library_value
        .add(canonical.clone(), "book".into())
        .is_some());
    let library = Rc::new(RefCell::new(library_value));
    let dialog_session = Rc::new(RefCell::new(DialogSession::new()));
    let covers = Rc::new(cover_loader::CoverController::new(
        crate::backend::fake::FakeBackend::new(),
        Rc::clone(&settings),
    ));
    let library_store = Rc::new(Some(LibraryStore::new(root.path().join("library.json"))));
    let leave_point = Rc::new(LeavePointService::new(
        Rc::clone(&state),
        runtime.clone(),
        Rc::clone(&dialog_session),
        Rc::clone(&settings),
        Rc::clone(&library),
        Rc::clone(&library_store),
    ));

    // The Library-screen dialog seeds the runtime with G; the user then edits two
    // axes to G' (differing from BOTH G and B) and quits with the dialog still up.
    dialog_session
        .borrow_mut()
        .open(DialogScope::Library, &runtime, &settings);
    let edited_global_view = ResolvedView {
        reading_direction: ReadingDirection::Rtl,
        spread_mode: SpreadMode::Auto,
        cover_mode: CoverMode::Paired,
        fit_mode: FitMode::Width,
    };
    runtime.apply(edited_global_view);
    stage_exit_state(
        &dialog_session,
        &covers,
        &runtime,
        &settings,
        &library,
        &library_store,
        &leave_point,
        |_| Ok(()),
    );

    let persisted_global = settings.borrow().view_defaults();
    assert_eq!(
        persisted_global, edited_global_view,
        "the exit path must commit the dialog's global edit into Settings"
    );
    assert_eq!(
        library.borrow().overrides_for(&canonical),
        ViewOverride {
            reading_direction: Some(ReadingDirection::Ltr),
            spread_mode: Some(SpreadMode::Single),
            cover_mode: Some(CoverMode::Standalone),
            fit_mode: Some(FitMode::Whole),
        },
        "committing the global edit must not disturb the book's own staged modes"
    );
}
