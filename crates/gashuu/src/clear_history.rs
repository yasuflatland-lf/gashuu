use crate::{
    add_controller::AddController,
    backend::BookServices,
    library_model::{LibrarySearchState, LibrarySelectionState},
    stores::PersistenceContext,
};
use gashuu_core::{Library, ThumbStore};
use std::{cell::RefCell, rc::Rc};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ClearOutcome {
    pub(crate) library_saved: bool,
    pub(crate) settings_saved: bool,
    pub(crate) cancelled_import: bool,
}

pub(crate) struct ClearReadingHistoryUseCase {
    library: Rc<RefCell<Library>>,
    search: Rc<RefCell<LibrarySearchState>>,
    selection: Rc<RefCell<LibrarySelectionState>>,
    persistence: PersistenceContext,
    services: BookServices,
    adder: Rc<AddController>,
}

impl ClearReadingHistoryUseCase {
    pub(crate) fn new(
        library: Rc<RefCell<Library>>,
        search: Rc<RefCell<LibrarySearchState>>,
        selection: Rc<RefCell<LibrarySelectionState>>,
        persistence: PersistenceContext,
        services: BookServices,
        adder: Rc<AddController>,
    ) -> Self {
        Self {
            library,
            search,
            selection,
            persistence,
            services,
            adder,
        }
    }

    pub(crate) fn run(&self, on_swept: Box<dyn FnOnce() + Send>) -> ClearOutcome {
        self.library.borrow_mut().clear();
        self.persistence
            .settings
            .borrow_mut()
            .clear_recent_sources();
        let library_save = self.persistence.save_library(&self.library.borrow());
        let settings_save = self.persistence.save_settings();
        if let Err(error) = &library_save {
            tracing::error!(%error, "failed to persist library while clearing reading history");
        }
        if let Err(error) = &settings_save {
            tracing::error!(%error, "failed to persist settings while clearing reading history");
        }
        let cancelled_import = clear_storage_after_library_save(
            library_save.is_ok(),
            self.services.thumb_store.as_ref(),
            self.services.importer.as_deref(),
            &self.adder,
            on_swept,
        );
        self.search
            .borrow_mut()
            .set_query(String::new(), &self.library.borrow());
        self.selection.borrow_mut().clear();
        ClearOutcome {
            library_saved: library_save.is_ok(),
            settings_saved: settings_save.is_ok(),
            cancelled_import,
        }
    }
}

