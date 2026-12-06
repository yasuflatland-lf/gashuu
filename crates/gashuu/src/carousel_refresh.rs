//! Library carousel refresh + projection: rebuild/bind the filtered carousel
//! model, (re)start cover loading for the visible rows, and map between visible
//! carousel rows and library book IDs.
//!
//! The library and settings handlers and screen transitions share this UI-thread projection.

use crate::add_books::{apply_outcomes_and_save, select_add_notice, AddNotice, AddReport};
use crate::add_controller;
use crate::carousel::{
    apply_selection_flags, bind_carousel_model, build_carousel_model, cover_requests,
};
use crate::library_model::{LibrarySearchState, LibrarySelectionState};
use crate::open_book::EmptyBookOutcome;
use crate::remove_books::RemoveOutcome;
use crate::stores::{save_library, LibraryStoreHandle};
use crate::{cover_loader, i18n, ViewerWindow};
use gashuu_core::BookId;
use gashuu_core::Library;
use slint::ComponentHandle;
use std::cell::RefCell;
use std::rc::Rc;

/// Build the empty-book auto-removal status line: the localized
/// `empty_book_removed` notice, with the localized library-save-failure detail
/// appended via the shared `format!("{base} \u{2014} {detail}")` pattern when
/// `save_error` is `Some`. Shared by the two removal paths (the open-time
/// `finalize_open` arm and the cover-time `on_empty_book_detected` handler) so
/// both paths report the same removal notice.
fn empty_book_removed_status(
    loader: &i18n_embed::fluent::FluentLanguageLoader,
    title: &str,
    save_error: Option<&str>,
) -> String {
    let base = crate::i18n::dynamic::empty_book_removed(loader, title);
    match save_error {
        Some(e) => {
            let detail = crate::i18n::dynamic::failed_save_library(loader, &e);
            format!("{base} \u{2014} {detail}")
        }
        None => base,
    }
}

/// Resolve a VISIBLE carousel `index` to its underlying book ID,
/// through the search state's projection — the SAME hop `on_carousel_open` uses
/// (the carousel row is an index into `visible_indices`, which maps to a library
/// row). Returns `None` for an out-of-range index or a carousel/library desync.
/// Borrows `library` and `search` only for the duration of the call.
pub(crate) fn visible_index_to_id(
    library: &RefCell<Library>,
    search: &RefCell<LibrarySearchState>,
    index: i32,
) -> Option<BookId> {
    if index < 0 {
        return None;
    }
    let search = search.borrow();
    let library_index = search.visible_indices().get(index as usize).copied()?;
    let lib = library.borrow();
    lib.books().get(library_index).map(|book| book.id().clone())
}

/// Return the 0-based VISIBLE (filtered) carousel row index of `id`, or `None`
/// if `id` is not among the currently visible rows. `visible_indices` is the
/// search state's projection (library rows in natural order that pass the filter
/// or are forced visible); the returned position is the index INTO that slice,
/// i.e. the carousel row to focus.
pub(crate) fn visible_focus_index_for_id(
    lib: &Library,
    visible_indices: &[usize],
    id: &BookId,
) -> Option<usize> {
    visible_indices.iter().position(|&library_index| {
        lib.books()
            .get(library_index)
            .is_some_and(|book| book.id() == id)
    })
}

/// Resolve the one-shot carousel `focused-index` to land on when ENTERING the
/// Library screen ("continue reading"): the VISIBLE row of `last_opened`, or `0`
/// as the fallback. The fallback covers every unresolvable case — no last-opened
/// book yet (`None`), the last-opened book filtered out of the current visible
/// set, an empty library, or a stale ID no longer in `books`. Resolved THROUGH
/// the visible projection (`visible_indices` from the search state) so the index
/// is a carousel row, not a full-library index. Pure (library + projection in,
/// `i32` out) so it is headless-testable; the result is set ONCE at entry — after
/// that, user navigation owns `focused-index` (never a continuous binding).
fn entry_focus_index(lib: &Library, visible_indices: &[usize]) -> i32 {
    lib.last_opened()
        .and_then(|id| visible_focus_index_for_id(lib, visible_indices, id))
        .map(|index| index as i32)
        .unwrap_or(0)
}

