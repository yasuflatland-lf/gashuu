use super::*;
use crate::test_support::{make_book_dir, opened};
use crate::view_sync::stored_resume;
use crate::viewport::ViewportState;
use gashuu_core::{
    CoverMode, FitMode, LibraryStore, ReadingDirection, ResolvedView, SettingsStore, SpreadMode,
    ViewOverride,
};
use std::cell::Cell;
use std::path::PathBuf;

/// Build a real failing `CoreError` for the save-result arguments. Uses the
/// `Io` variant (the simplest existing variant; `CoreError: From<io::Error>`),
/// constructed from an `std::io::Error`. No core changes — just construction.
fn err() -> CoreError {
    std::io::Error::other("x").into()
}

#[test]
fn notices_content_maps_every_save_outcome_to_its_own_field() {
    let leave_error = std::io::Error::other("leave save failed").into();
    let settings_error = std::io::Error::other("settings save failed").into();
    let library_error = std::io::Error::other("library save failed").into();
    let leave: Result<(), CoreError> = Err(leave_error);
    let settings: Result<(), CoreError> = Err(settings_error);
    let library: Result<(), CoreError> = Err(library_error);
    let ok = Ok(());
    for skipped in [0, 2] {
        for truncated in [false, true] {
            for (leave_save, leave_message) in
                [(&ok, None), (&leave, Some("I/O error: leave save failed"))]
            {
                for (settings_save, settings_message) in [
                    (None, None),
                    (Some(&ok), None),
                    (Some(&settings), Some("I/O error: settings save failed")),
                ] {
                    for (library_save, library_message) in [
                        (&ok, None),
                        (&library, Some("I/O error: library save failed")),
                    ] {
                        for detail in [SkippedDetail::None, SkippedDetail::Archive] {
                            let content = notices_content(
                                skipped,
                                detail,
                                truncated,
                                leave_save,
                                settings_save,
                                library_save,
                            );
                            assert_eq!(content.skipped, skipped);
                            assert_eq!(content.skipped_detail, detail);
                            assert_eq!(content.listing_truncated, truncated);
                            assert_eq!(content.leave_save_err.as_deref(), leave_message);
                            assert_eq!(content.settings_save_err.as_deref(), settings_message);
                            assert_eq!(content.library_save_err.as_deref(), library_message);
                        }
                    }
                }
            }
        }
    }
}

// ---- synchronous open-time library save (issue #360) ------------------

#[test]
fn apply_opened_persists_the_registered_book_before_returning() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store_path = dir.path().join("library.json");
    let save_store = LibraryStore::new(store_path.clone());
    let threads = Rc::new(RefCell::new(Vec::new()));
    let save_threads = Rc::clone(&threads);
    let (uc, _) = use_case_with_saves(
        Settings::default(),
        Rc::new(RefCell::new(Library::new())),
        move |library| {
            save_threads.borrow_mut().push(std::thread::current().id());
            save_store.save(library)
        },
        |_| Ok(()),
    );
    let (id, result) = opened(&make_book_dir(
        &dir.path().canonicalize().unwrap(),
        "fixture-book",
        3,
    ));

    assert!(matches!(
        uc.apply_opened(&id, result),
        OpenOutcome::Success { .. }
    ));

    let reloaded = LibraryStore::new(store_path)
        .load()
        .expect("reload library");
    let stored = reloaded
        .books()
        .iter()
        .find(|book| book.id() == &id)
        .expect("opened book must be persisted before returning");
    assert_eq!(stored.progress().total(), PageCount::new(3));
    assert_eq!(reloaded.last_opened(), Some(&id));
    let threads = threads.borrow();
    assert_eq!(threads.len(), 2);
    assert!(threads.iter().all(|id| *id == std::thread::current().id()));
}

#[test]
fn apply_opened_reports_a_failed_synchronous_save_in_the_success_notices() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = LibraryStore::new(dir.path().join("library.json"));
    let saves = Rc::new(Cell::new(0));
    let save_count = Rc::clone(&saves);
    let (uc, _) = use_case_with_saves(
        Settings::default(),
        Rc::new(RefCell::new(Library::new())),
        move |library| {
            save_count.set(save_count.get() + 1);
            if save_count.get() == 2 {
                Err(err())
            } else {
                store.save(library)
            }
        },
        |_| Ok(()),
    );
    let (id, result) = opened(&make_book_dir(
        &dir.path().canonicalize().unwrap(),
        "fixture-book",
        3,
    ));

    match uc.apply_opened(&id, result) {
        OpenOutcome::Success { notices, .. } => assert!(notices.library_save_err.is_some()),
        other => panic!("expected Success, got {other:?}"),
    }
}

// ---- OpenBookUseCase::run headless branches -----------------------------

/// Build a use case over fresh in-memory collaborators; `library` is passed in so
/// the test can inspect it after `run`. `Settings::default()` has
/// `track_recent_sources = false`, so no settings save is attempted either.
///
/// The library save is injected as a counting no-op (fully hermetic — no disk
/// I/O) and the counter is returned, so a caller can pin exactly how many
/// library saves the branch under test performed. Every `run` starts with the
/// leave-point save, so an unregistering branch must end at exactly ONE.
fn use_case_over(library: Rc<RefCell<Library>>) -> (OpenBookUseCase, Rc<Cell<usize>>) {
    let settings = Settings::default();
    let saves = Rc::new(Cell::new(0));
    let counted = Rc::clone(&saves);
    let use_case = use_case_with_saves(
        settings,
        library,
        move |_| {
            counted.set(counted.get() + 1);
            Ok(())
        },
        |_| panic!("settings save must not be attempted"),
    )
    .0;
    (use_case, saves)
}

