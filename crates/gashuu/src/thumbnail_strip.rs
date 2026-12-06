//! Shared thumbnail strip. Each open requests the leading window from the backend,
//! then scroll and resize events request newly visible pages and their neighbours.
//! Closing the book session suppresses pending deliveries. The strip epoch also
//! guards the model against callbacks from an earlier strip generation.

use crate::backend::{BookBackend, SessionId};
use crate::image_slot::{image_row_done, ImageSlot, SlotRow};
use crate::ui_marshal::{EpochCounter, EpochGuard};
use crate::{ThumbnailItem, ViewerWindow};
use gashuu_core::DEFAULT_THUMB_MAX_SIDE;
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

/// Extra cells fetched on each side of the visible window so a small scroll
/// reveals already-decoded thumbnails instead of momentary placeholders.
const VISIBLE_MARGIN: usize = 3;

/// Pages requested on the initial open before any viewport-geometry event has
/// arrived (the strip's `changed` handlers do not fire on the first bind). A
/// modest leading window keeps first-open work O(visible) on a typical display;
/// wider strips and scrolling backfill the rest via `visible-range-changed`.
const INITIAL_VISIBLE_PAGES: usize = 16;

/// Page indices visible in a horizontal strip whose first on-screen content pixel
/// is `first_px` from the content origin, in a viewport `viewport_w` px wide, with
/// cells laid out every `cell_stride` px. Includes `margin` extra cells on each
/// side and clamps the result to `[0, n)`.
///
/// Returns an empty vec when `n == 0` or the geometry is degenerate (a
/// non-positive stride or viewport) so a not-yet-laid-out strip requests nothing.
/// Pure (no I/O, no UI) — unit-tested at the boundaries like core's
/// `prefetch_indices`.
fn visible_pages(
    first_px: f32,
    viewport_w: f32,
    cell_stride: f32,
    n: usize,
    margin: usize,
) -> Vec<usize> {
    if n == 0 || cell_stride <= 0.0 || viewport_w <= 0.0 {
        return Vec::new();
    }
    let first_px = first_px.max(0.0);
    let first_cell = (first_px / cell_stride).floor() as isize;
    let last_cell = ((first_px + viewport_w) / cell_stride).ceil() as isize;
    let margin = margin as isize;
    let lo = (first_cell - margin).max(0) as usize;
    let hi = ((last_cell + margin).max(0) as usize).min(n);
    (lo..hi).collect()
}

/// From `pages`, keep only indices within `[0, page_count)` that are not already
/// in `requested`, inserting the kept ones so a later call returns them empty.
/// This is the de-dup gate guaranteeing each page is decoded at most once across
/// repeated/overlapping visible-range events. Pure over its inputs (no UI).
fn take_fresh(requested: &mut HashSet<usize>, page_count: usize, pages: Vec<usize>) -> Vec<usize> {
    pages
        .into_iter()
        .filter(|&p| p < page_count && requested.insert(p))
        .collect()
}

/// Build a row for a page, converting its index and image state to Slint fields.
fn thumbnail_item(page: usize, slot: ImageSlot) -> ThumbnailItem {
    let (image, loaded, failed) = slot.into_parts();
    ThumbnailItem {
        image,
        page: crate::page_index::to_slint(page),
        loaded,
        failed,
    }
}

/// Read the strip's existing image state for the scrubber preview.
pub(crate) fn thumbnail_slot_at(model: &ModelRc<ThumbnailItem>, page: usize) -> ImageSlot {
    match model.row_data(page) {
        Some(item) => item.slot(),
        None => {
            // `page` is outside the thumbnail model (strip/page_count desync): fall back to
            // the neutral loading placeholder, but log so the desync is diagnosable.
            tracing::warn!(
                page,
                row_count = model.row_count(),
                "thumb_state_at: page outside thumbnail model (strip/page_count desync)"
            );
            ImageSlot::Loading
        }
    }
}

struct StripGen {
    session: SessionId,
    page_count: usize,
    guard: EpochGuard,
    requested: HashSet<usize>,
}

struct Inner {
    backend: Rc<dyn BookBackend>,
    model: Rc<VecModel<ThumbnailItem>>,
    epochs: EpochCounter,
    current: RefCell<Option<StripGen>>,
}

