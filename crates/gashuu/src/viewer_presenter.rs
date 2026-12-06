use crate::empty_book::EmptyBookOutcome;
use crate::{
    finalize_empty_book_rejected, i18n, open_book, refresh_library_carousel, CarouselFocus,
    CarouselRefresh, ViewerWindow,
};
use crate::{
    page_loader::{PageController, PageSlot, SpreadDecodeRequest},
    slint_image::to_slint_image,
    thumbnail_strip::ThumbnailController,
    viewer_state::{SpreadCacheState, ViewerState},
    viewport::ViewportState,
};
use gashuu_core::{DecodedImage, ReadingDirection};
use slint::ComponentHandle;
use std::{cell::RefCell, rc::Rc};

/// Pushes spread images, status, scrubber, page jump and viewport geometry into the window.
#[derive(Clone)]
pub(crate) struct ViewerPresenter {
    state: Rc<RefCell<ViewerState>>,
    viewport: Rc<RefCell<ViewportState>>,
    pages: Rc<PageController>,
    localizer: Rc<i18n::Localizer>,
}

impl ViewerPresenter {
    pub(crate) fn new(
        state: Rc<RefCell<ViewerState>>,
        viewport: Rc<RefCell<ViewportState>>,
        pages: Rc<PageController>,
        localizer: Rc<i18n::Localizer>,
    ) -> Self {
        Self {
            state,
            viewport,
            pages,
            localizer,
        }
    }

    pub(crate) fn state(&self) -> &Rc<RefCell<ViewerState>> {
        &self.state
    }

    pub(crate) fn viewport(&self) -> &Rc<RefCell<ViewportState>> {
        &self.viewport
    }

    pub(crate) fn pages(&self) -> &Rc<PageController> {
        &self.pages
    }

    pub(crate) fn localizer(&self) -> &Rc<i18n::Localizer> {
        &self.localizer
    }

    pub(crate) fn clear_page_view(&self, ui: &ViewerWindow) {
        ui.set_leading_loading(false);
        ui.set_trailing_loading(false);
        ui.set_leading_page(slint::Image::default());
        ui.set_trailing_page(slint::Image::default());
        ui.set_single(true);
        self.viewport.borrow_mut().set_content(0.0, 0.0);
        self.apply_viewport(ui);
    }

    /// Reset the viewer after its book was closed without a replacement.
    pub(crate) fn clear_closed_book_view(&self, ui: &ViewerWindow, strip: &ThumbnailController) {
        debug_assert!(self.state.borrow().session().is_none());
        self.pages.reset_for_source();
        self.clear_page_view(ui);
        strip.clear();
        ui.set_current_book_name("".into());
        self.sync_page_chrome(ui);
    }

    /// Push the scrubber, page-jump text and strip highlight for the current state.
    fn sync_page_chrome(&self, ui: &ViewerWindow) {
        let state = self.state.borrow();
        // Keep the thumbnail-strip highlight in sync with the current spread's
        // leading page after every navigation/refresh.
        ui.set_current_index(crate::page_index::to_slint(state.index()));

        // Seed the scrubber chrome (1-based) from the current spread; `double` mirrors
        // whether it has a trailing page. Display-only — does NOT change the page body.
        let total = state.page_count();
        let current_1based = self.current_page_1based();
        ui.set_scrubber_total_pages(crate::page_index::count_to_slint(
            gashuu_core::PageCount::new(total),
        ));
        ui.set_scrubber_current_page(crate::page_index::to_slint(current_1based));
        // `preview_is_double` resolves the trailing page with the SAME layout as the body
        // (decode-free), so it's the exact "has a trailing page" predicate without decoding.
        let is_double = state.preview_is_double(state.index());
        ui.set_scrubber_double(is_double);
        ui.set_page_jump_text(format!("{}", current_1based).into());
    }

    pub(crate) fn apply_spread_geometry(
        &self,
        ui: &ViewerWindow,
        content_w: f32,
        content_h: f32,
        single: bool,
        failed_trailing_page: Option<usize>,
    ) {
        let loader = self.localizer.loader();
        let status = self.state.borrow().status_content();
        ui.set_single(single);
        let base_status = crate::i18n::dynamic::format_status(loader, &status);
        match failed_trailing_page {
            Some(failed) => ui.set_status_text(
                format!(
                    "{base_status}  {}",
                    crate::i18n::dynamic::page_unavailable(loader, failed)
                )
                .into(),
            ),
            None => ui.set_status_text(base_status.into()),
        }
        self.viewport.borrow_mut().set_content(content_w, content_h);
        self.apply_viewport(ui);
    }

