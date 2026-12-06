use super::resolve_visible_or_warn;
use crate::{
    backend::BookServices,
    carousel::{apply_selection_flags, set_carousel_selected},
    dialog_session::DialogSession,
    empty_book::remove_empty_book,
    finalize_empty_book_rejected, finalize_remove,
    i18n::dynamic,
    push_selection_toolbar_state,
    remove_books::{self, ConfirmDeleteModel},
    runtime_view::RuntimeView,
    selection_projection,
    stores::PersistenceContext,
    thumbnail_strip::ThumbnailController,
    ui_marshal::with_ui,
    viewer_presenter::ViewerPresenter,
    CarouselRefresh, ViewerWindow,
};
use gashuu_core::BookId;
use i18n_embed::fluent::FluentLanguageLoader;
use slint::ComponentHandle;
use std::{cell::RefCell, rc::Rc};

/// Toggles the book at the visible index, flips only that row's `selected` flag,
/// and refreshes the toolbar strings. Logs a warning and leaves selection unchanged on desync.
fn toggle_selection_at(
    ui: &ViewerWindow,
    carousel: &CarouselRefresh,
    index: i32,
    context: &'static str,
) {
    let Some(id) = resolve_visible_or_warn(carousel, index, context) else {
        return;
    };
    carousel.selection.borrow_mut().toggle(id.clone());
    let selected = carousel.selection.borrow().contains(&id);
    set_carousel_selected(ui, index as usize, selected);
    push_selection_toolbar_state(ui, carousel);
}

/// Builds the localized confirmation title, body lines, info text, and warning.
/// The body lists book titles first, then any overflow and outside-search lines.
/// The warning is empty unless the selection includes the open book.
fn confirm_delete_text(
    loader: &FluentLanguageLoader,
    model: &ConfirmDeleteModel,
) -> (String, Vec<String>, String, String) {
    let mut lines = model.titles.clone();
    if model.more > 0 {
        lines.push(dynamic::confirm_delete_more(loader, model.more));
    }
    if model.outside_search > 0 {
        lines.push(dynamic::confirm_delete_outside_search(
            loader,
            model.outside_search,
        ));
    }
    let warning = if model.includes_open_book {
        dynamic::confirm_delete_open_book(loader)
    } else {
        String::new()
    };
    (
        dynamic::confirm_delete_title(loader, model.count),
        lines,
        dynamic::confirm_delete_keep_files(loader),
        warning,
    )
}

