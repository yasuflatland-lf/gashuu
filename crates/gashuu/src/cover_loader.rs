//! Load carousel covers through the shared book backend in focus order.
//! Each refresh persists resolved counts, cancels older requests and advances
//! the UI epoch. Backend completions update their row on the UI thread.
//! Unknown counts arrive with the cover request and are queued for persistence.
//! Empty books trigger the library removal handler.

use crate::backend::{BackendError, BookBackend};
use crate::image_slot::{image_row_done, ImageSlot};
use crate::page_count_prefetch::PageCountPrefetch;
use crate::stores::LibraryStoreHandle;
use crate::ui_marshal::{ui_done, EpochCounter, EpochGuard};
use crate::ViewerWindow;
use gashuu_core::{ArchivePolicy, BookId, Library, Settings, ThumbStore, COVER_MAX_SIDE};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
#[cfg(test)]
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

/// Cover size for generation and desktop startup cache budget for pruning.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CoverCachePolicy {
    /// Bytes the startup sweep can retain across covers and strip thumbnails.
    pub(crate) max_bytes: u64,
    /// Longer-edge size, in pixels, for generated carousel covers. Decoupled
    /// from the page strip's `DEFAULT_THUMB_MAX_SIDE` (160 px): a focused cover
    /// slot is up to 240×336 logical px, which is 480×672 PHYSICAL px on a 2×
    /// (Retina) display, so a 160 px buffer was upscaled ~4× and looked blurry.
    /// 512 px keeps covers sharp at 1× and near-sharp at 2× while staying a
    /// single cover per book in the cache. `max_side` is part of the cache key,
    /// so raising it transparently invalidates and regenerates every stale 160
    /// px cover on the next run.
    max_side: u32,
}

impl CoverCachePolicy {
    /// The single canonical cover-cache policy. The values are load-bearing:
    /// `max_side` (512) is a cover-key ingredient, so changing it
    /// invalidates the existing on-disk cache; `max_bytes` (256 MiB) is the
    /// prune target.
    pub(crate) const DEFAULT: Self = Self {
        max_bytes: 256 * 1024 * 1024,
        max_side: COVER_MAX_SIDE,
    };
}

/// One carousel row, its backend request ID and its location for diagnostics.
pub struct CoverRequest {
    pub row: usize,
    pub id: BookId,
    pub path: PathBuf,
    /// The book's page count is unknown (never opened, nothing persisted). When
    /// set, the controller resolves the real total in the background (one archive
    /// open) and streams it to the row's `total`, fixing the "1 / 0" display.
    pub needs_count: bool,
}

/// Reorder cover requests so the row closest to `focus_row` is dispatched
/// first, expanding outward (focus, focus±1, focus±2, …). Workers are picked up
/// roughly in dispatch order, so on a large library the covers around the
/// focused book stream in first instead of waiting behind hundreds of off-screen
/// rows. A distance tie (focus−d vs focus+d) keeps the input's ascending-row
/// order (stable sort); a stale `focus_row` beyond the last row is harmless
/// (`abs_diff` never panics — the nearest rows still sort first).
pub(crate) fn prioritize_by_focus(
    mut requests: Vec<CoverRequest>,
    focus_row: usize,
) -> Vec<CoverRequest> {
    requests.sort_by_key(|r| r.row.abs_diff(focus_row));
    requests
}

/// Whether cover requests may be dispatched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CoverStream {
    Active,
    Suspended,
}

/// Keeps each carousel refresh's callbacks tied to its own rows.
pub struct CoverController {
    backend: Rc<dyn BookBackend>,
    settings: Rc<RefCell<Settings>>,
    epochs: EpochCounter,
    prefetch: PageCountPrefetch,
    stream: Cell<CoverStream>,
}

/// Best-effort cleanup of every persistent thumbnail for the removed book.
pub(crate) fn purge_thumbnails(thumbs: &dyn ThumbStore, id: &BookId) {
    if thumbs.purge_book(id) == 0 {
        tracing::warn!(
            path = %id,
            "no persistent thumbnails purged for removed book (none generated, or unwritable cache)"
        );
    }
}