    /// Push the current spread + status into the UI, then re-anchor the viewport to
    /// the new content size and push the resulting geometry.
    /// Call after releasing any mutable borrow of the viewer state.
    pub(crate) fn refresh(&self, ui: &ViewerWindow) {
        let state = self.state.borrow();
        let pages = &self.pages;
        let loader = self.localizer.loader();
        ui.set_rtl(matches!(state.reading_direction(), ReadingDirection::Rtl));
        match state.classify_spread(pages.backend()) {
            Some(slots) => {
                let leading_idx = slots.leading.0;
                let trailing_idx = slots.trailing.as_ref().map(|(index, _)| *index);
                pages.set_target(leading_idx, trailing_idx, slots.single);

                let leading_missing = slots.leading.1.is_none();
                let trailing_missing = slots
                    .trailing
                    .as_ref()
                    .is_some_and(|(_, decoded)| decoded.is_none());

                if !leading_missing && !trailing_missing {
                    let leading = slots.leading.1.as_ref().expect("checked HIT");
                    let trailing = slots
                        .trailing
                        .as_ref()
                        .and_then(|(_, decoded)| decoded.as_ref());
                    let (content_w, content_h) =
                        spread_content_size(leading, trailing.map(|img| img.as_ref()));
                    ui.set_leading_loading(false);
                    ui.set_trailing_loading(false);
                    pages.clear_dispatched_spread(leading_idx, trailing_idx);
                    apply_spread_images(
                        ui,
                        to_slint_image(leading),
                        trailing.map(|img| to_slint_image(img)),
                        slots.single,
                    );
                    self.apply_spread_geometry(ui, content_w, content_h, slots.single, None);
                } else {
                    ui.set_status_text(
                        crate::i18n::dynamic::format_status(loader, &state.status_content()).into(),
                    );
                    ui.set_single(slots.single);
                    ui.set_leading_page(slint::Image::default());
                    ui.set_trailing_page(slint::Image::default());
                    self.viewport.borrow_mut().set_content(0.0, 0.0);
                    self.apply_viewport(ui);
                    ui.set_leading_loading(leading_missing);
                    ui.set_trailing_loading(trailing_missing);
                    // Mounting the LoadingSlot perturbs PageView's TouchArea hit-testing (phantom
                    // `changed mouse-x`); suppress the pointer-reveal so chrome doesn't flip on MISS.
                    ui.invoke_arm_pointer_reveal_suppression();

                    if let Some(session) = state.session() {
                        pages.dispatch_spread(ui.as_weak(), session, spread_request(slots));
                    }
                }
            }
            None => {
                // Source loaded but empty (or none yet): clear and show single so the view
                // matches the status text ("No folder opened" / "Folder contains no images").
                ui.set_status_text(
                    crate::i18n::dynamic::format_status(loader, &state.status_content()).into(),
                );
                pages.clear_target();
                self.clear_page_view(ui);
            }
        }
        self.sync_page_chrome(ui);
    }

    /// Finalize an `open_book.apply_opened(request, result)` outcome on the UI — the headless use case
    /// returns data and this applies every Slint effect. On failure, set the localized
    /// error status; on success, refresh the viewer, rebuild the carousel when the
    /// open back-filled a page count (`count_changed`), launch thumbnails, and append
    /// each localized notice. The single place the carousel-open and bookmark-jump sites
    /// share this UI wiring, so the `OpenOutcome` match lives in exactly one spot.
    pub(crate) fn finalize_open(
        &self,
        ui: &ViewerWindow,
        thumbs: &ThumbnailController,
        deps: &CarouselRefresh,
        outcome: open_book::OpenOutcome,
    ) {
        let loader = deps.localizer.loader();
        match outcome {
            open_book::OpenOutcome::Error(error) => {
                ui.set_status_text(crate::i18n::dynamic::open_error(loader, &error).into());
            }
            open_book::OpenOutcome::Success {
                notices,
                count_changed,
            } => {
                self.pages.reset_for_source();
                self.refresh(ui);
                // On a page-count back-fill, rebuild the carousel preserving the ACTIVE filter
                // (moved out of the now-headless `OpenBookUseCase::run`). The chokepoint only
                // READS `visible_indices()`, so recompute the filter first.
                if count_changed {
                    {
                        let lib = deps.library.borrow();
                        deps.search.borrow_mut().recompute(&lib);
                    }
                    // Page-count refresh, NOT a filter change: never reset the carousel's
                    // focused index (matches the old open-coded path).
                    refresh_library_carousel(ui, deps, CarouselFocus::Keep);
                }
                thumbs.start(
                    ui.as_weak(),
                    self.state.borrow().session(),
                    self.state.borrow().page_count(),
                );
                for detail in crate::i18n::dynamic::format_notices(loader, &notices) {
                    let base = ui.get_status_text().to_string();
                    ui.set_status_text(format!("{base} \u{2014} {detail}").into());
                }
            }
            open_book::OpenOutcome::EmptyBookRejected {
                title,
                removed,
                save_error,
            } => {
                self.clear_closed_book_view(ui, thumbs);
                // Source opened cleanly but has zero pages: already removed + re-saved. This
                // arm does NOT switch screens (see the `enter_viewer` guard at the open sites).
                finalize_empty_book_rejected(
                    ui,
                    deps,
                    &EmptyBookOutcome {
                        title,
                        removed,
                        save_error,
                    },
                );
            }
        }
    }

