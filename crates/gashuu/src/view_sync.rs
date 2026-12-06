use crate::stores::{save_library, LibraryStoreHandle};
use crate::{dialog_session::DialogSession, runtime_view::RuntimeView, viewer_state::ViewerState};
use gashuu_core::{BookId, CoreError, Library, ResolvedView, Settings, ViewOverride};
use std::cell::RefCell;

use std::rc::Rc;

/// The leave/close point at which runtime view modes are persisted, naming WHERE
/// the runtime came from so [`LeavePointService::persist`] can route to the right sink.
/// One variant per production call site of the old write helpers.
#[derive(Clone, Copy, Debug)]
pub(crate) enum ViewModeRoute {
    /// Settings dialog closed on the Library screen (screen 0): the dialog edits
    /// the GLOBAL defaults, so the runtime is reconciled into `Settings`.
    DialogClosedOnLibrary,
    /// Settings dialog closed on the Viewer screen (screen 1): the dialog edits
    /// the CURRENT book's per-book override.
    DialogClosedOnViewer,
    /// Leaving the viewer for the Library (↑): persist the open book's override.
    LeaveViewer,
    /// Opening a different book while one is open (`OpenBookUseCase::apply_opened`):
    /// persist the OUTGOING book's override before the source is replaced.
    OpenDifferentBook,
    /// Desktop app exit: persist the open book's override, then reconcile into the GLOBAL
    /// defaults ONLY when no book is open.
    #[cfg(not(target_arch = "wasm32"))]
    AppExit,
    /// Web tab hidden / page hidden: persist without disturbing live UI state.
    /// Same as `AppExit` when no settings dialog is open; position-only otherwise.
    #[cfg(any(target_arch = "wasm32", test))]
    Suspend,
}

/// The leave-point persistence application service: one instance per app,
/// constructed in `main.rs` and shared by `Rc` with every leave point (the two
/// settings-dialog close branches, the ↑ leave-viewer key, `OpenBookUseCase`,
/// and exit staging).
///
/// It is a SERVICE OBJECT, not a state bundle: the handles below are its own
/// collaborators for this one transaction and are never exposed, so a caller
/// cannot reach through it for unrelated state. This mirrors how
/// `OpenBookUseCase` and `RemoveBooksUseCase` hold their collaborators as
/// fields, replacing the bare procedure that re-took the same five handles at
/// each of its four call sites and grew a parameter on every leave-point change.
pub(crate) struct LeavePointService {
    state: Rc<RefCell<ViewerState>>,
    runtime: RuntimeView,
    dialog_session: Rc<RefCell<DialogSession>>,
    settings: Rc<RefCell<Settings>>,
    library: Rc<RefCell<Library>>,
    library_store: LibraryStoreHandle,
}

impl LeavePointService {
    pub(crate) fn new(
        state: Rc<RefCell<ViewerState>>,
        runtime: RuntimeView,
        dialog_session: Rc<RefCell<DialogSession>>,
        settings: Rc<RefCell<Settings>>,
        library: Rc<RefCell<Library>>,
        library_store: LibraryStoreHandle,
    ) -> Self {
        Self {
            state,
            runtime,
            dialog_session,
            settings,
            library,
            library_store,
        }
    }

    /// Production entry point: runs [`Self::persist_with`] with the save the
    /// service was constructed over, i.e. through its own `LibraryStore` handle.
    pub(crate) fn persist(&self, route: ViewModeRoute) -> Result<(), CoreError> {
        self.persist_with(route, |library| save_library(&self.library_store, library))
    }

