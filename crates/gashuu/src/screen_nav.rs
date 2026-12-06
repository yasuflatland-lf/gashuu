use crate::{
    carousel, cover_loader,
    navigation::{screen_to_index, NavState},
    refresh_library_carousel, CarouselFocus, CarouselRefresh, ViewerWindow,
};
use std::cell::RefCell;

/// Switch the app to the Library carousel and sync the UI's `screen` property.
/// The single chokepoint for "go to Library" so no caller forgets to sync the
/// UI's `screen` property and restore carousel focus (mirrors `go_to_viewer`).
///
/// On every entry transition this REBUILDS the carousel model through the shared
/// `refresh_library_carousel` chokepoint. The model was bound once at boot, so a
/// per-row flag derived from `last_opened` (the "continue reading" ribbon) would
/// otherwise still carry its build-time value: after reading book X and coming
/// back, `last_opened` has changed but the bound rows have not. Rebuilding here
/// re-derives those rows from the CURRENT library, restarting cover loading from
/// the (already-warm) cache and re-applying the path-keyed selection — both
/// handled inside the chokepoint, so neither flashes nor drops. The rebuild sets the
/// carousel focus to the last-read book so Return resumes it. This is a ONE-SHOT
/// set at the entry moment, NOT a binding — after entry the user owns focus.
pub(crate) fn go_to_library(ui: &ViewerWindow, nav: &RefCell<NavState>, deps: &CarouselRefresh) {
    nav.borrow_mut().to_library();
    ui.set_screen(screen_to_index(nav.borrow().screen()));
    // Clear status-text on entry: the Library strip renders it, so the Viewer's page
    // status would otherwise leak under the carousel. Add/save feedback is set AFTER.
    ui.set_status_text("".into());
    deps.covers.resume();
    refresh_library_carousel(ui, deps, CarouselFocus::LastOpened);
    // Restore keyboard focus to the carousel so its key seams work immediately.
    ui.invoke_focus_carousel();
}

/// Switch the app to the Viewer and sync the UI's `screen` property. The single
/// chokepoint for "go to Viewer"; restores focus to the page area so keyboard
/// navigation keeps working.
pub(crate) fn go_to_viewer(
    ui: &ViewerWindow,
    nav: &RefCell<NavState>,
    covers: &cover_loader::CoverController,
) {
    nav.borrow_mut().to_viewer();
    ui.set_screen(screen_to_index(nav.borrow().screen()));
    covers.suspend();
    carousel::release_carousel_covers(ui);
    ui.invoke_focus_pages();
}