    /// Returns the current 1-based page number (0 when no pages loaded).
    pub(crate) fn current_page_1based(&self) -> usize {
        let state = self.state.borrow();
        if state.page_count() == 0 {
            0
        } else {
            crate::page_index::display_number(state.index())
        }
    }

    /// Push the viewport's render geometry (content_x/y/w/h, logical px as `f32`)
    /// into the UI properties.
    pub(crate) fn apply_viewport(&self, ui: &ViewerWindow) {
        let (x, y, w, h) = self.viewport.borrow().geometry();
        ui.set_content_x(x);
        ui.set_content_y(y);
        ui.set_content_w(w);
        ui.set_content_h(h);
    }
}

pub(crate) fn apply_spread_images(
    ui: &ViewerWindow,
    leading: slint::Image,
    trailing: Option<slint::Image>,
    single: bool,
) {
    ui.set_leading_page(leading);
    if single {
        ui.set_trailing_page(slint::Image::default());
    } else {
        ui.set_trailing_page(trailing.unwrap_or_default());
    }
    ui.set_single(single);
}

fn spread_content_size(leading: &DecodedImage, trailing: Option<&DecodedImage>) -> (f32, f32) {
    match trailing {
        Some(trailing) => (
            (leading.width() + trailing.width()) as f32,
            leading.height().max(trailing.height()) as f32,
        ),
        None => (leading.width() as f32, leading.height() as f32),
    }
}

fn page_slot(index: usize, decoded: Option<std::sync::Arc<DecodedImage>>) -> PageSlot {
    PageSlot {
        index,
        missing: decoded.is_none(),
    }
}