/// Clamp a carousel focused index into the valid range for a projection of
/// `visible_count` rows: `[0, visible_count - 1]`, or `0` when the projection is
/// empty. Pure so the destructive-delete refresh can pin the focused index to a
/// valid row BEFORE the Slint side reads it — an index past the shrunken
/// projection's end is the documented index-out-of-range crash risk. A negative
/// `old` (never produced by the live carousel, but defensive) floors to 0.
pub(crate) fn clamp_focused_index(old: i32, visible_count: usize) -> i32 {
    if visible_count == 0 {
        return 0;
    }
    let last = (visible_count - 1) as i32;
    old.clamp(0, last)
}

/// Push the full selection-toolbar state into the UI: the count text, the
/// select-all label, the pre-composed delete label, AND the `has-selection`
/// boolean gate (not just the strings, hence the name).
///
/// Called from every point where the selection set or the visible projection
/// changes (toggle, select-all, exit, carousel rebuild, language switch, boot)
/// so the toolbar state is always current without a full refresh.
///
/// Borrow discipline: `selection`, `search`, and `library` are distinct
/// `RefCell`s, so the three shared `Ref`s are taken together in one block scope
/// (both projection reads need the same trio) and drop at the block's `}` before
/// the UI setters run.
pub(crate) fn push_selection_toolbar_state(
    ui: &ViewerWindow,
    localizer: &i18n::Localizer,
    selection: &RefCell<LibrarySelectionState>,
    search: &RefCell<LibrarySearchState>,
    library: &RefCell<Library>,
) {
    let loader = localizer.loader();
    // One shared-borrow group: `selection`/`search`/`library` are distinct RefCells, so
    // holding all three immutable Refs at once is safe. The group drops at the block's `}`.
    let (total, visible_selected, all_visible) = {
        let sel = selection.borrow();
        let srch = search.borrow();
        let lib = library.borrow();
        (
            sel.count(),
            crate::selection_projection::visible_selected_count(&sel, &srch, &lib),
            crate::selection_projection::all_visible_selected(&sel, &srch, &lib),
        )
    };
    ui.set_carousel_selection_count_text(
        crate::i18n::dynamic::selection_count_text(loader, total, visible_selected).into(),
    );
    ui.set_carousel_select_all_label(
        crate::i18n::dynamic::select_all_label(loader, all_visible).into(),
    );
    // The destructive toolbar twins: the pre-composed "Delete (N)…" label and the
    // `has-selection` gate (DangerButton disabled at N=0), driven by the TOTAL selection count.
    ui.set_carousel_delete_label(
        crate::i18n::dynamic::selection_delete_label(loader, total).into(),
    );
    ui.set_carousel_has_selection(total > 0);
}

/// The shared collaborators a Library carousel refresh threads together: the
/// persisted `library` and its `library_store`, the `covers` stream controller,
/// the `search` projection, the bulk-`selection` state, and the `localizer` (for
/// composing the selection-toolbar strings after the projection changes). They
/// ALWAYS travel together for a carousel rebuild, so one bundle keeps
/// `refresh_library_carousel` / `apply_add_report` under the argument-count
/// limit and documents that they are one collaboration unit.
///
/// Owns its `Rc` handles (as `OpenBookUseCase` does) rather than borrowing them:
/// a Slint callback closure must be `'static`, so a borrowed bundle could not be
/// captured and every callback had to clone all six handles and re-assemble the
/// bundle inside its body. Each `wire_*` fn builds ONE bundle from its explicit
/// handle list and each callback captures one `carousel.clone()` (six refcount
/// bumps, no allocation).
#[derive(Clone)]
pub(crate) struct CarouselRefresh {
    pub(crate) library: Rc<RefCell<Library>>,
    pub(crate) library_store: LibraryStoreHandle,
    pub(crate) covers: Rc<cover_loader::CoverController>,
    pub(crate) search: Rc<RefCell<LibrarySearchState>>,
    pub(crate) selection: Rc<RefCell<LibrarySelectionState>>,
    pub(crate) localizer: Rc<i18n::Localizer>,
}

/// Focus to apply to the new visible rows before dispatching covers.
#[derive(Debug, Clone, Copy)]
pub(crate) enum CarouselFocus<'a> {
    /// Keep the current carousel row.
    Keep,
    /// Focus row zero after a query change or history clear.
    First,
    /// Focus the last-opened book, falling back to row zero.
    LastOpened,
    /// Focus this book if visible, otherwise keep the current row.
    Book(&'a BookId),
}

