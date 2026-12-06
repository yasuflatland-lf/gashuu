use crate::{
    dialog_session::DialogSession, runtime_view::RuntimeView, stores::PersistenceContext,
    viewer_state::ViewerState, viewport::ViewportState,
};
use gashuu_core::{CoreError, Library, ViewOverride};
use std::{cell::RefCell, rc::Rc};

pub(crate) struct ResetOutcome {
    pub(crate) save_error: Option<CoreError>,
}

pub(crate) struct ResetOverridesUseCase {
    state: Rc<RefCell<ViewerState>>,
    viewport: Rc<RefCell<ViewportState>>,
    dialog_session: Rc<RefCell<DialogSession>>,
    library: Rc<RefCell<Library>>,
    persistence: PersistenceContext,
}

impl ResetOverridesUseCase {
    pub(crate) fn new(
        state: Rc<RefCell<ViewerState>>,
        viewport: Rc<RefCell<ViewportState>>,
        dialog_session: Rc<RefCell<DialogSession>>,
        library: Rc<RefCell<Library>>,
        persistence: PersistenceContext,
    ) -> Self {
        Self {
            state,
            viewport,
            dialog_session,
            library,
            persistence,
        }
    }

    pub(crate) fn run(&self) -> ResetOutcome {
        let save_error = self.state.borrow().open_book().and_then(|id| {
            if !self
                .library
                .borrow_mut()
                .set_overrides(id, ViewOverride::none())
            {
                tracing::warn!(%id, "reset override: open book not found in library");
            }
            self.persistence.save_library(&self.library.borrow()).err()
        });
        let runtime = RuntimeView::new(Rc::clone(&self.state), Rc::clone(&self.viewport));
        self.dialog_session
            .borrow_mut()
            .reset_to_global(&runtime, &self.persistence.settings);
        ResetOutcome { save_error }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::{runtime_view::RuntimeView, LeavePointService};
    use gashuu_core::{BlobStore, FitMode, FsBlobStore, LibraryStore, Settings};
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    #[derive(Debug)]
    struct CountingStore {
        disk: FsBlobStore,
        writes: AtomicUsize,
    }

    impl BlobStore for CountingStore {
        fn read(&self, key: &str) -> Result<Option<Vec<u8>>, CoreError> {
            self.disk.read(key)
        }

        fn write_atomic(&self, key: &str, bytes: &[u8]) -> Result<(), CoreError> {
            self.disk.write_atomic(key, bytes)?;
            self.writes.fetch_add(1, Ordering::Relaxed);
            Ok(())
        }

        fn quarantine(&self, key: &str, now_secs: u64) -> Result<Option<String>, CoreError> {
            self.disk.quarantine(key, now_secs)
        }
    }

    fn fixture(dir: &std::path::Path) -> (ResetOverridesUseCase, Arc<CountingStore>) {
        let settings = Rc::new(RefCell::new(Settings::default()));
        let state = Rc::new(RefCell::new(ViewerState::new()));
        let viewport = Rc::new(RefCell::new(ViewportState::from_settings(
            &settings.borrow(),
        )));
        let session = Rc::new(RefCell::new(DialogSession::new()));
        let library = Rc::new(RefCell::new(Library::new()));
        let disk = Arc::new(CountingStore {
            disk: FsBlobStore::new(dir.to_owned()),
            writes: AtomicUsize::new(0),
        });
        let library_store = Rc::new(Some(LibraryStore::with_blob_store(disk.clone())));
        let leave_point = Rc::new(LeavePointService::new(
            state.clone(),
            RuntimeView::new(state.clone(), viewport.clone()),
            session.clone(),
            settings.clone(),
            library.clone(),
            library_store.clone(),
        ));
        let persistence = PersistenceContext {
            settings,
            library_store,
            settings_store: Rc::new(None),
            leave_point,
        };
        (
            ResetOverridesUseCase::new(state, viewport, session, library, persistence),
            disk,
        )
    }

    #[test]
    fn reset_overrides_clears_the_open_books_override_and_saves() {
        let dir = tempfile::tempdir().unwrap();
        let (reset, store) = fixture(dir.path());
        reset.state.borrow_mut().open_path(dir.path()).unwrap();
        let book = reset.state.borrow().open_book().unwrap().clone();
        reset.library.borrow_mut().add(book.clone(), "Book".into());
        reset.library.borrow_mut().set_overrides(
            &book,
            ViewOverride {
                fit_mode: Some(FitMode::Actual),
                ..ViewOverride::none()
            },
        );
        assert!(reset.run().save_error.is_none());
        assert_eq!(
            reset.library.borrow().overrides_for(&book),
            ViewOverride::none()
        );
        assert_eq!(store.writes.load(Ordering::Relaxed), 1);
        let saved = reset
            .persistence
            .library_store
            .as_ref()
            .as_ref()
            .unwrap()
            .load()
            .unwrap();
        assert_eq!(saved.books()[0].overrides(), ViewOverride::none());
    }

    #[test]
    fn reset_overrides_without_an_open_book_only_resets_the_session() {
        let dir = tempfile::tempdir().unwrap();
        let (reset, store) = fixture(dir.path());
        let global = reset.persistence.settings.borrow().view_defaults();
        reset.viewport.borrow_mut().set_fit(FitMode::Actual);
        let runtime = RuntimeView::new(reset.state.clone(), reset.viewport.clone());
        assert_ne!(runtime.current(), global);
        assert!(reset.run().save_error.is_none());
        assert_eq!(runtime.current(), global);
        assert!(reset.dialog_session.borrow().inherit_pending(global));
        assert_eq!(store.writes.load(Ordering::Relaxed), 0);
    }
}