impl CoverController {
    pub fn new(backend: Rc<dyn BookBackend>, settings: Rc<RefCell<Settings>>) -> Self {
        Self {
            backend,
            settings,
            epochs: EpochCounter::new(),
            prefetch: PageCountPrefetch::new(),
            stream: Cell::new(CoverStream::Active),
        }
    }

    /// Stop cover work: mark the stream suspended, cancel the backend's
    /// pending cover requests and advance the epoch so late deliveries
    /// are dropped. Idempotent.
    pub fn suspend(&self) {
        if self.stream.replace(CoverStream::Suspended) == CoverStream::Active {
            self.backend.cancel_covers();
            self.epochs.advance();
        }
    }

    /// Allow cover requests again. Dispatches nothing by itself: the
    /// caller's next `start` does.
    pub fn resume(&self) {
        self.stream.set(CoverStream::Active);
    }

    fn request_cover(
        &self,
        weak: &slint::Weak<ViewerWindow>,
        guard: &EpochGuard,
        req: CoverRequest,
        policy: ArchivePolicy,
    ) {
        let row = req.row;
        let id = req.id.clone();
        let on_cover = image_row_done(
            weak.clone(),
            guard.clone(),
            row,
            ViewerWindow::get_carousel_items,
            move |ui, error| match error {
                BackendError::EmptyBook => {
                    ui.invoke_empty_book_detected(id.as_str().into());
                    None
                }
                error @ BackendError::FormatDisabled { .. } => {
                    tracing::debug!(book = %id, path = %req.path.display(), %error, "cover: load failed");
                    Some(ImageSlot::Failed)
                }
                error => {
                    tracing::warn!(book = %id, path = %req.path.display(), %error, "cover: load failed");
                    Some(ImageSlot::Failed)
                }
            },
        );
        let on_count = req.needs_count.then(|| {
            let id = req.id.clone();
            let pending = self.prefetch.queue();
            ui_done(
                weak.clone(),
                guard.clone(),
                move |ui, result| match result {
                    Ok(count) => PageCountPrefetch::record_count(&pending, ui, row, id, count),
                    Err(BackendError::EmptyBook) => {
                        ui.invoke_empty_book_detected(id.as_str().into())
                    }
                    Err(error @ BackendError::FormatDisabled { .. }) => {
                        tracing::debug!(book = %id, %error, "cover: count open failed");
                    }
                    Err(error) => tracing::warn!(book = %id, %error, "cover: count open failed"),
                },
            )
        });
        self.backend.cover(
            &req.id,
            policy,
            CoverCachePolicy::DEFAULT.max_side,
            on_cover,
            on_count,
        );
    }

    /// Persist any still-pending prefetched page counts. Call on shutdown or on a web suspend event;
    /// safe to call repeatedly and while the event loop is running (pending counts are drained, not
    /// duplicated). Counts resolved after the last start survive a restart instead of being recomputed
    /// by re-opening every archive.
    pub fn flush_counts(&self, library: &RefCell<Library>, library_store: &LibraryStoreHandle) {
        self.prefetch.flush(library, library_store);
    }

    /// Persist pending counts and start a generation for the freshly built carousel.
    /// Callers must release their library borrow before the pending counts are applied.
    pub fn start(
        &self,
        ui_weak: slint::Weak<ViewerWindow>,
        library: &RefCell<Library>,
        library_store: &LibraryStoreHandle,
        requests: Vec<CoverRequest>,
    ) {
        self.prefetch.apply(library, library_store);
        self.backend.cancel_covers();
        let guard = self.epochs.advance();
        if self.stream.get() == CoverStream::Suspended {
            tracing::debug!(dispatched = 0, "cover loading dispatched");
            return;
        }
        if ui_weak.upgrade().is_none() {
            return;
        }

        let started = crate::clock::now();
        let dispatched = requests.len();
        let policy = self.settings.borrow().archive_policy();
        for req in requests {
            self.request_cover(&ui_weak, &guard, req, policy);
        }
        tracing::debug!(
            dispatched,
            elapsed_us = started.elapsed().as_micros() as u64,
            "cover loading dispatched"
        );
    }
}

