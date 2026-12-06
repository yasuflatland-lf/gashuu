use super::report_save_error;
use crate::add_controller::AddController;
use crate::backend::BookServices;
use crate::clear_history::ClearReadingHistoryUseCase;
use crate::dialog_session::{DialogScope, DialogSession};
use crate::enum_adapters::{
    cover_mode_to_index, fit_mode_to_index, index_to_cover_mode, index_to_fit_mode,
    index_to_language, index_to_reading_direction, index_to_spread_mode, language_to_index,
    reading_direction_to_index, spread_mode_to_index,
};
use crate::reset_overrides::{ResetOutcome, ResetOverridesUseCase};
use crate::runtime_view::RuntimeView;
use crate::stores::PersistenceContext;
use crate::ui_marshal::with_ui;
use crate::viewer_presenter::ViewerPresenter;
use crate::{
    i18n, push_selection_toolbar_state, refresh_library_carousel, CarouselRefresh, ViewModeRoute,
    ViewerWindow,
};
use slint::ComponentHandle;
use std::cell::RefCell;
use std::rc::Rc;

fn push_view_mode_indices(ui: &ViewerWindow, viewer: &ViewerPresenter) {
    let view = RuntimeView::new(Rc::clone(viewer.state()), Rc::clone(viewer.viewport())).current();
    ui.set_reading_direction_index(reading_direction_to_index(view.reading_direction));
    ui.set_spread_mode_index(spread_mode_to_index(view.spread_mode));
    ui.set_cover_mode_index(cover_mode_to_index(view.cover_mode));
    ui.set_fit_mode_index(fit_mode_to_index(view.fit_mode));
}

fn present_reset(ui: &ViewerWindow, viewer: &ViewerPresenter, outcome: ResetOutcome) {
    viewer.refresh(ui);
    push_view_mode_indices(ui, viewer);
    if let Some(error) = outcome.save_error {
        report_save_error(
            ui,
            viewer.localizer().loader(),
            super::SaveTarget::Library,
            &error,
            "failed to save library on override reset",
        );
    }
}

