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
#[path = "remove_books/tests.rs"]
mod tests;