fn use_case_with_saves(
    settings: Settings,
    library: Rc<RefCell<Library>>,
    save_library: impl Fn(&Library) -> Result<(), CoreError> + 'static,
    save_settings: impl Fn(&Settings) -> Result<(), CoreError> + 'static,
) -> (OpenBookUseCase, Rc<RefCell<ViewerState>>) {
    let parts = use_case_parts(settings, library, save_library, save_settings);
    (parts.use_case, parts.state)
}

/// Every collaborator the use case was built over, for the tests that assert
/// on more than the viewer state (the pending-inherit intent needs the
/// runtime view, the shared settings, and the session itself).
struct UseCaseParts {
    use_case: OpenBookUseCase,
    state: Rc<RefCell<ViewerState>>,
    runtime: RuntimeView,
    settings: Rc<RefCell<Settings>>,
    dialog_session: Rc<RefCell<DialogSession>>,
}

fn use_case_parts(
    settings: Settings,
    library: Rc<RefCell<Library>>,
    save_library: impl Fn(&Library) -> Result<(), CoreError> + 'static,
    save_settings: impl Fn(&Settings) -> Result<(), CoreError> + 'static,
) -> UseCaseParts {
    let state = Rc::new(RefCell::new(ViewerState::from_settings(&settings)));
    let viewport = Rc::new(RefCell::new(ViewportState::from_settings(&settings)));
    let runtime = RuntimeView::new(Rc::clone(&state), viewport);
    let dialog_session = Rc::new(RefCell::new(DialogSession::new()));
    let settings = Rc::new(RefCell::new(settings));
    let leave_point = Rc::new(LeavePointService::new(
        Rc::clone(&state),
        runtime.clone(),
        Rc::clone(&dialog_session),
        Rc::clone(&settings),
        Rc::clone(&library),
        Rc::new(None),
    ));
    let use_case = OpenBookUseCase::new(
        Rc::clone(&state),
        Rc::clone(&settings),
        runtime.clone(),
        Rc::clone(&dialog_session),
        library,
        leave_point,
        Box::new(save_library),
        Box::new(save_settings),
        crate::backend::fake::FakeBackend::new(),
        None,
        Arc::new(gashuu_core::NullThumbStore),
    );
    UseCaseParts {
        use_case,
        state,
        runtime,
        settings,
        dialog_session,
    }
}

#[test]
fn opening_new_book_closes_previous_session() {
    let (mut uc, state) = use_case_with_saves(
        Settings::default(),
        Rc::new(RefCell::new(Library::new())),
        |_| Ok(()),
        |_| Ok(()),
    );
    let backend = crate::backend::fake::FakeBackend::new();
    uc.backend = backend.clone();
    state.borrow_mut().install_test_book(2);
    let old = state.borrow().session().unwrap();
    let session = backend.new_session();
    let id = BookId::new("/book");
    let opened = OpenedBook {
        session,
        id: id.clone(),
        page_count: PageCount::new(2),
        skipped: 0,
        listing_truncated: false,
        is_dir: true,
    };
    assert!(matches!(
        uc.apply_opened(&id, Ok(opened)),
        OpenOutcome::Success { .. }
    ));
    assert_eq!(state.borrow().session(), Some(session));
    assert_eq!(backend.calls(), [crate::backend::fake::Call::Close(old)]);
}

#[test]
fn empty_book_rejection_closes_its_session() {
    let (mut uc, state) = use_case_with_saves(
        Settings::default(),
        Rc::new(RefCell::new(Library::new())),
        |_| Ok(()),
        |_| Ok(()),
    );
    let backend = crate::backend::fake::FakeBackend::new();
    uc.backend = backend.clone();
    let session = backend.new_session();
    let id = BookId::new("/empty");
    let opened = OpenedBook {
        session,
        id: id.clone(),
        page_count: None,
        skipped: 0,
        listing_truncated: false,
        is_dir: true,
    };
    assert!(matches!(
        uc.apply_opened(&id, Ok(opened)),
        OpenOutcome::EmptyBookRejected { .. }
    ));
    assert_eq!(state.borrow().session(), None);
    assert_eq!(
        backend.calls(),
        [crate::backend::fake::Call::Close(session)]
    );
}

