//! Tracks in-flight spread requests and applies the current target's pages together.

use crate::backend::{BookBackend, SessionId, SpreadPages};
use crate::page_index;
use crate::slint_image::to_slint_image;
use crate::ui_marshal::{ui_done, Epoch, EpochCounter};
use crate::viewer_presenter::apply_spread_images;
use crate::ViewerWindow;
use gashuu_core::{DecodedImage, Spread};
use std::cell::RefCell;
use std::collections::HashSet;
#[cfg(not(target_arch = "wasm32"))]
use std::marker::PhantomData;
use std::rc::Rc;
#[cfg(test)]
use std::sync::Arc;

/// Owns viewer page-decode dispatch bookkeeping.
///
/// `dispatched` is deliberately UI-thread-only state: it prevents duplicate
/// decode dispatches for a page while a result is in flight, and handlers clear
/// it when the corresponding scalar callback is applied.
pub struct PageController {
    epoch: EpochCounter,
    dispatched: RefCell<HashSet<usize>>,
    target: RefCell<Option<Spread>>,
    #[cfg(not(target_arch = "wasm32"))]
    _ui_thread: PhantomData<Rc<()>>,
    backend: Rc<dyn BookBackend>,
}

/// Per-page data for a spread in reading order.
/// The trailing slot exists exactly when the spread is double.
#[derive(Debug, Clone)]
pub(crate) struct SpreadSlots<T> {
    spread: Spread,
    leading: T,
    trailing: Option<T>,
}

impl<T> SpreadSlots<T> {
    pub(crate) fn new(spread: Spread, mut value: impl FnMut(usize) -> T) -> Self {
        let leading = value(spread.leading());
        let trailing = spread.trailing().map(value);
        Self {
            spread,
            leading,
            trailing,
        }
    }
    pub(crate) fn spread(&self) -> Spread {
        self.spread
    }
    pub(crate) fn is_single(&self) -> bool {
        !self.spread.is_double()
    }
    pub(crate) fn leading(&self) -> (usize, &T) {
        (self.spread.leading(), &self.leading)
    }
    pub(crate) fn trailing(&self) -> Option<(usize, &T)> {
        self.spread.trailing().zip(self.trailing.as_ref())
    }
    pub(crate) fn map<U>(self, mut f: impl FnMut(usize, T) -> U) -> SpreadSlots<U> {
        SpreadSlots {
            spread: self.spread,
            leading: f(self.spread.leading(), self.leading),
            trailing: self
                .spread
                .trailing()
                .zip(self.trailing)
                .map(|(i, v)| f(i, v)),
        }
    }
}

impl PageController {
    pub fn new(backend: Rc<dyn BookBackend>) -> Self {
        Self {
            backend,
            epoch: EpochCounter::new(),
            dispatched: RefCell::default(),
            target: RefCell::default(),
            #[cfg(not(target_arch = "wasm32"))]
            _ui_thread: PhantomData,
        }
    }
    pub(crate) fn backend(&self) -> &dyn BookBackend {
        self.backend.as_ref()
    }

    /// Current generation.
    pub fn current_epoch(&self) -> Epoch {
        self.epoch.current().epoch()
    }

    /// Start a fresh page-result generation and clear all dispatch reservations.
    ///
    /// Use this when the currently targeted spread/source changes and late
    /// marshals from the previous generation must be ignored.
    pub fn begin_generation(&self) -> Epoch {
        self.dispatched.borrow_mut().clear();
        self.epoch.advance().epoch()
    }

    /// Reset the controller for a different opened book/source.
    ///
    /// Opening a new source must both clear dispatch dedup state and advance the
    /// epoch so any late marshals from the previous book are dropped.
    pub fn reset_for_source(&self) -> Epoch {
        *self.target.borrow_mut() = None;
        self.begin_generation()
    }

    /// Set the currently targeted spread, advancing the epoch on a real target
    /// change so late decode marshals from the previous spread are dropped.
    pub(crate) fn set_target(&self, next: Spread) -> Epoch {
        let mut target = self.target.borrow_mut();
        if target.as_ref() == Some(&next) {
            return self.current_epoch();
        }
        *target = Some(next);
        drop(target);
        self.begin_generation()
    }

