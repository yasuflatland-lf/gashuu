use crate::{
    cover_loader,
    stores::{save_library, save_settings, LibraryStoreHandle, SettingsStoreHandle},
    LeavePointService, ViewModeRoute,
};
#[cfg(not(target_arch = "wasm32"))]
use crate::{
    dialog_session::DialogSession, runtime_view::RuntimeView, ui_marshal::with_ui, window_state,
    ViewerWindow,
};
use gashuu_core::{CoreError, Library, Settings};
#[cfg(not(target_arch = "wasm32"))]
use slint::ComponentHandle;
use std::{cell::RefCell, rc::Rc};

/// The app's single exit-persistence sequence: flush resolved page counts, stage
/// the position + view-mode write-back through `LeavePointService::persist_with(AppExit)`,
/// snapshot the window geometry, and save `Settings` once.
///
/// TWO callers: the normal quit (right after `ui.run()` returns) and the
/// self-update relaunch (from the `persist-before-relaunch` callback, just before
/// `relaunch_and_exit`). Both must run the SAME sequence — a self-update that
/// skipped it silently discarded the session's position/overrides/geometry.
///
/// BORROW SAFETY: the relaunch caller runs INSIDE the event loop, from a
/// `slint::Timer` dispatch — a top-level event-loop callback with no other
/// handler on the stack, so no `RefCell` borrow is live. Never call this from
/// inside another handler that holds a `borrow_mut()`.
#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::too_many_arguments)]
pub(crate) fn run_exit_persistence(
    ui: &ViewerWindow,
    covers: &cover_loader::CoverController,
    runtime: &RuntimeView,
    dialog_session: &RefCell<DialogSession>,
    settings: &RefCell<Settings>,
    library: &RefCell<Library>,
    leave_point: &LeavePointService,
    settings_store: &SettingsStoreHandle,
    library_store: &LibraryStoreHandle,
) {
    stage_exit_state(
        dialog_session,
        covers,
        runtime,
        settings,
        library,
        library_store,
        leave_point,
        |library| save_library(library_store, library),
    );
    // Record the final window geometry so the next launch restores it. Safe: the window
    // handle is still alive (`ui` in scope) and `settings` is unborrowed.
    window_state::capture_geometry(ui, &mut settings.borrow_mut());

    if let Err(e) = save_settings(settings_store, &settings.borrow()) {
        tracing::error!(error = %e, "failed to save settings on exit");
    }
}

/// The window-free half of [`run_exit_persistence`], with the library save
/// injected (the same seam `LeavePointService::persist_with` uses) so the sequence is
/// reachable without a live window. Production saves through `LibraryStore`.
///
/// ORDER IS LOAD-BEARING: the dialog session ENDS first. A settings dialog opened
/// on the Library screen leaves the runtime seeded with the GLOBAL defaults, and
/// `LeavePointService::persist(AppExit)` writes that runtime onto the open book — so a
/// quit with the dialog still up used to overwrite the book's own view modes
/// with the globals (issue #535, path (a)).
/// `end` first commits any Library-scope global edit, then restores the book
/// runtime, so the existing exit settings save persists that edit without letting
/// `AppExit` pin the global scratchpad onto the book (issue #556).
#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::too_many_arguments)]
fn stage_exit_state(
    dialog_session: &RefCell<DialogSession>,
    covers: &cover_loader::CoverController,
    runtime: &RuntimeView,
    settings: &RefCell<Settings>,
    library: &RefCell<Library>,
    library_store: &LibraryStoreHandle,
    leave_point: &LeavePointService,
    save: impl FnOnce(&Library) -> Result<(), CoreError>,
) {
    dialog_session.borrow_mut().end(runtime, settings);
    // Persist page counts the cover prefetch resolved after the last refresh, so a book
    // counted this session isn't re-counted next launch.
    covers.flush_counts(library, library_store);
    // Stage position + view-mode routing, then persist the library exactly once.
    // Both callers run at top-level shutdown points, so all cells are unborrowed.
    // Exit is now exactly one library write (formerly two).
    if let Err(e) = leave_point.persist_with(ViewModeRoute::AppExit, save) {
        // Log-only by necessity: the normal-quit caller has no event loop left to show a
        // notice, and the relaunch caller replaces the process moments later — but the
        // failure must not be silently discarded.
        tracing::error!(error = %e, "failed to persist the leave point on exit");
    }
}