fn spread_request(slots: SpreadCacheState) -> SpreadDecodeRequest {
    let leading = page_slot(slots.leading.0, slots.leading.1);
    match slots.trailing {
        Some((index, decoded)) => SpreadDecodeRequest::double(leading, page_slot(index, decoded)),
        None => SpreadDecodeRequest::single(leading),
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::{
        backend::{
            self,
            fake::{Call, FakeBackend},
        },
        cover_loader,
    };
    use gashuu_core::{Language, Library, Settings};
    fn presenter(pages: Rc<PageController>) -> ViewerPresenter {
        ViewerPresenter::new(
            Rc::new(RefCell::new(ViewerState::new())),
            Rc::new(RefCell::new(ViewportState::from_settings(
                &Settings::default(),
            ))),
            pages,
            Rc::new(i18n::Localizer::new(Language::En)),
        )
    }

    fn fixture() -> (ViewerWindow, ViewerPresenter, Rc<FakeBackend>) {
        let ui = cover_loader::test_window();
        let backend = FakeBackend::new();
        let viewer = presenter(Rc::new(PageController::new(backend.clone())));
        (ui, viewer, backend)
    }

    fn decodes(backend: &FakeBackend) -> Vec<Call> {
        backend
            .calls()
            .into_iter()
            .filter(|call| matches!(call, Call::DecodeSpread(..)))
            .collect()
    }

    #[test]
    fn refresh_without_a_book_clears_the_view_and_seeds_the_scrubber() {
        let (ui, viewer, backend) = fixture();
        ui.set_single(false);
        ui.set_page_jump_text("9".into());
        viewer.refresh(&ui);
        assert!(ui.get_single());
        assert_eq!(ui.get_scrubber_total_pages(), 0);
        assert_eq!(ui.get_scrubber_current_page(), 0);
        assert_eq!(ui.get_page_jump_text(), "0");
        assert!(decodes(&backend).is_empty());
    }

    #[test]
    fn refresh_on_a_miss_shows_loading_and_dispatches_once() {
        let (ui, viewer, backend) = fixture();
        viewer.state().borrow_mut().install_test_book(4);
        let s = viewer.state().borrow().session().unwrap();
        viewer.refresh(&ui);
        viewer.refresh(&ui);
        assert_eq!(decodes(&backend), vec![Call::DecodeSpread(s, 0, None)]);
        assert!(ui.get_leading_loading());
        assert_eq!(ui.get_scrubber_total_pages(), 4);
        assert_eq!(ui.get_page_jump_text(), "1");
    }

    #[test]
    fn refresh_on_a_hit_applies_images_and_content_geometry() {
        let (ui, viewer, backend) = fixture();
        viewer.state().borrow_mut().install_test_book(4);
        let s = viewer.state().borrow().session().unwrap();
        viewer.viewport().borrow_mut().resize(100.0, 100.0);
        backend.set_cached(
            s,
            0,
            std::sync::Arc::new(DecodedImage::new(vec![0; 32], 4, 2).unwrap()),
        );
        viewer.refresh(&ui);
        assert!(!ui.get_leading_loading());
        assert_eq!(ui.get_leading_page().size().to_array(), [4, 2]);
        assert!(ui.get_content_w() > 0.0);
        assert!(decodes(&backend).is_empty());
    }

    #[test]
    fn current_page_1based_is_zero_without_pages() {
        let (_, viewer, _) = fixture();
        assert_eq!(viewer.current_page_1based(), 0);
        viewer.state().borrow_mut().install_test_book(4);
        viewer.state().borrow_mut().jump_to(2);
        assert_eq!(viewer.current_page_1based(), 3);
    }

    fn populated_viewer(ui: &ViewerWindow) -> (Rc<PageController>, ThumbnailController) {
        let backend = backend::fake::FakeBackend::new();
        let pages = PageController::new(backend.clone());
        let strip = ThumbnailController::new(ui, backend.clone());
        strip.start(ui.as_weak(), Some(backend.new_session()), 3);
        let image = slint::Image::from_rgba8(slint::SharedPixelBuffer::new(2, 1));
        ui.set_leading_page(image.clone());
        ui.set_trailing_page(image);
        ui.set_leading_loading(true);
        ui.set_trailing_loading(true);
        ui.set_current_book_name("Book".into());
        ui.set_scrubber_total_pages(3);
        ui.set_scrubber_current_page(2);
        ui.set_page_jump_text("2".into());
        ui.set_current_index(1);
        ui.set_scrubber_double(true);
        pages.set_target(1, Some(2), false);
        assert!(pages.reserve_dispatch(1));
        (Rc::new(pages), strip)
    }

    #[test]
    fn closing_the_open_book_clears_the_viewer() {
        use slint::Model;
        let ui = cover_loader::test_window();
        let (pages, strip) = populated_viewer(&ui);
        let viewer = presenter(pages.clone());
        ui.set_status_text("Library notice".into());

        viewer.clear_closed_book_view(&ui, &strip);

        assert_eq!(ui.get_thumbnails().row_count(), 0);
        assert_eq!(ui.get_leading_page().size().to_array(), [0, 0]);
        assert_eq!(ui.get_trailing_page().size().to_array(), [0, 0]);
        assert!(!ui.get_leading_loading());
        assert!(!ui.get_trailing_loading());
        assert_eq!(ui.get_current_book_name(), "");
        assert_eq!(ui.get_scrubber_total_pages(), 0);
        assert_eq!(ui.get_scrubber_current_page(), 0);
        assert_eq!(ui.get_page_jump_text(), "0");
        assert_eq!(ui.get_current_index(), 0);
        assert!(!ui.get_scrubber_double());
        assert!(pages.reserve_dispatch(1));
        assert_eq!(ui.get_status_text(), "Library notice");
    }

    #[test]
    fn empty_book_rejection_clears_the_previous_books_viewer() {
        use slint::Model;
        let ui = cover_loader::test_window();
        let (pages, strip) = populated_viewer(&ui);
        let settings = Rc::new(RefCell::new(Settings::default()));
        let deps = CarouselRefresh {
            library: Rc::new(RefCell::new(Library::new())),
            library_store: Rc::new(None),
            covers: Rc::new(cover_loader::CoverController::new(
                backend::fake::FakeBackend::new(),
                settings,
            )),
            search: Default::default(),
            selection: Default::default(),
            localizer: Rc::new(i18n::Localizer::new(gashuu_core::Language::En)),
        };

        presenter(pages).finalize_open(
            &ui,
            &strip,
            &deps,
            open_book::OpenOutcome::EmptyBookRejected {
                title: "E".into(),
                removed: false,
                save_error: None,
            },
        );

        assert_eq!(ui.get_thumbnails().row_count(), 0);
        assert_eq!(ui.get_leading_page().size().to_array(), [0, 0]);
    }
}