    /// Clear the current target and advance the epoch once if a spread was
    /// active. Used when the viewer has no displayable source.
    pub fn clear_target(&self) -> Epoch {
        let had_target = self.target.borrow_mut().take().is_some();
        if had_target {
            self.begin_generation()
        } else {
            self.dispatched.borrow_mut().clear();
            self.current_epoch()
        }
    }

    /// Reserve `index` for async decode.
    ///
    /// Returns `true` only for the first reservation while the page is in flight;
    /// callers should dispatch only when this returns `true`.
    pub fn reserve_dispatch(&self, index: usize) -> bool {
        self.dispatched.borrow_mut().insert(index)
    }

    /// Clear the reservations for a completed spread.
    pub fn clear_dispatched_spread(&self, leading_idx: usize, trailing_idx: Option<usize>) {
        let mut dispatched = self.dispatched.borrow_mut();
        dispatched.remove(&leading_idx);
        if let Some(trailing_idx) = trailing_idx {
            dispatched.remove(&trailing_idx);
        }
    }

    /// Reserve each missing spread slot independently.
    ///
    /// `blocked_by_in_flight` is true only when there was MISS work requested
    /// but every missing page was already reserved by an earlier dispatch.
    pub fn reserve_missing_slots(
        &self,
        leading_idx: usize,
        leading_missing: bool,
        trailing: Option<(usize, bool)>,
    ) -> DispatchStatus {
        let mut status = DispatchStatus::default();
        let mut requested_missing = false;

        if leading_missing {
            requested_missing = true;
            status.leading_reserved = self.reserve_dispatch(leading_idx);
        }
        if let Some((trailing_idx, true)) = trailing {
            requested_missing = true;
            status.trailing_reserved = self.reserve_dispatch(trailing_idx);
        }

        status.blocked_by_in_flight = requested_missing && !status.any_reserved();
        status
    }

    /// Dispatch an atomic spread decode for any cache-missing slots.
    pub(crate) fn dispatch_spread(
        &self,
        ui_weak: slint::Weak<ViewerWindow>,
        session: SessionId,
        request: SpreadSlots<bool>,
    ) -> DispatchStatus {
        let (leading_idx, leading_missing) = request.leading();
        let trailing = request.trailing().map(|(index, missing)| (index, *missing));
        let status = self.reserve_missing_slots(leading_idx, *leading_missing, trailing);

        if !status.any_reserved() {
            return status;
        }

        self.backend.decode_spread(
            session,
            leading_idx,
            trailing.map(|(index, _)| index),
            ui_done(ui_weak, self.epoch.current(), move |ui, pages| {
                finish_decode_spread(ui, pages, request.is_single())
            }),
        );
        status
    }
}

/// Result of a dispatch attempt.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct DispatchStatus {
    pub leading_reserved: bool,
    pub trailing_reserved: bool,
    pub blocked_by_in_flight: bool,
}

impl DispatchStatus {
    pub fn any_reserved(self) -> bool {
        self.leading_reserved || self.trailing_reserved
    }
}

fn finish_decode_spread(ui: &ViewerWindow, pages: SpreadPages, requested_single: bool) {
    let (leading_idx, leading) = pages.leading;
    let trailing = pages.trailing;
    let leading = match leading {
        Ok(leading) => leading,
        Err(e) => {
            tracing::error!(index = leading_idx, error = %e, "failed to decode leading page");
            if let Some((trailing_idx, Err(e))) = &trailing {
                tracing::error!(index = trailing_idx, error = %e, "failed to decode trailing page");
            }
            ui.invoke_page_decode_error(
                page_index::to_slint(leading_idx),
                page_index::to_slint(leading_idx),
                page_index::optional_to_slint(trailing.as_ref().map(|(index, _)| *index)),
            );
            return;
        }
    };

    let (trailing_idx, trailing, failed_trailing_page) = match trailing {
        Some((trailing_idx, Ok(trailing))) => (Some(trailing_idx), Some(trailing), None),
        Some((trailing_idx, Err(e))) => {
            tracing::error!(index = trailing_idx, error = %e, "failed to decode trailing page");
            (Some(trailing_idx), None, Some(trailing_idx))
        }
        None => (None, None, None),
    };
    let final_single = requested_single || trailing.is_none();

    let (content_w, content_h) = spread_content_size(&leading, trailing.as_deref());
    let leading = to_slint_image(&leading);
    let trailing = trailing.as_deref().map(to_slint_image);
    apply_spread_images(ui, leading, trailing, final_single);
    ui.invoke_spread_anchored(
        content_w,
        content_h,
        final_single,
        page_index::optional_to_slint(failed_trailing_page),
        page_index::to_slint(leading_idx),
        page_index::optional_to_slint(trailing_idx),
    );
}