/// The behaviour-preservation barrier for the `apply_opened` split: the split
/// may not add, drop, or move a disk write. Counts BOTH effects on all five
/// paths at once, so moving a step across the empty-book early return (the one
/// mistake the split could plausibly make) shows up as a changed count rather
/// than as a silently different side effect.
///
/// The empty-book rows run BOTH ways on `track_recent_sources`: with tracking
/// off, a `record_recent` hoisted above the ADR-0009 bail-out would still write
/// nothing, so that row alone cannot see the move. The tracking-ON empty row is
/// what pins the recents push to the far side of the early return — its expected
/// 0 settings writes are unreachable unless the push really is skipped.
///
/// Rows collect into a `Vec` and assert once, so one broken path cannot mask
/// the other four.
#[test]
fn apply_opened_write_count_is_unchanged() {
    #[derive(Clone, Copy)]
    enum Scenario {
        Failed,
        StoredEmpty,
        StoredEmptyWithRecents,
        SuccessWithoutRecents,
        SuccessWithRecents,
    }

    let cases = [
        ("failed open", Scenario::Failed, (1, 0)),
        ("stored empty book", Scenario::StoredEmpty, (2, 0)),
        (
            "stored empty book with recents on",
            Scenario::StoredEmptyWithRecents,
            (2, 0),
        ),
        (
            "successful open with recents off",
            Scenario::SuccessWithoutRecents,
            (2, 0),
        ),
        (
            "successful open with recents on",
            Scenario::SuccessWithRecents,
            (2, 1),
        ),
    ];
    let mut failures = Vec::new();

    for (label, scenario, expected) in cases {
        let root = tempfile::tempdir().expect("tempdir");
        let source = root.path().join("source");
        let library = match scenario {
            Scenario::StoredEmpty | Scenario::StoredEmptyWithRecents => {
                std::fs::create_dir(&source).expect("create empty source");
                let (canonical, title) = book_path::identify(&source, true).unwrap();
                let mut library = Library::new();
                let _ = library.add(canonical, title);
                Rc::new(RefCell::new(library))
            }
            Scenario::SuccessWithoutRecents | Scenario::SuccessWithRecents => {
                std::fs::create_dir(&source).expect("create source");
                std::fs::write(source.join("page.png"), []).expect("write page");
                Rc::new(RefCell::new(Library::new()))
            }
            Scenario::Failed => Rc::new(RefCell::new(Library::new())),
        };
        let library_writes = Rc::new(Cell::new(0));
        let counted_library_writes = Rc::clone(&library_writes);
        let settings_writes = Rc::new(Cell::new(0));
        let counted_settings_writes = Rc::clone(&settings_writes);
        let mut settings = Settings::default();
        settings.set_track_recent_sources(matches!(
            scenario,
            Scenario::SuccessWithRecents | Scenario::StoredEmptyWithRecents
        ));
        let (use_case, _) = use_case_with_saves(
            settings,
            library,
            move |_| {
                counted_library_writes.set(counted_library_writes.get() + 1);
                Ok(())
            },
            move |_| {
                counted_settings_writes.set(counted_settings_writes.get() + 1);
                Ok(())
            },
        );
        let probe = match scenario {
            Scenario::Failed => Err(BackendError::Other {
                detail: "unavailable".to_string(),
            }),
            _ => opened(&source).1,
        };

        let _ = use_case.apply_opened(&book_path::request_id(&source).unwrap(), probe);
        let actual = (library_writes.get(), settings_writes.get());
        if actual != expected {
            failures.push(format!(
                "{label}: expected {expected:?} library/settings writes, got {actual:?}"
            ));
        }
    }

    assert!(
        failures.is_empty(),
        "write-count regressions:\n{}",
        failures.join("\n")
    );
}

/// Step 3 in isolation, which the whole-`apply_opened` tests cannot reach
/// separately: the stored `Book`'s title wins over the path derivation, the
/// save runs ONLY when something was actually removed, and the viewer is
/// closed either way so a zero-page source never stays mounted.
#[test]
fn reject_empty_prefers_stored_title_saves_only_removal_and_closes_viewer() {
    let root = tempfile::tempdir().expect("tempdir");
    // Canonicalise the PARENT so the paths below are already canonical identities
    // and `Library::add` stores them verbatim (macOS resolves a tempdir's `/var`).
    let root = root.path().canonicalize().expect("canonical tempdir");
    let stored = root.join("Stored Title.cbz");
    let absent = root.join("Never Added.cbz");
    // Seed the shelf while `stored` does NOT yet exist: `display_title` then takes the
    // file STEM ("Stored Title"). Creating the directory afterwards flips the same
    // derivation to the full directory NAME ("Stored Title.cbz"), so the stored title
    // and the path-derived fallback differ and the preference cannot pass vacuously.
    let mut seeded = Library::new();
    assert!(seeded
        .add(
            BookId::from_canonical_path(&stored).unwrap(),
            gashuu_core::display_title(&stored, false)
        )
        .is_some());
    std::fs::create_dir(&stored).expect("create stored empty source");
    std::fs::create_dir(&absent).expect("create absent empty source");
    assert_eq!(
        gashuu_core::display_title(&stored, true),
        "Stored Title.cbz",
        "fixture must make the path-derived fallback differ from the stored title"
    );
    let library = Rc::new(RefCell::new(seeded));
    let saves = Rc::new(Cell::new(0));
    let counted_saves = Rc::clone(&saves);
    let parts = use_case_parts(
        Settings::default(),
        Rc::clone(&library),
        move |_| {
            counted_saves.set(counted_saves.get() + 1);
            Ok(())
        },
        |_| panic!("settings save must not be attempted"),
    );

    parts
        .state
        .borrow_mut()
        .open_path(&stored)
        .expect("open stored empty source");
    let stored_outcome = parts
        .use_case
        .reject_empty(&BookId::from_canonical_path(&stored).unwrap());
    assert!(matches!(
        stored_outcome,
        OpenOutcome::EmptyBookRejected {
            ref title,
            removed: true,
            save_error: None,
        } if title == "Stored Title"
    ));
    assert_eq!(saves.get(), 1, "a removed book is saved once");
    assert!(parts.state.borrow().open_book().is_none());

    parts
        .state
        .borrow_mut()
        .open_path(&absent)
        .expect("open absent empty source");
    let absent_outcome = parts
        .use_case
        .reject_empty(&BookId::from_canonical_path(&absent).unwrap());
    assert!(matches!(
        absent_outcome,
        OpenOutcome::EmptyBookRejected { removed: false, .. }
    ));
    assert_eq!(
        saves.get(),
        1,
        "an absent book must not trigger another save"
    );
    assert!(parts.state.borrow().open_book().is_none());
}

