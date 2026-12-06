use crate::{
    carousel,
    navigation::{screen_to_index, NavState},
    refresh_library_carousel, CarouselFocus, CarouselRefresh, ViewerWindow,
};
use std::{cell::RefCell, rc::Rc};

/// Switches screens and synchronizes the window and carousel on entry.
#[derive(Clone)]
pub(crate) struct ScreenNav {
    nav: Rc<RefCell<NavState>>,
    carousel: CarouselRefresh,
}

impl ScreenNav {
    pub(crate) fn new(nav: Rc<RefCell<NavState>>, carousel: CarouselRefresh) -> Self {
        Self { nav, carousel }
    }

    /// Switch the app to the Library carousel and sync the UI's `screen` property.
    /// The single chokepoint for "go to Library" so no caller forgets to sync the
    /// UI's `screen` property and restore carousel focus (mirrors `to_viewer`).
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
    pub(crate) fn to_library(&self, ui: &ViewerWindow) {
        self.nav.borrow_mut().to_library();
        ui.set_screen(screen_to_index(self.nav.borrow().screen()));
        // Clear status-text on entry: the Library strip renders it, so the Viewer's page
        // status would otherwise leak under the carousel. Add/save feedback is set AFTER.
        ui.set_status_text("".into());
        self.carousel.covers.resume();
        refresh_library_carousel(ui, &self.carousel, CarouselFocus::LastOpened);
        // Restore keyboard focus to the carousel so its key seams work immediately.
        ui.invoke_focus_carousel();
    }

    /// Switch the app to the Viewer and sync the UI's `screen` property. The single
    /// chokepoint for "go to Viewer"; restores focus to the page area so keyboard
    /// navigation keeps working.
    pub(crate) fn to_viewer(&self, ui: &ViewerWindow) {
        self.nav.borrow_mut().to_viewer();
        ui.set_screen(screen_to_index(self.nav.borrow().screen()));
        self.carousel.covers.suspend();
        carousel::release_carousel_covers(ui);
        ui.invoke_focus_pages();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        backend::fake::FakeBackend, cover_loader, i18n, LibrarySearchState, LibrarySelectionState,
    };
    use gashuu_core::{Language, Library, Settings};

    #[test]
    fn screen_nav_round_trip_syncs_the_screen_property() {
        let ui = crate::test_support::headless_window();
        let nav = Rc::new(RefCell::new(NavState::new()));
        let carousel = CarouselRefresh {
            library: Rc::new(RefCell::new(Library::new())),
            library_store: Rc::new(None),
            covers: Rc::new(cover_loader::CoverController::new(
                FakeBackend::new(),
                Rc::new(RefCell::new(Settings::default())),
            )),
            search: Rc::new(RefCell::new(LibrarySearchState::default())),
            selection: Rc::new(RefCell::new(LibrarySelectionState::default())),
            localizer: Rc::new(i18n::Localizer::new(Language::En)),
        };
        let screens = ScreenNav::new(nav, carousel);
        screens.to_viewer(&ui);
        assert_eq!(ui.get_screen(), 1);
        ui.set_status_text("status".into());
        screens.to_library(&ui);
        assert_eq!(ui.get_screen(), 0);
        assert_eq!(ui.get_status_text(), "");
    }
}