/// Registers the carousel selection/focus, bulk-delete, and empty-book-removal callbacks onto `ui`.
/// Wiring dependencies follow the Wiring contexts section in docs/conventions.md.
pub(crate) fn wire_selection_handlers(
    ui: &ViewerWindow,
    viewer: &ViewerPresenter,
    carousel: &CarouselRefresh,
    persistence: &PersistenceContext,
    services: &BookServices,
    dialog_session: &Rc<RefCell<DialogSession>>,
    strip: &Rc<ThumbnailController>,
) {
    // Toggle the focused/clicked book's selection (VISIBLE index → path via the search
    // projection). Flips ONLY that row's `selected` flag, no model rebuild; desync = no-op.
    {
        let ui_weak = ui.as_weak();
        let carousel = carousel.clone();
        ui.on_carousel_toggle_selection(move |index| {
            with_ui(&ui_weak, |ui| {
                toggle_selection_at(
                    &ui,
                    &carousel,
                    index,
                    "carousel-toggle-selection: no book at index",
                );
            })
        });
    }

    // Cover clicked. NORMAL mode: only the CENTER cover arrives (side clicks fire move(∓1)),
    // and it only FOCUSES (open = Return/double-click). SELECTION mode: any click focuses + toggles.
    {
        let ui_weak = ui.as_weak();
        let carousel = carousel.clone();
        ui.on_carousel_cover_clicked(move |index| {
            with_ui(&ui_weak, |ui| {
                // Always focus the clicked cover (carousel and click both drive
                // focused-index). The visible index IS the carousel row index.
                ui.set_carousel_focused_index(index);
                if !ui.get_carousel_selection_mode() {
                    return; // normal mode: focus only, never open
                }
                toggle_selection_at(
                    &ui,
                    &carousel,
                    index,
                    "carousel-cover-clicked: no book at index in selection mode",
                );
            })
        });
    }

    // Select-all / deselect-all toggle (toolbar button or Cmd/Ctrl+A): if all visible are
    // selected, deselect all; else select all. Re-applies flags + refreshes toolbar strings.
    {
        let ui_weak = ui.as_weak();
        let carousel = carousel.clone();
        ui.on_carousel_select_all(move || {
            with_ui(&ui_weak, |ui| {
                {
                    let lib = carousel.library.borrow();
                    let srch = carousel.search.borrow();
                    let mut sel = carousel.selection.borrow_mut();
                    if selection_projection::all_visible_selected(&sel, &srch, &lib) {
                        selection_projection::deselect_visible(&mut sel, &srch, &lib);
                    } else {
                        selection_projection::select_visible(&mut sel, &srch, &lib);
                    }
                }
                // Re-apply the (updated) selection flags over the visible rows so
                // every badge appears/disappears without a full carousel rebuild.
                {
                    let lib = carousel.library.borrow();
                    let indices = carousel.search.borrow().visible_indices().to_vec();
                    let sel = carousel.selection.borrow();
                    apply_selection_flags(&ui, &lib, &indices, |path| sel.contains(path));
                }
                push_selection_toolbar_state(&ui, &carousel);
            })
        });
    }

    // Leave selection mode (Esc / toolbar exit). Slint already cleared `selection-mode`;
    // clear the Rust selection set and re-apply the now-empty flags so every badge disappears.
    {
        let ui_weak = ui.as_weak();
        let carousel = carousel.clone();
        ui.on_carousel_exit_selection(move || {
            with_ui(&ui_weak, |ui| {
                carousel.selection.borrow_mut().clear();
                let lib = carousel.library.borrow();
                let indices = carousel.search.borrow().visible_indices().to_vec();
                apply_selection_flags(&ui, &lib, &indices, |_| false);
                push_selection_toolbar_state(&ui, &carousel);
            })
        });
    }

    // Delete requested (toolbar or Delete/Backspace). Fired even at N=0, so an empty
    // selection is a no-op; else build the confirm-dialog content and mount the modal.
    {
        let ui_weak = ui.as_weak();
        let carousel = carousel.clone();
        let viewer = viewer.clone();
        ui.on_carousel_request_delete(move || {
            with_ui(&ui_weak, |ui| {
                // No-op on an empty selection (the key arm accepts even at zero).
                if carousel.selection.borrow().count() == 0 {
                    return;
                }
                // Build the dialog content under one shared-borrow group: the four distinct
                // RefCells hold immutable Refs safely; the owned result drops before UI setters.
                let model = {
                    let st = viewer.state().borrow();
                    remove_books::confirm_delete_model(
                        &carousel.selection.borrow(),
                        &carousel.search.borrow(),
                        &carousel.library.borrow(),
                        st.open_book(),
                    )
                };
                let (title, lines, info, warning) =
                    confirm_delete_text(carousel.localizer.loader(), &model);
                ui.set_confirm_delete_title(title.into());
                // `confirm-delete-body-lines` is a Slint `[string]`, so its setter takes a
                // `ModelRc<SharedString>`; wrap the lines in a one-shot `VecModel`.
                let body_lines: Vec<slint::SharedString> =
                    lines.into_iter().map(Into::into).collect();
                ui.set_confirm_delete_body_lines(slint::ModelRc::new(slint::VecModel::from(
                    body_lines,
                )));
                ui.set_confirm_delete_info(info.into());
                ui.set_confirm_delete_warning(warning.into());
                ui.set_show_confirm_delete(true);
            })
        });
    }

    // Delete confirmed: run the `RemoveBooksUseCase` transaction (mutate + save with
    // rollback, cover purge, close-if-open), then finalize the UI. Modal dismissed always.
    {
        let viewer = viewer.clone();
        let ui_weak = ui.as_weak();
        let carousel = carousel.clone();
        let runtime = RuntimeView::new(Rc::clone(viewer.state()), Rc::clone(viewer.viewport()));
        let remove_books = remove_books::RemoveBooksUseCase::new(
            Rc::clone(viewer.state()),
            runtime,
            Rc::clone(dialog_session),
            Rc::clone(&persistence.settings),
            Rc::clone(&carousel.library),
            Rc::clone(&carousel.search),
            Rc::clone(&carousel.selection),
            Rc::clone(&persistence.library_store),
            services.backend.clone(),
            services.importer.clone(),
            services.thumb_store.clone(),
        );
        let strip = Rc::clone(strip);
        ui.on_confirm_delete_accepted(move || {
            with_ui(&ui_weak, |ui| {
                let outcome = remove_books.run();
                // Dismiss the modal in every outcome (its stale content props are
                // rebuilt on the next open).
                ui.set_show_confirm_delete(false);
                finalize_remove(&ui, &carousel, outcome, |ui| {
                    viewer.clear_closed_book_view(ui, &strip);
                });
            })
        });
    }

    // A cover worker found a book with zero image pages: auto-remove it, persist, purge
    // its cover, rebuild the carousel, and notice. Idempotent (second signal = no-op).
    {
        let ui_weak = ui.as_weak();
        let persistence = persistence.clone();
        let services = services.clone();
        let carousel = carousel.clone();
        ui.on_empty_book_detected(move |id_str| {
            with_ui(&ui_weak, |ui| {
                let id = BookId::new(id_str.as_str());
                // The shared transaction (single home in empty_book): title capture
                // BEFORE removal -> Library::remove -> save -> best-effort cover purge.
                let removal = remove_empty_book(
                    &carousel.library,
                    &id,
                    None,
                    services.thumb_store.as_ref(),
                    services.importer.as_deref(),
                    |library| persistence.save_library(library),
                );
                finalize_empty_book_rejected(&ui, &carousel, &removal);
            })
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Localizer;
    use gashuu_core::Language;

    #[test]
    fn confirm_delete_text_orders_titles_then_more_then_outside_search() {
        let localizer = Localizer::new(Language::En);
        let loader = localizer.loader();
        let model = ConfirmDeleteModel {
            count: 12,
            titles: (1..=10).map(|i| format!("Book {i}")).collect(),
            more: 2,
            outside_search: 1,
            includes_open_book: true,
        };

        let (title, lines, info, warning) = confirm_delete_text(loader, &model);
        assert_eq!(title, dynamic::confirm_delete_title(loader, 12));
        assert_eq!(lines.len(), 12);
        assert_eq!(lines[..10], model.titles);
        assert_eq!(lines[10], dynamic::confirm_delete_more(loader, 2));
        assert_eq!(lines[11], dynamic::confirm_delete_outside_search(loader, 1));
        assert_eq!(info, dynamic::confirm_delete_keep_files(loader));
        assert_eq!(warning, dynamic::confirm_delete_open_book(loader));
    }

    #[test]
    fn confirm_delete_text_has_only_titles_and_no_warning_without_extras() {
        let localizer = Localizer::new(Language::En);
        let model = ConfirmDeleteModel {
            count: 2,
            titles: vec!["Book B".into(), "Book A".into()],
            more: 0,
            outside_search: 0,
            includes_open_book: false,
        };

        let (_, lines, _, warning) = confirm_delete_text(localizer.loader(), &model);
        assert_eq!(lines, model.titles);
        assert!(warning.is_empty());
    }
}