/// Suspend flush: stages the leave point (Suspend route) and saves library and settings.
/// Never ends the dialog session, closes a backend session, or modifies viewer/viewport runtime state.
#[cfg(any(target_arch = "wasm32", test))]
fn stage_suspend_state(
    covers: &cover_loader::CoverController,
    library: &RefCell<Library>,
    library_store: &LibraryStoreHandle,
    leave_point: &LeavePointService,
    settings: &RefCell<Settings>,
    save_library: impl FnOnce(&Library) -> Result<(), CoreError>,
    save_settings: impl FnOnce(&Settings) -> Result<(), CoreError>,
) {
    covers.flush_counts(library, library_store);
    if let Err(e) = leave_point.persist_with(ViewModeRoute::Suspend, save_library) {
        tracing::error!(error = %e, "failed to persist the leave point on suspend");
    }
    if let Err(e) = save_settings(&settings.borrow()) {
        tracing::error!(error = %e, "failed to save settings on suspend");
    }
}

/// Wire the self-update relaunch's persistence bridge. Lives here, not in
/// `handlers/update.rs`, where the relaunch closure is `Send` and cannot own the
/// UI-thread handles.
#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::too_many_arguments)]
pub(crate) fn wire_relaunch_persistence(
    ui: &ViewerWindow,
    covers: &Rc<cover_loader::CoverController>,
    runtime: &RuntimeView,
    dialog_session: &Rc<RefCell<DialogSession>>,
    settings: &Rc<RefCell<Settings>>,
    library: &Rc<RefCell<Library>>,
    leave_point: &Rc<LeavePointService>,
    settings_store: &SettingsStoreHandle,
    library_store: &LibraryStoreHandle,
) {
    let ui_weak = ui.as_weak();
    let covers = Rc::clone(covers);
    let runtime = runtime.clone();
    let dialog_session = Rc::clone(dialog_session);
    let settings = Rc::clone(settings);
    let library = Rc::clone(library);
    let leave_point = Rc::clone(leave_point);
    let settings_store = Rc::clone(settings_store);
    let library_store = Rc::clone(library_store);
    ui.on_persist_before_relaunch(move || {
        with_ui(&ui_weak, |ui| {
            run_exit_persistence(
                &ui,
                &covers,
                &runtime,
                &dialog_session,
                &settings,
                &library,
                &leave_point,
                &settings_store,
                &library_store,
            );
        });
    });
}

/// Wire the web suspend flush (page hide / visibility change) to [`stage_suspend_state`].
#[cfg(target_arch = "wasm32")]
pub(crate) fn wire_suspend_persistence(
    covers: &Rc<cover_loader::CoverController>,
    library: &Rc<RefCell<Library>>,
    library_store: &LibraryStoreHandle,
    leave_point: &Rc<LeavePointService>,
    settings: &Rc<RefCell<Settings>>,
    settings_store: &SettingsStoreHandle,
) {
    let covers = Rc::clone(covers);
    let library = Rc::clone(library);
    let library_store = Rc::clone(library_store);
    let leave_point = Rc::clone(leave_point);
    let settings = Rc::clone(settings);
    let settings_store = Rc::clone(settings_store);
    crate::web_lifecycle::wire_suspend_persistence(Rc::new(move || {
        stage_suspend_state(
            &covers,
            &library,
            &library_store,
            &leave_point,
            &settings,
            |l| save_library(&library_store, l),
            |s| save_settings(&settings_store, s),
        );
    }));
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "lifecycle/tests.rs"]
mod tests;