/// Project the CURRENT (already-recomputed) search state into the carousel:
/// rebuild + bind the filtered carousel model, apply the requested focus, and
/// (re)start cover loading for the visible rows. The SINGLE place the carousel +
/// cover stream are refreshed from the shared search state, shared by the initial
/// boot build, the debounced query callback, and book additions and removals.
///
/// This function only READS `visible_indices()`; it does NOT recompute. Every
/// caller mutates the search state through a recomputing entry point first —
/// `set_query` (startup seed and query changes), `force_visible` (add), or
/// `recompute` (empty-book removal and bulk delete).
///
/// Borrow discipline: all reads share ONE `library.borrow()` scope that drops
/// before the UI bind and `covers.start` (which takes a `borrow_mut` to persist
/// any prefetched page counts) — never hold a `borrow()` across `start`.
pub(crate) fn refresh_library_carousel(
    ui: &ViewerWindow,
    deps: &CarouselRefresh,
    focus: CarouselFocus<'_>,
) {
    // Read everything the refresh needs under a single borrow, then drop it
    // before the UI mutations and `covers.start`.
    let (book_count, model, cover_reqs, indices, focused_index) = {
        let lib = deps.library.borrow();
        let indices = deps.search.borrow().visible_indices().to_vec();
        let focused_index = match focus {
            CarouselFocus::Keep => None,
            CarouselFocus::First => Some(0),
            CarouselFocus::LastOpened => Some(entry_focus_index(&lib, &indices)),
            CarouselFocus::Book(id) => {
                let row = visible_focus_index_for_id(&lib, &indices, id);
                if row.is_none() {
                    tracing::warn!(%id, "requested carousel focus book is not visible");
                }
                row.map(|row| row as i32)
            }
        };
        (
            lib.books().len() as i32,
            build_carousel_model(&lib, &indices, &crate::book_availability::is_available),
            cover_requests(&lib, &indices),
            indices,
            focused_index,
        )
    };

    ui.set_library_book_count(book_count);
    // Idle bottom-strip label: the total library size, shown when no transient
    // notice occupies the strip (the count is the strip's idle state).
    ui.set_library_count_text(
        crate::i18n::dynamic::library_count_text(deps.localizer.loader(), book_count as usize)
            .into(),
    );
    bind_carousel_model(ui, model);
    #[cfg(not(target_arch = "wasm32"))]
    {
        use crate::book_availability::{desktop_inventory, request_check};
        use crate::carousel::patch_availability;
        use crate::CarouselItem;
        use slint::{Model, VecModel};

        // The cover requests already carry the same IDs in visible row order.
        let row_ids: Vec<BookId> = cover_reqs
            .iter()
            .map(|request| request.id.clone())
            .collect();
        let guard = desktop_inventory().begin_check();
        let weak = ui.as_weak();
        request_check(guard, row_ids.clone(), move |epoch, results| {
            if let Err(error) = slint::invoke_from_event_loop(move || {
                let Some(ui) = weak.upgrade() else {
                    return;
                };
                let Some(changed) = desktop_inventory().apply(epoch, results) else {
                    return;
                };
                if changed.is_empty() {
                    return;
                }
                let model = ui.get_carousel_items();
                if let Some(model) = model.as_any().downcast_ref::<VecModel<CarouselItem>>() {
                    patch_availability(model, &row_ids, &changed);
                }
            }) {
                tracing::debug!(%error, "dropped book availability results");
            }
        });
    }
    if let Some(row) = focused_index {
        ui.set_carousel_focused_index(row);
    }
    // Re-apply bulk selection over the freshly built (unselected) rows so a selection
    // survives a query change / add (keyed by ID, not index). Refs drop before covers.start.
    {
        let lib = deps.library.borrow();
        let selection = deps.selection.borrow();
        apply_selection_flags(ui, &lib, &indices, |id| selection.contains(id));
    }
    // Refresh the selection-toolbar state: the visible projection just changed (query,
    // add, boot), so the visible/all-selected counts may have moved.
    push_selection_toolbar_state(
        ui,
        &deps.localizer,
        &deps.selection,
        &deps.search,
        &deps.library,
    );
    // Dispatch covers nearest the focused row first so a large library streams the visible
    // neighbourhood immediately.
    let focus_row = ui.get_carousel_focused_index().max(0) as usize;
    deps.covers.start(
        ui.as_weak(),
        &deps.library,
        &deps.library_store,
        cover_loader::prioritize_by_focus(cover_reqs, focus_row),
    );
}

fn prune_selection_to_shelf(
    selection: &RefCell<LibrarySelectionState>,
    library: &RefCell<Library>,
) -> usize {
    let removed_ids: Vec<BookId> = {
        let library = library.borrow();
        let selection = selection.borrow();
        selection
            .selected()
            .filter(|id| library.book(id).is_none())
            .cloned()
            .collect()
    };
    let removed_count = removed_ids.len();
    for id in removed_ids {
        selection.borrow_mut().remove(&id);
    }
    removed_count
}

