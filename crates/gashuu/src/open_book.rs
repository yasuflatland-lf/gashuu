//! Applies a backend open result, persists the outgoing and incoming book,
//! and returns notices for the viewer to display.

use gashuu_core::PageCount;
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use gashuu_core::{BookId, CoreError, Library, Settings, ThumbStore};

use crate::backend::{BackendError, BookBackend, OpenedBook};
#[cfg(test)]
use crate::book_path;
use crate::dialog_session::DialogSession;
use crate::empty_book::remove_empty_book;

use crate::runtime_view::RuntimeView;
use crate::view_sync::LeavePointService;
use crate::viewer_state::ViewerState;
use crate::ViewModeRoute;

type SaveLibrary = Box<dyn Fn(&Library) -> Result<(), CoreError>>;
type SaveSettings = Box<dyn Fn(&Settings) -> Result<(), CoreError>>;

/// Neutral content description of notices to append to the status line after
/// an open. No i18n; all string formatting happens in `i18n::dynamic`.
///
/// `leave_save_err` and `library_save_err` are `None` on success.
/// `settings_save_err` is `None` if no save was attempted (tracking off) or
/// if the save succeeded.
/// Error details are pre-captured as `String` (via `Display`) so no
/// `CoreError` needs to escape this module.
#[derive(Debug, PartialEq)]
pub(crate) struct NoticesContent {
    pub(crate) skipped: usize,
    pub(crate) skipped_detail: SkippedDetail,
    pub(crate) listing_truncated: bool,
    pub(crate) leave_save_err: Option<String>,
    pub(crate) settings_save_err: Option<String>,
    pub(crate) library_save_err: Option<String>,
}

/// Result of [`OpenBookUseCase::apply_opened`]. Carries enough information for
/// the presenter to finalize the UI without any i18n logic in this module.
#[derive(Debug)]
pub(crate) enum OpenOutcome {
    /// The presentation layer localizes the failure.
    Error(BackendError),
    /// The open succeeded. `ViewerPresenter::finalize_open` refreshes the viewer,
    /// launches thumbnails, formats `notices` via `i18n::dynamic::format_notices`,
    /// and — when `count_changed` (the open back-filled a page count) — rebuilds
    /// the library carousel so the shelf reflects the new count.
    Success {
        notices: NoticesContent,
        count_changed: bool,
    },
    /// The source opened cleanly but has zero pages, so the book must NOT be
    /// entered in the viewer. The book has been removed from the library (if it
    /// was present) and the library re-saved. The carousel open handler stays on the Library
    /// screen, rebuilds the carousel, and shows a notice built from this data.
    ///
    /// `title` is the removed book's display title (looked up from the stored
    /// `Book` when present, otherwise derived from the path the same way `Book`
    /// derives it). `removed` is whether the book was actually in the library
    /// (false when opening a never-added empty source). `save_error` carries the
    /// pre-captured (untranslated) library-save error, `None` when the save
    /// succeeded or no save was attempted (nothing removed).
    EmptyBookRejected {
        title: String,
        removed: bool,
        save_error: Option<String>,
    },
}

/// Which "entries skipped" detail suffix the open path appends to the skipped
/// notice: folder opens add nothing; archive opens name the skip reasons
/// (zip-slip / oversized entries). Carried as data (not a pre-formatted string)
/// so the formatting layer can render it in the active UI language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SkippedDetail {
    None,
    /// The open source was an archive; skip reasons name zip-slip / oversized entries.
    Archive,
}

/// Coordinates the "open a book" use case. The headless collaborators it
/// threads are fields, so the open sites call [`OpenBookUseCase::apply_opened`]
/// with the requested ID and the backend result; `ViewerPresenter::finalize_open` applies the UI
/// effects (symmetry with `RemoveBooksUseCase`).
pub(crate) struct OpenBookUseCase {
    state: Rc<RefCell<ViewerState>>,
    settings: Rc<RefCell<Settings>>,
    runtime: RuntimeView,
    dialog_session: Rc<RefCell<DialogSession>>,
    library: Rc<RefCell<Library>>,
    leave_point: Rc<LeavePointService>,
    save_library: SaveLibrary,
    save_settings: SaveSettings,
    backend: Rc<dyn BookBackend>,
    importer: Option<Rc<dyn crate::backend::BookImporter>>,
    thumbs: Arc<dyn ThumbStore>,
}