/// Registers the settings/shortcuts dialog lifecycle callbacks (open, close,
/// shortcuts overlay open/close, reset overrides,
/// and the immediate data-clearing actions) onto `ui`.
/// Wiring dependencies follow the Wiring contexts section in docs/conventions.md.
pub(crate) fn wire_settings_handlers(
    ui: &ViewerWindow,
    viewer: &ViewerPresenter,
    carousel: &CarouselRefresh,
    persistence: &PersistenceContext,
    services: &BookServices,
    dialog_session: &Rc<RefCell<DialogSession>>,
    adder: &Rc<AddController>,
) {
    // Open the settings dialog. Display modes are read from the RUNTIME source of truth
    // so it never shows a stale value. Cache, preload and tracking come from Settings.
    {
        let viewer = viewer.clone();
        let ui_weak = ui.as_weak();
        let persistence = persistence.clone();
        let runtime = RuntimeView::new(Rc::clone(viewer.state()), Rc::clone(viewer.viewport()));
        let carousel = carousel.clone();
        let dialog_session = Rc::clone(dialog_session);
        ui.on_open_settings(move || {
            with_ui(&ui_weak, |ui| {
                // screen 1 = Viewer (per-book), screen 0 = Library (global defaults).
                let scope = if ui.get_screen() == 1 {
                    DialogScope::Viewer
                } else {
                    DialogScope::Library
                };
                let per_book = scope == DialogScope::Viewer;
                dialog_session
                    .borrow_mut()
                    .open(scope, &runtime, &persistence.settings);
                let s = persistence.settings.borrow();
                push_view_mode_indices(&ui, &viewer);
                ui.set_cache_size(s.cache_config().capacity() as i32);
                ui.set_preload_pages(s.cache_config().radius() as i32);
                ui.set_track_recent(s.track_recent_sources());
                ui.set_allow_rar_archives(s.archive_policy().allow_rar);
                // Clear any stale data-clearing status from a prior open so the
                // feedback line starts hidden each time the dialog opens.
                ui.set_data_action_status("".into());
                // Clear the manual "Check for updates now" feedback line too, else a stale
                // "You're on the latest version." would persist across close/reopen.
                ui.set_settings_update_status(Default::default());
                ui.set_language_index(language_to_index(s.language()));
                ui.set_key_bindings_text(
                    crate::i18n::dynamic::shortcuts_help(carousel.localizer.loader()).into(),
                );
                ui.set_settings_per_book(per_book);
                ui.set_show_settings(true);
            })
        });
    }

    // Close the settings dialog: hide, reconcile modes into Settings, persist, then
    // restore focus to the matching FocusScope (screen 0 Library, 1 Viewer) or keys die.
    {
        let ui_weak = ui.as_weak();
        let persistence = persistence.clone();
        let runtime = RuntimeView::new(Rc::clone(viewer.state()), Rc::clone(viewer.viewport()));
        let carousel = carousel.clone();
        let dialog_session = Rc::clone(dialog_session);
        ui.on_close_settings(move || {
            with_ui(&ui_weak, |ui| {
                ui.set_show_settings(false);
                let current_screen = ui.get_screen();
                let fallback_scope = if current_screen == 0 {
                    DialogScope::Library
                } else {
                    DialogScope::Viewer
                };
                let scope = dialog_session.borrow().scope().unwrap_or(fallback_scope);

                match scope {
                    DialogScope::Library => {
                        if let Err(e) = persistence
                            .leave_point
                            .persist(ViewModeRoute::DialogClosedOnLibrary)
                        {
                            report_save_error(
                                &ui,
                                carousel.localizer.loader(),
                                super::SaveTarget::Library,
                                &e,
                                "failed to save library from dialog",
                            );
                        }
                        if let Err(e) = persistence.save_settings() {
                            report_save_error(
                                &ui,
                                carousel.localizer.loader(),
                                super::SaveTarget::Settings,
                                &e,
                                "failed to save settings from dialog",
                            );
                        }
                        dialog_session
                            .borrow_mut()
                            .end(&runtime, &persistence.settings);
                    }
                    DialogScope::Viewer => {
                        dialog_session
                            .borrow_mut()
                            .end(&runtime, &persistence.settings);
                        // Persist the four view modes to this book's override.
                        // cache/preload/track are global, so save Settings too.
                        if let Err(e) = persistence
                            .leave_point
                            .persist(ViewModeRoute::DialogClosedOnViewer)
                        {
                            report_save_error(
                                &ui,
                                carousel.localizer.loader(),
                                super::SaveTarget::Library,
                                &e,
                                "failed to save library from dialog",
                            );
                        }
                        if let Err(e) = persistence.save_settings() {
                            report_save_error(
                                &ui,
                                carousel.localizer.loader(),
                                super::SaveTarget::Settings,
                                &e,
                                "failed to save settings from dialog",
                            );
                        }
                    }
                }

                if current_screen == 0 {
                    ui.invoke_focus_carousel();
                } else {
                    ui.invoke_focus_pages();
                }
            })
        });
    }

    // Load-bearing assumption: reachable only via the settings footer link, so
    // on_open_settings already populated key_bindings_text. A bypassing entry point MUST set it.
    {
        let ui_weak = ui.as_weak();
        ui.on_open_shortcuts(move || {
            with_ui(&ui_weak, |ui| {
                ui.set_show_shortcuts(true);
            })
        });
    }

    // Close the shortcuts overlay: return focus to the still-mounted SettingsDialog via a
    // focus epoch (if-gated elements can't be targeted directly). Must NOT close settings.
    {
        let ui_weak = ui.as_weak();
        ui.on_close_shortcuts(move || {
            with_ui(&ui_weak, |ui| {
                ui.set_show_shortcuts(false);
                // The overlay is only reachable while settings is mounted (branch always
                // taken); the guard keeps focus restore from no-oping if that changes.
                if ui.get_show_settings() {
                    ui.invoke_focus_settings();
                }
            })
        });
    }

    // Reset-to-global (viewer only): clear THIS book's override to inherit global
    // defaults, apply to the live view, and re-seed the dialog's combos.
    {
        let viewer = viewer.clone();
        let ui_weak = ui.as_weak();
        let reset = ResetOverridesUseCase::new(
            Rc::clone(viewer.state()),
            Rc::clone(viewer.viewport()),
            Rc::clone(dialog_session),
            Rc::clone(&carousel.library),
            persistence.clone(),
        );
        ui.on_reset_overrides(move || {
            with_ui(&ui_weak, |ui| {
                present_reset(&ui, &viewer, reset.run());
            })
        });
    }

    // Clear reading history (issue #178): immediate, no confirmation. Empties library +
    // recent-files, persists, rebuilds the carousel IN PLACE; the open viewer is untouched.
    {
        let ui_weak = ui.as_weak();
        let carousel = carousel.clone();
        let clear = ClearReadingHistoryUseCase::new(
            Rc::clone(&carousel.library),
            Rc::clone(&carousel.search),
            Rc::clone(&carousel.selection),
            persistence.clone(),
            services.clone(),
            Rc::clone(adder),
        );
        ui.on_clear_reading_history(move || {
            with_ui(&ui_weak, |ui| {
                #[cfg(target_arch = "wasm32")]
                let sweep_ui = ui.as_weak();
                let outcome = clear.run(Box::new(move || {
                    #[cfg(target_arch = "wasm32")]
                    if let Some(ui) = sweep_ui.upgrade() {
                        ui.invoke_storage_inventory_changed();
                    }
                }));
                if outcome.cancelled_import {
                    ui.set_add_active(false);
                    ui.set_status_text("".into());
                }
                ui.set_library_search_query("".into());
                refresh_library_carousel(&ui, &carousel, crate::CarouselFocus::First);
                // Show failure status if either save failed; success only when both
                // persisted cleanly.
                let status = if !outcome.library_saved || !outcome.settings_saved {
                    i18n::dynamic::reading_history_clear_failed(carousel.localizer.loader())
                } else {
                    i18n::dynamic::reading_history_cleared(carousel.localizer.loader())
                };
                ui.set_data_action_status(status.into());
            })
        });
    }

    // Clear persistent cover files and show status without rebuilding the carousel.
    {
        let ui_weak = ui.as_weak();
        let carousel = carousel.clone();
        #[cfg(not(target_arch = "wasm32"))]
        let services = services.clone();
        ui.on_clear_cover_cache(move || {
            with_ui(&ui_weak, |ui| {
                #[cfg(target_arch = "wasm32")]
                let report = {
                    crate::backend::web::clear_covers();
                    None
                };
                #[cfg(not(target_arch = "wasm32"))]
                let report = Some(services.thumb_store.clear());
                ui.set_data_action_status(
                    i18n::dynamic::cover_cache_cleared(carousel.localizer.loader(), report).into(),
                );
            })
        });
    }
}