fn clear_storage_after_library_save(
    library_save_succeeded: bool,
    thumbs: &dyn ThumbStore,
    importer: Option<&dyn crate::backend::BookImporter>,
    adder: &AddController,
    done: Box<dyn FnOnce() + Send>,
) -> bool {
    let cancelled_import = adder.cancel_import();
    if !library_save_succeeded {
        return cancelled_import;
    }

    if let Some(importer) = importer {
        #[cfg(any(test, target_arch = "wasm32"))]
        let inventory = crate::book_availability::web_inventory();
        importer.sweep(
            vec![],
            true,
            Box::new(move |_report| {
                #[cfg(any(test, target_arch = "wasm32"))]
                inventory.replace(_report.present);
                done();
            }),
        );
    }
    let report = thumbs.clear();
    tracing::info!(
        files = report.removed_files,
        bytes = report.removed_bytes,
        "cleared thumbnail cache with reading history"
    );
    cancelled_import
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::backend::fake::FakeBackend;
    use crate::recording_thumb_store::{Call, RecordingThumbStore};
    use crate::{
        dialog_session::DialogSession, runtime_view::RuntimeView, viewer_state::ViewerState,
        viewport::ViewportState, LeavePointService,
    };
    use gashuu_core::{BookId, FsThumbStore, LibraryStore, Settings, SettingsStore};
    use slint::ComponentHandle;
    use std::sync::Arc;

    fn fixture(
        store: Option<LibraryStore>,
        importer: Rc<FakeBackend>,
        thumbs: Arc<RecordingThumbStore>,
    ) -> ClearReadingHistoryUseCase {
        let settings = Rc::new(RefCell::new(Settings::default()));
        let state = Rc::new(RefCell::new(ViewerState::new()));
        let viewport = Rc::new(RefCell::new(ViewportState::from_settings(
            &settings.borrow(),
        )));
        let library = Rc::new(RefCell::new(Library::new()));
        let store = Rc::new(store);
        let leave_point = Rc::new(LeavePointService::new(
            state.clone(),
            RuntimeView::new(state, viewport),
            Rc::new(RefCell::new(DialogSession::new())),
            settings.clone(),
            library.clone(),
            store.clone(),
        ));
        let persistence = PersistenceContext {
            settings,
            library_store: store,
            settings_store: Rc::new(None),
            leave_point,
        };
        let services = BookServices {
            backend: importer.clone(),
            importer: Some(importer.clone()),
            thumb_store: thumbs,
        };
        ClearReadingHistoryUseCase::new(
            library,
            Default::default(),
            Default::default(),
            persistence,
            services,
            Rc::new(AddController::new(importer)),
        )
    }

    #[test]
    fn clear_history_saves_independently_and_resets_projection() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.json");
        let clear = fixture(
            Some(LibraryStore::new(path.clone())),
            FakeBackend::new(),
            Default::default(),
        );
        for title in ["First", "Second"] {
            clear
                .library
                .borrow_mut()
                .add(BookId::new(title), title.into());
        }
        clear
            .search
            .borrow_mut()
            .set_query("First".into(), &clear.library.borrow());
        assert_eq!(clear.search.borrow().visible_indices().len(), 1);
        clear.selection.borrow_mut().toggle(BookId::new("First"));
        {
            let mut settings = clear.persistence.settings.borrow_mut();
            settings.set_track_recent_sources(true);
            settings.push_recent("a".into());
            settings.set_track_recent_sources(false);
        }

        assert_eq!(
            clear.run(Box::new(|| {})),
            ClearOutcome {
                library_saved: true,
                settings_saved: false,
                cancelled_import: false
            }
        );
        assert!(path.is_file());
        assert!(clear.library.borrow().books().is_empty());
        assert!(clear
            .persistence
            .settings
            .borrow()
            .recent_sources()
            .is_empty());
        assert_eq!(clear.selection.borrow().count(), 0);
        assert!(clear.search.borrow().visible_indices().is_empty());
    }

    #[test]
    fn clear_history_skips_storage_cleanup_when_the_library_save_fails() {
        let thumbs = Arc::new(RecordingThumbStore::default());
        let importer = FakeBackend::new();
        let mut clear = fixture(None, importer.clone(), thumbs.clone());
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        clear.persistence.settings_store = Rc::new(Some(SettingsStore::new(path.clone())));
        let outcome = clear.run(Box::new(|| {}));
        assert!(!outcome.library_saved);
        assert!(outcome.settings_saved);
        assert!(path.is_file());
        assert!(thumbs.take_calls().is_empty());
        assert!(importer.calls().is_empty());
    }

    #[test]
    fn clearing_history_discards_an_in_flight_import_batch() {
        use crate::backend::{
            fake::{Call as BackendCall, FakeBackend},
            ImportedBook, SweepReport,
        };
        use crate::picker::UploadHandle;
        use gashuu_core::PageCount;
        use gashuu_core::{ArchivePolicy, BookId};

        let ui = crate::cover_loader::test_window();
        let importer = FakeBackend::new();
        let adder = Rc::new(AddController::new(importer.clone()));
        let library = Rc::new(RefCell::new(Library::new()));
        let inventory = crate::book_availability::web_inventory();
        let retained = BookId::new("books/locked/locked.cbz");
        inventory.replace(vec![]);
        ui.on_add_finalize({
            let adder = Rc::clone(&adder);
            let library = Rc::clone(&library);
            move |epoch| {
                let epoch = crate::ui_marshal::Epoch::from_slint(epoch).unwrap();
                if let Some((outcomes, _)) = adder.take_outcomes(epoch) {
                    crate::add_books::apply_outcomes(&mut library.borrow_mut(), outcomes);
                }
            }
        });
        adder.start_import(
            ui.as_weak(),
            (1..=2)
                .map(|key| UploadHandle {
                    key,
                    name: format!("{key}.cbz"),
                    size: 1,
                })
                .collect(),
            ArchivePolicy::default(),
            "add-books",
            None,
            importer.as_ref(),
        );
        let imported = |number| ImportedBook {
            duplicate: false,
            id: BookId::new(format!("books/upload-{number}/{number}.cbz")),
            title: format!("Book {number}"),
            page_count: PageCount::ONE,
        };
        importer.complete_import(Ok(imported(1)));
        assert!(inventory.contains(&imported(1).id));
        let thumbs = RecordingThumbStore::default();
        assert!(clear_storage_after_library_save(
            true,
            &thumbs,
            Some(importer.as_ref()),
            &adder,
            Box::new(|| {}),
        ));
        importer.complete_import(Ok(imported(2)));
        assert!(!inventory.contains(&imported(2).id));
        assert_eq!(
            importer.calls(),
            [
                BackendCall::Discard(imported(1).id),
                BackendCall::Sweep(vec![], true),
                BackendCall::Discard(imported(2).id)
            ],
        );
        importer.complete_sweep(SweepReport {
            removed: 1,
            skipped_recent: 0,
            skipped_locked: 1,
            present: vec![retained.clone()],
        });
        assert!(library.borrow().books().is_empty());
        assert!(!inventory.contains(&imported(1).id));
        assert!(!inventory.contains(&imported(2).id));
        assert!(inventory.contains(&retained));
    }

    #[test]
    fn successful_library_save_clears_thumbnail_cache() {
        let dir = tempfile::tempdir().expect("create thumbnail cache fixture");
        let cover = dir.path().join("cover.qoi");
        let strip = dir.path().join("strip.qoi");
        let stale_tmp = dir.path().join(".tmp-stale");
        let unrelated = dir.path().join("keep.txt");
        std::fs::write(&cover, b"cover").expect("write cover fixture");
        std::fs::write(&strip, b"strip").expect("write strip fixture");
        std::fs::write(&stale_tmp, b"temp").expect("write temp fixture");
        std::fs::write(&unrelated, b"keep").expect("write unrelated fixture");

        let thumbs =
            RecordingThumbStore::with_disk(FsThumbStore::with_dir(dir.path().to_path_buf()));
        let importer = crate::backend::fake::FakeBackend::new();
        let adder = AddController::new(importer.clone());
        clear_storage_after_library_save(
            true,
            &thumbs,
            Some(importer.as_ref()),
            &adder,
            Box::new(|| {}),
        );
        assert_eq!(
            importer.calls(),
            [crate::backend::fake::Call::Sweep(vec![], true)]
        );
        assert_eq!(thumbs.take_calls(), [Call::Clear]);

        assert!(!cover.exists(), "cover must be purged");
        assert!(!strip.exists(), "strip thumbnail must be purged");
        assert!(!stale_tmp.exists(), "stale cache temp must be purged");
        assert!(unrelated.exists(), "unowned files must remain");
    }

    #[test]
    fn failed_library_save_does_not_clear_thumbnail_cache() {
        let dir = tempfile::tempdir().expect("create thumbnail cache fixture");
        let cover = dir.path().join("cover.qoi");
        std::fs::write(&cover, b"cover").expect("write cover fixture");
        let thumbs =
            RecordingThumbStore::with_disk(FsThumbStore::with_dir(dir.path().to_path_buf()));

        let importer = crate::backend::fake::FakeBackend::new();
        let adder = AddController::new(importer.clone());
        clear_storage_after_library_save(
            false,
            &thumbs,
            Some(importer.as_ref()),
            &adder,
            Box::new(|| {}),
        );
        assert!(importer.calls().is_empty());

        assert!(
            thumbs.take_calls().is_empty(),
            "failed save must skip the cache"
        );
        assert!(cover.exists(), "failed save must preserve cached covers");
    }
}
