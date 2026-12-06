use super::{resolve_visible_or_warn, OpenFlow};
use crate::{
    backend::{BackendError, OpenedBook},
    book_path::{locate, request_id},
    current_book_name,
    dialog_session::{DialogScope, DialogSession},
    i18n, open_book,
    open_controller::OpenController,
    runtime_view::RuntimeView,
    screen_nav::ScreenNav,
    stores::PersistenceContext,
    ui_marshal::with_ui,
    viewer_presenter::ViewerPresenter,
    viewer_state::ViewerState,
    CarouselRefresh, ViewerWindow,
};
use gashuu_core::{BookId, Settings};
use slint::ComponentHandle;
use std::{cell::RefCell, rc::Rc};

fn open_and_enter(
    ui: &ViewerWindow,
    open_ctrl: &OpenController,
    settings: &RefCell<Settings>,
    state: &RefCell<ViewerState>,
    localizer: &i18n::Localizer,
    path: std::path::PathBuf,
) {
    if let Err(error) = start_open(
        ui.as_weak(),
        open_ctrl,
        &path,
        settings.borrow().archive_policy(),
        state.borrow().cache_config(),
    ) {
        ui.set_status_text(i18n::dynamic::open_error(localizer.loader(), &error).into());
    }
}

fn start_open(
    weak: slint::Weak<ViewerWindow>,
    ctrl: &OpenController,
    path: &std::path::Path,
    policy: gashuu_core::ArchivePolicy,
    cache: gashuu_core::CacheConfig,
) -> Result<(), BackendError> {
    ctrl.start(weak, request_id(path)?, policy, cache);
    Ok(())
}

/// UI-7: a visible dialog with an active session must close before an open is applied.
fn dialog_must_close_before_open(show_settings: bool, scope: Option<DialogScope>) -> bool {
    show_settings && scope.is_some()
}

/// Close an active settings dialog through its registered close handler. Returns whether it closed.
fn close_settings_dialog_if_active(
    ui: &ViewerWindow,
    dialog_session: &RefCell<DialogSession>,
) -> bool {
    let show_settings = ui.get_show_settings();
    let scope = dialog_session.borrow().scope();
    let should_close = dialog_must_close_before_open(show_settings, scope);
    if should_close {
        ui.invoke_close_settings();
    }
    should_close
}

/// End any in-progress settings-dialog session, then apply the backend open result.
///
/// ORDER IS LOAD-BEARING, and this pairing is why the two statements live in one
/// function: `apply_opened` opens with the `OpenDifferentBook` leave-point transaction,
/// which writes the CURRENT runtime onto the OUTGOING book. A settings dialog
/// opened on the Library screen leaves that runtime seeded with the GLOBAL
/// defaults, so an open that lands while the dialog is up used to overwrite the
/// previous book's own view modes with the globals (issue #535, path (b)).
/// Ending also commits a Library-scope global edit before restoring that book
/// runtime, so an async open cannot discard the edit when it clears the session
/// (issue #556). It mutates `Settings` in memory; existing save points are unchanged.
///
/// Extracted from the `on_open_finalize` closure so the ordering is reachable
/// without a live window; the borrow stays confined to the one statement.
fn end_session_and_apply_opened(
    dialog_session: &RefCell<DialogSession>,
    runtime: &RuntimeView,
    settings: &RefCell<Settings>,
    open_book: &open_book::OpenBookUseCase,
    request: &BookId,
    result: Result<OpenedBook, BackendError>,
) -> open_book::OpenOutcome {
    dialog_session.borrow_mut().end(runtime, settings);
    open_book.apply_opened(request, result)
}

/// Registers callbacks for opening and resuming books.
/// Wiring dependencies follow the Wiring contexts section in docs/conventions.md.
pub(crate) fn wire_open_book_handlers(
    ui: &ViewerWindow,
    viewer: &ViewerPresenter,
    carousel: &CarouselRefresh,
    screens: &ScreenNav,
    persistence: &PersistenceContext,
    open: &OpenFlow,
) {
    // Single-open finalize: drain only the current epoch, then run the complete
    // mutation/persistence/UI tail on the event-loop thread.
    {
        let viewer = viewer.clone();
        let ui_weak = ui.as_weak();
        let open = open.clone();
        let screens = screens.clone();
        let persistence = persistence.clone();
        let runtime = RuntimeView::new(Rc::clone(viewer.state()), Rc::clone(viewer.viewport()));
        let carousel = carousel.clone();
        ui.on_open_finalize(move |epoch| {
            let Some(epoch) = crate::ui_marshal::Epoch::from_slint(epoch) else {
                return;
            };
            with_ui(&ui_weak, |ui| {
                let Some(pending) = open.open_ctrl.take_outcome(epoch) else {
                    return;
                };
                close_settings_dialog_if_active(&ui, &open.dialog_session);
                let (request, result) = pending.into_result();
                let outcome = end_session_and_apply_opened(
                    &open.dialog_session,
                    &runtime,
                    &persistence.settings,
                    &open.open_book,
                    &request,
                    result,
                );
                // Enter the Viewer ONLY on a clean open: an empty source was already
                // removed, and a failed open must keep the user on the Library screen.
                let enter_viewer = matches!(outcome, open_book::OpenOutcome::Success { .. });
                viewer.finalize_open(&ui, &open.thumbs, &carousel, outcome);
                ui.set_current_book_name(current_book_name(viewer.state()).into());
                if enter_viewer {
                    screens.to_viewer(&ui);
                }
            })
        });
    }

    // Carousel open: Return on the focused book (or a double-click on the CENTER cover,
    // fired as the same `open(int)`); resumes its last-read page and enters the Viewer.
    {
        let ui_weak = ui.as_weak();
        let viewer = viewer.clone();
        let carousel = carousel.clone();
        let persistence = persistence.clone();
        let open = open.clone();
        ui.on_carousel_open(move |index| {
            with_ui(&ui_weak, |ui| {
                let Some(id) =
                    resolve_visible_or_warn(&carousel, index, "carousel-open: no book at index")
                else {
                    return;
                };
                open_and_enter(
                    &ui,
                    &open.open_ctrl,
                    &persistence.settings,
                    viewer.state(),
                    &carousel.localizer,
                    locate(&id),
                );
            })
        });
    }

    // Bookmark capsule: jump to the continue-reading book (`last_opened`). If still on
    // the shelf, open via the same path as Return; else (None/stale) show the no-bookmark notice.
    {
        let ui_weak = ui.as_weak();
        let viewer = viewer.clone();
        let carousel = carousel.clone();
        let persistence = persistence.clone();
        let open = open.clone();
        ui.on_carousel_continue_reading(move || {
            with_ui(&ui_weak, |ui| {
                // When present, last_opened always names a shelved book.
                let id = carousel.library.borrow().last_opened().cloned();
                let Some(id) = id else {
                    // No registered bookmark — answer the click with a notice so
                    // the always-enabled capsule still gives feedback.
                    ui.set_status_text(
                        crate::i18n::dynamic::bookmark_none(carousel.localizer.loader()).into(),
                    );
                    return;
                };
                open_and_enter(
                    &ui,
                    &open.open_ctrl,
                    &persistence.settings,
                    viewer.state(),
                    &carousel.localizer,
                    locate(&id),
                );
            })
        });
    }
}

#[cfg(test)]
#[path = "open/tests.rs"]
mod tests;