/// Step 4 in isolation. `None` (tracking off) is NOT the same as `Some(Ok(()))`
/// — the notices layer renders "no save attempted" differently from "the save
/// succeeded" — so both arms are pinned, along with the raw picked path being
/// what lands in `recent_sources`.
#[test]
fn record_recent_reports_gate_and_persists_enabled_entry() {
    let path = PathBuf::from("/manga/Recent.cbz");
    let disabled = use_case_parts(
        Settings::default(),
        Rc::new(RefCell::new(Library::new())),
        |_| Ok(()),
        |_| panic!("settings save must not be attempted"),
    );

    let disabled_result = disabled.use_case.record_recent(&path);
    assert!(disabled_result.is_none());
    assert!(disabled.settings.borrow().recent_sources().is_empty());

    let settings_writes = Rc::new(Cell::new(0));
    let counted_settings_writes = Rc::clone(&settings_writes);
    let mut enabled_settings = Settings::default();
    enabled_settings.set_track_recent_sources(true);
    let enabled = use_case_parts(
        enabled_settings,
        Rc::new(RefCell::new(Library::new())),
        |_| Ok(()),
        move |_| {
            counted_settings_writes.set(counted_settings_writes.get() + 1);
            Ok(())
        },
    );

    let enabled_result = enabled.use_case.record_recent(&path);
    assert!(matches!(enabled_result, Some(Ok(()))));
    assert_eq!(
        enabled.settings.borrow().recent_sources().first(),
        Some(&path)
    );
    assert_eq!(settings_writes.get(), 1);
}

/// Regression guard for #534: `apply_opened` used to `jump_to` the stored
/// resume BEFORE installing the book's own view modes, so the target was
/// normalised under the OUTGOING book's pairing and then re-normalised — a
/// composition that is not commutative across modes, landing the reader one
/// spread early.
///
/// One row per proved counterexample, as
/// `(runtime spread, runtime cover, book spread, book cover, total pages,
/// stored resume, expected index)`. `expected` is the DIRECT normalisation
/// under the book's own modes, so every row fails on the pre-fix ordering.
#[test]
fn resume_is_normalised_under_the_opened_books_own_modes() {
    let cases = [
        (
            SpreadMode::Single,
            CoverMode::Standalone,
            SpreadMode::Double,
            CoverMode::Paired,
            5,
            2,
            2,
        ),
        (
            SpreadMode::Single,
            CoverMode::Paired,
            SpreadMode::Double,
            CoverMode::Standalone,
            6,
            3,
            3,
        ),
        (
            SpreadMode::Double,
            CoverMode::Standalone,
            SpreadMode::Single,
            CoverMode::Standalone,
            5,
            2,
            2,
        ),
        (
            SpreadMode::Double,
            CoverMode::Standalone,
            SpreadMode::Single,
            CoverMode::Paired,
            5,
            2,
            2,
        ),
        (
            SpreadMode::Double,
            CoverMode::Standalone,
            SpreadMode::Double,
            CoverMode::Paired,
            6,
            2,
            2,
        ),
        (
            SpreadMode::Double,
            CoverMode::Paired,
            SpreadMode::Single,
            CoverMode::Standalone,
            3,
            1,
            1,
        ),
        (
            SpreadMode::Double,
            CoverMode::Paired,
            SpreadMode::Single,
            CoverMode::Paired,
            3,
            1,
            1,
        ),
        (
            SpreadMode::Double,
            CoverMode::Paired,
            SpreadMode::Double,
            CoverMode::Standalone,
            7,
            3,
            3,
        ),
    ];

    for (before_spread, before_cover, book_spread, book_cover, total, resume, expected) in cases {
        let root = tempfile::tempdir().expect("tempdir");
        let source = make_book_dir(root.path(), "fixture-book", total);
        let canonical = book_path::identify(&source, true).unwrap().0;
        let mut settings = Settings::default();
        settings.set_view_defaults(ResolvedView {
            spread_mode: before_spread,
            cover_mode: before_cover,
            ..Default::default()
        });
        let mut seeded = Library::new();
        seeded.register_opened(&canonical, "book", PageCount::new(total));
        assert!(seeded.set_resume_page(&canonical, resume));
        assert!(seeded.set_overrides(
            &canonical,
            ViewOverride {
                spread_mode: Some(book_spread),
                cover_mode: Some(book_cover),
                reading_direction: None,
                fit_mode: None,
            }
        ));
        let library = Rc::new(RefCell::new(seeded));
        let (use_case, state) = use_case_with_saves(
            settings,
            library,
            |_| Ok(()),
            |_| panic!("settings save must not be attempted"),
        );
        let (request, probe) = opened(&source);

        assert!(matches!(
            use_case.apply_opened(&request, probe),
            OpenOutcome::Success { .. }
        ));

        let state = state.borrow();
        assert_eq!(
                state.index(),
                expected,
                "resume {resume} of {total}: {before_spread:?}/{before_cover:?} -> {book_spread:?}/{book_cover:?}"
            );
        let spread = state
            .preview_spread(resume)
            .expect("stored resume must have a spread");
        assert!(
            spread.contains(resume),
            "spread {spread:?} must contain stored resume {resume}"
        );
    }
}

/// The reorder must be a no-op on the already-correct path: when the book's
/// override equals the runtime modes, the index is still the stored resume's
/// normalisation (Double/Standalone over 5 pages puts page 2 on the {1,2} spread).
#[test]
fn resume_unchanged_when_book_modes_match_runtime() {
    let root = tempfile::tempdir().expect("tempdir");
    let source = make_book_dir(root.path(), "fixture-book", 5);
    let canonical = book_path::identify(&source, true).unwrap().0;
    let mut settings = Settings::default();
    settings.set_view_defaults(ResolvedView {
        spread_mode: SpreadMode::Double,
        cover_mode: CoverMode::Standalone,
        ..Default::default()
    });
    let mut seeded = Library::new();
    seeded.register_opened(&canonical, "book", PageCount::new(5));
    assert!(seeded.set_resume_page(&canonical, 2));
    assert!(seeded.set_overrides(
        &canonical,
        ViewOverride {
            spread_mode: Some(SpreadMode::Double),
            cover_mode: Some(CoverMode::Standalone),
            reading_direction: None,
            fit_mode: None,
        }
    ));
    let (use_case, state) = use_case_with_saves(
        settings,
        Rc::new(RefCell::new(seeded)),
        |_| Ok(()),
        |_| panic!("settings save must not be attempted"),
    );
    let (request, probe) = opened(&source);

    assert!(matches!(
        use_case.apply_opened(&request, probe),
        OpenOutcome::Success { .. }
    ));

    assert_eq!(state.borrow().index(), 1);
}