impl OpenBookUseCase {
    // Use-case constructors list their collaborators and persistence effects explicitly.
    // Callback wiring takes contexts as described in docs/conventions.md.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        state: Rc<RefCell<ViewerState>>,
        settings: Rc<RefCell<Settings>>,
        runtime: RuntimeView,
        dialog_session: Rc<RefCell<DialogSession>>,
        library: Rc<RefCell<Library>>,
        leave_point: Rc<LeavePointService>,
        save_library: SaveLibrary,
        save_settings: SaveSettings,
        backend: Rc<dyn BookBackend>,
        importer: Option<Rc<dyn crate::backend::BookImporter>>,
        thumbs: Arc<dyn ThumbStore>,
    ) -> Self {
        Self {
            state,
            settings,
            runtime,
            dialog_session,
            library,
            leave_point,
            save_library,
            save_settings,
            backend,
            importer,
            thumbs,
        }
    }

    /// Apply a completed backend open on the UI thread. All shared-state
    /// mutation and persistence remain in this half.
    ///
    /// The body is pure ORCHESTRATION: one named private step per responsibility,
    /// in an order that is itself load-bearing. Read the steps in order —
    /// [`Self::persist_outgoing`] (library write 1) → [`Self::install`] →
    /// [`Self::reject_empty`] (library write 2 + cache write, early return) →
    /// [`Self::record_recent`] (settings write) → [`Self::register_and_resume`] →
    /// [`Self::persist_registered`] (library write 2 on the success path). Moving
    /// a step across the empty-book bail-out changes which side effects a zero-page
    /// source triggers, which is spec-pinned by ADR-0009.
    pub(crate) fn apply_opened(
        &self,
        request: &BookId,
        result: Result<OpenedBook, BackendError>,
    ) -> OpenOutcome {
        let path = request.location();
        // Preserve the result so the live UI can report a leave-point failure even
        // after the new book opens successfully.
        let leave_save = self.persist_outgoing();
        let is_dir = match self.install(result, path) {
            Ok(is_dir) => is_dir,
            #[cfg(not(target_arch = "wasm32"))]
            Err(BackendError::Missing { .. }) => {
                return OpenOutcome::Error(BackendError::Missing {
                    detail: self.library.borrow().title_for(request, false),
                });
            }
            Err(error) => return OpenOutcome::Error(error),
        };
        let id = self.state.borrow().open_book().cloned();
        // `page_count()` returns a `Copy` `Option<PageCount>`; the `borrow()` drops at
        // the `;` so it cannot conflict with the `borrow_mut()`s the later steps take.
        let page_count = self.state.borrow().page_count();
        // Reject an empty book HERE, before `register_opened` and before the recents push, so
        // a zero-page source bypasses both (spec-pinned, ADR-0009). Deliberately an early
        // return rather than a single exit point.
        if page_count.is_none() {
            if let Some(id) = id.as_ref() {
                return self.reject_empty(id);
            }
        }
        // Non-empty path only: the recents push + settings save were DEFERRED past the
        // empty-book check above precisely so a rejected source never reaches them.
        let settings_save = self.record_recent(path);
        let count_changed = self.register_and_resume(id.as_ref(), page_count, path);
        let library_save = self.persist_registered();
        let skipped = self.state.borrow().last_open_skipped();
        let listing_truncated = self.state.borrow().last_open_truncated();
        // `is_dir` comes from the probe, not a fresh `path.is_dir()` — the whole
        // point of the split is that this half touches no filesystem.
        let skipped_detail = if is_dir {
            SkippedDetail::None
        } else {
            SkippedDetail::Archive
        };
        // On a `count_changed` back-fill the carousel rebuild + thumbnail launch are
        // applied by `finalize_open` (success path only), keeping this use case headless.
        OpenOutcome::Success {
            notices: notices_content(
                skipped,
                skipped_detail,
                listing_truncated,
                &leave_save,
                settings_save.as_ref(),
                &library_save,
            ),
            count_changed,
        }
    }

    /// Step 1 — library write 1. Capture the OUTGOING book's position and view
    /// modes and save them together BEFORE the source is replaced; once
    /// [`Self::install`] runs, `open_book()` names the incoming book and the
    /// outgoing book's runtime is unrecoverable. Routed through the leave-point
    /// chokepoint's save-injection seam so the open use case's own
    /// `save_library` effect stays the one that performs the write.
    fn persist_outgoing(&self) -> Result<(), CoreError> {
        self.leave_point
            .persist_with(ViewModeRoute::OpenDifferentBook, |library| {
                (self.save_library)(library)
            })
    }

    /// Step 2 — install the opened session. Returns the
    /// backend's `is_dir` (which decides the skipped-entries detail suffix) or the
    /// backend error. Nothing is persisted here: the recents push
    /// and the register save are deliberately deferred past the empty-book check.
    fn install(
        &self,
        result: Result<OpenedBook, BackendError>,
        path: &Path,
    ) -> Result<bool, BackendError> {
        let opened = result.inspect_err(|error| {
            tracing::error!(error = %error, "failed to open source");
        })?;
        if let Some(previous) = self.state.borrow_mut().install_opened(&opened) {
            self.backend.close(previous);
        }
        self.dialog_session.borrow_mut().clear_pending_inherit();
        tracing::info!(path = %path.display(), "opened source");
        Ok(opened.is_dir)
    }

    /// Step 3 — library write 2 + cache write, then an early return (ADR-0009).
    /// Delegates to the shared transaction so the title capture → remove → save
    /// → thumbnail purge sequence stays single-homed (#150 added the purge; the old
    /// cover-load-only asymmetry orphaned cached covers).
    ///
    /// Closing the zero-page source clears the title and prevents the Library
    /// from returning to an empty viewer. Restore the global view so exit and
    /// suspend reconcile the global defaults. [`Self::persist_outgoing`] already
    /// saved the outgoing book's position and view override.
    fn reject_empty(&self, id: &BookId) -> OpenOutcome {
        let fallback = self.state.borrow().open_title().map(str::to_owned);
        self.runtime
            .close_open_book(self.backend.as_ref(), &self.settings, &self.dialog_session);
        let removal = remove_empty_book(
            &self.library,
            id,
            fallback,
            self.thumbs.as_ref(),
            self.importer.as_deref(),
            |library| (self.save_library)(library),
        );
        OpenOutcome::EmptyBookRejected {
            title: removal.title,
            removed: removal.removed,
            save_error: removal.save_error,
        }
    }

    /// Step 4 — the settings write, gated on recent-source tracking. `None` means
    /// no save was ATTEMPTED (tracking off), which the notices treat differently
    /// from an attempted save that failed. Keeps the raw path the user picked for a future
    /// recents menu. No UI reads `recent_sources` yet. Deliberately does NOT reconcile runtime view modes into `Settings`:
    /// they are per-book here, and reconciling would clobber the globals
    /// (the ADR-0007 write-direction trap).
    fn record_recent(&self, path: &Path) -> Option<Result<(), CoreError>> {
        let mut settings = self.settings.borrow_mut();
        if !settings.track_recent_sources() {
            return None;
        }
        settings.push_recent(path.to_path_buf());
        let result = (self.save_settings)(&settings);
        if let Err(e) = &result {
            tracing::error!(error = %e, "failed to save settings on open");
        }
        Some(result)
    }

    /// Steps 5 + 6 — register the book, back-fill its page count, install this
    /// book's resolved view, and resume. Returns whether the back-fill changed the
    /// stored count (the flag `finalize_open` gates the carousel rebuild on).
    ///
    /// THE TWO HALVES ARE INSEPARABLE (#534): the resolved view must be applied
    /// BEFORE `jump_to`, or the stored resume index is normalised under the
    /// OUTGOING book's pairing and then re-normalised under this one — a
    /// composition that is not commutative across spread/cover modes and lands the
    /// reader a spread early. They live in one method so no later edit can put a
    /// step between them or reorder them.
    fn register_and_resume(
        &self,
        id: Option<&BookId>,
        page_count: Option<PageCount>,
        path: &Path,
    ) -> bool {
        // `register_opened` = idempotent add + back-fill + resume lookup; its `borrow_mut`
        // is confined to this statement and released before the state updates below.
        let (count_changed, resume_page) = if let Some(id) = id {
            let state = self.state.borrow();
            let title = state.open_title().expect("installed book has a title");
            let reg = self
                .library
                .borrow_mut()
                .register_opened(id, title, page_count);
            (reg.count_changed, Some(reg.resume.last_viewed()))
        } else {
            // Unreachable in practice: a successful open always sets `open_book`. Log if
            // the invariant breaks so the book-not-registered failure isn't silent.
            tracing::warn!(
                path = %path.display(),
                "open_book was None after a successful open; book not registered in library"
            );
            (false, None)
        };
        // Resolve this book's per-book override (empty => globals) and install its modes
        // BEFORE `jump_to`, so the resume index is normalised under this book's pairing,
        // not the outgoing book's.
        let resolved = {
            let overrides = id
                .map(|id| self.library.borrow().overrides_for(id))
                .unwrap_or_default();
            overrides.resolve(self.settings.borrow().view_defaults())
        };
        self.runtime.apply(resolved);
        // Resume at the recorded position, now that this book's own spread/cover modes
        // are installed, so `jump_to` normalises under the correct pairing. For a
        // never-read book `last_viewed` is 0 and this is a no-op.
        if let Some(page) = resume_page {
            self.state.borrow_mut().jump_to(page);
        }
        count_changed
    }

    /// Step 7 — library write 2 on the success path: persist the registered book
    /// plus its back-filled page count.
    ///
    /// This MUST stay a SYNCHRONOUS save. A detached write could land after a
    /// later save and revert the reading position or drop the book (#360).
    /// Opening a different book is therefore exactly two library writes: the
    /// outgoing leave-point write and this one (formerly three).
    fn persist_registered(&self) -> Result<(), CoreError> {
        let result = (self.save_library)(&self.library.borrow());
        if let Err(e) = &result {
            tracing::error!(error = %e, "failed to save library on open");
        }
        result
    }
}

