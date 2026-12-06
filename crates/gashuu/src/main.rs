// Windows release builds use the "windows" subsystem to suppress the extra console
// window; debug keeps the console for `tracing`. No-op on non-Windows targets.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

slint::include_modules!();

mod add_books;
mod add_controller;
mod backend;
mod book_availability;
mod book_path;
mod bootstrap;
mod carousel;
mod carousel_refresh;
mod clear_history;
mod clock;
mod cover_loader;
mod dialog_session;
mod empty_book;
mod enum_adapters;
mod handlers;
mod i18n;
mod image_slot;
mod keymap;
mod library_model;
mod lifecycle;
mod navigation;
mod open_book;
mod open_controller;
mod page_count_prefetch;
mod page_index;
mod page_jump;
mod page_loader;
mod picker;
mod platform;
#[cfg(test)]
mod recording_thumb_store;
mod remove_books;
mod reset_overrides;
mod runtime_view;
mod screen_nav;
mod selection_projection;
mod slint_image;
mod stores;
#[cfg(test)]
mod test_support;
mod thumbnail_strip;
mod ui_marshal;
#[cfg(not(target_arch = "wasm32"))]
mod update;
mod view_sync;
mod viewer_presenter;
mod viewer_state;
mod viewport;
#[cfg(not(target_arch = "wasm32"))]
mod window_state;

use bootstrap::Bootstrap;
pub(crate) use carousel_refresh::{
    apply_add_report, finalize_empty_book_rejected, finalize_remove, push_selection_toolbar_state,
    refresh_library_carousel, visible_index_to_id, CarouselFocus, CarouselRefresh,
};
use dialog_session::DialogSession;
#[cfg(target_arch = "wasm32")]
use gashuu_core::BlobStore;
#[cfg(target_arch = "wasm32")]
use gashuu_core::CoreError;
use gashuu_core::{LibraryStore, SettingsStore};
use library_model::{LibrarySearchState, LibrarySelectionState};
use navigation::{screen_to_index, NavState};
use page_loader::PageController;
#[cfg(target_arch = "wasm32")]
use platform::web::blob_store::{KvBlobStore, LocalStorageKv};
use runtime_view::RuntimeView;
use screen_nav::ScreenNav;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use stores::PersistenceContext;
use thumbnail_strip::ThumbnailController;
pub(crate) use view_sync::{current_book_name, LeavePointService, ViewModeRoute};
use viewer_presenter::ViewerPresenter;
use viewer_state::ViewerState;
use viewport::ViewportState;

#[cfg(not(target_arch = "wasm32"))]
fn main() -> color_eyre::Result<()> {
    color_eyre::install()?;
    // ICU4X bundles no Japanese line-break dictionary, so Slint's text layout spams a
    // `log::warn!` per CJK run; silence the `icu_provider` target, keeping RUST_LOG.
    let env_filter = tracing_subscriber::EnvFilter::from_default_env().add_directive(
        "icu_provider=off"
            .parse()
            .expect("static directive is valid"),
    );
    tracing_subscriber::fmt().with_env_filter(env_filter).init();

    let boot = bootstrap::load_persisted(
        SettingsStore::default_location(),
        LibraryStore::default_location(),
    );
    run_app(boot)?;
    Ok(())
}

#[cfg(target_arch = "wasm32")]
fn main() {
    console_error_panic_hook::set_once();
    tracing_wasm::set_as_global_default_with_config(
        tracing_wasm::WASMLayerConfigBuilder::new()
            .set_max_level(tracing::Level::INFO)
            .build(),
    );
    let (settings_store, library_store) = match LocalStorageKv::detect() {
        Some(kv) => {
            let blobs: Arc<dyn BlobStore> = Arc::new(KvBlobStore::new(kv));
            (
                Ok(SettingsStore::with_blob_store(Arc::clone(&blobs))),
                Ok(LibraryStore::with_blob_store(blobs)),
            )
        }
        None => (Err(CoreError::NoConfigDir), Err(CoreError::NoDataDir)),
    };
    let mut boot = bootstrap::load_persisted(settings_store, library_store);
    if let Some(library) = boot.library.as_mut() {
        if bootstrap::remove_demo_entries(library) {
            if let Err(error) = stores::save_library(&boot.library_store, library) {
                tracing::warn!(%error, "could not save library after removing session-only books");
            }
        }
    }
    if let Err(e) = run_app(boot) {
        tracing::error!(error = %e, "gashuu web shell failed to start");
    }
}