/// A never-read book has no stored resume, so the deferred `jump_to(0)` must
/// still leave the reader on page 0 even with a non-empty override installed.
#[test]
fn never_read_book_still_opens_at_page_zero() {
    let root = tempfile::tempdir().expect("tempdir");
    let source = make_book_dir(root.path(), "fixture-book", 5);
    let canonical = book_path::identify(&source, true).unwrap().0;
    let mut settings = Settings::default();
    settings.set_view_defaults(ResolvedView {
        spread_mode: SpreadMode::Single,
        cover_mode: CoverMode::Standalone,
        ..Default::default()
    });
    let mut seeded = Library::new();
    seeded.register_opened(&canonical, "book", PageCount::new(5));
    assert!(seeded.set_overrides(
        &canonical,
        ViewOverride {
            spread_mode: Some(SpreadMode::Double),
            cover_mode: Some(CoverMode::Paired),
            reading_direction: None,
            fit_mode: None,
        }
    ));
    let (use_case, state) = use_case_with_saves(
        settings,
        Rc::new(RefCell::new(seeded)),
        |_| Ok(()),
        |_| panic!("settings save must not be attempted"),
    );
    let (request, probe) = opened(&source);

    assert!(matches!(
        use_case.apply_opened(&request, probe),
        OpenOutcome::Success { .. }
    ));

    assert_eq!(state.borrow().index(), 0);
}

#[test]
fn apply_opened_failed_maps_to_error_and_leaves_state() {
    let root = tempfile::tempdir().expect("tempdir");
    let source = make_book_dir(root.path(), "fixture-book", 2);
    let canonical = book_path::identify(&source, true).unwrap().0;
    let library = Rc::new(RefCell::new(Library::new()));
    let (use_case, state) = use_case_with_saves(
        Settings::default(),
        Rc::clone(&library),
        |_| Ok(()),
        |_| panic!("settings save must not be attempted"),
    );
    state.borrow_mut().open_path(&source).unwrap();

    let outcome = use_case.apply_opened(
        &book_path::request_id(Path::new("/missing")).unwrap(),
        Err(BackendError::WorkerUnavailable),
    );

    assert!(matches!(
        outcome,
        OpenOutcome::Error(BackendError::WorkerUnavailable)
    ));
    assert!(library.borrow().books().is_empty());
    assert_eq!(state.borrow().open_book(), Some(&canonical));
}

#[test]
fn apply_opened_empty_probe_rejects_and_closes() {
    let root = tempfile::tempdir().expect("tempdir");
    let library = Rc::new(RefCell::new(Library::new()));
    let (use_case, state) = use_case_with_saves(
        Settings::default(),
        Rc::clone(&library),
        |_| Ok(()),
        |_| panic!("settings save must not be attempted"),
    );
    let (request, probe) = opened(root.path());

    let outcome = use_case.apply_opened(&request, probe);

    assert!(matches!(
        outcome,
        OpenOutcome::EmptyBookRejected { removed: false, .. }
    ));
    assert!(state.borrow().open_book().is_none());
    assert!(state.borrow().session().is_none());
    assert!(library.borrow().books().is_empty());
}

#[test]
fn empty_book_rejection_resets_runtime_to_global_view() {
    let parts = reject_empty_book_with_outgoing_view_override();
    assert_eq!(
        parts.runtime.current(),
        parts.settings.borrow().view_defaults()
    );
}

#[test]
fn empty_book_rejection_then_exit_leaves_global_settings_unchanged() {
    assert_empty_rejection_preserves_global_view(ViewModeRoute::AppExit);
}

#[test]
fn empty_book_rejection_then_suspend_leaves_global_settings_unchanged() {
    assert_empty_rejection_preserves_global_view(ViewModeRoute::Suspend);
}

fn assert_empty_rejection_preserves_global_view(route: ViewModeRoute) {
    let parts = reject_empty_book_with_outgoing_view_override();
    let defaults = parts.settings.borrow().view_defaults();
    assert_eq!(defaults.reading_direction, ReadingDirection::Ltr);
    parts
        .use_case
        .leave_point
        .persist_with(route, |_| Ok(()))
        .unwrap();
    assert_eq!(parts.settings.borrow().view_defaults(), defaults);
}

fn reject_empty_book_with_outgoing_view_override() -> UseCaseParts {
    let root = tempfile::tempdir().unwrap();
    let book = make_book_dir(root.path(), "fixture-book", 1);
    let empty = root.path().join("empty");
    std::fs::create_dir(&empty).unwrap();
    let mut defaults = Settings::default();
    defaults.set_view_defaults(ResolvedView {
        reading_direction: ReadingDirection::Ltr,
        spread_mode: SpreadMode::Single,
        cover_mode: CoverMode::Standalone,
        fit_mode: FitMode::Whole,
    });
    let global_view = defaults.view_defaults();
    let parts = use_case_parts(
        defaults,
        Rc::new(RefCell::new(Library::new())),
        |_| Ok(()),
        |_| Ok(()),
    );
    let (request, probe) = opened(&book);
    assert!(matches!(
        parts.use_case.apply_opened(&request, probe),
        OpenOutcome::Success { .. }
    ));
    parts.runtime.apply(ResolvedView {
        reading_direction: ReadingDirection::Rtl,
        spread_mode: SpreadMode::Double,
        cover_mode: CoverMode::Paired,
        fit_mode: FitMode::Actual,
    });

    let (request, probe) = opened(&empty);
    assert!(matches!(
        parts.use_case.apply_opened(&request, probe),
        OpenOutcome::EmptyBookRejected { .. }
    ));
    assert!(parts.state.borrow().open_book().is_none());
    assert_eq!(parts.settings.borrow().view_defaults(), global_view);
    parts
}