/// Registers the view-mode and preference setter callbacks (reading direction,
/// spread, cover, fit, cache size, preload, recents tracking, language) onto `ui`.
/// Wiring dependencies follow the Wiring contexts section in docs/conventions.md.
pub(crate) fn wire_view_mode_handlers(
    ui: &ViewerWindow,
    viewer: &ViewerPresenter,
    carousel: &CarouselRefresh,
    persistence: &PersistenceContext,
) {
    // Settings setters (one per control). Mode/cover/direction are idempotent via their
    // "changed" bool; fit uses an equality guard. borrow_mut in the `if` drops before refresh.
    {
        let viewer = viewer.clone();
        let ui_weak = ui.as_weak();
        ui.on_set_reading_direction(move |i| {
            with_ui(&ui_weak, |ui| {
                let dir = index_to_reading_direction(i);
                // Mutates the runtime view mode only; while a book is open it persists to
                // the book's per-book override via the leave-point service, not Settings.
                if viewer.state().borrow_mut().set_reading_direction(dir) {
                    viewer.refresh(&ui);
                }
            })
        });
    }
    {
        let viewer = viewer.clone();
        let ui_weak = ui.as_weak();
        ui.on_set_spread_mode(move |i| {
            with_ui(&ui_weak, |ui| {
                let mode = index_to_spread_mode(i);
                // Mutates the runtime view mode only; while a book is open it persists to
                // the book's per-book override via the leave-point service, not Settings.
                if viewer.state().borrow_mut().set_spread_mode(mode) {
                    viewer.refresh(&ui);
                }
            })
        });
    }
    {
        let viewer = viewer.clone();
        let ui_weak = ui.as_weak();
        ui.on_set_cover_mode(move |i| {
            with_ui(&ui_weak, |ui| {
                let mode = index_to_cover_mode(i);
                // Mutates the runtime view mode only; while a book is open it persists to
                // the book's per-book override via the leave-point service, not Settings.
                if viewer.state().borrow_mut().set_cover_mode(mode) {
                    viewer.refresh(&ui);
                }
            })
        });
    }
    {
        let viewer = viewer.clone();
        let ui_weak = ui.as_weak();
        ui.on_set_fit_mode(move |i| {
            with_ui(&ui_weak, |ui| {
                let mode = index_to_fit_mode(i);
                // Equality guard (viewport setter isn't idempotent-by-return); the viewport
                // owns fit_mode, persisted to the book's per-book override, not Settings.
                if viewer.viewport().borrow().fit_mode() != mode {
                    viewer.viewport().borrow_mut().set_fit(mode);
                    viewer.refresh(&ui);
                }
            })
        });
    }
    {
        let persistence = persistence.clone();
        let viewer = viewer.clone();
        // Cache size applies to newly opened books; no refresh of the current view.
        ui.on_set_cache_size(move |v| {
            let cfg = persistence
                .settings
                .borrow_mut()
                .set_cache_capacity(usize::try_from(v).unwrap_or(0));
            viewer.state().borrow_mut().set_cache_config(cfg);
        });
    }
    {
        let ui_weak = ui.as_weak();
        let persistence = persistence.clone();
        let viewer = viewer.clone();
        // Prefetch radius applies to newly opened books and may raise the cache size.
        ui.on_set_preload_pages(move |v| {
            let cfg = persistence
                .settings
                .borrow_mut()
                .set_prefetch_radius(usize::try_from(v).unwrap_or(0));
            viewer.state().borrow_mut().set_cache_config(cfg);
            with_ui(&ui_weak, |ui| ui.set_cache_size(cfg.capacity() as i32));
        });
    }
    {
        let persistence = persistence.clone();
        ui.on_set_track_recent(move |b| {
            persistence
                .settings
                .borrow_mut()
                .set_track_recent_sources(b);
        });
    }
    {
        let persistence = persistence.clone();
        ui.on_set_allow_rar_archives(move |b| {
            persistence.settings.borrow_mut().set_allow_rar_archives(b);
        });
    }
    {
        let viewer = viewer.clone();
        let ui_weak = ui.as_weak();
        let persistence = persistence.clone();
        let carousel = carousel.clone();
        ui.on_set_language(move |i| {
            with_ui(&ui_weak, |ui| {
                let lang = index_to_language(i);
                // Ignore the dropdown's callback for the current language.
                if !persistence.settings.borrow_mut().set_language(lang) {
                    return;
                }
                // Reload the Fluent catalog. Loud-panic policy: embedded catalogs +
                // exhaustive langid_for make load failure unreachable; a panic surfaces bugs.
                viewer.localizer().switch(lang);
                // Push the loaded catalog into the Strings global so every Fluent label
                // flips to the new language before the next paint.
                viewer.localizer().push_strings_to_ui(&ui);
                #[cfg(target_arch = "wasm32")]
                ui.invoke_storage_inventory_changed();
                ui.set_key_bindings_text(
                    crate::i18n::dynamic::shortcuts_help(viewer.localizer().loader()).into(),
                );
                viewer.refresh(&ui);
                // Recompose the selection-toolbar strings in the new language.
                push_selection_toolbar_state(&ui, &carousel);
                // Recompose the library-count label too: the language switch skips
                // `refresh_library_carousel`, so re-push it from the current book count.
                ui.set_library_count_text(
                    crate::i18n::dynamic::library_count_text(
                        viewer.localizer().loader(),
                        carousel.library.borrow().books().len(),
                    )
                    .into(),
                );
            })
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        backend::fake::FakeBackend, page_loader::PageController, test_support::headless_window,
        viewer_state::ViewerState, viewport::ViewportState,
    };
    use gashuu_core::{CoreError, Language, Settings};

    #[test]
    fn reset_save_error_survives_the_refresh() {
        let ui = headless_window();
        let viewer = ViewerPresenter::new(
            Rc::new(RefCell::new(ViewerState::new())),
            Rc::new(RefCell::new(ViewportState::from_settings(
                &Settings::default(),
            ))),
            Rc::new(PageController::new(FakeBackend::new())),
            Rc::new(i18n::Localizer::new(Language::En)),
        );
        present_reset(
            &ui,
            &viewer,
            ResetOutcome {
                save_error: Some(CoreError::NoDataDir),
            },
        );
        assert_eq!(
            ui.get_status_text().as_str(),
            i18n::dynamic::failed_save_library(viewer.localizer().loader(), &CoreError::NoDataDir)
        );
    }
}
