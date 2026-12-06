//! Fluent localizer — the sole i18n system for the crate.
//!
//! Owns the [`FluentLanguageLoader`] lifecycle behind [`Localizer`]: `new`
//! loads a locale, `switch` swaps it atomically, `push_strings_to_ui` pushes
//! every static UI string into the Slint [`Strings`] global, and `loader`
//! exposes the raw loader for dynamic strings resolved in [`dynamic`].
//!
//! [`FluentLanguageLoader`] uses interior mutability for its language state,
//! so `&self` receivers on [`Localizer`] are sufficient; wrapping the whole
//! struct in an `Rc<Localizer>` (rather than `Rc<RefCell<Localizer>>`) is safe
//! and lets Slint callbacks clone the `Rc` without a runtime borrow-check.

pub(crate) mod dynamic;
mod loader;

use gashuu_core::Language;
use i18n_embed::fluent::{fluent_language_loader, FluentLanguageLoader};
use i18n_embed::LanguageLoader as _;
use i18n_embed_fl::fl;
use loader::{langid_for, Localizations};
// `ComponentHandle` must be in scope to call `.global::<T>()` here; the `as _` form
// avoids an unused-import warning since the trait name itself is never referenced.
use crate::{Strings, ViewerWindow};
use slint::ComponentHandle as _;

/// Fluent localizer, wrapping a [`FluentLanguageLoader`].
///
/// All mutating methods take `&self` because `FluentLanguageLoader` uses
/// interior mutability; an `Rc<Localizer>` is sufficient for sharing across
/// Slint callbacks.
pub(crate) struct Localizer {
    loader: FluentLanguageLoader,
}

impl Localizer {
    /// Construct a [`Localizer`] for the given [`Language`].
    ///
    /// [`FluentLanguageLoader::load_languages`] auto-appends the fallback
    /// language ("en") to the requested list when absent, then atomically
    /// replaces all loader state via `ArcSwap`.  No separate
    /// `load_fallback_language` call is needed — its result would be
    /// discarded by the subsequent `load_languages` swap.  This auto-append
    /// behavior (relied on by ADR-0008's design) is pinned by
    /// `switch_swaps_languages_and_keeps_fallback`; an i18n-embed upgrade
    /// that drops it will fail that test loudly.  The fallback is
    /// structurally guaranteed but cannot be observed as a runtime resolution
    /// event while all catalogs are kept in ID lockstep by
    /// `all_ftl_ids_present_in_every_locale`.
    ///
    /// # Panics
    ///
    /// Panics if the embedded catalog assets cannot be loaded.  The catalogs
    /// are compile-time-embedded via `RustEmbed` and `langid_for` is
    /// exhaustive, so a failure here is a programmer error, not a runtime
    /// condition.
    pub(crate) fn new(lang: Language) -> Self {
        let loader = fluent_language_loader!();

        // load_languages auto-appends the fallback ("en") when absent and replaces all loader
        // state atomically; a separate load_fallback_language call would be redundant.
        let requested = langid_for(lang);
        loader
            .load_languages(&Localizations, &[requested])
            .unwrap_or_else(|e| {
                panic!("failed to load Fluent catalog for '{lang:?}': {e}");
            });

        // Disable bidi isolation marks (FSI/PDI): the app isn't bidirectional and they'd insert
        // invisible codepoints breaking byte-identical tests. Must come AFTER load_languages.
        loader.set_use_isolating(false);

        Self { loader }
    }

    /// Switch the active language to `lang`.
    ///
    /// `load_languages` performs a full atomic swap of all loader state —
    /// there is no layering.  The fallback ("en") is re-included via
    /// auto-append, and bundle-level config (isolation marks) must be and is
    /// re-applied after each call.  The same "programmer error" policy as
    /// [`new`] applies: a failure to load a compile-time-embedded asset is a
    /// `panic`.
    ///
    /// [`new`]: Localizer::new
    pub(crate) fn switch(&self, lang: Language) {
        let requested = langid_for(lang);
        self.loader
            .load_languages(&Localizations, &[requested])
            .unwrap_or_else(|e| {
                panic!("failed to switch Fluent catalog to '{lang:?}': {e}");
            });
        // Re-apply after load_languages replaces all bundles; per set_use_isolating's doc,
        // the setting takes effect only after load_languages.
        self.loader.set_use_isolating(false);
    }

    /// Return a shared reference to the underlying [`FluentLanguageLoader`].
    ///
    /// Callers in [`dynamic`] borrow this to call `fl!()` directly, keeping
    /// the loader private to this module while still allowing the dynamic
    /// message functions to resolve strings without going through
    /// [`push_strings_to_ui`].
    ///
    /// [`dynamic`]: super::dynamic
    /// [`push_strings_to_ui`]: Localizer::push_strings_to_ui
    pub(crate) fn loader(&self) -> &FluentLanguageLoader {
        &self.loader
    }