#[test]
fn apply_opened_saves_leave_point_before_registering_new_book() {
    let root = tempfile::tempdir().expect("tempdir");
    let book_a_parent = root.path().join("book-a-parent");
    let book_b_parent = root.path().join("book-b-parent");
    std::fs::create_dir(&book_a_parent).expect("create book A parent");
    std::fs::create_dir(&book_b_parent).expect("create book B parent");
    let book_a = make_book_dir(&book_a_parent, "fixture-book", 3);
    let book_b = make_book_dir(&book_b_parent, "fixture-book", 2);
    let canonical_a = book_path::identify(&book_a, true).unwrap().0;
    let canonical_b = book_path::identify(&book_b, true).unwrap().0;

    let mut seeded = Library::new();
    assert!(seeded.add(canonical_a.clone(), "book".into()).is_some());
    let library = Rc::new(RefCell::new(seeded));
    let saves = Rc::new(RefCell::new(Vec::new()));
    let observed = Rc::clone(&saves);
    let observed_a = canonical_a.clone();
    let observed_b = canonical_b.clone();
    let (use_case, state) = use_case_with_saves(
        Settings::default(),
        Rc::clone(&library),
        move |value| {
            observed.borrow_mut().push((
                stored_resume(value, &observed_a),
                value.books().iter().any(|book| book.id() == &observed_b),
            ));
            Ok(())
        },
        |_| Ok(()),
    );

    assert!(matches!(use_case.run(&book_a), OpenOutcome::Success { .. }));
    saves.borrow_mut().clear();
    assert!(state.borrow_mut().jump_to(2));
    let (request, probe) = opened(&book_b);

    assert!(matches!(
        use_case.apply_opened(&request, probe),
        OpenOutcome::Success { .. }
    ));

    assert_eq!(
        saves.borrow().as_slice(),
        &[(2, false), (2, true)],
        "call 1 persists A before B exists; call 2 persists registered B"
    );
}

#[test]
fn run_returns_error_for_unopenable_path() {
    // A non-existent path can never be opened; `run` bails at the open error before
    // registration, so the failure path registers nothing.
    let dir = tempfile::tempdir().expect("tempdir");
    let missing = dir.path().join("does-not-exist");
    let library = Rc::new(RefCell::new(Library::new()));
    let (use_case, saves) = use_case_over(Rc::clone(&library));

    let outcome = use_case.run(&missing);

    assert!(
        matches!(outcome, OpenOutcome::Error(_)),
        "an unopenable path must yield Error, got {outcome:?}"
    );
    assert!(
        library.borrow().books().is_empty(),
        "a failed open registers nothing"
    );
    assert_eq!(
        saves.get(),
        1,
        "only the leave-point save runs; the failure path never saves again"
    );
}

#[test]
fn run_rejects_empty_source_and_does_not_enter_viewer() {
    // An empty folder opens cleanly with zero pages: `run` returns `EmptyBookRejected`.
    // The book was never in the library, so the removal is a no-op and no
    // removal save is attempted.
    let dir = tempfile::tempdir().expect("tempdir");
    let library = Rc::new(RefCell::new(Library::new()));
    let (use_case, saves) = use_case_over(Rc::clone(&library));

    let outcome = use_case.run(dir.path());

    match outcome {
        OpenOutcome::EmptyBookRejected {
            removed,
            save_error,
            ..
        } => {
            assert!(!removed, "a never-added empty source is not removed");
            assert!(
                save_error.is_none(),
                "no save is attempted when nothing was removed"
            );
        }
        other => panic!("expected EmptyBookRejected, got {other:?}"),
    }
    assert!(
        library.borrow().books().is_empty(),
        "an empty source is never registered in the library"
    );
    assert_eq!(
        saves.get(),
        1,
        "only the leave-point save runs; the no-op removal never saves again"
    );
}

#[test]
fn empty_book_rejection_unmounts_the_source() {
    let dir = tempfile::tempdir().expect("tempdir");
    let library = Rc::new(RefCell::new(Library::new()));
    let (use_case, state) = use_case_with_saves(
        Settings::default(),
        Rc::clone(&library),
        |_| Ok(()),
        |_| Ok(()),
    );

    let outcome = use_case.run(dir.path());

    assert!(
        matches!(outcome, OpenOutcome::EmptyBookRejected { .. }),
        "an empty source must be rejected, got {outcome:?}"
    );
    let state = state.borrow();
    assert!(state.open_book().is_none());
    assert_eq!(state.page_count(), None);
    assert!(state.session().is_none());
}

