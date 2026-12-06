use crate::{
    refresh_library_carousel, screen_nav::ScreenNav, ui_marshal::with_ui,
    viewer_presenter::ViewerPresenter, CarouselRefresh, ViewerWindow,
};
use slint::ComponentHandle;

/// Registers library search and carousel navigation callbacks.
/// Wiring dependencies follow the Wiring contexts section in docs/conventions.md.
pub(crate) fn wire_carousel_handlers(
    ui: &ViewerWindow,
    viewer: &ViewerPresenter,
    carousel: &CarouselRefresh,
    screens: &ScreenNav,
) {
    // Library search: the debounced NavBar query (the ONLY query-update path). Replace the
    // filter, rebuild the filtered carousel + cover stream, reset focus to row 0.
    {
        let ui_weak = ui.as_weak();
        let carousel = carousel.clone();
        ui.on_library_search_changed(move |query| {
            with_ui(&ui_weak, |ui| {
                // `search` and `library` are distinct RefCells, so a mut borrow of one and a
                // shared borrow of the other can't conflict; the shared borrow drops before refresh.
                carousel
                    .search
                    .borrow_mut()
                    .set_query(query.to_string(), &carousel.library.borrow());
                // The selection (keyed by path) is ORTHOGONAL to the query: the rebuild
                // re-applies it over the new visible rows, so a query change never drops a book.
                refresh_library_carousel(&ui, &carousel, crate::CarouselFocus::First);
            })
        });
    }

    // Carousel move: Left/Right shift the focused cover by `delta`, clamped to shelf bounds
    // (hard stops, no wrap). focused-index is the single source of truth for the centered cover.
    {
        let ui_weak = ui.as_weak();
        let carousel = carousel.clone();
        ui.on_carousel_move(move |delta| {
            with_ui(&ui_weak, |ui| {
                // Clamp to the VISIBLE (filtered) row count, not the full library:
                // Left/Right move within the currently displayed carousel slice.
                let count = carousel.search.borrow().visible_indices().len();
                if count == 0 {
                    return; // empty shelf or no matches: nothing to move
                }
                let last = (count - 1) as i32;
                let next = (ui.get_carousel_focused_index() + delta).clamp(0, last);
                ui.set_carousel_focused_index(next);
            })
        });
    }
    // Carousel back: Down returns to the open book (Viewer). With no book open there is
    // nothing to return to (Viewer has no empty state), so refuse and explain via the strip.
    {
        let ui_weak = ui.as_weak();
        let viewer = viewer.clone();
        let carousel = carousel.clone();
        let screens = screens.clone();
        ui.on_carousel_back(move || {
            with_ui(&ui_weak, |ui| {
                if viewer.state().borrow().open_book().is_none() {
                    ui.set_status_text(
                        crate::i18n::dynamic::no_open_book(carousel.localizer.loader()).into(),
                    );
                    return;
                }
                screens.to_viewer(&ui);
            })
        });
    }
}