impl Inner {
    fn request_pages(&self, weak: slint::Weak<ViewerWindow>, pages: Vec<usize>) {
        let mut current = self.current.borrow_mut();
        let Some(gen) = current.as_mut() else {
            return;
        };
        let fresh = take_fresh(&mut gen.requested, gen.page_count, pages);
        for page in fresh {
            self.backend.thumbnail(
                gen.session,
                page,
                DEFAULT_THUMB_MAX_SIDE,
                image_row_done(
                    weak.clone(),
                    gen.guard.clone(),
                    page,
                    ViewerWindow::get_thumbnails,
                    move |_, e| {
                        tracing::warn!(page, error = %e, "thumbnail generation failed");
                        Some(ImageSlot::Failed)
                    },
                ),
            );
        }
    }
}

/// Owns the thumbnail strip model and its per-open request bookkeeping.
pub struct ThumbnailController {
    inner: Rc<Inner>,
}

impl ThumbnailController {
    /// Build the strip's model, bind it to the UI as the `thumbnails` model, wire
    /// the lazy backfill callback, and return the controller. Call once during UI
    /// setup.
    pub fn new(ui: &ViewerWindow, backend: Rc<dyn BookBackend>) -> Self {
        let model = Rc::new(VecModel::<ThumbnailItem>::default());
        ui.set_thumbnails(ModelRc::from(model.clone()));
        let inner = Rc::new(Inner {
            model,
            epochs: EpochCounter::new(),
            backend,
            current: RefCell::new(None),
        });

        // Backfill on scroll/resize: translate each event's pixel geometry (first pixel,
        // viewport width, cell stride) to a page window (+margin) and request new pages.
        let cb_inner = Rc::clone(&inner);
        let weak = ui.as_weak();
        ui.on_thumbnail_strip_visible_range_changed(move |first_px, viewport_w, cell_stride| {
            let pages = match cb_inner.current.borrow().as_ref() {
                Some(gen) => visible_pages(
                    first_px,
                    viewport_w,
                    cell_stride,
                    gen.page_count,
                    VISIBLE_MARGIN,
                ),
                None => return,
            };
            cb_inner.request_pages(weak.clone(), pages);
        });

        Self { inner }
    }

    /// Drop every row and advance the epoch so late thumbnails are ignored.
    pub fn clear(&self) {
        self.inner.epochs.advance();
        *self.inner.current.borrow_mut() = None;
        self.inner.model.set_vec(Vec::new());
    }