#[test]
fn empty_book_rejection_after_open_book_closes_it() {
    let root = tempfile::tempdir().expect("tempdir");
    let book_a_parent = root.path().join("book-a-parent");
    std::fs::create_dir(&book_a_parent).expect("create book A parent");
    let book_a = make_book_dir(&book_a_parent, "fixture-book", 3);
    let canonical_a = book_path::identify(&book_a, true).unwrap().0;
    let book_b = root.path().join("empty-book-b");
    std::fs::create_dir(&book_b).expect("create empty book B");
    let canonical_b = book_path::identify(&book_b, true).unwrap().0;

    let mut seeded = Library::new();
    assert!(seeded
        .add(canonical_b.clone(), "empty-book-b".into())
        .is_some());
    let library = Rc::new(RefCell::new(seeded));
    let (use_case, state) = use_case_with_saves(
        Settings::default(),
        Rc::clone(&library),
        |_| Ok(()),
        |_| Ok(()),
    );

    let first_outcome = use_case.run(&book_a);

    assert!(
        matches!(first_outcome, OpenOutcome::Success { .. }),
        "book A must open successfully, got {first_outcome:?}"
    );
    assert_eq!(state.borrow().open_book(), Some(&canonical_a));

    let second_outcome = use_case.run(&book_b);

    assert!(
        matches!(
            second_outcome,
            OpenOutcome::EmptyBookRejected { removed: true, .. }
        ),
        "book B must be rejected and removed, got {second_outcome:?}"
    );
    let state = state.borrow();
    assert!(state.open_book().is_none());
    assert_eq!(state.page_count(), None);
    drop(state);
    assert!(
        library
            .borrow()
            .books()
            .iter()
            .all(|book| book.id() != &canonical_b),
        "empty book B must be removed from the library"
    );
}

#[test]
fn run_success_registers_probed_count_persists_and_resumes() {
    let root = tempfile::tempdir().expect("tempdir");
    let source = make_book_dir(root.path(), "fixture-book", 4);
    let canonical = book_path::identify(&source, true).unwrap().0;
    let library_store = root.path().join("saved-library.json");
    let settings_store = root.path().join("saved-settings.json");

    let mut seeded = Library::new();
    assert!(seeded.add(canonical.clone(), "book".into()).is_some());
    assert!(seeded.set_resume_page(&canonical, 2));
    let library = Rc::new(RefCell::new(seeded));

    let save_library_to = library_store.clone();
    let (use_case, state) = use_case_with_saves(
        Settings::default(),
        Rc::clone(&library),
        move |value| LibraryStore::new(save_library_to.clone()).save(value),
        move |value| SettingsStore::new(settings_store.clone()).save(value),
    );

    let outcome = use_case.run(&source);

    match outcome {
        OpenOutcome::Success {
            notices,
            count_changed,
        } => {
            assert!(count_changed, "probing must back-fill the page count");
            assert!(notices.library_save_err.is_none());
        }
        other => panic!("expected Success, got {other:?}"),
    }
    assert_eq!(
        state.borrow().index(),
        2,
        "the viewer must resume at the pre-seeded page"
    );

    let saved = LibraryStore::new(library_store)
        .load()
        .expect("reload injected library save");
    let stored = saved
        .books()
        .iter()
        .find(|book| book.id() == &canonical)
        .expect("registered fixture must reach the injected save");
    assert_eq!(
        stored.progress().total(),
        PageCount::new(4),
        "the injected save must receive the probed page count"
    );
    assert_eq!(stored.progress().last_viewed(), 2);
}

#[test]
fn run_library_save_failure_is_reported_on_success() {
    let root = tempfile::tempdir().expect("tempdir");
    let source = make_book_dir(root.path(), "fixture-book", 1);
    let settings_store = root.path().join("saved-settings.json");
    let library = Rc::new(RefCell::new(Library::new()));
    let (use_case, _) = use_case_with_saves(
        Settings::default(),
        Rc::clone(&library),
        |_| Err(err()),
        move |value| SettingsStore::new(settings_store.clone()).save(value),
    );

    let outcome = use_case.run(&source);

    match outcome {
        OpenOutcome::Success { notices, .. } => {
            let detail = notices
                .library_save_err
                .expect("the injected library failure must be surfaced");
            assert!(detail.contains('x'));
        }
        other => panic!("expected Success with a save notice, got {other:?}"),
    }
    assert_eq!(library.borrow().books().len(), 1);
}

#[test]
fn run_with_recent_tracking_saves_settings_once() {
    let root = tempfile::tempdir().expect("tempdir");
    let source = make_book_dir(root.path(), "fixture-book", 1);
    let library_store = root.path().join("saved-library.json");
    let settings_store = root.path().join("saved-settings.json");
    let settings_saves = Rc::new(std::cell::Cell::new(0));
    let observed_saves = Rc::clone(&settings_saves);
    let save_library_to = library_store.clone();
    let save_settings_to = settings_store.clone();
    let mut settings = Settings::default();
    settings.set_track_recent_sources(true);
    let (use_case, _) = use_case_with_saves(
        settings,
        Rc::new(RefCell::new(Library::new())),
        move |value| LibraryStore::new(save_library_to.clone()).save(value),
        move |value| {
            observed_saves.set(observed_saves.get() + 1);
            SettingsStore::new(save_settings_to.clone()).save(value)
        },
    );

    let outcome = use_case.run(&source);

    assert!(matches!(outcome, OpenOutcome::Success { .. }));
    assert_eq!(settings_saves.get(), 1);
    let saved = SettingsStore::new(settings_store)
        .load()
        .expect("reload injected settings save");
    assert_eq!(saved.recent_sources().first(), Some(&source));
}

