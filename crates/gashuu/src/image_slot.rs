//! Shared state and UI-thread completion for asynchronously loaded image rows.

use crate::backend::{BackendError, Done};
use crate::slint_image::to_slint_image;
use crate::ui_marshal::{ui_done, EpochGuard};
use crate::{CarouselItem, ThumbnailItem, ViewerWindow};
use gashuu_core::DecodedImage;
use slint::{Image, Model, ModelRc, VecModel};
use std::sync::Arc;

/// What an async image row shows.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ImageSlot {
    Loading,
    Loaded(Image),
    Failed,
}

impl ImageSlot {
    /// The Slint triple `(image, loaded, failed)` with mutually exclusive flags.
    pub(crate) fn into_parts(self) -> (Image, bool, bool) {
        match self {
            Self::Loading => (Image::default(), false, false),
            Self::Loaded(image) => (image, true, false),
            Self::Failed => (Image::default(), false, true),
        }
    }

    /// Read a Slint triple back. The loaded flag takes precedence.
    pub(crate) fn from_parts(image: Image, loaded: bool, failed: bool) -> Self {
        match (loaded, failed) {
            (true, _) => Self::Loaded(image),
            (false, true) => Self::Failed,
            (false, false) => Self::Loading,
        }
    }
}

/// A Slint row that renders one image slot.
pub(crate) trait SlotRow: Clone + 'static {
    fn slot(&self) -> ImageSlot;
    fn set_slot(&mut self, slot: ImageSlot);
}

impl SlotRow for ThumbnailItem {
    fn slot(&self) -> ImageSlot {
        ImageSlot::from_parts(self.image.clone(), self.loaded, self.failed)
    }

    fn set_slot(&mut self, slot: ImageSlot) {
        (self.image, self.loaded, self.failed) = slot.into_parts();
    }
}

impl SlotRow for CarouselItem {
    fn slot(&self) -> ImageSlot {
        ImageSlot::from_parts(self.cover.clone(), self.cover_loaded, self.cover_failed)
    }

    fn set_slot(&mut self, slot: ImageSlot) {
        (self.cover, self.cover_loaded, self.cover_failed) = slot.into_parts();
    }
}

/// Read, modify and write one row if the model is a `VecModel` and the row exists.
/// Returns whether the row was written.
pub(crate) fn patch_row<T: Clone + 'static>(
    model: &ModelRc<T>,
    row: usize,
    f: impl FnOnce(&mut T),
) -> bool {
    let Some(model) = model.as_any().downcast_ref::<VecModel<T>>() else {
        return false;
    };
    patch_vec_row(model, row, f)
}

/// Read, modify and write one row of a concrete `VecModel` if the row exists.
pub(crate) fn patch_vec_row<T: Clone + 'static>(
    model: &VecModel<T>,
    row: usize,
    f: impl FnOnce(&mut T),
) -> bool {
    let Some(mut item) = model.row_data(row) else {
        return false;
    };
    f(&mut item);
    model.set_row_data(row, item);
    true
}

