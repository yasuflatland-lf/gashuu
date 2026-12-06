use super::report_save_error;
use crate::image_slot::ImageSlot;
use crate::keymap::{map_key, KeyCommand};
use crate::page_index;
use crate::page_jump::parse_page_jump;
use crate::screen_nav::ScreenNav;
use crate::stores::PersistenceContext;
use crate::thumbnail_strip::thumbnail_slot_at;
use crate::ui_marshal::with_ui;
use crate::viewer_presenter::ViewerPresenter;
use crate::viewer_state::scrub_fraction_to_page;
use crate::{ViewModeRoute, ViewerWindow};
use gashuu_core::FitMode;
use slint::ComponentHandle;

/// Registers the viewer input callbacks (thumbnails, page jump, chrome reveal, scrubber, thumbnail-strip toggle) onto `ui`.
/// Wiring dependencies follow the Wiring contexts section in docs/conventions.md.
pub(crate) fn wire_viewer_input_handlers(ui: &ViewerWindow, viewer: &ViewerPresenter) {
    // Async page-decode bridge: `page_loader` applies images on the event loop, then
    // invokes this scalar callback so the UI-thread viewport/localizer update geometry.
    {
        let viewer = viewer.clone();
        let ui_weak = ui.as_weak();
        ui.on_spread_anchored(
            move |content_w, content_h, single, trailing_failed, leading_idx, trailing_idx| {
                with_ui(&ui_weak, |ui| {
                    let leading = page_index::from_slint(leading_idx).unwrap_or_default();
                    let trailing = page_index::from_slint(trailing_idx);
                    viewer.pages().clear_dispatched_spread(leading, trailing);
                    ui.set_leading_loading(false);
                    ui.set_trailing_loading(false);
                    // Unmounting the LoadingSlot perturbs PageView's TouchArea hit-testing
                    // (see the presenter's cache-miss path); suppress the phantom pointer-reveal on decode finish.
                    ui.invoke_arm_pointer_reveal_suppression();
                    let failed = page_index::from_slint(trailing_failed);
                    viewer.apply_spread_geometry(&ui, content_w, content_h, single, failed);
                })
            },
        );
    }

    // Decode failures are surfaced only through this async callback. The worker
    // logs the concrete errors before sending the failed page and spread indices.
    {
        let viewer = viewer.clone();
        let ui_weak = ui.as_weak();
        ui.on_page_decode_error(move |failed, leading_idx, trailing_idx| {
            with_ui(&ui_weak, |ui| {
                let leading = page_index::from_slint(leading_idx).unwrap_or_default();
                let trailing = page_index::from_slint(trailing_idx);
                viewer.pages().clear_dispatched_spread(leading, trailing);
                let page = page_index::from_slint(failed).unwrap_or_default();
                ui.set_status_text(
                    crate::i18n::dynamic::page_decode_error(viewer.localizer().loader(), page)
                        .into(),
                );
                viewer.clear_page_view(&ui);
                // clear_page_view unmounts the LoadingSlot, perturbing PageView's TouchArea
                // hit-testing; suppress the phantom pointer-reveal (mirrors on_spread_anchored).
                ui.invoke_arm_pointer_reveal_suppression();
            })
        });
    }

    // Thumbnail click: jump to the clicked page's spread, refresh, then restore
    // focus to the page area so keyboard navigation keeps working.
    {
        let viewer = viewer.clone();
        let ui_weak = ui.as_weak();
        ui.on_thumbnail_clicked(move |page| {
            with_ui(&ui_weak, |ui| {
                let Some(page) = page_index::from_slint(page) else {
                    return;
                };
                if viewer.state().borrow_mut().jump_to(page) {
                    viewer.refresh(&ui);
                }
                ui.invoke_focus_pages();
            })
        });
    }

    // On invalid or no-op input the field snaps back to the current page; this
    // is the feedback mechanism instead of a visible error message.
    {
        let viewer = viewer.clone();
        let ui_weak = ui.as_weak();
        ui.on_page_jump_request(move |text: slint::SharedString| {
            with_ui(&ui_weak, |ui| {
                let Some(total) = viewer.state().borrow().page_count() else {
                    return;
                };
                let did_jump = if let Some(page_0based) = parse_page_jump(text.as_str(), total) {
                    let moved = viewer.state().borrow_mut().jump_to(page_0based);
                    if moved {
                        viewer.refresh(&ui);
                        // Belt-and-suspenders: if refresh gains an early-return path,
                        // the field still shows the canonical post-jump page.
                        ui.set_page_jump_text(
                            format!("{}", {
                                let state = viewer.state().borrow();
                                state
                                    .page_count()
                                    .map_or(0, |_| page_index::display_number(state.index()))
                            })
                            .into(),
                        );
                    }
                    moved
                } else {
                    tracing::debug!(input = %text, "page_jump: invalid input, restoring");
                    false
                };
                if !did_jump {
                    ui.set_page_jump_text(
                        format!("{}", {
                            let state = viewer.state().borrow();
                            state
                                .page_count()
                                .map_or(0, |_| page_index::display_number(state.index()))
                        })
                        .into(),
                    );
                }
                ui.invoke_focus_pages();
            })
        });
    }

    // Page-jump cancel: restore the field to the current page.
    {
        let viewer = viewer.clone();
        let ui_weak = ui.as_weak();
        ui.on_page_jump_cancel(move || {
            with_ui(&ui_weak, |ui| {
                ui.set_page_jump_text(
                    format!("{}", {
                        let state = viewer.state().borrow();
                        state
                            .page_count()
                            .map_or(0, |_| page_index::display_number(state.index()))
                    })
                    .into(),
                );
                ui.invoke_focus_pages();
            })
        });
    }

    // Reveal the auto-hiding chrome and re-arm its idle-fade. Fired on mouse-move over
    // the page and on scrubber drag (arrow turns reveal via the `nav` handler below).
    {
        let ui_weak = ui.as_weak();
        ui.on_reveal_chrome(move || {
            with_ui(&ui_weak, |ui| {
                ui.invoke_reveal_chrome_now();
            })
        });
    }

    // Drag preview: update ONLY the popover thumbnails + counter; the page body is
    // unchanged until commit (spec decision 11). Thumbnails from the existing model, no decode.
    {
        let viewer = viewer.clone();
        let ui_weak = ui.as_weak();
        ui.on_scrub_preview(move |frac| {
            with_ui(&ui_weak, |ui| {
                let Some(total) = viewer.state().borrow().page_count() else {
                    return;
                };
                // Single source of rounding: resolve the knob fraction to a 0-based page via
                // `scrub_fraction_to_page` (clamp, RTL inversion, round-half-up).
                let lead = scrub_fraction_to_page(
                    frac,
                    total.get(),
                    viewer.state().borrow().reading_direction(),
                );
                // Resolve the exact spread the commit path would land on through the same
                // pairing authority used by the page body.
                let Some(spread) = viewer.state().borrow().preview_spread(lead) else {
                    return;
                };
                ui.set_scrubber_double(spread.is_double());
                // Pull thumbnail state (image + loaded/failed flags) from the existing model
                // (no decode) so the popover renders the loading/failed placeholder, not blank.
                let model = ui.get_thumbnails();
                let (image, loaded, failed) =
                    thumbnail_slot_at(&model, spread.leading()).into_parts();
                ui.set_scrubber_preview_a(image);
                ui.set_scrubber_preview_a_loaded(loaded);
                ui.set_scrubber_preview_a_failed(failed);
                let (image, loaded, failed) = match spread.trailing() {
                    Some(trail) => thumbnail_slot_at(&model, trail),
                    None => ImageSlot::Loading,
                }
                .into_parts();
                ui.set_scrubber_preview_b(image);
                ui.set_scrubber_preview_b_loaded(loaded);
                ui.set_scrubber_preview_b_failed(failed);
                // Keep the chrome visible during the drag.
                ui.invoke_reveal_chrome_now();
            })
        });
    }

    // Commit on release: jump to the spread containing the released page, then
    // refresh (which re-seeds the scrubber + counter to the committed spread).
    {
        let viewer = viewer.clone();
        let ui_weak = ui.as_weak();
        ui.on_scrub_commit(move |frac| {
            with_ui(&ui_weak, |ui| {
                // Single source of rounding: resolve the release fraction to a page via
                // `scrub_fraction_to_page` (same helper as preview), then jump.
                let total = viewer
                    .state()
                    .borrow()
                    .page_count()
                    .map_or(0, gashuu_core::PageCount::get);
                let page = scrub_fraction_to_page(
                    frac,
                    total,
                    viewer.state().borrow().reading_direction(),
                );
                // Refresh unconditionally: unlike the nav handler, a scrub commit always
                // re-seeds the scrubber + counter, even when the jump is a no-op.
                let _moved = viewer.state().borrow_mut().jump_to(page);
                viewer.refresh(&ui);
                ui.invoke_focus_pages();
            })
        });
    }

    // Toggle the thumbnail strip. No refresh needed: showing/hiding it changes PageView's
    // height, which auto-fires the existing `viewport-resized` wiring.
    {
        let ui_weak = ui.as_weak();
        ui.on_toggle_thumbnails(move || {
            with_ui(&ui_weak, |ui| {
                ui.set_show_thumbnails(!ui.get_show_thumbnails());
            })
        });
    }
}