#[test]
fn run_without_recent_tracking_never_saves_settings() {
    let root = tempfile::tempdir().expect("tempdir");
    let source = make_book_dir(root.path(), "fixture-book", 1);
    let library_store = root.path().join("saved-library.json");
    let settings_store = root.path().join("saved-settings.json");
    let settings_saves = Rc::new(std::cell::Cell::new(0));
    let observed_saves = Rc::clone(&settings_saves);
    let save_library_to = library_store.clone();
    let save_settings_to = settings_store.clone();
    let (use_case, _) = use_case_with_saves(
        Settings::default(),
        Rc::new(RefCell::new(Library::new())),
        move |value| LibraryStore::new(save_library_to.clone()).save(value),
        move |value| {
            observed_saves.set(observed_saves.get() + 1);
            SettingsStore::new(save_settings_to.clone()).save(value)
        },
    );

    let outcome = use_case.run(&source);

    assert!(matches!(outcome, OpenOutcome::Success { .. }));
    assert_eq!(settings_saves.get(), 0);
    assert!(
        !settings_store.exists(),
        "tracking off must not write settings"
    );
}

// ---- the pending-inherit discard on open (#540, scope item 6) ----------

/// Opening a book must DISCARD the outgoing book's pending "reset to global"
/// intent, and the discard cannot be left to the equality predicate: the
/// intent records the resolved GLOBAL view, and a book with no override
/// resolves to exactly that view, so the incoming book would match the
/// outgoing book's reset by coincidence. Without
/// `clear_pending_inherit()` a later leave point can incorrectly short-circuit
/// a real diff for the incoming book.
///
/// Book A carries a full override that differs from the globals, so its own
/// write-back at the open of book B is a real mutation (to `none()`, the
/// reset being honoured for the book it was made on); book B has no override
/// at all, so it resolves to the globals and walks straight into the trap.
#[test]
fn opening_a_book_discards_the_outgoing_books_pending_inherit() {
    let root = tempfile::tempdir().expect("tempdir");
    let book_a_parent = root.path().join("book-a-parent");
    let book_b_parent = root.path().join("book-b-parent");
    std::fs::create_dir(&book_a_parent).expect("create book A parent");
    std::fs::create_dir(&book_b_parent).expect("create book B parent");
    let book_a = make_book_dir(&book_a_parent, "fixture-book", 3);
    let book_b = make_book_dir(&book_b_parent, "fixture-book", 2);
    let canonical_a = book_path::identify(&book_a, true).unwrap().0;
    let canonical_b = book_path::identify(&book_b, true).unwrap().0;

    let mut settings = Settings::default();
    settings.set_view_defaults(ResolvedView {
        reading_direction: ReadingDirection::Rtl,
        spread_mode: SpreadMode::Double,
        cover_mode: CoverMode::Paired,
        fit_mode: FitMode::Actual,
    });
    let global_view = settings.view_defaults();
    // A's stored override differs from the globals in all four fields, so the
    // write-back that clears it at B's open cannot pass vacuously.
    let book_a_override = ViewOverride {
        reading_direction: Some(ReadingDirection::Ltr),
        spread_mode: Some(SpreadMode::Single),
        cover_mode: Some(CoverMode::Standalone),
        fit_mode: Some(FitMode::Whole),
    };
    let mut seeded = Library::new();
    seeded.register_opened(&canonical_a, "book", PageCount::new(3));
    assert!(seeded.set_overrides(&canonical_a, book_a_override));
    let library = Rc::new(RefCell::new(seeded));
    let parts = use_case_parts(
        settings,
        Rc::clone(&library),
        |_| Ok(()),
        |_| panic!("settings save must not be attempted"),
    );
    let (runtime, settings, session) = (parts.runtime, parts.settings, parts.dialog_session);

    // Open A, then reset it to global — the runtime moves off A's override and
    // the session records the installed (global) view as the pending intent.
    let (request, result) = opened(&book_a);
    assert!(matches!(
        parts.use_case.apply_opened(&request, result),
        OpenOutcome::Success { .. }
    ));
    session.borrow_mut().reset_to_global(&runtime, &settings);
    assert!(
        session.borrow().inherit_pending(runtime.current()),
        "fixture must arm the pending intent before opening the next book"
    );

    let (request, result) = opened(&book_b);
    assert!(matches!(
        parts.use_case.apply_opened(&request, result),
        OpenOutcome::Success { .. }
    ));

    // The reset is still honoured for the book it was made on: A's leave-point
    // write-back (which runs before the discard) empties A's override.
    assert_eq!(
        library.borrow().overrides_for(&canonical_a),
        ViewOverride::none(),
        "the outgoing book's reset must still be honoured at its leave point"
    );
    // The trap is live: B has no override, so its runtime equals the very view
    // the reset recorded. Only the explicit discard separates the two.
    assert_eq!(
        runtime.current(),
        global_view,
        "book B must resolve to the globals, or the equality trap is not exercised"
    );
    assert!(
        !session.borrow().inherit_pending(runtime.current()),
        "opening a book must discard the outgoing book's pending reset intent"
    );

    // Make B's still-open runtime differ from every global at write time.
    // With the pending intent discarded, B's next leave point writes that
    // four-field diff; without the discard, the stale guard would emit none.
    settings.borrow_mut().set_view_defaults(ResolvedView {
        reading_direction: ReadingDirection::Ltr,
        spread_mode: SpreadMode::Single,
        cover_mode: CoverMode::Standalone,
        fit_mode: FitMode::Whole,
    });
    parts
        .use_case
        .leave_point
        .persist_with(ViewModeRoute::LeaveViewer, |_| Ok(()))
        .expect("leave-point save must succeed");
    assert_eq!(
        library.borrow().overrides_for(&canonical_b),
        ViewOverride {
            reading_direction: Some(global_view.reading_direction),
            spread_mode: Some(global_view.spread_mode),
            cover_mode: Some(global_view.cover_mode),
            fit_mode: Some(global_view.fit_mode),
        },
        "the incoming book's real diff must not inherit the outgoing reset"
    );
}