    /// The ONE place a leave point persists the library: stages the position
    /// write-back (viewer-leaving routes) and the view-mode routing for `route`,
    /// then saves the library at most ONCE. Returns the save result for surfacing.
    /// Settings saves deliberately stay at their call sites (already <= 1 per
    /// event; consolidation evaluated and declined — geometry capture must precede
    /// the exit-time settings save).
    ///
    /// ADR-0007 clobber-trap, made structural here (it once shipped as a real bug):
    /// once view modes became per-book with a global fallback, EVERY "copy runtime →
    /// global" op (`RuntimeView::store_as_global`) became a potential CLOBBER — the runtime may
    /// hold a per-book value, so reconciling it would overwrite the GLOBAL default
    /// with one book's preference. The routing match below is the invariant: the
    /// GLOBAL sink is written ONLY by (a) the Library-screen settings dialog close and
    /// (b) exit or dialog-free suspend when no book is open. The PER-BOOK sink is written at leave
    /// points (the Viewer-screen settings dialog close, the ↑ leave-viewer key, and
    /// opening a different book while one is open). Note (a): the Library dialog
    /// legitimately reconciles into global even while a book is loaded in
    /// `ViewerState`, because the runtime was global-seeded
    /// by `RuntimeView::apply_global` at dialog open — so this path must NOT be
    /// blanket-guarded on `open_book().is_none()`, or Library-dialog edits would be
    /// dropped. The exit path keeps the per-book write FIRST, then the open-state
    /// guard on the global reconcile.
    /// Suspend writes the per-book or global sink only when no dialog session is active.
    ///
    /// This is also the SAVE-INJECTION SEAM: `open_book.rs` and `lifecycle.rs`'s
    /// `stage_exit_state` call it with their own effect so the one-save boundary
    /// and the write ORDERING are provable without touching the process data
    /// directory. [`Self::persist`] is the thin production wrapper.
    pub(crate) fn persist_with(
        &self,
        route: ViewModeRoute,
        save: impl FnOnce(&Library) -> Result<(), CoreError>,
    ) -> Result<(), CoreError> {
        let writes_position = match route {
            ViewModeRoute::DialogClosedOnLibrary | ViewModeRoute::DialogClosedOnViewer => false,
            ViewModeRoute::LeaveViewer | ViewModeRoute::OpenDifferentBook => true,
            #[cfg(not(target_arch = "wasm32"))]
            ViewModeRoute::AppExit => true,
            #[cfg(any(target_arch = "wasm32", test))]
            ViewModeRoute::Suspend => true,
        };
        if writes_position {
            stage_position_write_back(&self.state, &self.library);
        }
        stage_view_modes_to_sink(
            route,
            &self.state,
            &self.runtime,
            &self.dialog_session,
            &self.settings,
            &self.library,
        );

        let result = save(&self.library.borrow());
        if let Err(e) = &result {
            tracing::error!(error = %e, "failed to save library at leave point");
        }
        result
    }
}

/// Stage the ADR-0007 view-mode sink mutation without performing I/O.
fn stage_view_modes_to_sink(
    route: ViewModeRoute,
    state: &RefCell<ViewerState>,
    runtime: &RuntimeView,
    dialog_session: &RefCell<DialogSession>,
    settings: &RefCell<Settings>,
    library: &RefCell<Library>,
) {
    match route {
        ViewModeRoute::DialogClosedOnLibrary => {
            runtime.store_as_global(&mut settings.borrow_mut());
        }
        ViewModeRoute::DialogClosedOnViewer
        | ViewModeRoute::LeaveViewer
        | ViewModeRoute::OpenDifferentBook => {
            stage_view_override_write_back(state, runtime, dialog_session, settings, library);
        }
        #[cfg(not(target_arch = "wasm32"))]
        ViewModeRoute::AppExit => {
            stage_exit_view_modes(state, runtime, dialog_session, settings, library);
        }
        #[cfg(any(target_arch = "wasm32", test))]
        ViewModeRoute::Suspend => {
            if dialog_session.borrow().scope().is_none() {
                stage_exit_view_modes(state, runtime, dialog_session, settings, library);
            }
        }
    }
}

fn stage_exit_view_modes(
    state: &RefCell<ViewerState>,
    runtime: &RuntimeView,
    dialog_session: &RefCell<DialogSession>,
    settings: &RefCell<Settings>,
    library: &RefCell<Library>,
) {
    // Per-book override FIRST (no-op if no book is open), so the open
    // book's modes are saved before the open-state-guarded global reconcile.
    stage_view_override_write_back(state, runtime, dialog_session, settings, library);
    if !runtime.has_open_book() {
        runtime.store_as_global(&mut settings.borrow_mut());
    }
}

/// The title captured by the open probe for the active book.
pub(crate) fn current_book_name(state: &RefCell<ViewerState>) -> String {
    state.borrow().open_title().unwrap_or_default().to_owned()
}

/// Pure helper: decide if and what to write back to the Library.
///
/// Returns `Some((book_id, page_index))` when a write-back should be
/// performed (a book is open), `None` otherwise. Extracted for table-testing
/// so the predicate can be verified independently of the effectful
/// `stage_position_write_back` that actually calls `library.set_resume_page`.
fn position_to_write_back(open_book: Option<&BookId>, page: usize) -> Option<(BookId, usize)> {
    open_book.map(|p| (p.clone(), page))
}

