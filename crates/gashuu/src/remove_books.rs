//! Bulk deletion and the selection data used by the confirmation dialog.
//! The selection handlers present the dialog and apply the UI effects of
//! [`RemoveBooksUseCase::run`] through [`finalize_remove`](crate::carousel_refresh::finalize_remove).

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use gashuu_core::{Book, BookId, CoreError, Library, RemovalReport, Settings, ThumbStore};

use crate::cover_loader::purge_thumbnails;
use crate::dialog_session::DialogSession;
use crate::library_model::{LibrarySearchState, LibrarySelectionState};
use crate::runtime_view::RuntimeView;
use crate::stores::{save_library, LibraryStoreHandle};
use crate::viewer_state::ViewerState;

/// Maximum number of book titles listed verbatim in the delete-confirmation
/// dialog body before the list is truncated with an "…and M more" line. Beyond
/// this the dialog would grow unboundedly for a large bulk selection.
const CONFIRM_DELETE_LIST_CAP: usize = 10;

/// Result of [`RemoveBooksUseCase::run`]. Carries enough for the library handlers to
/// finalize the UI (status line / carousel rebuild) without any i18n logic here.
#[derive(Debug, PartialEq)]
pub(crate) enum RemoveOutcome {
    /// Nothing was selected — the destructive path is a no-op; the caller should
    /// not even have reached the confirm dialog, but the guard is honest.
    NoSelection,
    /// The library mutated in memory but the persistence save failed. The shelf
    /// has been rolled back byte-identically and the selection is PRESERVED, so
    /// the user can retry. `error` is the pre-captured (untranslated) detail.
    SaveFailed { error: String },
    /// `n` books were removed and saved. `closed_open_book` is true when the book
    /// that was open in the viewer was among them (the viewer was cleared to the
    /// no-book-open state). `n` counts only the books actually removed
    /// (`RemovalReport::removed`), excluding any stale `not_found` ids.
    Removed { n: usize, closed_open_book: bool },
}

/// Remove every book in `ids` from `library` and persist, rolling back the
/// in-memory shelf byte-identically if the save fails.
///
/// The transaction (issue §4):
/// 1. Capture FULL clones of the books about to be removed (so a rollback can
///    re-insert them WITHOUT the `add()`-trap that would reset
///    `resume_page`/`page_count`/`overrides` — see [`Library::restore`]).
/// 2. `remove_many(ids)` drops them in one retain pass and reports the outcome.
/// 3. `save(library)`; on `Err`, `restore` the captured clones (which re-sorts
///    into natural order) and return the error. Caches are NOT touched on
///    failure — only the persisted shelf is the transaction boundary.
///
/// On success the caller purges thumbnails and clears the selection; on failure it
/// must do neither. `save` is injected (a `LibraryStore` save in production) so this is
/// unit-testable against an in-memory failing/succeeding save.
pub(crate) fn remove_books_with_rollback(
    library: &mut Library,
    ids: &[BookId],
    save: impl FnOnce(&Library) -> Result<(), CoreError>,
) -> Result<RemovalReport, CoreError> {
    // 1. Keep whole-Book clones of the entries we are about to remove, BEFORE the
    //    retain pass drops them, so a failed save can restore them losslessly.
    let removed_books: Vec<Book> = library
        .books()
        .iter()
        .filter(|b| ids.contains(b.id()))
        .cloned()
        .collect();
    // 1b. Snapshot the pre-removal `last_opened` bookmark too: `remove_many` clears
    //     it when the deletion set contains it, so a rollback must hand it back to
    //     recover the truly byte-identical pre-delete state (the "continue reading"
    //     bookmark would otherwise be silently lost on a failed save).
    let prior_last_opened = library.last_opened().cloned();
    // 2. Drop them and report what actually matched (vs. stale not_found inputs).
    let report = library.remove_many(ids);
    // 3. Persist; roll back the in-memory shelf byte-identically on failure.
    match save(library) {
        Ok(()) => Ok(report),
        Err(e) => {
            // `restore` re-inserts the whole clones, re-establishes natural order
            // via the aggregate's own `book_order`, and restores the bookmark —
            // the caller never sorts.
            library.restore(removed_books, prior_last_opened);
            Err(e)
        }
    }
}

/// Whether the open book is among the removed IDs.
pub(crate) fn removed_contains_open(open_book: Option<&BookId>, removed: &[BookId]) -> bool {
    open_book.is_some_and(|open| removed.contains(open))
}

