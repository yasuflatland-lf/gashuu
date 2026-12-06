use crate::{
    clock,
    stores::{LibraryStoreHandle, SettingsStoreHandle},
};
use gashuu_core::{CoreError, Library, LibraryStore, Settings, SettingsStore};
use std::rc::Rc;

/// Persisted state loaded at startup: the values, their store handles, and the load notices to surface.
pub(crate) struct Bootstrap {
    pub(crate) settings: Settings,
    pub(crate) library: Option<Library>,
    pub(crate) settings_store: SettingsStoreHandle,
    pub(crate) library_store: LibraryStoreHandle,
    pub(crate) load_errs: Vec<String>,
}

/// Load a persisted value, falling back to its `Default` on a RECOVERABLE
/// failure. `label` names the source for both the `errs` notice
/// (`"<label> (<e>)"`, surfaced on the home screen) and the log. A missing file
/// returns `Ok(default)` from the loader, so this fallback fires only on a
/// GENUINE failure (corrupt data, I/O error, `NoDataDir`). An existing source
/// file is quarantined before returning the default. Stays UI-side (it logs via
/// `tracing`) so `gashuu-core` remains headless.
fn load_or_default<'a, T: Default, S>(
    label: &str,
    store: Result<&'a S, &CoreError>,
    load: impl FnOnce(&'a S) -> Result<T, CoreError>,
    quarantine: impl FnOnce(&'a S, u64) -> Result<Option<String>, CoreError>,
    errs: &mut Vec<String>,
) -> T {
    let store = match store {
        Ok(store) => store,
        Err(e) => {
            tracing::warn!(error = %e, "failed to load {label}; using defaults");
            errs.push(format!("{label} ({e})"));
            return T::default();
        }
    };
    match load(store) {
        Ok(value) => value,
        Err(e) => {
            tracing::warn!(error = %e, "failed to load {label}; using defaults");
            let unix_now_secs = clock::unix_now_secs();
            errs.push(quarantine_load_failure(
                label,
                quarantine(store, unix_now_secs),
                &e,
            ));
            T::default()
        }
    }
}

/// Turn a failed load and its quarantine outcome into a home-screen notice.
fn quarantine_load_failure(
    label: &str,
    outcome: Result<Option<String>, CoreError>,
    load_error: &CoreError,
) -> String {
    match outcome {
        Ok(Some(destination)) => {
            tracing::warn!(label, kept_as = %destination, "corrupt file kept aside");
            format!("{label} ({load_error}); corrupt file kept as {destination}")
        }
        Ok(None) => format!("{label} ({load_error})"),
        Err(quarantine_error) => {
            tracing::warn!(
                error = %quarantine_error,
                label,
                "failed to keep corrupt file aside"
            );
            format!("{label} ({load_error})")
        }
    }
}

/// Rewrite an existing `settings.json` when it no longer matches the canonical
/// serialization of the loaded settings — i.e. the file was corrupt (recovered to
/// defaults) or carried out-of-bounds values that `Settings::normalize` repaired
/// (e.g. an inflated window size discarded for the default). This persists the
/// repair at startup so a bad file is fixed immediately instead of relying on the
/// next clean exit. A missing file is left untouched (a fresh install writes on its
/// first real save). Best-effort: a write failure is logged and surfaced, never
/// fatal.
fn repair_settings_file_if_needed(
    store: Option<&SettingsStore>,
    settings: &Settings,
    errs: &mut Vec<String>,
) {
    let Some(store) = store else {
        return;
    };
    let on_disk = match store.stored_text() {
        Ok(Some(text)) => text,
        Ok(None) => return,
        Err(_) => String::new(),
    };
    let Ok(canonical) = settings.to_json() else {
        return;
    };
    if canonical == on_disk {
        return;
    }
    if let Err(e) = store.save(settings) {
        tracing::warn!(error = %e, "failed to rewrite repaired settings file");
        errs.push(format!("settings rewrite ({e})"));
    }
}

/// Load settings and library through the resolved stores, quarantining corrupt
/// documents and repairing settings on startup.
pub(crate) fn load_persisted(
    settings_store: Result<SettingsStore, CoreError>,
    library_store: Result<LibraryStore, CoreError>,
) -> Bootstrap {
    // Both web stores use one backend, so report its absence once.
    #[cfg(target_arch = "wasm32")]
    if matches!(
        (&settings_store, &library_store),
        (Err(CoreError::NoConfigDir), Err(CoreError::NoDataDir))
    ) {
        tracing::warn!("localStorage unavailable; using defaults");
        return Bootstrap {
            settings: Settings::default(),
            library: None,
            settings_store: Rc::new(None),
            library_store: Rc::new(None),
            load_errs: vec!["storage (localStorage unavailable)".to_owned()],
        };
    }

    // Load persisted state, collecting notices to surface AFTER the initial refresh,
    // which overwrites status-text.
    let mut load_errs: Vec<String> = Vec::new();
    let settings = load_or_default(
        "settings",
        settings_store.as_ref(),
        SettingsStore::load,
        SettingsStore::quarantine,
        &mut load_errs,
    );
    // Self-heal an invalid settings file: in-memory values are already sane, but the
    // bad bytes persist. Rewrite at startup so a crash before clean exit can't lose it.
    repair_settings_file_if_needed(settings_store.as_ref().ok(), &settings, &mut load_errs);
    let library = load_or_default(
        "library",
        library_store.as_ref(),
        |store| store.load().map(Some),
        LibraryStore::quarantine,
        &mut load_errs,
    );

    let settings_store: SettingsStoreHandle = Rc::new(settings_store.ok());
    let library_store: LibraryStoreHandle = Rc::new(library_store.ok());

    Bootstrap {
        settings,
        library,
        settings_store,
        library_store,
        load_errs,
    }
}

#[cfg(any(test, target_arch = "wasm32"))]
fn is_session_only_id(id: &gashuu_core::BookId) -> bool {
    id.as_str().starts_with("gashuu-web:")
}

#[cfg(any(test, target_arch = "wasm32"))]
pub(crate) fn remove_demo_entries(library: &mut Library) -> bool {
    let ids: Vec<_> = library
        .books()
        .iter()
        .map(|book| book.id())
        .filter(|id| is_session_only_id(id))
        .cloned()
        .collect();
    if ids.is_empty() {
        return false;
    }
    library.remove_many(&ids);
    true
}

#[cfg(test)]
#[path = "bootstrap/tests.rs"]
mod tests;