#[cfg(test)]
pub(crate) fn test_window() -> ViewerWindow {
    struct Platform;
    impl slint::platform::Platform for Platform {
        fn create_window_adapter(
            &self,
        ) -> Result<Rc<dyn slint::platform::WindowAdapter>, slint::PlatformError> {
            use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
            Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
        }
    }
    slint::platform::set_platform(Box::new(Platform)).unwrap();
    ViewerWindow::new().unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::fake::{Call, FakeBackend};
    use crate::image_slot::{patch_vec_row, SlotRow};
    use crate::slint_image::to_slint_image;
    use crate::CarouselItem;
    use gashuu_core::{CoreError, DecodedImage, PageCount};
    use slint::{ComponentHandle, Model, SharedString, VecModel};
    use std::sync::Arc;

    /// The cover-cache policy values are load-bearing for on-disk compatibility:
    /// `max_side` (512) is a cover-key ingredient, so the
    /// refactor must NOT change it (a different value silently invalidates every
    /// existing cached cover). `max_bytes` (256 MiB) is the prune target. Pin
    /// both so a future edit that drifts them fails loudly here.
    #[test]
    fn default_policy_preserves_on_disk_values() {
        assert_eq!(
            CoverCachePolicy::DEFAULT.max_side,
            512,
            "max_side is a cache-key ingredient; changing it breaks existing covers"
        );
        assert_eq!(
            CoverCachePolicy::DEFAULT.max_bytes,
            256 * 1024 * 1024,
            "max_bytes is the on-disk cover-cache prune target"
        );
    }

    /// The policy is an immutable `Copy` value object (mirrors core's
    /// `CacheConfig`): copying it yields an equal instance.
    #[test]
    fn policy_is_copy_and_eq() {
        let a = CoverCachePolicy::DEFAULT;
        let b = a; // Copy
        assert_eq!(a, b);
    }

    fn carousel_item(title: &str) -> CarouselItem {
        CarouselItem {
            cover: slint::Image::default(),
            title: title.into(),
            current: 3,
            total: 10,
            progress: 0.3,
            available: true,
            selected: true,
            bookmarked: true,
            cover_failed: false,
            cover_loaded: false,
        }
    }

    #[test]
    fn patching_a_failed_cover_out_of_range_is_noop() {
        let vm = VecModel::from(vec![carousel_item("alpha")]);
        patch_vec_row(&vm, 5, |row| row.set_slot(ImageSlot::Failed));
        assert!(!vm.row_data(0).expect("row 0").cover_failed);
    }

    fn req(row: usize) -> CoverRequest {
        let id = BookId::new(format!("/manga/{row}.cbz"));
        CoverRequest {
            row,
            path: PathBuf::from(id.as_str()),
            id,
            needs_count: false,
        }
    }

    proptest::proptest! {
        #[test]
        fn prioritize_is_a_stable_distance_order(
            input in proptest::collection::vec(0usize..40, 0..=40),
            focus in 0usize..60,
        ) {
            let requests = input.iter().enumerate().map(|(index, &row)| {
                let mut request = req(row);
                request.id = BookId::new(format!("/request/{index}"));
                request.needs_count = index % 2 == 0;
                request
            }).collect();
            let ordered = prioritize_by_focus(requests, focus);
            let mut actual = Vec::new();
            for request in ordered {
                let index = request.id.as_str().strip_prefix("/request/").unwrap()
                    .parse::<usize>().unwrap();
                proptest::prop_assert_eq!(&request.path, &req(request.row).path);
                proptest::prop_assert_eq!(request.needs_count, index % 2 == 0);
                actual.push((request.row, index));
            }

            let mut permutation = actual.clone();
            permutation.sort_unstable_by_key(|&(_, index)| index);
            let expected: Vec<_> = input.into_iter().enumerate()
                .map(|(index, row)| (row, index)).collect();
            proptest::prop_assert_eq!(permutation, expected);

            for pair in actual.windows(2) {
                let [(left, left_index), (right, right_index)] = pair else { unreachable!() };
                proptest::prop_assert!(
                    (left.abs_diff(focus), left_index) < (right.abs_diff(focus), right_index),
                    "out of order at focus {}: {:?}", focus, pair
                );
            }
        }
    }

    #[test]
    fn start_cancels_covers_then_requests_each_book_in_focus_order() {
        let ui = test_window();
        let fake = FakeBackend::new();
        let controller =
            CoverController::new(fake.clone(), Rc::new(RefCell::new(Settings::default())));
        let mut requests = prioritize_by_focus(vec![req(0), req(1)], 1);
        requests[0].needs_count = true;
        controller.start(
            ui.as_weak(),
            &RefCell::new(Library::new()),
            &Rc::new(None),
            requests,
        );
        assert_eq!(
            fake.calls(),
            [
                Call::CancelCovers,
                Call::Cover {
                    id: req(1).id,
                    policy: ArchivePolicy::default(),
                    max_side: 512,
                    wants_count: true
                },
                Call::Cover {
                    id: req(0).id,
                    policy: ArchivePolicy::default(),
                    max_side: 512,
                    wants_count: false
                },
            ]
        );
    }

    #[test]
    fn start_passes_the_settings_archive_policy_to_every_cover() {
        let ui = test_window();
        let fake = FakeBackend::new();
        let settings = Rc::new(RefCell::new(Settings::default()));
        let controller = CoverController::new(fake.clone(), Rc::clone(&settings));
        settings.borrow_mut().allow_rar_archives = false;
        controller.start(
            ui.as_weak(),
            &RefCell::new(Library::new()),
            &Rc::new(None),
            vec![req(0), req(1)],
        );
        assert_eq!(
            fake.calls(),
            [
                Call::CancelCovers,
                Call::Cover {
                    id: req(0).id,
                    policy: ArchivePolicy { allow_rar: false },
                    max_side: 512,
                    wants_count: false,
                },
                Call::Cover {
                    id: req(1).id,
                    policy: ArchivePolicy { allow_rar: false },
                    max_side: 512,
                    wants_count: false,
                },
            ]
        );
    }

    #[test]
    fn start_persists_previously_resolved_counts_before_cancelling() {
        assert_start_persists_resolved_counts(false);
    }

    #[test]
    fn start_while_suspended_still_persists_resolved_counts() {
        assert_start_persists_resolved_counts(true);
    }

    fn assert_start_persists_resolved_counts(suspended: bool) {
        use gashuu_core::{BlobStore, LibraryStore};

        // The store observes the fake's call log at the instant the library is saved.
        thread_local! {
            static BACKEND: Rc<FakeBackend> = FakeBackend::new();
        }
        #[derive(Debug)]
        struct Saves {
            writes: AtomicUsize,
            expected_calls: Vec<Call>,
        }
        impl BlobStore for Saves {
            fn write_atomic(&self, _: &str, bytes: &[u8]) -> Result<(), CoreError> {
                BACKEND.with(|backend| assert_eq!(backend.calls(), self.expected_calls));
                let saved = Library::from_json(std::str::from_utf8(bytes).unwrap())?;
                assert_eq!(saved.books()[0].progress().total(), PageCount::new(1));
                self.writes.fetch_add(1, Relaxed);
                Ok(())
            }

            fn read(&self, _: &str) -> Result<Option<Vec<u8>>, CoreError> {
                unreachable!("refresh only saves")
            }

            fn quarantine(&self, _: &str, _: u64) -> Result<Option<String>, CoreError> {
                unreachable!("refresh only saves")
            }
        }
        let ui = test_window();
        let fake = BACKEND.with(Rc::clone);
        let controller =
            CoverController::new(fake.clone(), Rc::new(RefCell::new(Settings::default())));
        let mut expected_calls = Vec::new();
        if suspended {
            controller.suspend();
            expected_calls.push(Call::CancelCovers);
        }
        let saves = Arc::new(Saves {
            writes: AtomicUsize::new(0),
            expected_calls: expected_calls.clone(),
        });
        let store = Rc::new(Some(LibraryStore::with_blob_store(saves.clone())));
        let library = RefCell::new(Library::new());
        let id = req(0).id;
        library.borrow_mut().add(id.clone(), "book".into()).unwrap();
        PageCountPrefetch::record_count(&controller.prefetch.queue(), &ui, 0, id, PageCount::ONE);
        controller.start(slint::Weak::default(), &library, &store, vec![]);
        assert_eq!(
            library.borrow().books()[0].progress().total(),
            PageCount::new(1)
        );
        assert_eq!(saves.writes.load(Relaxed), 1);
        expected_calls.push(Call::CancelCovers);
        assert_eq!(fake.calls(), expected_calls);
    }

    fn start_cover(ui: &ViewerWindow) -> (Rc<FakeBackend>, CoverController) {
        ui.set_carousel_items(Rc::new(VecModel::from(vec![carousel_item("book")])).into());
        let fake = FakeBackend::new();
        let controller =
            CoverController::new(fake.clone(), Rc::new(RefCell::new(Settings::default())));
        let mut request = req(0);
        request.needs_count = true;
        controller.start(
            ui.as_weak(),
            &RefCell::new(Library::new()),
            &Rc::new(None),
            vec![request],
        );
        (fake, controller)
    }

    #[test]
    fn suspend_cancels_covers_and_drops_late_deliveries() {
        let ui = test_window();
        let (fake, controller) = start_cover(&ui);
        // Model a completion that has already passed the backend generation check.
        let (on_cover, _) = fake.take_cover(0);
        controller.suspend();
        on_cover(Ok(cover_image()));
        assert!(!ui.get_carousel_items().row_data(0).unwrap().cover_loaded);
        assert_eq!(fake.calls().last(), Some(&Call::CancelCovers));
    }

    fn start_pair(controller: &CoverController, ui: &ViewerWindow) {
        controller.start(
            ui.as_weak(),
            &RefCell::new(Library::new()),
            &Rc::new(None),
            prioritize_by_focus(vec![req(0), req(1)], 1),
        );
    }

    #[test]
    fn start_while_suspended_requests_no_covers() {
        let ui = test_window();
        let fake = FakeBackend::new();
        let controller = CoverController::new(fake.clone(), Default::default());
        controller.suspend();
        start_pair(&controller, &ui);
        assert_eq!(fake.calls(), [Call::CancelCovers, Call::CancelCovers]);
    }

    #[test]
    fn resume_then_start_requests_covers_again() {
        let ui = test_window();
        let fake = FakeBackend::new();
        let controller = CoverController::new(fake.clone(), Default::default());
        controller.suspend();
        controller.resume();
        assert_eq!(fake.calls(), [Call::CancelCovers]);
        start_pair(&controller, &ui);
        let ids: Vec<_> = fake
            .calls()
            .into_iter()
            .filter_map(|call| match call {
                Call::Cover { id, .. } => Some(id),
                _ => None,
            })
            .collect();
        assert_eq!(ids, [req(1).id, req(0).id]);
    }

    #[test]
    fn suspend_is_idempotent() {
        let ui = test_window();
        let fake = FakeBackend::new();
        let controller = CoverController::new(fake.clone(), Default::default());
        controller.suspend();
        controller.suspend();
        assert_eq!(fake.calls(), [Call::CancelCovers]);
        controller.resume();
        start_pair(&controller, &ui);
        assert!(matches!(fake.calls().last(), Some(Call::Cover { .. })));
    }

    fn cover_image() -> Arc<DecodedImage> {
        Arc::new(DecodedImage::new(vec![255; 8], 2, 1).unwrap())
    }

    fn io_error() -> BackendError {
        BackendError::from_core(&CoreError::Io(std::io::Error::other("read failed")))
    }

    #[test]
    fn stale_generation_cover_and_count_are_ignored() {
        let ui = test_window();
        let (fake, controller) = start_cover(&ui);
        let (on_cover, on_count) = fake.take_cover(0);
        let mut replacement = carousel_item("replacement");
        // Slint treats empty images as unequal, even after cloning.
        let image = DecodedImage::new(vec![0; 4], 1, 1).unwrap();
        replacement.cover = to_slint_image(&image);
        ui.set_carousel_items(Rc::new(VecModel::from(vec![replacement.clone()])).into());
        controller.start(
            ui.as_weak(),
            &RefCell::new(Library::new()),
            &Rc::new(None),
            vec![],
        );

        on_cover(Ok(cover_image()));
        on_count.expect("requested count")(Ok(PageCount::ONE));

        let model = ui.get_carousel_items();
        assert_eq!(model.row_count(), 1);
        assert_eq!(model.row_data(0).unwrap(), replacement);
        assert!(controller.prefetch.queue().lock().unwrap().is_empty());
    }

    #[test]
    fn current_generation_cover_and_count_update_row_and_queue_count() {
        let ui = test_window();
        let (fake, controller) = start_cover(&ui);
        let count = PageCount::new(7).unwrap();
        fake.complete_cover(0, Ok(cover_image()), Some(Ok(count)));

        let row = ui.get_carousel_items().row_data(0).unwrap();
        assert!(row.cover_loaded);
        assert!(!row.cover_failed);
        assert_eq!(row.cover.size().width, 2);
        assert_eq!(row.cover.size().height, 1);
        assert_eq!(row.total, 7);
        assert_eq!(controller.prefetch.queue().lock().unwrap().len(), 1);

        let id = req(0).id;
        let mut library = Library::new();
        library.add(id, "book".into()).unwrap();
        let library = RefCell::new(library);
        controller.flush_counts(&library, &Rc::new(None));
        assert_eq!(
            library.borrow().books()[0].progress().total(),
            PageCount::new(7)
        );
    }

    fn assert_empty_book_detected(
        cover: Result<Arc<DecodedImage>, BackendError>,
        count: Option<Result<PageCount, BackendError>>,
    ) {
        let ui = test_window();
        let (fake, controller) = start_cover(&ui);
        let detected = Rc::new(RefCell::new(Vec::new()));
        ui.on_empty_book_detected({
            let detected = detected.clone();
            move |id| detected.borrow_mut().push(id)
        });

        fake.complete_cover(0, cover, count);

        assert_eq!(*detected.borrow(), [SharedString::from(req(0).id.as_str())]);
        assert!(!ui.get_carousel_items().row_data(0).unwrap().cover_failed);
        assert!(controller.prefetch.queue().lock().unwrap().is_empty());
    }

    #[test]
    fn empty_cover_completion_signals_empty_book_once() {
        assert_empty_book_detected(Err(BackendError::EmptyBook), None);
    }

    #[test]
    fn empty_count_completion_signals_empty_book_once() {
        assert_empty_book_detected(Ok(cover_image()), Some(Err(BackendError::EmptyBook)));
    }

    #[test]
    fn format_disabled_cover_marks_row_failed_and_keeps_the_book() {
        let ui = test_window();
        let (fake, _controller) = start_cover(&ui);
        let detected = Rc::new(std::cell::Cell::new(false));
        ui.on_empty_book_detected({
            let detected = Rc::clone(&detected);
            move |_| detected.set(true)
        });

        fake.complete_cover(
            0,
            Err(BackendError::FormatDisabled {
                kind: gashuu_core::ArchiveKind::Rar,
            }),
            None,
        );

        let row = ui.get_carousel_items().row_data(0).unwrap();
        assert!(row.cover_failed);
        assert!(!row.cover_loaded);
        assert!(!detected.get());
    }

    #[test]
    fn cover_io_error_marks_cover_failed() {
        let ui = test_window();
        let (fake, _controller) = start_cover(&ui);
        fake.complete_cover(0, Err(io_error()), None);

        let row = ui.get_carousel_items().row_data(0).unwrap();
        assert!(row.cover_failed);
        assert!(!row.cover_loaded);
    }

    #[test]
    fn count_io_error_leaves_cover_loaded_and_queue_empty() {
        let ui = test_window();
        let (fake, controller) = start_cover(&ui);
        fake.complete_cover(0, Ok(cover_image()), Some(Err(io_error())));

        let row = ui.get_carousel_items().row_data(0).unwrap();
        assert!(row.cover_loaded);
        assert!(!row.cover_failed);
        assert!(controller.prefetch.queue().lock().unwrap().is_empty());
    }
}