/// Registers the viewport geometry callbacks (resize, zoom, pan) onto `ui`.
/// Wiring dependencies follow the Wiring contexts section in docs/conventions.md.
pub(crate) fn wire_viewport_handlers(ui: &ViewerWindow, viewer: &ViewerPresenter) {
    // Zoom/pan callbacks from PageView: update ViewportState, then re-push geometry.
    // Borrow rule: release `borrow_mut()` before `apply_viewport`, which borrows the viewport itself.
    {
        let viewer = viewer.clone();
        let ui_weak = ui.as_weak();
        ui.on_viewport_resized(move |w, h| {
            with_ui(&ui_weak, |ui| {
                viewer.viewport().borrow_mut().resize(w, h);
                viewer.apply_viewport(&ui);
            })
        });
    }
    {
        let viewer = viewer.clone();
        // Drag start: snapshot the current offset; no geometry change yet.
        ui.on_begin_pan(move || {
            viewer.viewport().borrow_mut().begin_pan();
        });
    }
    {
        let viewer = viewer.clone();
        let ui_weak = ui.as_weak();
        ui.on_pan_to(move |dx, dy| {
            with_ui(&ui_weak, |ui| {
                viewer.viewport().borrow_mut().pan_to(dx, dy);
                viewer.apply_viewport(&ui);
            })
        });
    }
    {
        let viewer = viewer.clone();
        // Pinch start: snapshot the current zoom factor; no geometry change yet
        // (mirrors begin_pan for drag).
        ui.on_begin_pinch(move || {
            viewer.viewport().borrow_mut().begin_pinch();
        });
    }
    {
        let viewer = viewer.clone();
        let ui_weak = ui.as_weak();
        // `scale` is cumulative (1.0 at start); `x`/`y` are the focal point in viewport
        // coords. NOTE: Slint callback order is (x, y, scale); pinch_to takes (scale, x, y).
        ui.on_pinch_to(move |x, y, scale| {
            with_ui(&ui_weak, |ui| {
                viewer.viewport().borrow_mut().pinch_to(scale, x, y);
                viewer.apply_viewport(&ui);
            })
        });
    }
    {
        let viewer = viewer.clone();
        let ui_weak = ui.as_weak();
        // Two-finger scroll pan while zoomed in. Sign passes straight through from Slint;
        // if inverted on some platform, flip it in the Slint `scroll-pan` call, not here.
        ui.on_scroll_pan(move |dx, dy| {
            with_ui(&ui_weak, |ui| {
                viewer.viewport().borrow_mut().pan_by(dx, dy);
                viewer.apply_viewport(&ui);
            })
        });
    }
}