/// Coordinates the "remove the selected books" use case. Mirrors
/// [`OpenBookUseCase`](crate::open_book::OpenBookUseCase): the shared
/// collaborators it threads are fields, so the (single) delete-confirm site calls
/// [`run`](RemoveBooksUseCase::run) with no arguments. It stays lean and headless
/// — it touches no Slint and returns a [`RemoveOutcome`]. The carousel rebuild / status /
/// focus restoration / viewer title-blank all happen in
/// [`finalize_remove`](crate::carousel_refresh::finalize_remove) from that
/// outcome.
pub(crate) struct RemoveBooksUseCase {
    backend: Rc<dyn crate::backend::BookBackend>,
    state: Rc<RefCell<ViewerState>>,
    runtime: RuntimeView,
    dialog_session: Rc<RefCell<DialogSession>>,
    settings: Rc<RefCell<Settings>>,
    library: Rc<RefCell<Library>>,
    search: Rc<RefCell<LibrarySearchState>>,
    selection: Rc<RefCell<LibrarySelectionState>>,
    library_store: LibraryStoreHandle,
    importer: Option<Rc<dyn crate::backend::BookImporter>>,
    thumbs: Arc<dyn ThumbStore>,
}

impl RemoveBooksUseCase {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        state: Rc<RefCell<ViewerState>>,
        runtime: RuntimeView,
        dialog_session: Rc<RefCell<DialogSession>>,
        settings: Rc<RefCell<Settings>>,
        library: Rc<RefCell<Library>>,
        search: Rc<RefCell<LibrarySearchState>>,
        selection: Rc<RefCell<LibrarySelectionState>>,
        library_store: LibraryStoreHandle,
        backend: Rc<dyn crate::backend::BookBackend>,
        importer: Option<Rc<dyn crate::backend::BookImporter>>,
        thumbs: Arc<dyn ThumbStore>,
    ) -> Self {
        Self {
            state,
            runtime,
            dialog_session,
            settings,
            library,
            search,
            selection,
            library_store,
            backend,
            importer,
            thumbs,
        }
    }

    /// Execute the destructive transaction in the issue's non-negotiable order:
    /// snapshot the selection → mutate+save with rollback → purge thumbnails (best
    /// effort) → close the viewer's open book if it was deleted → recompute the
    /// search projection → clear the selection (success only).
    ///
    /// Lean and headless: touches no Slint. Returns [`RemoveOutcome::NoSelection`]
    /// for an empty selection, [`RemoveOutcome::SaveFailed`] (selection PRESERVED,
    /// shelf rolled back) when the persistence save fails, and
    /// [`RemoveOutcome::Removed`] otherwise.
    /// [`finalize_remove`](crate::carousel_refresh::finalize_remove) consumes the
    /// outcome to rebuild the carousel, compose the status line, restore focus, and
    /// blank the viewer title (the Slint side of the headless close recorded by
    /// `closed_open_book`).
    pub(crate) fn run(&self) -> RemoveOutcome {
        // 1. Snapshot the selected IDs (deterministic BTreeSet order). Empty
        //    selection short-circuits before any mutation.
        let ids: Vec<BookId> = self.selection.borrow().selected().cloned().collect();
        if ids.is_empty() {
            return RemoveOutcome::NoSelection;
        }

        // 2. Mutate + save with rollback. The `library.borrow_mut()` is confined
        //    to this statement so the thumbnail cleanup below cannot conflict.
        let report = match remove_books_with_rollback(
            &mut self.library.borrow_mut(),
            &ids,
            |library| save_library(&self.library_store, library),
        ) {
            Ok(report) => report,
            Err(e) => {
                tracing::error!(error = %e, "failed to save library on bulk remove; rolled back");
                // SaveFailed preserves the selection (no `selection.clear()`),
                // so the user can retry; the shelf was rolled back in-memory.
                return RemoveOutcome::SaveFailed {
                    error: format!("{e}"),
                };
            }
        };

        // 3. Purge every cached thumbnail for each removed book.
        for id in &report.removed {
            purge_thumbnails(self.thumbs.as_ref(), id);
        }

        // 4. If the open book was deleted, close it and restore the global view.
        //    Headless only; `closed_open_book` tells `finalize_remove` to blank the title.
        let closed_open_book = {
            let open_book = self.state.borrow().open_book().cloned();
            if removed_contains_open(open_book.as_ref(), &report.removed) {
                self.runtime.close_open_book(
                    self.backend.as_ref(),
                    &self.settings,
                    &self.dialog_session,
                );
                true
            } else {
                false
            }
        };

        if let Some(importer) = &self.importer {
            for id in &report.removed {
                importer.discard(id);
            }
        }

        // 5. Recompute the visible projection against the shrunken library so the
        //    carousel rebuild in `carousel_refresh` reads a fresh, valid index set.
        self.search.borrow_mut().recompute(&self.library.borrow());

        // 6. Selection is cleared ONLY on success (SaveFailed returned earlier).
        self.selection.borrow_mut().clear();

        RemoveOutcome::Removed {
            n: report.removed.len(),
            closed_open_book,
        }
    }
}

