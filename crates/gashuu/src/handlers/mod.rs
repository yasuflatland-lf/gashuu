//! Slint callback wiring follows the Wiring contexts section in docs/conventions.md.

use crate::{
    dialog_session::DialogSession, open_book, open_controller::OpenController,
    thumbnail_strip::ThumbnailController, ViewerWindow,
};
use gashuu_core::CoreError;
use std::{cell::RefCell, rc::Rc};

mod add;
mod carousel;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod drag_drop;
mod open;
mod selection;
pub(crate) mod settings;
#[cfg(target_arch = "wasm32")]
pub(crate) mod storage;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod update;
pub(crate) mod viewer;

// Re-export the wire_* fns and start_update_check at the handlers:: level.
// The drag_drop and update re-exports are desktop-only.
pub(crate) use add::wire_add_handlers;
pub(crate) use carousel::wire_carousel_handlers;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use drag_drop::wire_drag_drop_handlers;
pub(crate) use open::wire_open_book_handlers;
pub(crate) use selection::wire_selection_handlers;
pub(crate) use settings::{wire_settings_handlers, wire_view_mode_handlers};
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use update::{start_update_check, wire_update_handlers, CheckRequest};
pub(crate) use viewer::{wire_nav_handlers, wire_viewer_input_handlers, wire_viewport_handlers};

/// Collaborators for applying an open result and presenting the new book.
#[derive(Clone)]
pub(crate) struct OpenFlow {
    pub(crate) open_book: Rc<open_book::OpenBookUseCase>,
    pub(crate) open_ctrl: Rc<OpenController>,
    pub(crate) thumbs: Rc<ThumbnailController>,
    pub(crate) dialog_session: Rc<RefCell<DialogSession>>,
}

/// Resolve a visible carousel row, logging the projection sizes on a desync.
pub(super) fn resolve_visible_or_warn(
    carousel: &crate::CarouselRefresh,
    index: i32,
    context: &'static str,
) -> Option<gashuu_core::BookId> {
    let id = crate::visible_index_to_id(&carousel.library, &carousel.search, index);
    if id.is_none() {
        tracing::warn!(
            index,
            visible_len = carousel.search.borrow().visible_indices().len(),
            library_len = carousel.library.borrow().books().len(),
            context,
            "no book at visible carousel row"
        );
    }
    id
}

/// Which persisted store a failed save belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SaveTarget {
    Library,
    Settings,
}

/// The localized status text for a failed save of `target`.
fn save_error_text(
    loader: &i18n_embed::fluent::FluentLanguageLoader,
    target: SaveTarget,
    e: &CoreError,
) -> String {
    match target {
        SaveTarget::Library => crate::i18n::dynamic::failed_save_library(loader, e),
        SaveTarget::Settings => crate::i18n::dynamic::could_not_save_settings(loader, e),
    }
}

/// Log a failed persistence save and surface it on the status line — the single
/// home of the direct log+status save-failure shape shared by callback handlers.
/// Aggregated notices and headless/exit paths keep their own handling.
fn report_save_error(
    ui: &ViewerWindow,
    loader: &i18n_embed::fluent::FluentLanguageLoader,
    target: SaveTarget,
    e: &CoreError,
    context: &'static str,
) {
    tracing::error!(error = %e, "{context}");
    ui.set_status_text(save_error_text(loader, target, e).into());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{dynamic, Localizer};
    use gashuu_core::Language;

    #[test]
    fn resolve_visible_or_warn_returns_none_out_of_range() {
        use crate::backend::fake::FakeBackend;
        use crate::cover_loader::CoverController;
        use crate::library_model::LibrarySearchState;
        use gashuu_core::{BookId, Library};

        let mut library = Library::new();
        for (id, title) in [("a", "Another"), ("b", "Match B"), ("c", "Match C")] {
            library.add(BookId::new(id), title.into()).unwrap();
        }
        let mut search = LibrarySearchState::default();
        search.set_query("Match".into(), &library);
        let carousel = crate::CarouselRefresh {
            library: Rc::new(RefCell::new(library)),
            library_store: Rc::new(None),
            covers: Rc::new(CoverController::new(FakeBackend::new(), Default::default())),
            search: Rc::new(RefCell::new(search)),
            selection: Default::default(),
            localizer: Rc::new(Localizer::new(Language::En)),
        };

        assert_eq!(resolve_visible_or_warn(&carousel, 5, "test"), None);
        assert_eq!(
            resolve_visible_or_warn(&carousel, 1, "test"),
            Some(BookId::new("c"))
        );
    }

    #[test]
    fn library_save_error_names_the_library() {
        let err = CoreError::from(std::io::Error::other("disk full"));
        for language in [Language::En, Language::Ja] {
            let localizer = Localizer::new(language);
            let loader = localizer.loader();
            let text = save_error_text(loader, SaveTarget::Library, &err);
            assert_eq!(text, dynamic::failed_save_library(loader, &err));
            assert_ne!(text, dynamic::could_not_save_settings(loader, &err));
        }
    }

    #[test]
    fn settings_save_error_names_the_settings() {
        let err = CoreError::from(std::io::Error::other("disk full"));
        for language in [Language::En, Language::Ja] {
            let localizer = Localizer::new(language);
            let loader = localizer.loader();
            assert_eq!(
                save_error_text(loader, SaveTarget::Settings, &err),
                dynamic::could_not_save_settings(loader, &err)
            );
        }
    }

    #[test]
    fn save_error_text_embeds_the_error_detail() {
        let err = CoreError::from(std::io::Error::other("disk full"));
        for language in [Language::En, Language::Ja] {
            let localizer = Localizer::new(language);
            for target in [SaveTarget::Library, SaveTarget::Settings] {
                let text = save_error_text(localizer.loader(), target, &err);
                assert!(text.contains(&err.to_string()));
            }
        }
    }
}