/// Stage the current reading position in the Library without persisting.
///
/// Called at every leave point: ↑ to Library, opening a different book,
/// and app exit. `set_resume_page` returns `false` when the path is absent or
/// the value is unchanged (idempotent). [`LeavePointService::persist`] performs the
/// single save after every applicable mutation has been staged.
///
/// Borrow discipline: `state` and `library` are distinct `RefCell`s, so
/// borrowing one never affects the other. The opening `let` takes a single
/// shared borrow of `state` and reads both fields from it; that `Ref` drops at
/// the end of the statement, before `library` is borrowed. Each statement's
/// borrows drop before the next statement acquires a different borrow,
/// following the one-statement rule in `docs/patterns.md`.
fn stage_position_write_back(state: &RefCell<ViewerState>, library: &RefCell<Library>) {
    // Extract the (id, page) tuple from the viewer state under one shared
    // borrow; the `Ref` drops at the `;` before `library` is borrowed.
    let Some((id, page)) = ({
        let s = state.borrow();
        position_to_write_back(s.open_book(), s.resume_index_to_persist())
    }) else {
        return; // no book open — nothing to write back
    };
    library.borrow_mut().set_resume_page(&id, page);
}

/// Pure helper: decide what view override to write back for the open book.
///
/// Returns `Some((book_id, override))` when a book is open (so the
/// caller persists it), `None` otherwise. The override carries only runtime modes
/// that differ from `global`; matching fields remain inherited.
///
/// `inherit_pending` is the "Reset to global" guard: when the open book was just
/// reset and no mode has changed since, the write-back must keep the override
/// EMPTY (`ViewOverride::none()`) rather than re-pin the runtime — otherwise
/// closing the dialog would instantly undo the reset. Cleared by any real mode
/// change, because `DialogSession` derives the guard from runtime equality.
///
/// Extracted (mirrors `position_to_write_back`) so the predicate is unit-tested
/// without the effectful `set_overrides` + `save`.
fn view_override_to_write_back(
    open_book: Option<&BookId>,
    view: ResolvedView,
    global: ResolvedView,
    inherit_pending: bool,
) -> Option<(BookId, ViewOverride)> {
    open_book.map(|p| {
        let overrides = if inherit_pending {
            // Keep inheriting: an empty override falls back to every global default.
            ViewOverride::none()
        } else {
            ViewOverride::differences_from(view, global)
        };
        (p.clone(), overrides)
    })
}

/// Write the current runtime view modes back to the OPEN book's override and
/// stage it without persisting. Reached ONLY via [`LeavePointService::persist`] (the
/// routing chokepoint) for the viewer leave/close, open-a-different-book, and exit paths, so a bare
/// keyboard toggle (D/R/C/fit) persists per-book without opening the dialog.
/// No-op when no book is open.
///
/// Borrow discipline (mirrors `stage_position_write_back`): the current runtime
/// view is built in its own statement, then the session predicate and diff are
/// each computed in one statement. All shared borrows drop before
/// `library.borrow_mut()`.
fn stage_view_override_write_back(
    state: &RefCell<ViewerState>,
    runtime: &RuntimeView,
    dialog_session: &RefCell<DialogSession>,
    settings: &RefCell<Settings>,
    library: &RefCell<Library>,
) {
    let current = runtime.current();
    let inherit_pending = dialog_session.borrow().inherit_pending(current);
    let Some((id, overrides)) = ({
        let s = state.borrow();
        view_override_to_write_back(
            s.open_book(),
            current,
            settings.borrow().view_defaults(),
            inherit_pending,
        )
    }) else {
        return; // no book open — nothing to write back
    };
    library.borrow_mut().set_overrides(&id, overrides);
}

/// The stored resume position of `id`. Panics if the book is missing from the shelf,
/// so a test cannot read 0 for a book that vanished.
#[cfg(test)]
pub(crate) fn stored_resume(library: &Library, id: &BookId) -> usize {
    library
        .book(id)
        .expect("book must still be on the shelf")
        .progress()
        .last_viewed()
}

#[cfg(test)]
#[path = "view_sync/tests.rs"]
mod tests;