/// Selection details presented by the bulk-delete confirmation dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ConfirmDeleteModel {
    /// Total selection, including IDs that no longer resolve in the library.
    pub(crate) count: usize,
    /// Up to [`CONFIRM_DELETE_LIST_CAP`] resolvable titles in selection order.
    pub(crate) titles: Vec<String>,
    pub(crate) more: usize,
    pub(crate) outside_search: usize,
    pub(crate) includes_open_book: bool,
}

pub(crate) fn confirm_delete_model(
    selection: &LibrarySelectionState,
    search: &LibrarySearchState,
    library: &Library,
    open_book: Option<&BookId>,
) -> ConfirmDeleteModel {
    let count = selection.count();
    let titles = selection
        .selected()
        .filter_map(|id| library.book(id))
        .take(CONFIRM_DELETE_LIST_CAP)
        .map(|book| book.title().to_owned())
        .collect();
    let visible_selected =
        crate::selection_projection::visible_selected_count(selection, search, library);
    ConfirmDeleteModel {
        count,
        titles,
        more: count.saturating_sub(CONFIRM_DELETE_LIST_CAP),
        outside_search: count.saturating_sub(visible_selected),
        includes_open_book: open_book.is_some_and(|id| selection.contains(id)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view_sync::{stored_resume, LeavePointService, ViewModeRoute};
    use crate::viewport::ViewportState;
    use gashuu_core::{CoverMode, FitMode, PageCount, ReadingDirection, ResolvedView, SpreadMode};

    /// Build a real failing `CoreError` for the save-result arguments. Uses the
    /// `Io` variant (the simplest existing variant; `CoreError: From<io::Error>`),
    /// constructed from an `std::io::Error`. No core changes — just construction.
    fn err() -> CoreError {
        std::io::Error::other("x").into()
    }

    // ---- remove_books_with_rollback ---------------------------------------

    /// Build a library with three books, the middle one carrying a non-default
    /// reading position so the `add()`-trap (which resets resume_page to 0) would
    /// surface in a byte-comparison rollback test.
    fn lib_with_three() -> Library {
        let mut lib = Library::new();
        for name in ["a.cbz", "b.cbz", "c.cbz"] {
            assert!(lib
                .add(
                    BookId::new(format!("/manga/{name}")),
                    name.trim_end_matches(".cbz").into()
                )
                .is_some());
        }
        assert!(lib.set_resume_page(&BookId::new("/manga/b.cbz"), 17));
        assert!(lib.set_page_count(&BookId::new("/manga/b.cbz"), PageCount::new(80).unwrap()));
        lib
    }

    #[test]
    fn rollback_restores_library_byte_identically_on_save_failure() {
        // The rollback path's whole point: a failed save must leave the shelf byte-
        // identical, even for non-default resume_page/page_count the add()-trap would reset.
        let mut lib = lib_with_three();
        let before = lib.to_json().unwrap();

        let result = remove_books_with_rollback(
            &mut lib,
            &[BookId::new("/manga/b.cbz"), BookId::new("/manga/c.cbz")],
            |_| Err(err()),
        );

        assert!(result.is_err(), "a failing save must return Err");
        assert_eq!(
            lib.to_json().unwrap(),
            before,
            "the shelf must be byte-identical after a rolled-back save"
        );
        assert_eq!(lib.books().len(), 3, "all books restored");
        assert_eq!(
            stored_resume(&lib, &BookId::new("/manga/b.cbz")),
            17,
            "restored book keeps its resume_page (add() would reset it to 0)"
        );
    }

    #[test]
    fn rollback_restores_last_opened_bookmark_on_save_failure() {
        // The Alloy counterexample end-to-end: the open book is deleted (so remove_many
        // clears last_opened), the save fails, and the rollback must restore the bookmark
        // alongside the books — otherwise "continue reading" is silently lost.
        let mut lib = Library::new();
        for name in ["a.cbz", "b.cbz"] {
            assert!(lib
                .add(
                    BookId::new(format!("/manga/{name}")),
                    name.trim_end_matches(".cbz").into()
                )
                .is_some());
        }
        let b = BookId::new("/manga/b.cbz");
        lib.register_opened(&b, "b", None);
        assert_eq!(lib.last_opened(), Some(&b), "B is the bookmark");

        let result = remove_books_with_rollback(&mut lib, std::slice::from_ref(&b), |_| Err(err()));

        assert!(result.is_err(), "a failing save must return Err");
        assert_eq!(lib.books().len(), 2, "both books restored");
        assert_eq!(
            lib.last_opened(),
            Some(&b),
            "rollback must restore the last_opened bookmark, not just the books"
        );
    }

    #[test]
    fn success_path_returns_report_and_keeps_removal() {
        // On a successful save the books stay removed and the report names them.
        let mut lib = lib_with_three();
        let report = remove_books_with_rollback(
            &mut lib,
            &[BookId::new("/manga/a.cbz"), BookId::new("/manga/c.cbz")],
            |_| Ok(()),
        )
        .expect("a succeeding save returns Ok(report)");

        assert_eq!(report.removed.len(), 2, "two books reported removed");
        assert!(report.not_found.is_empty());
        let titles: Vec<&str> = lib.books().iter().map(|b| b.title()).collect();
        assert_eq!(titles, vec!["b"], "only the unremoved book survives");
    }

    #[test]
    fn report_excludes_not_found_paths_from_the_removed_count() {
        // A stale path (no stored book) is reported not_found, NOT among removed,
        // so the user-facing "removed N" never over-counts a path already gone.
        let mut lib = lib_with_three();
        let report = remove_books_with_rollback(
            &mut lib,
            &[BookId::new("/manga/a.cbz"), BookId::new("/manga/ghost.cbz")],
            |_| Ok(()),
        )
        .expect("succeeding save");

        assert_eq!(report.removed, vec![BookId::new("/manga/a.cbz")]);
        assert_eq!(
            report.not_found,
            vec![BookId::new("/manga/ghost.cbz")],
            "the stale path is not_found, excluded from the removed count"
        );
    }

    // ---- removed_contains_open (open-book-close decision table) ------------

    #[test]
    fn removed_contains_open_decides_close() {
        let [a, b, c] = ["/manga/a.cbz", "/manga/b.cbz", "/manga/c.cbz"].map(BookId::new);
        let removed = [a.clone(), b];
        for (open_book, removed, expected) in [
            (Some(&a), &removed, true),
            (Some(&c), &removed, false),
            (None, &removed, false),
        ] {
            assert_eq!(
                removed_contains_open(open_book, removed),
                expected,
                "{open_book:?}"
            );
        }
    }

    /// A library + search + selection fixture with `n` books named `book00..`,
    /// all visible under the empty query. Returns the pieces the builder needs.
    fn delete_fixture(n: usize) -> (Library, LibrarySearchState, LibrarySelectionState) {
        let mut lib = Library::new();
        for i in 0..n {
            assert!(lib
                .add(
                    BookId::new(format!("/manga/book{i:02}.cbz")),
                    format!("book{i:02}")
                )
                .is_some());
        }
        let mut search = LibrarySearchState::default();
        search.set_query(String::new(), &lib);
        let selection = LibrarySelectionState::default();
        (lib, search, selection)
    }

    mod props {
        use super::*;
        use crate::{
            backend::{fake::FakeBackend, BookServices},
            cover_loader::CoverController,
            handlers::wire_selection_handlers,
            i18n::Localizer,
            page_loader::PageController,
            stores::PersistenceContext,
            test_support::headless_window,
            thumbnail_strip::ThumbnailController,
            viewer_presenter::ViewerPresenter,
            CarouselRefresh, ViewerWindow,
        };
        use gashuu_core::{Language, NullThumbStore};
        use proptest::prelude::*;
        use slint::Model;

        fn confirmation_window() -> (ViewerWindow, CarouselRefresh) {
            let ui = headless_window();
            let backend = FakeBackend::new();
            let settings = Rc::new(RefCell::new(Settings::default()));
            let state = Rc::new(RefCell::new(ViewerState::new()));
            let viewport = Rc::new(RefCell::new(ViewportState::from_settings(
                &settings.borrow(),
            )));
            let dialog = Rc::new(RefCell::new(DialogSession::new()));
            let carousel = CarouselRefresh {
                library: Default::default(),
                library_store: Rc::new(None),
                covers: Rc::new(CoverController::new(backend.clone(), settings.clone())),
                search: Default::default(),
                selection: Default::default(),
                localizer: Rc::new(Localizer::new(Language::En)),
            };
            let viewer = ViewerPresenter::new(
                state.clone(),
                viewport.clone(),
                Rc::new(PageController::new(backend.clone())),
                carousel.localizer.clone(),
            );
            let persistence = PersistenceContext {
                leave_point: Rc::new(LeavePointService::new(
                    state.clone(),
                    RuntimeView::new(state, viewport),
                    dialog.clone(),
                    settings.clone(),
                    carousel.library.clone(),
                    carousel.library_store.clone(),
                )),
                settings,
                settings_store: Rc::new(None),
                library_store: carousel.library_store.clone(),
            };
            let services = BookServices {
                backend: backend.clone(),
                importer: None,
                thumb_store: Arc::new(NullThumbStore),
            };
            let strip = Rc::new(ThumbnailController::new(&ui, backend));
            wire_selection_handlers(
                &ui,
                &viewer,
                &carousel,
                &persistence,
                &services,
                &dialog,
                &strip,
            );
            (ui, carousel)
        }

        // The window and callbacks can serve every case on the same test thread.
        thread_local! {
            static CONFIRMATION: (ViewerWindow, CarouselRefresh) = confirmation_window();
        }

        proptest! {
            /// The dialog counts the selection and lists capped titles, overflow, then books outside the search.
            #[test]
            fn prop_confirm_body_lists_capped_titles_then_more_then_outside(
                (n, visible) in (1usize..=25).prop_flat_map(|n| (Just(n), 0..=n)),
            ) {
                prop_assert_eq!(CONFIRM_DELETE_LIST_CAP, 10);
                let mut lib = Library::new();
                let mut sel = LibrarySelectionState::default();
                let mut expected = Vec::new();
                for i in 0..n {
                    let id = BookId::new(format!("/manga/{i:02}.cbz"));
                    let group = if i < visible { "shown" } else { "hidden" };
                    // Deliberately put titles in reverse natural order relative to the IDs.
                    let title = format!("Book {:02} {group}", n - i);
                    lib.add(id.clone(), title.clone());
                    sel.insert(id);
                    if i < CONFIRM_DELETE_LIST_CAP {
                        expected.push(title);
                    }
                }
                let mut search = LibrarySearchState::default();
                search.set_query("shown".into(), &lib);
                if n > CONFIRM_DELETE_LIST_CAP {
                    expected.push(format!("\u{2026}and {} more", n - CONFIRM_DELETE_LIST_CAP));
                }
                if visible < n {
                    expected.push(format!("Includes {} book(s) outside the current search.", n - visible));
                }

                CONFIRMATION.with(|(ui, carousel)| {
                    *carousel.library.borrow_mut() = lib;
                    *carousel.search.borrow_mut() = search;
                    *carousel.selection.borrow_mut() = sel;
                    ui.invoke_carousel_request_delete();
                    let actual: Vec<_> = ui.get_confirm_delete_body_lines().iter()
                        .map(|line| line.to_string()).collect();
                    prop_assert!(ui.get_show_confirm_delete());
                    prop_assert_eq!(ui.get_confirm_delete_title().to_string(), format!("Delete {n} book(s)?"));
                    prop_assert_eq!(actual, expected);
                    prop_assert!(ui.get_confirm_delete_warning().is_empty());
                    Ok(())
                })?;
            }
        }
    }

    #[test]
    fn confirm_delete_lists_titles_in_path_order() {
        let mut lib = Library::new();
        let spaced = BookId::new("/m/A 2.cbz");
        let nested = BookId::new("/m/A/1.cbz");
        lib.add(spaced.clone(), "A 2".into());
        lib.add(nested.clone(), "1".into());
        let mut selection = LibrarySelectionState::default();
        selection.insert(spaced);
        selection.insert(nested);
        let mut search = LibrarySearchState::default();
        search.recompute(&lib);

        let model = confirm_delete_model(&selection, &search, &lib, None);
        assert_eq!(model.titles, ["1", "A 2"]);
    }

    #[test]
    fn confirm_delete_warns_when_open_book_is_selected() {
        let (lib, search, mut sel) = delete_fixture(2);
        let open = BookId::new("/manga/book00.cbz");
        sel.toggle(open.clone());
        let model = confirm_delete_model(&sel, &search, &lib, Some(&open));
        assert!(model.includes_open_book);
    }

    #[test]
    fn confirm_delete_no_warning_when_open_book_not_selected() {
        let (lib, search, mut sel) = delete_fixture(2);
        // Select book01, but the open book is book00 (not selected).
        sel.toggle(BookId::new("/manga/book01.cbz"));
        let open = BookId::new("/manga/book00.cbz");
        let model = confirm_delete_model(&sel, &search, &lib, Some(&open));
        assert!(!model.includes_open_book);
    }

    #[test]
    fn confirm_delete_skips_unresolvable_path() {
        // Projection drift: a path with no library entry is skipped from the LIST but
        // still counts (honesty rule), and being outside search adds an outside-search line.
        let (lib, search, mut sel) = delete_fixture(1);
        sel.toggle(BookId::new("/manga/book00.cbz")); // resolvable
        sel.toggle(BookId::new("/manga/ghost.cbz")); // not in library
        let model = confirm_delete_model(&sel, &search, &lib, None);
        assert_eq!(model.titles, ["book00"]);
        assert_eq!(model.count, 2);
        assert_eq!(model.outside_search, 1);
    }

    #[test]
    fn remove_books_purges_every_thumbnail_of_removed_books_only() {
        use crate::recording_thumb_store::{Call, RecordingThumbStore};

        let dir = tempfile::tempdir().unwrap();
        let library = lib_with_three();
        let a = BookId::new("/manga/a.cbz");
        let b = BookId::new("/manga/b.cbz");
        // A has an unknown page count and B has a known count, so a purge
        // gated on a known page count would fail this test.
        assert_eq!(
            library.book(&a).and_then(|bk| bk.progress().total()),
            None,
            "book A should have no recorded page count"
        );
        assert_eq!(
            library.book(&b).and_then(|bk| bk.progress().total()),
            PageCount::new(80),
            "book B should have a recorded page count of 80"
        );
        let mut selection = LibrarySelectionState::default();
        for id in [&a, &b, &BookId::new("/manga/absent.cbz")] {
            selection.insert(id.clone());
        }
        let thumbs = std::sync::Arc::new(RecordingThumbStore::default());
        let importer = crate::backend::fake::FakeBackend::new();
        let settings = Settings::default();
        let state = Rc::new(RefCell::new(ViewerState::from_settings(&settings)));
        let viewport = Rc::new(RefCell::new(ViewportState::from_settings(&settings)));
        let use_case = RemoveBooksUseCase::new(
            Rc::clone(&state),
            RuntimeView::new(state, viewport),
            Rc::new(RefCell::new(DialogSession::new())),
            Rc::new(RefCell::new(settings)),
            Rc::new(RefCell::new(library)),
            Rc::new(RefCell::new(LibrarySearchState::default())),
            Rc::new(RefCell::new(selection)),
            Rc::new(Some(gashuu_core::LibraryStore::new(
                dir.path().join("library.json"),
            ))),
            crate::backend::fake::FakeBackend::new(),
            Some(importer.clone()),
            thumbs.clone(),
        );

        assert_eq!(
            use_case.run(),
            RemoveOutcome::Removed {
                n: 2,
                closed_open_book: false
            }
        );
        assert_eq!(
            importer.calls(),
            [
                crate::backend::fake::Call::Discard(a.clone()),
                crate::backend::fake::Call::Discard(b.clone())
            ]
        );
        assert_eq!(
            thumbs.take_calls(),
            [Call::PurgeBook(a), Call::PurgeBook(b)]
        );
    }

    struct RemovedOpenBook {
        runtime: RuntimeView,
        settings: Rc<RefCell<Settings>>,
        leave_point: LeavePointService,
    }

    fn remove_open_book_with_view_override() -> RemovedOpenBook {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("page.png"), []).unwrap();
        let mut defaults = Settings::default();
        defaults.set_view_defaults(ResolvedView {
            reading_direction: ReadingDirection::Ltr,
            spread_mode: SpreadMode::Single,
            cover_mode: CoverMode::Standalone,
            fit_mode: FitMode::Whole,
        });
        let state = Rc::new(RefCell::new(ViewerState::from_settings(&defaults)));
        let viewport = Rc::new(RefCell::new(ViewportState::from_settings(&defaults)));
        let runtime = RuntimeView::new(Rc::clone(&state), viewport);
        let global_view = defaults.view_defaults();
        let settings = Rc::new(RefCell::new(defaults));
        state.borrow_mut().open_path(dir.path()).unwrap();
        runtime.apply(ResolvedView {
            reading_direction: ReadingDirection::Rtl,
            spread_mode: SpreadMode::Double,
            cover_mode: CoverMode::Paired,
            fit_mode: FitMode::Actual,
        });
        let id = state.borrow().open_book().cloned().unwrap();
        let mut library = Library::new();
        assert!(library.add(id.clone(), "Book".into()).is_some());
        let library = Rc::new(RefCell::new(library));
        let mut selection = LibrarySelectionState::default();
        selection.insert(id);
        let dialog_session = Rc::new(RefCell::new(DialogSession::new()));
        let library_store = Rc::new(Some(gashuu_core::LibraryStore::new(
            dir.path().join("library.json"),
        )));
        let leave_point = LeavePointService::new(
            Rc::clone(&state),
            runtime.clone(),
            Rc::clone(&dialog_session),
            Rc::clone(&settings),
            Rc::clone(&library),
            Rc::clone(&library_store),
        );
        let use_case = RemoveBooksUseCase::new(
            Rc::clone(&state),
            runtime.clone(),
            dialog_session,
            Rc::clone(&settings),
            library,
            Rc::new(RefCell::new(LibrarySearchState::default())),
            Rc::new(RefCell::new(selection)),
            library_store,
            crate::backend::fake::FakeBackend::new(),
            None,
            Arc::new(gashuu_core::NullThumbStore),
        );
        assert_eq!(
            use_case.run(),
            RemoveOutcome::Removed {
                n: 1,
                closed_open_book: true,
            }
        );
        assert!(state.borrow().open_book().is_none());
        assert_eq!(settings.borrow().view_defaults(), global_view);
        RemovedOpenBook {
            runtime,
            settings,
            leave_point,
        }
    }

    #[test]
    fn removing_the_open_book_resets_runtime_to_global_view() {
        let fixture = remove_open_book_with_view_override();
        assert_eq!(
            fixture.runtime.current(),
            fixture.settings.borrow().view_defaults()
        );
    }

    #[test]
    fn removing_the_open_book_then_exit_leaves_global_settings_unchanged() {
        assert_removal_preserves_global_view(ViewModeRoute::AppExit);
    }

    #[test]
    fn removing_the_open_book_then_suspend_leaves_global_settings_unchanged() {
        assert_removal_preserves_global_view(ViewModeRoute::Suspend);
    }

    fn assert_removal_preserves_global_view(route: ViewModeRoute) {
        let fixture = remove_open_book_with_view_override();
        let defaults = fixture.settings.borrow().view_defaults();
        assert_eq!(defaults.reading_direction, ReadingDirection::Ltr);
        fixture.leave_point.persist_with(route, |_| Ok(())).unwrap();
        assert_eq!(fixture.settings.borrow().view_defaults(), defaults);
    }

    // ---- the pending-inherit discard on remove (#540, scope item 6) --------

    /// Deleting the OPEN book must discard that book's pending "reset to global"
    /// intent along with the book itself. The closed viewer uses the global view,
    /// which still matches the recorded intent, so `clear_pending_inherit()` must
    /// explicitly discard it.
    #[test]
    fn removing_open_book_closes_its_session_and_discards_pending_inherit() {
        let book_dir = tempfile::tempdir().expect("create book directory");
        let store_dir = tempfile::tempdir().expect("create store directory");
        let mut raw = Settings::default();
        raw.set_view_defaults(ResolvedView {
            reading_direction: ReadingDirection::Rtl,
            spread_mode: SpreadMode::Double,
            cover_mode: CoverMode::Paired,
            fit_mode: FitMode::Actual,
        });
        let state = Rc::new(RefCell::new(ViewerState::from_settings(&raw)));
        let viewport = Rc::new(RefCell::new(ViewportState::from_settings(&raw)));
        let runtime = RuntimeView::new(Rc::clone(&state), viewport);
        let settings = Rc::new(RefCell::new(raw));
        state
            .borrow_mut()
            .open_path(book_dir.path())
            .expect("open the fixture book");
        let open = state
            .borrow()
            .open_book()
            .cloned()
            .expect("the fixture book must be open");

        let mut lib = Library::new();
        assert!(lib
            .add(
                open.clone(),
                state.borrow().open_title().unwrap().to_owned()
            )
            .is_some());
        let library = Rc::new(RefCell::new(lib));
        let mut search = LibrarySearchState::default();
        search.recompute(&library.borrow());
        let mut selection = LibrarySelectionState::default();
        selection.insert(open.clone());

        // Arm the intent the way the dialog does: move the runtime off the globals,
        // then reset it back, so the recorded view is genuinely re-installed.
        let session = Rc::new(RefCell::new(DialogSession::new()));
        let _ = state
            .borrow_mut()
            .set_spread_mode(gashuu_core::SpreadMode::Single);
        session.borrow_mut().reset_to_global(&runtime, &settings);
        assert!(
            session.borrow().inherit_pending(runtime.current()),
            "fixture must arm the pending intent before the removal"
        );

        let backend = crate::backend::fake::FakeBackend::new();
        let old = state.borrow().session().unwrap();
        let mut use_case = RemoveBooksUseCase::new(
            Rc::clone(&state),
            runtime.clone(),
            Rc::clone(&session),
            Rc::clone(&settings),
            Rc::clone(&library),
            Rc::new(RefCell::new(search)),
            Rc::new(RefCell::new(selection)),
            Rc::new(Some(gashuu_core::LibraryStore::new(
                store_dir.path().join("library.json"),
            ))),
            backend.clone(),
            Some(backend.clone()),
            Arc::new(gashuu_core::NullThumbStore),
        );

        let saved_store = use_case.library_store.clone();
        use_case.library_store = Rc::new(Some(gashuu_core::LibraryStore::new(
            store_dir.path().to_path_buf(),
        )));
        assert!(matches!(use_case.run(), RemoveOutcome::SaveFailed { .. }));
        assert!(backend.calls().is_empty());
        use_case.library_store = saved_store;
        assert_eq!(
            use_case.run(),
            RemoveOutcome::Removed {
                n: 1,
                closed_open_book: true
            }
        );

        assert_eq!(
            backend.calls(),
            [
                crate::backend::fake::Call::Close(old),
                crate::backend::fake::Call::Discard(open)
            ]
        );
        // Removal restores the global runtime view. The recorded view still
        // matches it, so the discard has to be explicit.
        assert!(
            !session.borrow().inherit_pending(runtime.current()),
            "deleting the open book must discard its pending reset intent"
        );
    }

    #[test]
    fn bulk_remove_and_empty_reject_close_the_book_the_same_way() {
        use crate::backend::{fake::FakeBackend, OpenedBook};
        use crate::open_book::{OpenBookUseCase, OpenOutcome};

        for bulk_remove in [true, false] {
            let dir = tempfile::tempdir().unwrap();
            let mut defaults = Settings::default();
            defaults.set_view_defaults(ResolvedView {
                reading_direction: ReadingDirection::Ltr,
                spread_mode: SpreadMode::Single,
                cover_mode: CoverMode::Standalone,
                fit_mode: FitMode::Whole,
            });
            let globals = defaults.view_defaults();
            let state = Rc::new(RefCell::new(ViewerState::from_settings(&defaults)));
            let viewport = Rc::new(RefCell::new(ViewportState::from_settings(&defaults)));
            let runtime = RuntimeView::new(Rc::clone(&state), viewport);
            let settings = Rc::new(RefCell::new(defaults));
            let dialog_session = Rc::new(RefCell::new(DialogSession::new()));
            let backend = FakeBackend::new();
            let open_id = BookId::new("/manga/open.cbz");
            let empty_id = BookId::new("/manga/empty.cbz");
            let mut library = Library::new();
            assert!(library.add(open_id.clone(), "Open".into()).is_some());
            assert!(library.add(empty_id.clone(), "Empty".into()).is_some());
            let library = Rc::new(RefCell::new(library));
            let store = Rc::new(Some(gashuu_core::LibraryStore::new(
                dir.path().join("library.json"),
            )));
            let _ = state.borrow_mut().install_opened(&OpenedBook {
                session: backend.new_session(),
                id: open_id.clone(),
                page_count: PageCount::new(3),
                skipped: 0,
                listing_truncated: false,
                is_dir: false,
            });
            dialog_session
                .borrow_mut()
                .reset_to_global(&runtime, &settings);
            assert!(dialog_session.borrow().inherit_pending(runtime.current()));
            runtime.apply(ResolvedView {
                reading_direction: ReadingDirection::Rtl,
                spread_mode: SpreadMode::Double,
                cover_mode: CoverMode::Paired,
                fit_mode: FitMode::Width,
            });

            if bulk_remove {
                let mut selection = LibrarySelectionState::default();
                selection.insert(open_id);
                let remove = RemoveBooksUseCase::new(
                    Rc::clone(&state),
                    runtime.clone(),
                    Rc::clone(&dialog_session),
                    Rc::clone(&settings),
                    Rc::clone(&library),
                    Rc::new(RefCell::new(LibrarySearchState::default())),
                    Rc::new(RefCell::new(selection)),
                    store,
                    backend,
                    None,
                    Arc::new(gashuu_core::NullThumbStore),
                );
                assert_eq!(
                    remove.run(),
                    RemoveOutcome::Removed {
                        n: 1,
                        closed_open_book: true
                    }
                );
            } else {
                let leave_point = Rc::new(LeavePointService::new(
                    Rc::clone(&state),
                    runtime.clone(),
                    Rc::clone(&dialog_session),
                    Rc::clone(&settings),
                    Rc::clone(&library),
                    Rc::clone(&store),
                ));
                let open = OpenBookUseCase::new(
                    Rc::clone(&state),
                    Rc::clone(&settings),
                    runtime.clone(),
                    Rc::clone(&dialog_session),
                    Rc::clone(&library),
                    leave_point,
                    Box::new(move |library| save_library(&store, library)),
                    Box::new(|_| Ok(())),
                    backend.clone(),
                    None,
                    Arc::new(gashuu_core::NullThumbStore),
                );
                assert!(matches!(
                    open.apply_opened(
                        &empty_id,
                        Ok(OpenedBook {
                            session: backend.new_session(),
                            id: empty_id.clone(),
                            page_count: None,
                            skipped: 0,
                            listing_truncated: false,
                            is_dir: false,
                        })
                    ),
                    OpenOutcome::EmptyBookRejected { removed: true, .. }
                ));
            }
            let current = runtime.current();
            assert_eq!(state.borrow().session(), None);
            assert_eq!(current, globals);
            assert!(!dialog_session.borrow().inherit_pending(current));
        }
    }
}
