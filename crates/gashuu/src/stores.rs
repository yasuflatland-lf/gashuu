use crate::LeavePointService;
use gashuu_core::{CoreError, Library, LibraryStore, Settings, SettingsStore};
use std::{cell::RefCell, rc::Rc};

/// Shared handle to the settings store. `None` when the OS config directory
/// or browser storage is unavailable. The app still runs, and [`save_settings`]
/// reports `CoreError::NoConfigDir`.
pub(crate) type SettingsStoreHandle = Rc<Option<SettingsStore>>;

/// Shared handle to the library store; `None` mirrors [`SettingsStoreHandle`]
/// with `CoreError::NoDataDir`.
pub(crate) type LibraryStoreHandle = Rc<Option<LibraryStore>>;

/// Settings, both stores, and the leave-point service shared by UI wiring.
#[derive(Clone)]
pub(crate) struct PersistenceContext {
    pub(crate) settings: Rc<RefCell<Settings>>,
    pub(crate) settings_store: SettingsStoreHandle,
    pub(crate) library_store: LibraryStoreHandle,
    pub(crate) leave_point: Rc<LeavePointService>,
}

impl PersistenceContext {
    /// Save the shared settings through [`save_settings`].
    pub(crate) fn save_settings(&self) -> Result<(), CoreError> {
        save_settings(&self.settings_store, &self.settings.borrow())
    }

    /// Save `library` through [`save_library`].
    pub(crate) fn save_library(&self, library: &Library) -> Result<(), CoreError> {
        save_library(&self.library_store, library)
    }
}

/// Save `settings` through the resolved store, or report `CoreError::NoConfigDir`.
pub(crate) fn save_settings(
    store: &SettingsStoreHandle,
    settings: &Settings,
) -> Result<(), CoreError> {
    match store.as_ref() {
        Some(store) => store.save(settings),
        None => Err(CoreError::NoConfigDir),
    }
}

/// Library twin of [`save_settings`]; the unresolved case is `CoreError::NoDataDir`.
pub(crate) fn save_library(store: &LibraryStoreHandle, library: &Library) -> Result<(), CoreError> {
    match store.as_ref() {
        Some(store) => store.save(library),
        None => Err(CoreError::NoDataDir),
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::book_path;
    use crate::{dialog_session::DialogSession, runtime_view::RuntimeView};
    use crate::{viewer_state::ViewerState, viewport::ViewportState};

    #[test]
    fn persistence_context_reports_directory_errors_for_unresolved_stores() {
        let settings = Rc::new(RefCell::new(Settings::default()));
        let library_store = Rc::new(None);
        let state = Rc::new(RefCell::new(ViewerState::new()));
        let viewport = Rc::new(RefCell::new(ViewportState::from_settings(
            &settings.borrow(),
        )));
        let leave_point = Rc::new(LeavePointService::new(
            state.clone(),
            RuntimeView::new(state, viewport),
            Rc::new(RefCell::new(DialogSession::new())),
            settings.clone(),
            Rc::new(RefCell::new(Library::new())),
            library_store.clone(),
        ));
        let persistence = PersistenceContext {
            settings,
            settings_store: Rc::new(None),
            library_store,
            leave_point,
        };

        assert!(matches!(
            persistence.save_settings(),
            Err(CoreError::NoConfigDir)
        ));
        assert!(matches!(
            persistence.save_library(&Library::new()),
            Err(CoreError::NoDataDir)
        ));
    }

    #[test]
    fn unresolved_store_handles_return_the_original_directory_errors() {
        let library_store: LibraryStoreHandle = Rc::new(None);
        let settings_store: SettingsStoreHandle = Rc::new(None);

        let library_result = save_library(&library_store, &Library::new());
        let settings_result = save_settings(&settings_store, &Settings::default());

        assert!(matches!(library_result, Err(CoreError::NoDataDir)));
        assert!(matches!(settings_result, Err(CoreError::NoConfigDir)));
    }

    /// The RESOLVED arm of the same two dispatch helpers: the test above pins only
    /// the `None` arm, so replacing either `Some(store) => store.save(…)` with
    /// `Ok(())` survives it. This one reads the value back off the handle's own
    /// path, so that mutation fails here (a missing file loads as the default,
    /// which carries neither the added book nor the flipped flag).
    #[test]
    fn resolved_store_handles_save_through_to_the_stores_own_path() {
        let dir = tempfile::tempdir().expect("tempdir");
        let library_path = dir.path().join("library.json");
        let settings_path = dir.path().join("settings.json");
        let library_store: LibraryStoreHandle =
            Rc::new(Some(LibraryStore::new(library_path.clone())));
        let settings_store: SettingsStoreHandle =
            Rc::new(Some(SettingsStore::new(settings_path.clone())));

        let book = dir.path().join("book");
        std::fs::create_dir(&book).expect("create book");
        // Add the canonical identity, the form the load path normalizes to (on macOS
        // a tempdir's `/var` resolves to `/private/var`), so the round trip compares
        // like with like.
        let (stored, title) = book_path::identify(&book, true).unwrap();
        let mut library_value = Library::new();
        assert!(library_value.add(stored.clone(), title).is_some());
        // `track_recent_sources` is off by default and untouched by `normalize`,
        // so it survives the round trip iff the save actually happened.
        let settings_value = Settings {
            track_recent_sources: true,
            ..Settings::default()
        };

        save_library(&library_store, &library_value).expect("save via a resolved library handle");
        save_settings(&settings_store, &settings_value)
            .expect("save via a resolved settings handle");

        assert!(
            library_path.exists(),
            "the library must land on the store's path"
        );
        assert!(
            settings_path.exists(),
            "the settings must land on the store's path"
        );
        let reloaded_library = LibraryStore::new(library_path)
            .load()
            .expect("reload the saved library");
        let reloaded_settings = SettingsStore::new(settings_path)
            .load()
            .expect("reload the saved settings");
        assert_eq!(
            reloaded_library
                .books()
                .iter()
                .map(|b| b.id().clone())
                .collect::<Vec<_>>(),
            vec![stored],
            "the resolved handle must persist the library it was handed"
        );
        assert!(
            reloaded_settings.track_recent_sources,
            "the resolved handle must persist the settings it was handed"
        );
    }
}