/// The shared UI tail of an empty-book auto-removal, called by both the open-time
/// `finalize_open` arm and the cover-time `on_empty_book_detected` handler so the
/// two cannot drift. After a successful removal, prunes the selection before
/// the refresh so bulk selection is always a subset of books on the shelf.
/// Recomputes the projection because row indices shift after removal, then
/// rebuilds the carousel through the chokepoint (removed book
/// disappears; the cover-epoch bump drops any sibling cover still streaming for
/// it; active filter preserved; no focus reset), then — only when THIS path
/// performed the removal (`removed == true`) — surfaces the auto-removal notice
/// (with the library-save-failure detail appended). The `removed`-idempotency
/// guard is single-sourced here: a `removed == false` (race, or a never-added
/// empty source) rebuilds but stays silent.
pub(crate) fn finalize_empty_book_rejected(
    ui: &ViewerWindow,
    deps: &CarouselRefresh,
    removal: &EmptyBookOutcome,
) {
    if removal.removed {
        prune_selection_to_shelf(&deps.selection, &deps.library);
    }
    deps.search.borrow_mut().recompute(&deps.library.borrow());
    refresh_library_carousel(ui, deps, CarouselFocus::Keep);
    if removal.removed {
        let status = empty_book_removed_status(
            deps.localizer.loader(),
            &removal.title,
            removal.save_error.as_deref(),
        );
        ui.set_status_text(status.into());
    }
}

/// Finalize a `RemoveBooksUseCase::run()` outcome on the UI — the mirror of
/// `finalize_open`. The use case stays lean (returns data); this owns the Slint
/// tail per outcome arm, so the destructive path's UI finalize lives in one
/// place and cannot drift from the open path's.
pub(crate) fn finalize_remove(
    ui: &ViewerWindow,
    deps: &CarouselRefresh,
    outcome: RemoveOutcome,
    close_viewer: impl FnOnce(&ViewerWindow),
) {
    let loader = deps.localizer.loader();
    match outcome {
        RemoveOutcome::NoSelection => {
            // Defensive: the request handler guards against an empty selection.
            ui.invoke_focus_carousel();
        }
        RemoveOutcome::SaveFailed { error } => {
            // Shelf rolled back and selection PRESERVED by `run` (rows unchanged);
            // stay in selection mode so the user can retry.
            ui.set_status_text(crate::i18n::dynamic::delete_save_failed(loader, &error).into());
            ui.invoke_focus_carousel();
        }
        RemoveOutcome::Removed {
            n,
            closed_open_book,
        } => {
            if closed_open_book {
                close_viewer(ui);
            }
            // `run` already recomputed the projection and cleared the selection. Rebuild from
            // the fresh visible set (`Keep` — the focused index is clamped below).
            refresh_library_carousel(ui, deps, CarouselFocus::Keep);
            #[cfg(target_arch = "wasm32")]
            ui.invoke_storage_inventory_changed();
            // Clamp the focused index into the NEW visible row count BEFORE Slint can
            // read a stale out-of-range value (index-out-of-range is the crash risk).
            let visible_count = deps.search.borrow().visible_indices().len();
            let clamped = clamp_focused_index(ui.get_carousel_focused_index(), visible_count);
            ui.set_carousel_focused_index(clamped);
            // Exit selection mode: drop the toolbar and re-apply all-false flags
            // (selection itself was already cleared by `run`).
            ui.set_carousel_selection_mode(false);
            {
                let lib = deps.library.borrow();
                let indices = deps.search.borrow().visible_indices().to_vec();
                apply_selection_flags(ui, &lib, &indices, |_| false);
            }
            push_selection_toolbar_state(
                ui,
                &deps.localizer,
                &deps.selection,
                &deps.search,
                &deps.library,
            );
            // Status LAST (status-last ordering): the deleted-books notice. `n`
            // already excludes stale IDs.
            ui.set_status_text(crate::i18n::dynamic::deleted_books(loader, n).into());
            ui.invoke_focus_carousel();
        }
    }
}

/// Route a neutral / success add notice to the quiet idle strip. Clears any
/// error toast so the two channels never show duplicate text.
fn set_status_strip(ui: &ViewerWindow, text: String) {
    ui.set_add_toast_text("".into());
    ui.set_status_text(text.into());
}