    /// Push every Fluent-served static string into the [`Strings`] global on
    /// `ui`.
    ///
    /// This is the single chokepoint between the Fluent catalog and the Slint
    /// presentation layer: all [`fl!`] calls in the crate live here so they
    /// remain easy to grep and audit.  Call it at boot (after [`new`]) and after
    /// every [`switch`] to keep the global in sync with the active locale.
    ///
    /// Slint batches property changes and repaints them together before the next
    /// frame, so a sequential push of every localized Strings setter cannot produce
    /// a half-translated frame — the entire swap is visually atomic.
    ///
    /// All `fl!()` calls resolve IDs against the `i18n.toml`-declared crate
    /// catalog.
    ///
    /// [`new`]: Localizer::new
    /// [`switch`]: Localizer::switch
    pub(crate) fn push_strings_to_ui(&self, ui: &ViewerWindow) {
        let strings = ui.global::<Strings>();

        // ---- Plain pushes (id == property name, no arguments) ----------
        strings.set_settings_book_title(fl!(self.loader, "settings-book-title").into());
        strings.set_settings_title(fl!(self.loader, "settings-title").into());
        strings.set_settings_section_reading(fl!(self.loader, "settings-section-reading").into());
        strings.set_settings_section_display(fl!(self.loader, "settings-section-display").into());
        strings.set_settings_section_performance(
            fl!(self.loader, "settings-section-performance").into(),
        );
        strings.set_settings_section_general(fl!(self.loader, "settings-section-general").into());
        strings.set_settings_section_data(fl!(self.loader, "settings-section-data").into());
        strings.set_settings_direction_label(fl!(self.loader, "settings-direction-label").into());
        strings.set_settings_direction_ltr(fl!(self.loader, "settings-direction-ltr").into());
        strings.set_settings_direction_rtl(fl!(self.loader, "settings-direction-rtl").into());
        strings.set_settings_direction_a11y(fl!(self.loader, "settings-direction-a11y").into());
        strings.set_settings_spread_label(fl!(self.loader, "settings-spread-label").into());
        strings.set_settings_spread_single(fl!(self.loader, "settings-spread-single").into());
        strings.set_settings_spread_double(fl!(self.loader, "settings-spread-double").into());
        strings.set_settings_spread_auto(fl!(self.loader, "settings-spread-auto").into());
        strings.set_settings_spread_a11y(fl!(self.loader, "settings-spread-a11y").into());
        strings.set_settings_cover_label(fl!(self.loader, "settings-cover-label").into());
        strings.set_settings_cover_standalone(fl!(self.loader, "settings-cover-standalone").into());
        strings.set_settings_cover_paired(fl!(self.loader, "settings-cover-paired").into());
        strings.set_settings_cover_a11y(fl!(self.loader, "settings-cover-a11y").into());
        strings.set_settings_fit_label(fl!(self.loader, "settings-fit-label").into());
        strings.set_settings_fit_whole(fl!(self.loader, "settings-fit-whole").into());
        strings.set_settings_fit_width(fl!(self.loader, "settings-fit-width").into());
        strings.set_settings_fit_actual(fl!(self.loader, "settings-fit-actual").into());
        strings.set_settings_fit_a11y(fl!(self.loader, "settings-fit-a11y").into());
        strings.set_settings_cache_label(fl!(self.loader, "settings-cache-label").into());
        strings.set_settings_cache_a11y(fl!(self.loader, "settings-cache-a11y").into());
        strings.set_settings_preload_label(fl!(self.loader, "settings-preload-label").into());
        strings.set_settings_preload_a11y(fl!(self.loader, "settings-preload-a11y").into());
        strings.set_settings_track_recent_label(
            fl!(self.loader, "settings-track-recent-label").into(),
        );
        strings
            .set_settings_track_recent_a11y(fl!(self.loader, "settings-track-recent-a11y").into());
        strings.set_settings_allow_rar_label(fl!(self.loader, "settings-allow-rar-label").into());
        strings.set_settings_allow_rar_a11y(fl!(self.loader, "settings-allow-rar-a11y").into());
        strings.set_settings_performance_note(fl!(self.loader, "settings-performance-note").into());
        strings.set_settings_language_label(fl!(self.loader, "settings-language-label").into());
        strings.set_settings_language_a11y(fl!(self.loader, "settings-language-a11y").into());
        // General section — data-clearing actions.
        strings.set_settings_clear_history_label(
            fl!(self.loader, "settings-clear-history-label").into(),
        );
        strings
            .set_settings_clear_cache_label(fl!(self.loader, "settings-clear-cache-label").into());
        strings.set_settings_shortcuts_label(fl!(self.loader, "settings-shortcuts-label").into());
        strings.set_settings_reset_to_global(fl!(self.loader, "settings-reset-to-global").into());
        strings.set_shortcuts_title(fl!(self.loader, "shortcuts-title").into());
        strings.set_carousel_empty_title(fl!(self.loader, "carousel-empty-title").into());
        strings.set_carousel_empty_subtitle(fl!(self.loader, "carousel-empty-subtitle").into());
        strings.set_carousel_empty_cta(fl!(self.loader, "carousel-empty-cta").into());
        strings.set_carousel_empty_cta_files(fl!(self.loader, "carousel-empty-cta-files").into());
        strings.set_carousel_no_results_title(fl!(self.loader, "carousel-no-results-title").into());
        strings.set_carousel_no_results_hint(fl!(self.loader, "carousel-no-results-hint").into());
        strings.set_drag_drop_hint(fl!(self.loader, "drag-drop-hint").into());
        strings.set_cover_failed_label(fl!(self.loader, "cover-failed-label").into());
        strings.set_navbar_search_placeholder(fl!(self.loader, "navbar-search-placeholder").into());
        strings.set_navbar_search_a11y(fl!(self.loader, "navbar-search-a11y").into());
        strings.set_navbar_add_files_a11y(fl!(self.loader, "navbar-add-files-a11y").into());
        strings.set_navbar_add_folder_a11y(fl!(self.loader, "navbar-add-folder-a11y").into());
        strings.set_navbar_add_books_a11y(fl!(self.loader, "navbar-add-books-a11y").into());
        strings.set_continue_reading(fl!(self.loader, "continue-reading").into());
        strings
            .set_viewer_pill_goto_page_a11y(fl!(self.loader, "viewer-pill-goto-page-a11y").into());
        strings.set_viewer_pill_thumbnails_a11y(
            fl!(self.loader, "viewer-pill-thumbnails-a11y").into(),
        );
        strings.set_common_close(fl!(self.loader, "common-close").into());
        strings.set_confirm_delete_cancel(fl!(self.loader, "confirm-delete-cancel").into());

        // ---- Plain pushes (SettingsDialog: About / auto-update epic) ------
        strings.set_settings_section_about(fl!(self.loader, "settings-section-about").into());
        strings
            .set_settings_auto_update_label(fl!(self.loader, "settings-auto-update-label").into());
        strings.set_settings_auto_update_a11y(fl!(self.loader, "settings-auto-update-a11y").into());
        strings.set_settings_check_updates_label(
            fl!(self.loader, "settings-check-updates-label").into(),
        );

        // ---- Plain pushes (UpdateAvailableDialog) --------------------------
        strings.set_update_available_title(fl!(self.loader, "update-available-title").into());
        strings.set_update_notes_label(fl!(self.loader, "update-notes-label").into());
        strings.set_update_accept_label(fl!(self.loader, "update-accept-label").into());
        strings.set_update_later_label(fl!(self.loader, "update-later-label").into());
        strings.set_update_skip_label(fl!(self.loader, "update-skip-label").into());

        // ---- Plain pushes (update-check dynamic status, handlers/update.rs) -
        strings.set_update_status_checking(fl!(self.loader, "update-status-checking").into());
        strings.set_update_status_latest(fl!(self.loader, "update-status-latest").into());
        strings.set_update_status_failed(fl!(self.loader, "update-status-failed").into());
        strings.set_update_status_downloading(fl!(self.loader, "update-status-downloading").into());
        strings.set_update_status_download_failed(
            fl!(self.loader, "update-status-download-failed").into(),
        );
        strings.set_update_status_restarting(fl!(self.loader, "update-status-restarting").into());

        // ---- Plain pushes (SelectionToolbar) ------------------------------
        strings.set_selection_enter(fl!(self.loader, "selection-enter").into());
        strings.set_selection_exit_a11y(fl!(self.loader, "selection-exit-a11y").into());
        strings.set_selection_delete(fl!(self.loader, "selection-delete").into());

        // 4 pre-composed Stepper labels: composed via Fluent named args so verb/noun order
        // survives Japanese verb-final grammar — never Slint-side string concatenation.
        let cache_label = fl!(self.loader, "settings-cache-a11y");
        strings.set_stepper_decrease_cache(
            fl!(
                self.loader,
                "stepper-decrease",
                label = cache_label.as_str()
            )
            .into(),
        );
        strings.set_stepper_increase_cache(
            fl!(
                self.loader,
                "stepper-increase",
                label = cache_label.as_str()
            )
            .into(),
        );
        let preload_label = fl!(self.loader, "settings-preload-a11y");
        strings.set_stepper_decrease_preload(
            fl!(
                self.loader,
                "stepper-decrease",
                label = preload_label.as_str()
            )
            .into(),
        );
        strings.set_stepper_increase_preload(
            fl!(
                self.loader,
                "stepper-increase",
                label = preload_label.as_str()
            )
            .into(),
        );
    }
}

#[cfg(test)]
mod tests;