/// Complete one image row on the UI thread while its epoch is current.
/// On failure, `on_error` can supply a replacement slot or leave the row alone.
pub(crate) fn image_row_done<T: SlotRow>(
    weak: slint::Weak<ViewerWindow>,
    guard: EpochGuard,
    row: usize,
    rows: fn(&ViewerWindow) -> ModelRc<T>,
    on_error: impl FnOnce(&ViewerWindow, BackendError) -> Option<ImageSlot> + Send + 'static,
) -> Done<Result<Arc<DecodedImage>, BackendError>> {
    ui_done(
        weak,
        guard,
        move |ui, result: Result<Arc<DecodedImage>, _>| {
            let slot = match result {
                Ok(image) => Some(ImageSlot::Loaded(to_slint_image(&image))),
                Err(error) => on_error(ui, error),
            };
            if let Some(slot) = slot {
                patch_row(&rows(ui), row, |item| item.set_slot(slot));
            }
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::headless_window;
    use crate::ui_marshal::EpochCounter;
    use slint::{ComponentHandle, SharedPixelBuffer};

    fn slots() -> [ImageSlot; 3] {
        [
            ImageSlot::Loading,
            ImageSlot::Loaded(Image::from_rgba8(SharedPixelBuffer::new(2, 1))),
            ImageSlot::Failed,
        ]
    }

    #[test]
    fn parts_round_trip_for_every_slot() {
        for slot in slots() {
            let (image, loaded, failed) = slot.clone().into_parts();
            assert_eq!(ImageSlot::from_parts(image, loaded, failed), slot);
        }
    }

    #[test]
    fn parts_are_never_loaded_and_failed() {
        for slot in slots() {
            let (_, loaded, failed) = slot.into_parts();
            assert!(!(loaded && failed));
        }
    }

    #[test]
    fn from_parts_prefers_loaded_over_failed() {
        let image = Image::from_rgba8(SharedPixelBuffer::new(2, 1));
        assert_eq!(
            ImageSlot::from_parts(image.clone(), true, true),
            ImageSlot::Loaded(image)
        );
    }

    fn thumbnail_rows(count: i32) -> ModelRc<ThumbnailItem> {
        let rows: Vec<_> = (0..count)
            .map(|page| ThumbnailItem {
                page,
                ..Default::default()
            })
            .collect();
        ModelRc::new(VecModel::from(rows))
    }

    #[test]
    fn patch_row_writes_one_row() {
        let model = thumbnail_rows(3);
        let before: Vec<_> = model.iter().collect();
        assert!(patch_row(&model, 1, |row| row.set_slot(ImageSlot::Failed)));
        assert_eq!(model.row_count(), 3);
        assert_eq!(model.row_data(0).unwrap(), before[0]);
        let changed = model.row_data(1).unwrap();
        assert_eq!(changed.slot(), ImageSlot::Failed);
        assert_eq!(changed.page, before[1].page);
        assert_eq!(model.row_data(2).unwrap(), before[2]);
    }

    #[test]
    fn patch_row_ignores_out_of_range_rows() {
        let model = thumbnail_rows(3);
        let before: Vec<_> = model.iter().collect();
        assert!(!patch_row(&model, 3, |_| panic!("row is out of range")));
        assert_eq!(model.iter().collect::<Vec<_>>(), before);
    }

    #[test]
    fn patch_row_ignores_a_model_that_is_not_a_vec_model() {
        assert!(!patch_row(&ModelRc::<ThumbnailItem>::default(), 0, |_| {
            panic!("model is not a VecModel");
        }));
    }

    #[test]
    fn carousel_slot_touches_only_cover_fields() {
        let before = CarouselItem {
            title: "beta".into(),
            current: 3,
            total: 10,
            progress: 0.3,
            available: true,
            selected: true,
            bookmarked: true,
            ..Default::default()
        };
        for slot in slots() {
            let mut row = before.clone();
            row.set_slot(slot.clone());
            assert_eq!(row.slot(), slot);
            assert_eq!(row.title, before.title);
            assert_eq!(row.current, before.current);
            assert_eq!(row.total, before.total);
            assert_eq!(row.progress, before.progress);
            assert_eq!(row.available, before.available);
            assert_eq!(row.selected, before.selected);
            assert_eq!(row.bookmarked, before.bookmarked);
        }
    }

    fn window_with_thumbnails() -> ViewerWindow {
        let ui = headless_window();
        ui.set_thumbnails(thumbnail_rows(2));
        ui
    }

    fn decoded_image() -> Arc<DecodedImage> {
        Arc::new(DecodedImage::new(vec![0; 8], 2, 1).unwrap())
    }

    #[test]
    fn image_row_done_sets_loaded_on_success() {
        let ui = window_with_thumbnails();
        let before = ui.get_thumbnails().row_data(0).unwrap();
        let done = image_row_done(
            ui.as_weak(),
            EpochCounter::new().current(),
            1,
            ViewerWindow::get_thumbnails,
            |_, _| panic!("success must not invoke the error handler"),
        );
        done(Ok(decoded_image()));
        let model = ui.get_thumbnails();
        let row = model.row_data(1).unwrap();
        assert!(row.loaded);
        assert!(!row.failed);
        assert_eq!(row.image.size().width, 2);
        assert_eq!(row.image.size().height, 1);
        assert_eq!(row.page, 1);
        assert_eq!(model.row_data(0).unwrap(), before);
    }

    #[test]
    fn image_row_done_uses_the_error_slot() {
        let ui = window_with_thumbnails();
        let before = ui.get_thumbnails().row_data(0).unwrap();
        let done = image_row_done(
            ui.as_weak(),
            EpochCounter::new().current(),
            1,
            ViewerWindow::get_thumbnails,
            |_, error| {
                assert!(matches!(error, BackendError::EmptyBook));
                Some(ImageSlot::Failed)
            },
        );
        done(Err(BackendError::EmptyBook));
        let model = ui.get_thumbnails();
        assert_eq!(model.row_data(1).unwrap().slot(), ImageSlot::Failed);
        assert_eq!(model.row_data(0).unwrap(), before);
    }

    #[test]
    fn image_row_done_with_none_leaves_the_row() {
        let ui = window_with_thumbnails();
        let before: Vec<_> = ui.get_thumbnails().iter().collect();
        let done = image_row_done(
            ui.as_weak(),
            EpochCounter::new().current(),
            1,
            ViewerWindow::get_thumbnails,
            |_, _| None,
        );
        done(Err(BackendError::EmptyBook));
        assert_eq!(ui.get_thumbnails().iter().collect::<Vec<_>>(), before);
    }

    #[test]
    fn image_row_done_ignores_a_stale_guard() {
        let ui = window_with_thumbnails();
        let epochs = EpochCounter::new();
        let done = image_row_done(
            ui.as_weak(),
            epochs.current(),
            1,
            ViewerWindow::get_thumbnails,
            |_, _| panic!("stale completion must not invoke the error handler"),
        );
        epochs.advance();
        ui.set_thumbnails(thumbnail_rows(2));
        let before: Vec<_> = ui.get_thumbnails().iter().collect();
        done(Ok(decoded_image()));
        assert_eq!(ui.get_thumbnails().iter().collect::<Vec<_>>(), before);
    }
}