/// Route a skip / failure add notice to the attention-grabbing toast. Clears the
/// strip's transient text so it falls back to the idle library count (no dup).
fn set_add_toast(ui: &ViewerWindow, text: String) {
    ui.set_status_text("".into());
    ui.set_add_toast_text(text.into());
}

/// Apply already-probed add `outcomes` to the library, persist, rebuild the
/// filtered carousel, and surface the outcome on the status line, restoring
/// carousel focus in every case. The UI-thread tail of the bulk add (issue 206),
/// run from the `add-finalize` handler once the off-thread probe completes.
///
/// Shared by the Add Books and Add Folder paths; `op` distinguishes the two only
/// in the save-failure trace message. When nothing new was added there is nothing
/// to persist or rebuild, so it short-circuits after the status update.
///
/// Sources with no image pages (or that cannot be opened) were rejected by the
/// probe + `apply_outcomes` before they entered the library; the status notice
/// names how many were skipped (added-some-skipped-some, or none-added-all-empty),
/// falling back to the already-in-library message only when the skip count is zero.
///
/// Newly added books are FORCED visible under the active filter (so an add never
/// silently hides the new book behind a non-matching query); the filter text
/// stays in place, and the forced override is cleared on the next user query
/// change (see `LibrarySearchState::set_query`).
pub(crate) fn apply_add_report(
    ui: &ViewerWindow,
    deps: &CarouselRefresh,
    outcomes: Vec<add_controller::ProbeOutcome>,
    op: &'static str,
    loader: &i18n_embed::fluent::FluentLanguageLoader,
) {
    let (report, save_result) =
        apply_outcomes_and_save(&mut deps.library.borrow_mut(), outcomes, |library| {
            save_library(&deps.library_store, library)
        });
    let AddReport {
        added: added_ids,
        skipped,
    } = report;
    if added_ids.is_empty() {
        // Nothing new entered the library: nothing to persist or rebuild. Route
        // through the pure decision fn so every branch is testable without Slint.
        match select_add_notice(0, skipped) {
            AddNotice::NoneAddedAllSkipped { skipped: s } => {
                // Every picked path was rejected: surface it on the toast so the
                // failure is noticed, not lost in the quiet strip.
                set_add_toast(ui, crate::i18n::dynamic::no_books_added_empty(loader, s));
            }
            _ => {
                // "Already in library" is neutral info → quiet strip.
                set_status_strip(ui, crate::i18n::dynamic::already_in_library(loader));
            }
        }
        ui.invoke_focus_carousel();
        return;
    }
    // Rebuild from in-memory state even if the save fails, so the added books are visible
    // (the save error is surfaced below).
    // `search` and `library` are distinct RefCells, so this mut+shared borrow can't conflict.
    // `force_visible` recomputes internally, so the visible set is consistent before refresh.
    deps.search
        .borrow_mut()
        .force_visible(added_ids.clone(), &deps.library.borrow());
    refresh_library_carousel(
        ui,
        deps,
        added_ids
            .first()
            .map_or(CarouselFocus::Keep, CarouselFocus::Book),
    );
    #[cfg(target_arch = "wasm32")]
    ui.invoke_storage_inventory_changed();
    match save_result {
        Err(e) => {
            tracing::error!(error = %e, "failed to save library after {op}");
            // Save failure is an error the user must see → toast, not the strip.
            set_add_toast(
                ui,
                crate::i18n::dynamic::added_books_save_failed(loader, added_ids.len(), &e),
            );
        }
        Ok(()) => {
            // Some books were added; route through the pure decision fn so the
            // 4-way mapping is testable without Slint.
            match select_add_notice(added_ids.len(), skipped) {
                AddNotice::AddedWithSkips {
                    added: n,
                    skipped: s,
                } => {
                    // Partial add: some images were skipped → warn on the toast.
                    set_add_toast(ui, crate::i18n::dynamic::added_books_skipped(loader, n, s));
                }
                AddNotice::Added { added: n } => {
                    // Clean success → quiet strip.
                    set_status_strip(ui, crate::i18n::dynamic::added_books(loader, n));
                }
                // added_ids is non-empty here, so AlreadyInLibrary and
                // NoneAddedAllSkipped are unreachable; exhaustive for safety.
                _ => set_status_strip(
                    ui,
                    crate::i18n::dynamic::added_books(loader, added_ids.len()),
                ),
            }
        }
    }
    ui.invoke_focus_carousel();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::fake::{Call, FakeBackend};
    use slint::Model;

    fn refresh_deps(library: Library, query: &str) -> (CarouselRefresh, Rc<FakeBackend>) {
        let mut search = LibrarySearchState::default();
        search.set_query(query.into(), &library);
        let backend = FakeBackend::new();
        let deps = CarouselRefresh {
            library: Rc::new(RefCell::new(library)),
            library_store: Rc::new(None),
            covers: Rc::new(cover_loader::CoverController::new(
                backend.clone(),
                Rc::new(RefCell::new(gashuu_core::Settings::default())),
            )),
            search: Rc::new(RefCell::new(search)),
            selection: Rc::new(RefCell::new(LibrarySelectionState::default())),
            localizer: Rc::new(i18n::Localizer::new(gashuu_core::Language::En)),
        };
        (deps, backend)
    }

    fn numbered_library() -> Library {
        let mut library = Library::new();
        for index in 0..30 {
            let id = BookId::new(format!("/manga/{index:02}.cbz"));
            assert!(library.add(id, format!("Book {index:02}")).is_some());
        }
        library
    }

    fn first_cover_after_last_cancel(backend: &FakeBackend) -> BookId {
        let calls = backend.calls();
        let cancel = calls
            .iter()
            .rposition(|call| *call == Call::CancelCovers)
            .unwrap();
        calls[cancel + 1..]
            .iter()
            .find_map(|call| match call {
                Call::Cover { id, .. } => Some(id.clone()),
                _ => None,
            })
            .expect("expected a cover request after cancellation")
    }

    #[test]
    fn add_dispatches_the_added_book_first() {
        use add_controller::{ProbeKind, ProbeOutcome, ProbeSubject};
        use std::num::NonZeroUsize;

        let ui = cover_loader::test_window();
        let (deps, backend) = refresh_deps(numbered_library(), "");
        refresh_library_carousel(&ui, &deps, CarouselFocus::First);
        let id = BookId::new("/manga/zz.cbz");
        let outcome = ProbeOutcome {
            index: 0,
            subject: ProbeSubject::Upload("zz.cbz".into()),
            kind: ProbeKind::Imported {
                duplicate: false,
                id: id.clone(),
                title: "Book zz".into(),
                count: NonZeroUsize::new(5).unwrap(),
            },
        };
        apply_add_report(&ui, &deps, vec![outcome], "add", deps.localizer.loader());
        let row = visible_focus_index_for_id(
            &deps.library.borrow(),
            deps.search.borrow().visible_indices(),
            &id,
        )
        .unwrap();
        assert!(row > 10);
        assert_eq!(ui.get_carousel_focused_index(), row as i32);
        assert_eq!(first_cover_after_last_cancel(&backend), id);
    }

    #[test]
    fn last_opened_entry_dispatches_the_bookmarked_book_first() {
        let ui = cover_loader::test_window();
        let (deps, backend) = refresh_deps(numbered_library(), "");
        deps.library
            .borrow_mut()
            .register_opened(&BookId::new("/manga/25.cbz"), "", None);
        refresh_library_carousel(&ui, &deps, CarouselFocus::LastOpened);
        assert_eq!(ui.get_carousel_focused_index(), 25);
        assert_eq!(
            first_cover_after_last_cancel(&backend),
            BookId::new("/manga/25.cbz")
        );
    }

    #[test]
    fn last_opened_entry_without_bookmark_starts_at_row_zero() {
        let ui = cover_loader::test_window();
        let (deps, backend) = refresh_deps(numbered_library(), "");
        ui.set_carousel_focused_index(7);
        refresh_library_carousel(&ui, &deps, CarouselFocus::LastOpened);
        assert_eq!(ui.get_carousel_focused_index(), 0);
        assert_eq!(
            first_cover_after_last_cancel(&backend),
            BookId::new("/manga/00.cbz")
        );
    }

    #[test]
    fn keep_focus_dispatches_from_the_current_focus() {
        let ui = cover_loader::test_window();
        let (deps, backend) = refresh_deps(numbered_library(), "");
        ui.set_carousel_focused_index(7);
        refresh_library_carousel(&ui, &deps, CarouselFocus::Keep);
        assert_eq!(ui.get_carousel_focused_index(), 7);
        assert_eq!(
            first_cover_after_last_cancel(&backend),
            BookId::new("/manga/07.cbz")
        );
    }

    #[test]
    fn first_focus_dispatches_from_row_zero() {
        let ui = cover_loader::test_window();
        let (deps, backend) = refresh_deps(numbered_library(), "");
        ui.set_carousel_focused_index(12);
        refresh_library_carousel(&ui, &deps, CarouselFocus::First);
        assert_eq!(ui.get_carousel_focused_index(), 0);
        assert_eq!(
            first_cover_after_last_cancel(&backend),
            BookId::new("/manga/00.cbz")
        );
    }

    #[test]
    fn book_focus_not_visible_keeps_the_current_focus() {
        let ui = cover_loader::test_window();
        let (deps, backend) = refresh_deps(numbered_library(), "");
        ui.set_carousel_focused_index(3);
        refresh_library_carousel(
            &ui,
            &deps,
            CarouselFocus::Book(&BookId::new("/manga/missing.cbz")),
        );
        assert_eq!(ui.get_carousel_focused_index(), 3);
        assert_eq!(
            first_cover_after_last_cancel(&backend),
            BookId::new("/manga/03.cbz")
        );
    }

    #[test]
    fn finalize_remove_closes_the_viewer_when_the_open_book_was_removed() {
        let ui = cover_loader::test_window();
        let (deps, _) = refresh_deps(Library::new(), "");
        let mut closed = 0;
        finalize_remove(
            &ui,
            &deps,
            RemoveOutcome::Removed {
                n: 1,
                closed_open_book: true,
            },
            |ui| {
                closed += 1;
                ui.set_status_text("Closing".into());
            },
        );
        assert_eq!(closed, 1);
        assert_eq!(
            ui.get_status_text().as_str(),
            i18n::dynamic::deleted_books(deps.localizer.loader(), 1)
        );
    }

    #[test]
    fn finalize_remove_keeps_the_viewer_otherwise() {
        let ui = cover_loader::test_window();
        let (deps, _) = refresh_deps(Library::new(), "");
        for outcome in [
            RemoveOutcome::Removed {
                n: 1,
                closed_open_book: false,
            },
            RemoveOutcome::SaveFailed {
                error: "disk full".into(),
            },
            RemoveOutcome::NoSelection,
        ] {
            finalize_remove(&ui, &deps, outcome, |_| panic!("unexpected viewer close"));
        }
    }

    fn removal_library() -> Library {
        let mut library = Library::new();
        for title in ["four-x", "one-x", "three-x", "two"] {
            assert!(library.add(BookId::new(title), title.into()).is_some());
        }
        library
    }

    fn titles_after_empty_book_removal(deps: &CarouselRefresh) -> Vec<String> {
        let ui = cover_loader::test_window();
        assert!(deps.library.borrow_mut().remove(&BookId::new("four-x")));
        finalize_empty_book_rejected(
            &ui,
            deps,
            &EmptyBookOutcome {
                title: "four-x".into(),
                removed: true,
                save_error: None,
            },
        );
        ui.get_carousel_items()
            .iter()
            .map(|item| item.title.to_string())
            .collect()
    }

    #[test]
    fn prune_selection_to_shelf_drops_only_removed_books() {
        let [a, b, c] = ["A", "B", "C"].map(BookId::new);
        let mut library = Library::new();
        assert!(library.add(a.clone(), "A".into()).is_some());
        assert!(library.add(b.clone(), "B".into()).is_some());
        let library = RefCell::new(library);
        let mut selection = LibrarySelectionState::default();
        selection.insert(a.clone());
        selection.insert(b.clone());
        selection.insert(c);
        let selection = RefCell::new(selection);

        assert_eq!(prune_selection_to_shelf(&selection, &library), 1);
        assert_eq!(selection.borrow().selected().collect::<Vec<_>>(), [&a, &b]);
    }

    #[test]
    fn prune_selection_to_shelf_is_a_no_op_when_consistent() {
        let [a, b] = ["A", "B"].map(BookId::new);
        let mut library = Library::new();
        assert!(library.add(a, "A".into()).is_some());
        assert!(library.add(b.clone(), "B".into()).is_some());
        let library = RefCell::new(library);
        let mut selection = LibrarySelectionState::default();
        selection.insert(b.clone());
        let selection = RefCell::new(selection);

        assert_eq!(prune_selection_to_shelf(&selection, &library), 0);
        assert_eq!(selection.borrow().selected().collect::<Vec<_>>(), [&b]);
    }

    #[test]
    fn empty_book_removal_prunes_the_selection_before_the_toolbar_refresh() {
        let ui = cover_loader::test_window();
        let empty = BookId::new("E");
        let mut library = Library::new();
        assert!(library.add(empty.clone(), "E".into()).is_some());
        assert!(library.add(BookId::new("X"), "X".into()).is_some());
        let (deps, _) = refresh_deps(library, "");
        deps.selection.borrow_mut().insert(empty.clone());
        ui.set_carousel_selection_mode(true);
        ui.set_carousel_has_selection(true);

        assert!(deps.library.borrow_mut().remove(&empty));
        finalize_empty_book_rejected(
            &ui,
            &deps,
            &EmptyBookOutcome {
                title: "E".into(),
                removed: true,
                save_error: None,
            },
        );

        assert_eq!(deps.selection.borrow().count(), 0);
        assert!(!ui.get_carousel_has_selection());
        assert!(ui.get_carousel_selection_mode());
    }

    #[test]
    fn stale_removal_leaves_the_selection_untouched() {
        let ui = cover_loader::test_window();
        let stale = BookId::new("E");
        let remaining = BookId::new("X");
        let mut library = Library::new();
        assert!(library.add(remaining.clone(), "X".into()).is_some());
        let (deps, _) = refresh_deps(library, "");
        deps.selection.borrow_mut().insert(stale.clone());
        deps.selection.borrow_mut().insert(remaining.clone());

        finalize_empty_book_rejected(
            &ui,
            &deps,
            &EmptyBookOutcome {
                title: "E".into(),
                removed: false,
                save_error: None,
            },
        );

        let selection = deps.selection.borrow();
        assert_eq!(
            selection.selected().collect::<Vec<_>>(),
            [&stale, &remaining]
        );
    }

    #[test]
    fn empty_book_removal_under_a_filter_shows_only_matching_books() {
        let (deps, _) = refresh_deps(removal_library(), "x");
        assert_eq!(titles_after_empty_book_removal(&deps), ["one-x", "three-x"]);
    }

    #[test]
    fn empty_book_removal_keeps_forced_visible_books() {
        let (deps, _) = refresh_deps(removal_library(), "x");
        deps.search
            .borrow_mut()
            .force_visible([BookId::new("two")], &deps.library.borrow());
        assert_eq!(
            titles_after_empty_book_removal(&deps),
            ["one-x", "three-x", "two"]
        );
    }

    #[test]
    fn empty_book_removal_without_a_filter_lists_every_remaining_book() {
        let (deps, _) = refresh_deps(removal_library(), "");
        assert_eq!(
            titles_after_empty_book_removal(&deps),
            ["one-x", "three-x", "two"]
        );
    }

    #[test]
    fn visible_focus_index_for_id_uses_filtered_rows() {
        let mut lib = Library::new();
        assert!(lib
            .add(BookId::new("/manga/alpha.cbz"), "alpha".into())
            .is_some());
        assert!(lib
            .add(BookId::new("/manga/beta.cbz"), "beta".into())
            .is_some());
        assert!(lib
            .add(BookId::new("/manga/gamma.cbz"), "gamma".into())
            .is_some());

        let path = lib.books()[2].id().clone();
        // gamma is the only visible row, so its visible position is 0.
        assert_eq!(visible_focus_index_for_id(&lib, &[2], &path), Some(0));
        // gamma is not among the visible rows, so it has no visible position.
        assert_eq!(visible_focus_index_for_id(&lib, &[0, 1], &path), None);
    }

    // ---- entry_focus_index (continue reading) ----------------------------

    proptest::proptest! {
        #[test]
        fn entry_focus_is_the_bookmark_position_in_the_projection(
            n in 0usize..=6,
            bookmark in proptest::option::of(0usize..6),
            visible in proptest::collection::vec(0usize..8, 0..=8),
        ) {
            let mut library = Library::new();
            for index in 0..n {
                let id = BookId::new(format!("/manga/{index}.cbz"));
                assert!(library.add(id, format!("Book {index}")).is_some());
            }
            let bookmark = bookmark.filter(|&index| index < n);
            if let Some(index) = bookmark {
                let id = library.books()[index].id().clone();
                library.register_opened(&id, "", None);
            }
            let expected = visible.iter().position(|&index| Some(index) == bookmark).unwrap_or(0);
            proptest::prop_assert_eq!(entry_focus_index(&library, &visible), expected as i32);
        }

        #[test]
        fn clamp_focus_pins_to_projection_boundaries(
            old in proptest::prop_oneof![proptest::num::i32::ANY, -80i32..80],
            count in 0usize..=40,
        ) {
            let expected = if old < 0 || count == 0 {
                0
            } else if old as usize >= count {
                (count - 1) as i32
            } else {
                old
            };
            proptest::prop_assert_eq!(clamp_focused_index(old, count), expected);
        }
    }
}