    /// Reset the strip and request the leading window of the active session.
    pub fn start(
        &self,
        ui_weak: slint::Weak<ViewerWindow>,
        session: Option<SessionId>,
        page_count: usize,
    ) {
        let Some(session) = session else {
            self.clear();
            return;
        };
        let guard = self.inner.epochs.advance();
        *self.inner.current.borrow_mut() = Some(StripGen {
            session,
            page_count,
            guard,
            requested: HashSet::new(),
        });

        let placeholders: Vec<_> = (0..page_count)
            .map(|i| thumbnail_item(i, ImageSlot::Loading))
            .collect();
        self.inner.model.set_vec(placeholders);
        let initial = (0..INITIAL_VISIBLE_PAGES.min(page_count)).collect();
        self.inner.request_pages(ui_weak, initial);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::backend::fake::{Call, FakeBackend};
    use crate::backend::BackendError;
    use std::sync::Arc;

    fn headless_window() -> ViewerWindow {
        struct HeadlessPlatform;
        impl slint::platform::Platform for HeadlessPlatform {
            fn create_window_adapter(
                &self,
            ) -> Result<Rc<dyn slint::platform::WindowAdapter>, slint::PlatformError> {
                use slint::platform::software_renderer::{
                    MinimalSoftwareWindow, RepaintBufferType,
                };
                Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
            }
        }
        slint::platform::set_platform(Box::new(HeadlessPlatform)).unwrap();
        ViewerWindow::new().unwrap()
    }

    #[test]
    fn clear_drops_rows_and_ignores_late_thumbnails() {
        let ui = headless_window();
        let backend = FakeBackend::new();
        let strip = ThumbnailController::new(&ui, backend.clone());
        strip.start(ui.as_weak(), Some(backend.new_session()), 3);
        strip.clear();
        let image = gashuu_core::DecodedImage::new(vec![0; 4], 1, 1).unwrap();
        backend.complete_thumbnail(0, Ok(Arc::new(image)));
        assert_eq!(ui.get_thumbnails().row_count(), 0);
    }

    #[test]
    fn start_without_session_equals_clear() {
        let ui = headless_window();
        let backend = FakeBackend::new();
        let strip = ThumbnailController::new(&ui, backend.clone());
        strip.start(ui.as_weak(), Some(backend.new_session()), 3);
        strip.start(ui.as_weak(), None, 0);
        assert_eq!(ui.get_thumbnails().row_count(), 0);
    }

    #[test]
    fn strip_requests_initial_window_once_per_page() {
        let ui = headless_window();
        let backend = FakeBackend::new();
        let strip = ThumbnailController::new(&ui, backend.clone());
        let session = backend.new_session();
        strip.start(ui.as_weak(), Some(session), INITIAL_VISIBLE_PAGES + 5);
        ui.invoke_thumbnail_strip_visible_range_changed(0.0, 300.0, 100.0);
        let expected: Vec<_> = (0..INITIAL_VISIBLE_PAGES)
            .map(|page| Call::Thumbnail(session, page, DEFAULT_THUMB_MAX_SIDE))
            .collect();
        assert_eq!(backend.calls(), expected);
    }

    #[test]
    fn strip_failed_thumbnail_sets_failed_cell() {
        let ui = headless_window();
        let backend = FakeBackend::new();
        let strip = ThumbnailController::new(&ui, backend.clone());
        strip.start(ui.as_weak(), Some(backend.new_session()), 2);
        backend.complete_thumbnail(
            1,
            Err(BackendError::Other {
                detail: "corrupt page".into(),
            }),
        );
        let model = ui.get_thumbnails();
        let failed = model.row_data(1).unwrap();
        assert!(failed.failed);
        assert!(!failed.loaded);
        assert!(!model.row_data(0).unwrap().failed);
    }

    // Pure mapping test (no display server): proves the sum type collapses to
    // the correct (loaded, failed) booleans at each of the three cell states.
    #[test]
    fn thumbnail_item_loading_maps_to_neither_flag() {
        let item = thumbnail_item(5, ImageSlot::Loading);
        assert_eq!(item.page, 5);
        assert!(!item.loaded);
        assert!(!item.failed);
    }

    #[test]
    fn thumbnail_item_loaded_sets_loaded_flag() {
        // slint::Image::default() constructs headlessly (no backend).
        let item = thumbnail_item(2, ImageSlot::Loaded(slint::Image::default()));
        assert_eq!(item.page, 2);
        assert!(item.loaded);
        assert!(!item.failed);
    }

    #[test]
    fn thumbnail_item_failed_sets_failed_flag() {
        let item = thumbnail_item(9, ImageSlot::Failed);
        assert_eq!(item.page, 9);
        assert!(!item.loaded);
        assert!(item.failed);
    }

    // ---- visible_pages: pure boundary tests (mirror cache::prefetch_indices) ----

    #[test]
    fn visible_pages_from_origin_no_margin() {
        // stride 100, viewport 300 at the origin → exactly cells 0,1,2.
        assert_eq!(visible_pages(0.0, 300.0, 100.0, 10, 0), vec![0, 1, 2]);
    }

    #[test]
    fn visible_pages_includes_margin_and_clamps_low() {
        // At the origin the low side cannot go negative — clamps to 0.
        assert_eq!(visible_pages(0.0, 300.0, 100.0, 10, 2), vec![0, 1, 2, 3, 4]);
    }

    #[test]
    fn visible_pages_scrolled_middle() {
        // first_px 250 → first cell 2; last px 550 → ceil 6; margin 0 → [2,3,4,5].
        assert_eq!(visible_pages(250.0, 300.0, 100.0, 20, 0), vec![2, 3, 4, 5]);
    }

    #[test]
    fn visible_pages_clamps_high_at_n() {
        // Far right with margin 1: the high side clamps to the last page.
        assert_eq!(
            visible_pages(1700.0, 300.0, 100.0, 20, 1),
            vec![16, 17, 18, 19]
        );
    }

    #[test]
    fn visible_pages_negative_first_px_treated_as_origin() {
        // A Flickable can momentarily over-scroll; a negative first pixel clamps to 0.
        assert_eq!(visible_pages(-50.0, 300.0, 100.0, 10, 0), vec![0, 1, 2]);
    }

    #[test]
    fn visible_pages_empty_source_is_empty() {
        assert_eq!(visible_pages(0.0, 300.0, 100.0, 0, 3), Vec::<usize>::new());
    }

    #[test]
    fn visible_pages_degenerate_geometry_is_empty() {
        // Not-yet-laid-out strip: a zero viewport or zero stride requests nothing.
        assert_eq!(visible_pages(0.0, 0.0, 100.0, 10, 1), Vec::<usize>::new());
        assert_eq!(visible_pages(0.0, 300.0, 0.0, 10, 1), Vec::<usize>::new());
    }

    // ---- take_fresh: de-dup gate ----

    proptest::proptest! {
        #[test]
        fn take_fresh_returns_every_previously_unrequested_in_range_page(
            page_count in 0usize..50,
            batches in proptest::collection::vec(
                proptest::collection::vec(0usize..80, 0..=12), 0..=40,
            ),
        ) {
            let mut requested = HashSet::new();
            let mut seen = HashSet::new();
            for batch in batches {
                let in_range: HashSet<_> = batch.iter().copied()
                    .filter(|&page| page < page_count).collect();
                let expected: HashSet<_> = in_range.difference(&seen).copied().collect();
                let fresh = take_fresh(&mut requested, page_count, batch);
                let distinct: HashSet<_> = fresh.iter().copied().collect();
                proptest::prop_assert_eq!(fresh.len(), distinct.len());
                proptest::prop_assert_eq!(distinct, expected);
                seen.extend(in_range);
                proptest::prop_assert_eq!(&requested, &seen);
            }
        }
    }

    #[test]
    fn take_fresh_dedups_repeated_requests() {
        let mut req = HashSet::new();
        assert_eq!(take_fresh(&mut req, 10, vec![0, 1, 2]), vec![0, 1, 2]);
        // Overlapping event: only the genuinely new page survives.
        assert_eq!(take_fresh(&mut req, 10, vec![1, 2, 3]), vec![3]);
        // A fully-covered event issues no new decode.
        assert_eq!(
            take_fresh(&mut req, 10, vec![0, 1, 2, 3]),
            Vec::<usize>::new()
        );
    }

    #[test]
    fn take_fresh_clamps_out_of_range() {
        let mut req = HashSet::new();
        // Indices >= page_count are dropped (never marked requested).
        assert_eq!(take_fresh(&mut req, 3, vec![1, 2, 3, 4]), vec![1, 2]);
        assert!(!req.contains(&3) && !req.contains(&4));
    }

    fn item(page: i32, loaded: bool, failed: bool) -> ThumbnailItem {
        ThumbnailItem {
            image: slint::Image::default(),
            page,
            loaded,
            failed,
        }
    }

    fn model(items: Vec<ThumbnailItem>) -> ModelRc<ThumbnailItem> {
        ModelRc::new(VecModel::from(items))
    }

    #[test]
    fn thumbnail_slot_at_covers_all_flag_combinations_and_missing_rows() {
        let pixels = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(1, 1);
        let image = slint::Image::from_rgba8(pixels);
        let blank = slint::Image::default();
        for (page, loaded, failed, expected) in [
            (0, false, false, (false, false, &blank)),
            (0, false, true, (false, true, &blank)),
            (0, true, false, (true, false, &image)),
            (0, true, true, (true, false, &image)),
            (5, true, false, (false, false, &blank)),
        ] {
            let mut thumbnail = item(0, loaded, failed);
            thumbnail.image = image.clone();
            let (image, loaded, failed) =
                thumbnail_slot_at(&model(vec![thumbnail]), page).into_parts();
            assert_eq!((loaded, failed, &image), expected);
        }
    }
}
