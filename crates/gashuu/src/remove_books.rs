//! The "remove the selected books" bulk-delete application use case, split out
//! of `app.rs` (#241).
//!
//! The bulk-remove surface here ([`RemoveBooksUseCase`] + [`RemoveOutcome`] +
//! [`remove_books_with_rollback`] + [`removed_contains_open`] + the
//! [`ConfirmDeleteContent`] builder) is consumed by the library handlers and the
//! Slint `ConfirmDialog` wiring, the destructive-delete handlers in
//! `handlers::library` being the live runtime callers (PR-5 #129). The use case
//! is lean and headless — it returns a [`RemoveOutcome`] and touches no Slint; the
//! UI tail lives in
//! [`finalize_remove`](crate::carousel_refresh::finalize_remove).

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use gashuu_core::{Book, BookId, CoreError, Library, RemovalReport, Settings, ThumbStore};
use i18n_embed::fluent::FluentLanguageLoader;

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

/// Fully localized display content for the bulk-delete confirmation dialog, built by
/// [`confirm_delete_content`] and rendered by the Slint `ConfirmDialog`. Each
/// field is already localized (the builder resolves them via the active loader),
/// but the struct itself carries no i18n logic — it is a plain data bundle so the
/// composition (truncation, the outside-search line, the open-book warning) is
/// unit-testable without a live `ViewerWindow`.
pub(crate) struct ConfirmDeleteContent {
    /// Dialog title, e.g. "Remove 3 books?" — driven by the TOTAL selection count.
    pub title: String,
    /// Up to [`CONFIRM_DELETE_LIST_CAP`] selected book titles (in selection /
    /// `BTreeSet` ID order), followed by an "…and M more" line when the
    /// selection exceeds the cap, and finally an "N selected outside the current
    /// search" line when some selected books are not in the visible projection.
    pub body_lines: Vec<String>,
    /// Reassurance that the files on disk are kept (only the library entry goes).
    pub info: String,
    /// Warning shown when the currently OPEN book is among the selection (it will
    /// be closed). Empty string when no open book is selected.
    pub warning: String,
}