/// Collect neutral open-result notices without i18n. Formatting is deferred
/// to `i18n::dynamic::format_notices`.
///
/// Order: truncated listing → skipped entries → leave-save failure →
/// settings-save failure → library-save failure.
/// `None` `settings_save` means tracking was off (no save attempted).
pub(crate) fn notices_content(
    skipped: usize,
    skipped_detail: SkippedDetail,
    listing_truncated: bool,
    leave_save: &Result<(), CoreError>,
    settings_save: Option<&Result<(), CoreError>>,
    library_save: &Result<(), CoreError>,
) -> NoticesContent {
    NoticesContent {
        skipped,
        skipped_detail,
        listing_truncated,
        leave_save_err: leave_save.as_ref().err().map(|e| format!("{e}")),
        settings_save_err: settings_save.and_then(|r| r.as_ref().err().map(|e| format!("{e}"))),
        library_save_err: library_save.as_ref().err().map(|e| format!("{e}")),
    }
}

#[cfg(test)]
impl OpenBookUseCase {
    pub(crate) fn run(&self, path: &Path) -> OpenOutcome {
        let id = match book_path::request_id(path) {
            Ok(id) => id,
            Err(e) => return OpenOutcome::Error(e),
        };
        let opened = OpenedBook::open_for_test(
            &id,
            self.settings.borrow().archive_policy(),
            self.state.borrow().cache_config(),
        );
        self.apply_opened(&id, opened)
    }
}

#[cfg(test)]
#[path = "open_book/tests.rs"]
mod tests;