/// OPFS cover-cache prune target on the web, smaller than desktop's
/// `CoverCachePolicy::DEFAULT.max_bytes` because browser storage quota is shared.
#[cfg(target_arch = "wasm32")]
const WEB_COVER_CACHE_MAX_BYTES: u64 = 64 * 1024 * 1024;

/// Build the window, wire every cross-platform handler, and run the event loop.
/// Desktop-only wiring sits in `#[cfg(not(target_arch = "wasm32"))]` blocks inside.
/// On wasm32 `ui.run()` never returns (winit unwinds out of the start function).
fn run_app(boot: Bootstrap) -> Result<(), slint::PlatformError> {
    let Bootstrap {
        settings,
        library,
        settings_store,
        library_store,
        load_errs,
    } = boot;
    let ui = ViewerWindow::new()?;
    #[cfg(target_arch = "wasm32")]
    platform::web::font::load_japanese_fallback(ui.as_weak());
    #[cfg(target_arch = "wasm32")]
    platform::web::viewport::follow_browser_viewport(&ui);
    #[cfg(target_arch = "wasm32")]
    platform::web::pointer::apply_pointer_mode(&ui);
    // Boot the Fluent localizer with the persisted language; `apply()` pushes
    // every static string into the Strings global before the first paint.
    let localizer = Rc::new(i18n::Localizer::new(settings.language()));
    localizer.push_strings_to_ui(&ui);
    // macOS picks files and folders in one panel. The web picker supports files only.
    let picker = picker::platform_picker();
    let importer = backend::platform_importer();
    ui.set_combined_add_picker(cfg!(target_os = "macos") || !picker.supports_folders());
    ui.set_add_picker_includes_folders(cfg!(target_os = "macos"));
    let state = Rc::new(RefCell::new(ViewerState::from_settings(&settings)));
    let viewport = Rc::new(RefCell::new(ViewportState::from_settings(&settings)));
    let settings = Rc::new(RefCell::new(settings));
    let dialog_session = Rc::new(RefCell::new(DialogSession::new()));

    // The persisted shelf, shared so the carousel model build, the focused-index
    // clamp, and later PR-L's add / PR-R's position write-back can all reach it.
    #[cfg(target_arch = "wasm32")]
    let library_loaded = library.is_some();
    let library = Rc::new(RefCell::new(library.unwrap_or_default()));

    #[cfg(not(target_arch = "wasm32"))]
    let thumb_store: Arc<dyn gashuu_core::ThumbStore> = match gashuu_core::FsThumbStore::new() {
        Ok(store) => Arc::new(store),
        Err(error) => {
            tracing::warn!(%error, "no thumbnail cache directory; thumbnails will not be persisted");
            Arc::new(gashuu_core::NullThumbStore)
        }
    };
    #[cfg(target_arch = "wasm32")]
    let thumb_store: Arc<dyn gashuu_core::ThumbStore> = Arc::new(gashuu_core::NullThumbStore);
    let backend = backend::platform_backend(Arc::clone(&thumb_store));

    let thumbs = Rc::new(ThumbnailController::new(&ui, Rc::clone(&backend)));

    // Cover controller for the carousel (epoch + cancel guard). `start` runs after the
    // model is (re)built so a refresh supersedes covers still streaming from the prior view.
    let covers = Rc::new(cover_loader::CoverController::new(
        Rc::clone(&backend),
        Rc::clone(&settings),
    ));

    // Page controller for the viewer body. Owns async page-decode epoch and
    // dispatch dedup for cache-miss spreads.
    let pages = Rc::new(PageController::new(backend.clone()));

    let viewer = ViewerPresenter::new(
        Rc::clone(&state),
        Rc::clone(&viewport),
        pages,
        Rc::clone(&localizer),
    );

    // Bulk-add controller (issue 206): probes each source off the UI thread so a bulk
    // add never freezes the event loop. `start` dispatches; `add-finalize` applies.
    let adder = Rc::new(add_controller::AddController::new(Rc::clone(&backend)));

    // Single-open controller: opens and inspects one source off the UI thread;
    // `open-finalize` applies only the current epoch on the event loop.
    let open_ctrl = Rc::new(open_controller::OpenController::new(backend.clone()));

    // Shared library-search filter state, so every path (search, add/open backfill,
    // open-time rebuild) projects the SAME visible-index set. Starts on the empty query.
    let search = Rc::new(RefCell::new(LibrarySearchState::default()));
    ui.set_library_search_query("".into());
    // Seed the visible set under the empty query so search state is consistent before
    // the first `refresh_library_carousel`, which only READS `visible_indices()`.
    search
        .borrow_mut()
        .set_query(String::new(), &library.borrow());

    // Shared bulk-selection state, keyed by path so it is orthogonal to the search
    // projection — a query change never drops a selection.
    let selection = Rc::new(RefCell::new(LibrarySelectionState::default()));

    let runtime = RuntimeView::new(Rc::clone(&state), Rc::clone(&viewport));
    let leave_point = Rc::new(LeavePointService::new(
        Rc::clone(&state),
        runtime.clone(),
        Rc::clone(&dialog_session),
        Rc::clone(&settings),
        Rc::clone(&library),
        Rc::clone(&library_store),
    ));

    // The "open a book" use-case, shared via `Rc` so the open flow lives in one place
    // (`open_book::OpenBookUseCase`); the use case is headless and `finalize_open` applies
    // the UI effects.
    let open_book = Rc::new(open_book::OpenBookUseCase::new(
        Rc::clone(&state),
        Rc::clone(&settings),
        runtime,
        Rc::clone(&dialog_session),
        Rc::clone(&library),
        Rc::clone(&leave_point),
        Box::new({
            let store = Rc::clone(&library_store);
            move |library| stores::save_library(&store, library)
        }),
        Box::new({
            let store = Rc::clone(&settings_store);
            move |settings| stores::save_settings(&store, settings)
        }),
        backend.clone(),
        importer.clone(),
        Arc::clone(&thumb_store),
    ));

    let persistence = PersistenceContext {
        settings,
        settings_store,
        library_store: Rc::clone(&library_store),
        leave_point,
    };
    let services = backend::BookServices {
        backend,
        importer,
        thumb_store,
    };
    let open = handlers::OpenFlow {
        open_book,
        open_ctrl,
        thumbs,
        dialog_session: Rc::clone(&dialog_session),
    };

    // Seed the carousel from the persisted library so boot shows saved books. This is
    // the single build+bind+focus-reset+cover-start path; cover streaming starts once here.
    let carousel = CarouselRefresh {
        library,
        library_store,
        covers,
        search,
        selection,
        localizer: Rc::clone(&localizer),
    };
    #[cfg(target_arch = "wasm32")]
    handlers::storage::wire_storage_status(&ui, &carousel, &persistence);
    #[cfg(target_arch = "wasm32")]
    handlers::storage::wire_startup_sweep(
        &ui,
        &carousel,
        services.importer.as_deref(),
        library_loaded,
    );
    refresh_library_carousel(&ui, &carousel, CarouselFocus::LastOpened);

    #[cfg(not(target_arch = "wasm32"))]
    {
        // One startup sweep keeps the cover cache under its size cap + reclaims orphans
        // (issue 143). Dispatched AFTER the initial stream so visible covers get workers first.
        backend::desktop::spawn_thumb_prune(
            Arc::clone(&services.thumb_store),
            cover_loader::CoverCachePolicy::DEFAULT.max_bytes,
        );
    }

    #[cfg(target_arch = "wasm32")]
    backend::web::prune_covers(WEB_COVER_CACHE_MAX_BYTES);

    // Top-level screen state machine (boots to Library). `Rc<RefCell<…>>` so carousel
    // callbacks and the Viewer's GoToLibrary arm share screen transitions.
    let nav = Rc::new(RefCell::new(NavState::new()));
    // Push the initial screen so the window shows the Library on boot.
    ui.set_screen(screen_to_index(nav.borrow().screen()));
    let screens = ScreenNav::new(nav, carousel.clone());

    // The centered title-bar name starts blank — nothing is open yet — and is
    // set to the folder/archive name on a successful open (see the open handlers).
    ui.set_current_book_name("".into());

    // Initial paint so rtl/single/status are all initialized before the first
    // folder is opened (refresh shows "No folder opened" and clears the images).
    viewer.refresh(&ui);

    // Surface load failures AFTER the initial refresh (which overwrites status-text).
    // Missing files return Ok(default), so this fires only on genuine failures.
    if !load_errs.is_empty() {
        ui.set_status_text(
            crate::i18n::dynamic::load_failed(localizer.loader(), &load_errs.join(" and ")).into(),
        );
    }

    // Wire all event handlers onto the window.
    handlers::wire_add_handlers(&ui, &picker, &adder, &carousel, &persistence, &services);
    handlers::wire_open_book_handlers(&ui, &viewer, &carousel, &screens, &persistence, &open);
    handlers::wire_carousel_handlers(&ui, &viewer, &carousel, &screens);
    handlers::wire_selection_handlers(
        &ui,
        &viewer,
        &carousel,
        &persistence,
        &services,
        &dialog_session,
        &open.thumbs,
    );
    handlers::wire_viewer_input_handlers(&ui, &viewer);
    handlers::wire_settings_handlers(
        &ui,
        &viewer,
        &carousel,
        &persistence,
        &services,
        &dialog_session,
        &adder,
    );
    handlers::wire_view_mode_handlers(&ui, &viewer, &carousel, &persistence);
    handlers::wire_viewport_handlers(&ui, &viewer);
    handlers::wire_nav_handlers(&ui, &viewer, &screens, &persistence);
    #[cfg(not(target_arch = "wasm32"))]
    {
        // File/folder drag-and-drop onto the Library screen, feeding the same bulk-add
        // pipeline as the Add buttons (handlers/drag_drop.rs).
        handlers::wire_drag_drop_handlers(&ui, &persistence.settings, &adder);
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        // GitHub Releases update checker: wire the dialog/settings callbacks, then kick off
        // a throttled, non-forced background check. Reuses the shared settings cell.
        handlers::wire_update_handlers(&ui, &persistence.settings, &persistence.settings_store);
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        lifecycle::wire_relaunch_persistence(
            &ui,
            &viewer,
            &carousel,
            &dialog_session,
            &persistence,
        );
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        handlers::start_update_check(
            &ui,
            &persistence.settings,
            &persistence.settings_store,
            handlers::CheckRequest::Automatic,
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        // Restore the last window size + position before the first paint. No-op on a
        // fresh install; off-screen positions are dropped in favor of centering.
        window_state::restore_geometry(&ui, &persistence.settings.borrow());
    }

    #[cfg(target_arch = "wasm32")]
    lifecycle::wire_suspend_persistence(&carousel, &persistence);

    ui.run()?;
    #[cfg(not(target_arch = "wasm32"))]
    {
        lifecycle::run_exit_persistence(&ui, &viewer, &carousel, &dialog_session, &persistence);
    }
    Ok(())
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use gashuu_core::{LibraryStore, SettingsStore};

    #[test]
    fn repair_settings_file_rewrites_a_file_with_key_bindings() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let legacy =
            r#"{"version":1,"key_bindings":{"next":["down"],"prev":["up"]},"cache_size":99}"#;
        std::fs::write(&path, legacy).unwrap();
        let boot = super::bootstrap::load_persisted(
            Ok(SettingsStore::new(path.clone())),
            Ok(LibraryStore::new(dir.path().join("library.json"))),
        );
        assert!(boot.load_errs.is_empty());
        assert_eq!(boot.settings.cache_config().capacity(), 99);
        let repaired = std::fs::read_to_string(path).unwrap();
        assert!(!repaired.contains("key_bindings"));
        assert_eq!(repaired, boot.settings.to_json().unwrap());
    }
}