/// Build the [`ConfirmDeleteContent`] for the current selection. Pure (no I/O,
/// no Slint) and fully testable.
///
/// - `title` uses the TOTAL selection count (`selection.count()`).
/// - `body_lines` lists up to [`CONFIRM_DELETE_LIST_CAP`] resolvable titles in
///   selection order. A selected ID with no library entry (projection drift)
///   is skipped from the LIST but still counts toward the title/`count()` — we
///   stay honest: the title reflects what the user selected, the list reflects
///   what we can name.
/// - When `count > CAP`, an "…and M more" line is appended (`M = count - CAP`).
/// - When some selected books are outside the visible search projection
///   (`count > visible_selected_count`), an "N selected outside the current
///   search" line is appended LAST so the user is not surprised that filtered-out
///   books are deleted too.
/// - `warning` is non-empty only when `open_book` is selected.
pub(crate) fn confirm_delete_content(
    loader: &FluentLanguageLoader,
    selection: &LibrarySelectionState,
    search: &LibrarySearchState,
    library: &Library,
    open_book: Option<&BookId>,
) -> ConfirmDeleteContent {
    let count = selection.count();

    // List up to CAP resolvable titles in selection order; an ID absent from the
    // library is skipped from the LIST but still counts toward `count` (see fn doc).
    let mut body_lines: Vec<String> = selection
        .selected()
        .filter_map(|id| library.book(id))
        .take(CONFIRM_DELETE_LIST_CAP)
        .map(|book| book.title().to_string())
        .collect();

    // "…and M more" when the TOTAL selection exceeds the listed cap.
    if count > CONFIRM_DELETE_LIST_CAP {
        body_lines.push(crate::i18n::dynamic::confirm_delete_more(
            loader,
            count - CONFIRM_DELETE_LIST_CAP,
        ));
    }

    // "N selected outside the current search" as the LAST body line, when some
    // selected books are not in the visible projection.
    let visible_selected =
        crate::selection_projection::visible_selected_count(selection, search, library);
    if count > visible_selected {
        body_lines.push(crate::i18n::dynamic::confirm_delete_outside_search(
            loader,
            count - visible_selected,
        ));
    }

    // The open-book warning fires only when the open file is itself selected.
    let warning = match open_book {
        Some(open) if selection.contains(open) => {
            crate::i18n::dynamic::confirm_delete_open_book(loader)
        }
        _ => String::new(),
    };

    ConfirmDeleteContent {
        title: crate::i18n::dynamic::confirm_delete_title(loader, count),
        body_lines,
        info: crate::i18n::dynamic::confirm_delete_keep_files(loader),
        warning,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view_sync::{LeavePointService, ViewModeRoute};
    use crate::viewport::ViewportState;
    use gashuu_core::{CoverMode, FitMode, ReadingDirection, ResolvedView, SpreadMode};
    use std::num::NonZeroUsize;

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
        assert!(lib.set_page_count(&BookId::new("/manga/b.cbz"), NonZeroUsize::new(80).unwrap()));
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
            lib.book(&BookId::new("/manga/b.cbz"))
                .map(|b| b.progress().last_viewed())
                .unwrap_or(0),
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
    fn open_book_in_removed_decides_close() {
        let removed = vec![BookId::new("/manga/a.cbz"), BookId::new("/manga/b.cbz")];
        assert!(
            removed_contains_open(Some(&BookId::new("/manga/b.cbz")), &removed),
            "an open book among the removed paths triggers a close"
        );
    }

    #[test]
    fn open_book_not_in_removed_keeps_viewer() {
        let removed = vec![BookId::new("/manga/a.cbz")];
        assert!(
            !removed_contains_open(Some(&BookId::new("/manga/keep.cbz")), &removed),
            "an open book outside the removed set must not be closed"
        );
    }

    #[test]
    fn nothing_open_never_closes() {
        let removed = vec![BookId::new("/manga/a.cbz")];
        assert!(
            !removed_contains_open(None, &removed),
            "no open book means there is nothing to close"
        );
    }

    // These build a real En loader and assert STRUCTURALLY (line counts, count digits)
    // rather than byte-exact strings, to avoid coupling to the i18n functions' wording.

    use gashuu_core::Language;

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

    fn en_loader() -> crate::i18n::Localizer {
        crate::i18n::Localizer::new(Language::En)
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

        let loc = en_loader();
        let content = confirm_delete_content(loc.loader(), &selection, &search, &lib, None);
        assert_eq!(content.body_lines, ["1", "A 2"]);
    }

    #[test]
    fn confirm_content_lists_titles_and_title_carries_count() {
        let (lib, search, mut sel) = delete_fixture(3);
        for i in 0..3 {
            sel.toggle(BookId::new(format!("/manga/book{i:02}.cbz")));
        }
        let loc = en_loader();
        let content = confirm_delete_content(loc.loader(), &sel, &search, &lib, None);

        // Three resolvable titles, no truncation, no outside-search line.
        assert_eq!(content.body_lines.len(), 3, "all three titles listed");
        assert!(
            content.title.contains('3'),
            "title must carry the selection count, got {:?}",
            content.title
        );
        assert!(
            !content.info.is_empty(),
            "keep-files info is always present"
        );
        assert!(content.warning.is_empty(), "no open book ⇒ no warning");
    }

    #[test]
    fn confirm_content_truncates_beyond_cap_with_more_line() {
        // 12 selected ⇒ 10 titles + 1 "…and 2 more" line = 11 body lines.
        let (lib, search, mut sel) = delete_fixture(12);
        for i in 0..12 {
            sel.toggle(BookId::new(format!("/manga/book{i:02}.cbz")));
        }
        let loc = en_loader();
        let content = confirm_delete_content(loc.loader(), &sel, &search, &lib, None);

        assert_eq!(
            content.body_lines.len(),
            CONFIRM_DELETE_LIST_CAP + 1,
            "10 titles + 1 'and M more' line"
        );
        let more = content.body_lines.last().unwrap();
        assert!(
            more.contains('2'),
            "the 'and M more' line must carry M = count - cap = 2, got {more:?}"
        );
        assert!(content.title.contains("12"), "title carries the full count");
    }

    #[test]
    fn confirm_content_both_truncation_and_outside_search_lines_appended() {
        // Narrow the query so only book00 is visible but select all 12 (M=2, N=11 distinct).
        // Ordering contract: "and M more" ALWAYS precedes the outside-search line.
        let (lib, mut search, mut sel) = delete_fixture(12);
        // Only "book00" contains the literal "book00" as a substring (book01 etc.
        // do not); the query is an exact substring match, case-insensitive.
        search.set_query("book00".to_string(), &lib);
        for i in 0..12 {
            sel.toggle(BookId::new(format!("/manga/book{i:02}.cbz")));
        }
        let loc = en_loader();
        let content = confirm_delete_content(loc.loader(), &sel, &search, &lib, None);

        assert_eq!(
            content.body_lines.len(),
            CONFIRM_DELETE_LIST_CAP + 2,
            "CAP titles + 'and M more' + outside-search line, got {:?}",
            content.body_lines
        );
        // Index CAP must be the "…and M more" line (M = 12 - 10 = 2).
        let more_line = &content.body_lines[CONFIRM_DELETE_LIST_CAP];
        assert!(
            more_line.contains('2'),
            "'and M more' line at index CAP must carry M = 2, got {more_line:?}"
        );
        // Index CAP+1 must be the outside-search line (12 - 1 visible = 11).
        let outside_line = &content.body_lines[CONFIRM_DELETE_LIST_CAP + 1];
        assert!(
            outside_line.contains("11"),
            "outside-search line at index CAP+1 must carry 11, got {outside_line:?}"
        );
        assert!(
            content.title.contains("12"),
            "title carries the full selection count, got {:?}",
            content.title
        );
    }

    #[test]
    fn confirm_content_appends_outside_search_line() {
        // 3 books; narrow the query so only one is visible, but select all three.
        // count(3) > visible_selected(1) ⇒ an outside-search line is appended.
        let (lib, mut search, mut sel) = delete_fixture(3);
        // Only book00 matches this query.
        search.set_query("book00".to_string(), &lib);
        for i in 0..3 {
            sel.toggle(BookId::new(format!("/manga/book{i:02}.cbz")));
        }
        let loc = en_loader();
        let content = confirm_delete_content(loc.loader(), &sel, &search, &lib, None);

        // 3 titles + 1 outside-search line (count - visible_selected = 3 - 1 = 2).
        assert_eq!(
            content.body_lines.len(),
            4,
            "3 titles + outside-search line"
        );
        let last = content.body_lines.last().unwrap();
        assert!(
            last.contains('2'),
            "outside-search line must carry 2 (count - visible_selected), got {last:?}"
        );
    }

    #[test]
    fn confirm_content_no_outside_search_line_when_all_visible() {
        // All selected books are visible ⇒ no outside-search line.
        let (lib, search, mut sel) = delete_fixture(2);
        for i in 0..2 {
            sel.toggle(BookId::new(format!("/manga/book{i:02}.cbz")));
        }
        let loc = en_loader();
        let content = confirm_delete_content(loc.loader(), &sel, &search, &lib, None);
        assert_eq!(
            content.body_lines.len(),
            2,
            "no outside-search line when the whole selection is visible"
        );
    }

    #[test]
    fn confirm_content_warns_when_open_book_is_selected() {
        let (lib, search, mut sel) = delete_fixture(2);
        let open = BookId::new("/manga/book00.cbz");
        sel.toggle(open.clone());
        let loc = en_loader();
        let content = confirm_delete_content(loc.loader(), &sel, &search, &lib, Some(&open));
        assert!(
            !content.warning.is_empty(),
            "the open book being selected must produce a non-empty warning"
        );
    }

    #[test]
    fn confirm_content_no_warning_when_open_book_not_selected() {
        let (lib, search, mut sel) = delete_fixture(2);
        // Select book01, but the open book is book00 (not selected).
        sel.toggle(BookId::new("/manga/book01.cbz"));
        let open = BookId::new("/manga/book00.cbz");
        let loc = en_loader();
        let content = confirm_delete_content(loc.loader(), &sel, &search, &lib, Some(&open));
        assert!(
            content.warning.is_empty(),
            "an unselected open book must not produce a warning"
        );
    }

    #[test]
    fn confirm_content_skips_unresolvable_path_from_list_but_counts_it_in_title() {
        // Projection drift: a path with no library entry is skipped from the LIST but
        // still counts (honesty rule), and being outside search adds an outside-search line.
        let (lib, search, mut sel) = delete_fixture(1);
        sel.toggle(BookId::new("/manga/book00.cbz")); // resolvable
        sel.toggle(BookId::new("/manga/ghost.cbz")); // not in library
        let loc = en_loader();
        let content = confirm_delete_content(loc.loader(), &sel, &search, &lib, None);

        assert_eq!(
            content.body_lines.len(),
            2,
            "exactly one title line + one outside-search line, got {:?}",
            content.body_lines
        );
        assert_eq!(
            content.body_lines.first().map(String::as_str),
            Some("book00"),
            "the resolvable title leads the body, got {:?}",
            content.body_lines
        );
        assert!(
            !content.body_lines.iter().any(|l| l.contains("ghost")),
            "the unresolvable path must not appear as a title line, got {:?}",
            content.body_lines
        );
        // But it still counts toward the title (count == 2, honesty rule).
        assert!(
            content.title.contains('2'),
            "title still counts the unresolvable selection, got {:?}",
            content.title
        );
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
            NonZeroUsize::new(80),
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
        let defaults = Settings {
            reading_direction: ReadingDirection::Ltr,
            spread_mode: SpreadMode::Single,
            cover_mode: CoverMode::Standalone,
            fit_mode: FitMode::Whole,
            ..Settings::default()
        };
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
        let raw = Settings {
            reading_direction: ReadingDirection::Rtl,
            spread_mode: SpreadMode::Double,
            cover_mode: CoverMode::Paired,
            fit_mode: FitMode::Actual,
            ..Settings::default()
        };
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
            let defaults = Settings {
                reading_direction: ReadingDirection::Ltr,
                spread_mode: SpreadMode::Single,
                cover_mode: CoverMode::Standalone,
                fit_mode: FitMode::Whole,
                ..Settings::default()
            };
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
                page_count: 3,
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
                            page_count: 0,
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