pub(crate) fn spread_content_size(
    leading: &DecodedImage,
    trailing: Option<&DecodedImage>,
) -> (f32, f32) {
    match trailing {
        Some(trailing) => (
            leading.width().saturating_add(trailing.width()) as f32,
            leading.height().max(trailing.height()) as f32,
        ),
        None => (leading.width() as f32, leading.height() as f32),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::fake::{Call, FakeBackend};
    use crate::backend::BackendError;
    use proptest::prelude::*;
    use slint::ComponentHandle;
    use std::cell::RefCell;

    #[test]
    fn spread_content_size_cases() {
        let leading = image(100, 200);
        let trailing = image(50, 300);
        assert_eq!(spread_content_size(&leading, None), (100.0, 200.0));
        assert_eq!(
            spread_content_size(&leading, Some(&trailing)),
            (150.0, 300.0)
        );
    }

    fn spread(index: usize, double: bool) -> Spread {
        use gashuu_core::{CoverMode, PageCount, SpreadMode, SpreadNavigation};
        let mut nav = SpreadNavigation::new(
            if double {
                SpreadMode::Double
            } else {
                SpreadMode::Single
            },
            CoverMode::Paired,
        );
        nav.set_page_count(PageCount::new(10));
        nav.jump_to(index);
        nav.spread().unwrap()
    }

    #[test]
    fn spread_slots_new_follows_the_spread() {
        use gashuu_core::{CoverMode, PageCount, SpreadMode, SpreadNavigation};
        let mut nav = SpreadNavigation::new(SpreadMode::Double, CoverMode::Standalone);
        nav.set_page_count(PageCount::new(6));
        let slots = SpreadSlots::new(nav.spread().unwrap(), |i| i * 10);
        assert_eq!(slots.leading(), (0, &0));
        assert_eq!(slots.trailing(), None);
        assert!(slots.is_single());
        nav.next();
        let slots = SpreadSlots::new(nav.spread().unwrap(), |i| i * 10);
        assert_eq!(slots.leading(), (1, &10));
        assert_eq!(slots.trailing(), Some((2, &20)));
        assert!(!slots.is_single());
    }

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

    #[derive(Clone, Debug)]
    enum DispatchOp {
        Reserve(usize),
        Clear(usize),
        SetTarget(usize, Option<usize>),
        ResetSource,
    }

    proptest! {
        #[test]
        fn dispatch_reservations_match_the_active_target_epoch(
            ops in proptest::collection::vec(
                prop_oneof![
                    (0usize..6).prop_map(DispatchOp::Reserve),
                    (0usize..6).prop_map(DispatchOp::Clear),
                    (0usize..3, proptest::option::of(0usize..3))
                        .prop_map(|(leading, trailing)| DispatchOp::SetTarget(leading, trailing)),
                    Just(DispatchOp::ResetSource),
                ],
                0..=40,
            ),
        ) {
            let controller = PageController::new(FakeBackend::new());
            let mut reserved = HashSet::new();
            let mut target = None;
            let mut changes = 0;
            prop_assert_eq!(controller.current_epoch().get(), 1 + changes);
            for op in ops {
                match op {
                    DispatchOp::Reserve(page) => {
                        prop_assert_eq!(controller.reserve_dispatch(page), reserved.insert(page));
                    }
                    DispatchOp::Clear(page) => {
                        controller.clear_dispatched_spread(page, None);
                        reserved.remove(&page);
                    }
                    DispatchOp::SetTarget(leading, trailing) => {
                        let next = spread(leading, trailing.is_some());
                        if target != Some(next) {
                            changes += 1;
                            reserved.clear();
                            target = Some(next);
                        }
                        prop_assert_eq!(controller.set_target(next).get(), 1 + changes);
                    }
                    DispatchOp::ResetSource => {
                        changes += 1;
                        target = None;
                        reserved.clear();
                        prop_assert_eq!(controller.reset_for_source().get(), 1 + changes);
                    }
                }
                prop_assert_eq!(controller.current_epoch().get(), 1 + changes);
                prop_assert_eq!(&*controller.dispatched.borrow(), &reserved);
            }
        }
    }

    #[test]
    fn spread_reservation_still_reserves_new_partner_when_one_slot_is_in_flight() {
        let controller = PageController::new(FakeBackend::new());
        assert!(controller.reserve_dispatch(4));

        let status = controller.reserve_missing_slots(4, true, Some((5, true)));

        assert!(!status.leading_reserved);
        assert!(status.trailing_reserved);
        assert!(!status.blocked_by_in_flight);
        assert!(controller.dispatched.borrow().contains(&4));
        assert!(controller.dispatched.borrow().contains(&5));
    }

    #[test]
    fn target_changes_advance_epoch_and_clear_dispatches() {
        let controller = PageController::new(FakeBackend::new());
        let epoch = controller.current_epoch();

        let first = controller.set_target(spread(1, false));
        assert_ne!(first, epoch);
        assert_eq!(controller.set_target(spread(1, false)), first);

        assert!(controller.reserve_dispatch(1));
        let second = controller.set_target(spread(2, true));

        assert_ne!(second, first);
        assert!(!controller.dispatched.borrow().contains(&1));
    }

    #[test]
    fn dispatch_spread_requests_both_indices_once() {
        let ui = headless_window();
        let backend = FakeBackend::new();
        let pages = PageController::new(backend.clone());
        let session = backend.new_session();
        let request = SpreadSlots::new(spread(0, true), |_| true);
        assert!(pages
            .dispatch_spread(ui.as_weak(), session, request.clone())
            .any_reserved());
        assert!(
            pages
                .dispatch_spread(ui.as_weak(), session, request)
                .blocked_by_in_flight
        );
        assert_eq!(
            backend.calls(),
            vec![Call::DecodeSpread(session, 0, Some(1))]
        );
    }

    #[test]
    fn stale_spread_done_is_ignored() {
        let ui = headless_window();
        let errors = capture_decode_errors(&ui);
        let anchor = capture_anchor(&ui);

        let backend = FakeBackend::new();
        let pages = PageController::new(backend.clone());
        let epoch = pages.set_target(spread(0, false));
        pages.dispatch_spread(
            ui.as_weak(),
            backend.new_session(),
            SpreadSlots::new(spread(0, false), |_| true),
        );
        assert!(pages.set_target(spread(1, false)).get() > epoch.get());
        assert!(pages.reserve_dispatch(1));
        backend.complete_spread(
            0,
            SpreadPages {
                leading: (0, Err(BackendError::EmptyBook)),
                trailing: None,
            },
        );
        assert!(errors.borrow().is_empty());
        assert_eq!(*anchor.borrow(), None);
        assert!(pages.dispatched.borrow().contains(&1));
        assert!(!pages.dispatched.borrow().contains(&0));
    }

    #[test]
    fn current_spread_leading_error_reports_page_index() {
        let ui = headless_window();
        let errors = capture_decode_errors(&ui);

        let backend = FakeBackend::new();
        let pages = PageController::new(backend.clone());
        pages.set_target(spread(3, false));
        pages.dispatch_spread(
            ui.as_weak(),
            backend.new_session(),
            SpreadSlots::new(spread(3, false), |_| true),
        );
        backend.complete_spread(
            0,
            SpreadPages {
                leading: (3, Err(BackendError::EmptyBook)),
                trailing: None,
            },
        );

        assert_eq!(errors.borrow().as_slice(), &[(3, 3, -1)]);
    }

    type Anchor = (f32, f32, bool, i32, i32, i32);

    fn capture_anchor(ui: &ViewerWindow) -> Rc<RefCell<Option<Anchor>>> {
        let anchor = Rc::new(RefCell::new(None));
        ui.on_spread_anchored({
            let anchor = Rc::clone(&anchor);
            move |w, h, single, failed, leading, trailing| {
                *anchor.borrow_mut() = Some((w, h, single, failed, leading, trailing));
            }
        });
        anchor
    }

    fn capture_decode_errors(ui: &ViewerWindow) -> Rc<RefCell<Vec<(i32, i32, i32)>>> {
        let errors = Rc::new(RefCell::new(Vec::new()));
        ui.on_page_decode_error({
            let errors = Rc::clone(&errors);
            move |failed, leading, trailing| errors.borrow_mut().push((failed, leading, trailing))
        });
        errors
    }

    fn image(w: u32, h: u32) -> Arc<DecodedImage> {
        Arc::new(DecodedImage::new(vec![0; (w * h * 4) as usize], w, h).unwrap())
    }

    fn dispatch_double(ui: &ViewerWindow, backend: &FakeBackend, pages: &PageController) {
        pages.set_target(spread(4, true));
        pages.dispatch_spread(
            ui.as_weak(),
            backend.new_session(),
            SpreadSlots::new(spread(4, true), |_| true),
        );
    }

    #[test]
    fn single_page_anchor_reports_its_own_size() {
        let ui = headless_window();
        let anchor = capture_anchor(&ui);

        let backend = FakeBackend::new();
        let pages = PageController::new(backend.clone());
        pages.set_target(spread(0, false));
        pages.dispatch_spread(
            ui.as_weak(),
            backend.new_session(),
            SpreadSlots::new(spread(0, false), |_| true),
        );
        backend.complete_spread(
            0,
            SpreadPages {
                leading: (0, Ok(image(3, 5))),
                trailing: None,
            },
        );

        assert_eq!(*anchor.borrow(), Some((3.0, 5.0, true, -1, 0, -1)));
    }

    #[test]
    fn double_spread_anchor_sums_widths_and_takes_max_height() {
        let ui = headless_window();
        let anchor = capture_anchor(&ui);
        let backend = FakeBackend::new();
        let pages = PageController::new(backend.clone());
        dispatch_double(&ui, &backend, &pages);
        backend.complete_spread(
            0,
            SpreadPages {
                leading: (4, Ok(image(3, 5))),
                trailing: Some((5, Ok(image(2, 7)))),
            },
        );

        assert_eq!(*anchor.borrow(), Some((5.0, 7.0, false, -1, 4, 5)));
    }

    #[test]
    fn leading_failure_reports_the_whole_spread() {
        let ui = headless_window();
        let errors = capture_decode_errors(&ui);
        let anchor = capture_anchor(&ui);
        let backend = FakeBackend::new();
        let pages = PageController::new(backend.clone());
        dispatch_double(&ui, &backend, &pages);
        backend.complete_spread(
            0,
            SpreadPages {
                leading: (4, Err(BackendError::EmptyBook)),
                trailing: Some((5, Ok(image(2, 7)))),
            },
        );

        assert_eq!(errors.borrow().as_slice(), &[(4, 4, 5)]);
        assert_eq!(*anchor.borrow(), None);
    }

    #[test]
    fn both_failures_report_once() {
        let ui = headless_window();
        let errors = capture_decode_errors(&ui);
        let backend = FakeBackend::new();
        let pages = PageController::new(backend.clone());
        dispatch_double(&ui, &backend, &pages);
        backend.complete_spread(
            0,
            SpreadPages {
                leading: (4, Err(BackendError::EmptyBook)),
                trailing: Some((5, Err(BackendError::EmptyBook))),
            },
        );

        assert_eq!(errors.borrow().as_slice(), &[(4, 4, 5)]);
    }

    #[test]
    fn failed_trailing_page_degrades_to_single_and_names_the_page() {
        let ui = headless_window();
        let anchor = capture_anchor(&ui);
        let errors = capture_decode_errors(&ui);
        let backend = FakeBackend::new();
        let pages = PageController::new(backend.clone());
        dispatch_double(&ui, &backend, &pages);
        backend.complete_spread(
            0,
            SpreadPages {
                leading: (4, Ok(image(3, 5))),
                trailing: Some((5, Err(BackendError::EmptyBook))),
            },
        );

        assert_eq!(*anchor.borrow(), Some((3.0, 5.0, true, 5, 4, 5)));
        assert!(errors.borrow().is_empty());
    }
}