/// Registers the keyboard navigation hub and window-resize callbacks onto `ui`.
/// Wiring dependencies follow the Wiring contexts section in docs/conventions.md.
pub(crate) fn wire_nav_handlers(
    ui: &ViewerWindow,
    viewer: &ViewerPresenter,
    screens: &ScreenNav,
    persistence: &PersistenceContext,
) {
    // Keyboard navigation forwarded from the FocusScope.
    {
        let viewer = viewer.clone();
        let ui_weak = ui.as_weak();
        let screens = screens.clone();
        let persistence = persistence.clone();
        ui.on_nav(move |token| {
            with_ui(&ui_weak, |ui| {
                let dir = viewer.state().borrow().reading_direction();
                let Some(cmd) = map_key(token.as_str(), dir) else {
                    return;
                };
                let started = crate::clock::now();
                match cmd {
                    KeyCommand::Turn(action) => {
                        let moved = viewer.state().borrow_mut().apply(action);
                        if moved {
                            viewer.refresh(&ui);
                        }
                        // Log every page-turn latency (cache hits target <50ms; a miss shows the loading
                        // slot and decodes off the UI thread, ADR-0012). Observe with RUST_LOG=debug.
                        tracing::debug!(
                            elapsed_ms = started.elapsed().as_secs_f64() * 1000.0,
                            moved,
                            "page turn"
                        );
                        // Page turns deliberately do NOT reveal the auto-hiding chrome, so the
                        // menu/scrubber don't flash on every turn (pointer move + drag still reveal).
                    }
                    // Runtime state is the single source of truth for these modes;
                    // The leave-point service routes them to Settings/override at the next leave.
                    KeyCommand::ToggleSpread => {
                        if viewer.state().borrow_mut().toggle_spread() {
                            viewer.refresh(&ui);
                        }
                    }
                    KeyCommand::ToggleReadingDirection => {
                        if viewer.state().borrow_mut().toggle_reading_direction() {
                            viewer.refresh(&ui);
                        }
                    }
                    KeyCommand::ToggleCover => {
                        if viewer.state().borrow_mut().toggle_cover() {
                            viewer.refresh(&ui);
                        }
                    }
                    // Zoom/fit mutate ViewportState then push geometry; viewport owns fit_mode
                    // (persisted at leave, zoom/pan session-only). Never hold borrow across apply.
                    KeyCommand::ZoomIn => {
                        viewer.viewport().borrow_mut().zoom_step(true);
                        viewer.apply_viewport(&ui);
                    }
                    KeyCommand::ZoomOut => {
                        viewer.viewport().borrow_mut().zoom_step(false);
                        viewer.apply_viewport(&ui);
                    }
                    KeyCommand::ResetView => {
                        viewer.viewport().borrow_mut().reset();
                        viewer.apply_viewport(&ui);
                    }
                    // Fit changes reset zoom + re-center; the viewport owns fit_mode,
                    // persisted at the next leave (zoom/pan are session-only).
                    KeyCommand::FitActual => {
                        viewer.viewport().borrow_mut().set_fit(FitMode::Actual);
                        viewer.apply_viewport(&ui);
                    }
                    KeyCommand::CycleFit => {
                        viewer.viewport().borrow_mut().cycle_fit();
                        viewer.apply_viewport(&ui);
                    }
                    // Toggle the thumbnail strip. No refresh needed: it changes PageView's
                    // height, which auto-fires the existing `viewport-resized` wiring.
                    KeyCommand::ToggleThumbnails => {
                        ui.set_show_thumbnails(!ui.get_show_thumbnails());
                    }
                    // Up arrow returns to the Library carousel. Direction-independent
                    // (decoded in keymap); the seam flips NavState + syncs `screen`.
                    KeyCommand::GoToLibrary => {
                        // Stage position AND view modes, then save exactly once before
                        // leaving. A D/R/C/fit toggle persists without opening settings.
                        let leave_save =
                            persistence.leave_point.persist(ViewModeRoute::LeaveViewer);
                        // Screen navigation rebuilds the carousel on entry so the continue-reading
                        // ribbon reflects the `last_opened` just persisted, and snaps focus to it.
                        screens.to_library(&ui);
                        if let Err(e) = leave_save {
                            report_save_error(
                                &ui,
                                viewer.localizer().loader(),
                                super::SaveTarget::Library,
                                &e,
                                "failed to save library on viewer leave",
                            );
                        }
                    }
                }
            })
        });
    }

    // Viewport resize: re-resolve SpreadMode::Auto against the new aspect; refresh only
    // when the effective layout actually flipped (no churn when resizing Single/Double).
    {
        let viewer = viewer.clone();
        let ui_weak = ui.as_weak();
        ui.on_resized(move |w, h| {
            with_ui(&ui_weak, |ui| {
                if viewer.state().borrow_mut().set_viewport_size(w, h) {
                    viewer.refresh(&ui);
                }
            })
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        backend::fake::{Call, FakeBackend},
        i18n,
        page_loader::{PageController, SpreadSlots},
        viewer_state::ViewerState,
        viewport::ViewportState,
    };
    use gashuu_core::{Language, Settings};
    use std::{cell::RefCell, rc::Rc};

    fn test_spread(index: usize, double: bool) -> gashuu_core::Spread {
        let mut nav = gashuu_core::SpreadNavigation::new(
            if double {
                gashuu_core::SpreadMode::Double
            } else {
                gashuu_core::SpreadMode::Single
            },
            gashuu_core::CoverMode::Paired,
        );
        nav.set_page_count(gashuu_core::PageCount::new(6));
        nav.jump_to(index);
        nav.spread().unwrap()
    }

    fn wired_viewer() -> (
        ViewerWindow,
        Rc<PageController>,
        Rc<i18n::Localizer>,
        Rc<FakeBackend>,
    ) {
        let ui = crate::test_support::headless_window();
        let state = Rc::new(RefCell::new(ViewerState::new()));
        let viewport = Rc::new(RefCell::new(ViewportState::from_settings(
            &Settings::default(),
        )));
        let backend = FakeBackend::new();
        let pages = Rc::new(PageController::new(backend.clone()));
        let localizer = Rc::new(i18n::Localizer::new(Language::En));
        wire_viewer_input_handlers(
            &ui,
            &ViewerPresenter::new(state, viewport, pages.clone(), localizer.clone()),
        );
        (ui, pages, localizer, backend)
    }

    #[test]
    fn page_decode_error_releases_both_reservations_of_the_spread() {
        let (ui, pages, _, backend) = wired_viewer();
        let spread = test_spread(4, true);
        pages.set_target(spread);
        assert!(pages.reserve_dispatch(4));
        assert!(pages.reserve_dispatch(5));

        ui.invoke_page_decode_error(4, 4, 5);

        let session = backend.new_session();
        pages.dispatch_spread(ui.as_weak(), session, SpreadSlots::new(spread, |i| i == 5));
        assert_eq!(
            backend.calls(),
            vec![Call::DecodeSpread(session, 4, Some(5))]
        );
        assert!(pages.reserve_dispatch(4));
    }

    #[test]
    fn page_decode_error_on_a_single_page_releases_it() {
        let (ui, pages, localizer, _) = wired_viewer();
        pages.set_target(test_spread(3, false));
        assert!(pages.reserve_dispatch(3));

        ui.invoke_page_decode_error(3, 3, -1);

        assert!(pages.reserve_dispatch(3));
        assert_eq!(
            ui.get_status_text().as_str(),
            i18n::dynamic::page_decode_error(localizer.loader(), 3)
        );
    }
}
