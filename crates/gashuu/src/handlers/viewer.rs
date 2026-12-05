use super::report_save_error;
use crate::carousel::{thumb_state_at, ThumbState};
use crate::keymap::{map_key, KeyCommand};
use crate::library_model::{LibrarySearchState, LibrarySelectionState};
use crate::navigation::NavState;
use crate::page_jump::parse_page_jump;
use crate::page_loader::PageController;
use crate::viewer_state::{scrub_fraction_to_page, ViewerState};
use crate::viewport::ViewportState;
use crate::{
    apply_spread_geometry, apply_viewport, clear_page_view, current_page_1based, go_to_library,
    refresh, with_ui, CarouselRefresh, LeavePointService, ViewModeRoute, ViewerWindow,
};
use crate::{cover_loader, i18n};
use gashuu_core::{FitMode, Library};
use slint::ComponentHandle;
use std::cell::RefCell;
use std::rc::Rc;

/// Registers the viewer input callbacks (thumbnails, page jump, chrome reveal, scrubber, thumbnail-strip toggle) onto `ui`.
/// Panel constraint (#151): explicit handle list IS the dependency list — no AppState bundle.
pub(crate) fn wire_viewer_input_handlers(
    ui: &ViewerWindow,
    state: &Rc<RefCell<ViewerState>>,
    viewport: &Rc<RefCell<ViewportState>>,
    pages: &Rc<PageController>,
    localizer: &Rc<i18n::Localizer>,
) {
    let state = Rc::clone(state);
    let viewport = Rc::clone(viewport);
    let pages = Rc::clone(pages);
    let localizer = Rc::clone(localizer);

    // Async page-decode bridge: `page_loader` applies images on the event loop, then
    // invokes this scalar callback so the UI-thread viewport/localizer update geometry.
    {
        let ui_weak = ui.as_weak();
        let state = Rc::clone(&state);
        let viewport = Rc::clone(&viewport);
        let pages = Rc::clone(&pages);
        let localizer = Rc::clone(&localizer);
        ui.on_spread_anchored(
            move |content_w, content_h, single, trailing_failed, leading_idx, trailing_idx| {
                with_ui(&ui_weak, |ui| {
                    let leading = leading_idx.max(0) as usize;
                    let trailing = (trailing_idx >= 0).then_some(trailing_idx as usize);
                    pages.clear_dispatched_spread(leading, trailing);
                    ui.set_leading_loading(false);
                    ui.set_trailing_loading(false);
                    // Unmounting the LoadingSlot perturbs PageView's TouchArea hit-testing
                    // (see main.rs MISS path); suppress the phantom pointer-reveal on decode finish.
                    ui.invoke_arm_pointer_reveal_suppression();
                    let failed = (trailing_failed >= 0).then_some(trailing_failed as usize);
                    let status = state.borrow().status_content();
                    apply_spread_geometry(
                        &ui,
                        &viewport,
                        localizer.loader(),
                        content_w,
                        content_h,
                        single,
                        failed,
                        &status,
                    );
                })
            },
        );
    }

    // Decode failures are surfaced only through this async callback. The worker
    // logs the concrete errors before sending the failed page and spread indices.
    {
        let ui_weak = ui.as_weak();
        let viewport = Rc::clone(&viewport);
        let pages = Rc::clone(&pages);
        let localizer = Rc::clone(&localizer);
        ui.on_page_decode_error(move |failed, leading_idx, trailing_idx| {
            with_ui(&ui_weak, |ui| {
                let leading = leading_idx.max(0) as usize;
                let trailing = (trailing_idx >= 0).then_some(trailing_idx as usize);
                pages.clear_dispatched_spread(leading, trailing);
                let page = failed.max(0) as usize;
                ui.set_status_text(
                    crate::i18n::dynamic::page_decode_error(localizer.loader(), page).into(),
                );
                clear_page_view(&ui, &viewport);
                // clear_page_view unmounts the LoadingSlot, perturbing PageView's TouchArea
                // hit-testing; suppress the phantom pointer-reveal (mirrors on_spread_anchored).
                ui.invoke_arm_pointer_reveal_suppression();
            })
        });
    }

    // Thumbnail click: jump to the clicked page's spread, refresh, then restore
    // focus to the page area so keyboard navigation keeps working.
    {
        let ui_weak = ui.as_weak();
        let state = Rc::clone(&state);
        let viewport = Rc::clone(&viewport);
        let pages = Rc::clone(&pages);
        let localizer = Rc::clone(&localizer);
        ui.on_thumbnail_clicked(move |page| {
            with_ui(&ui_weak, |ui| {
                if state.borrow_mut().jump_to(page as usize) {
                    refresh(
                        &ui,
                        &state.borrow(),
                        &viewport,
                        localizer.loader(),
                        &pages,
                        ui.as_weak(),
                    );
                }
                ui.invoke_focus_pages();
            })
        });
    }

    // On invalid or no-op input the field snaps back to the current page; this
    // is the feedback mechanism instead of a visible error message.
    {
        let ui_weak = ui.as_weak();
        let state = Rc::clone(&state);
        let viewport = Rc::clone(&viewport);
        let pages = Rc::clone(&pages);
        let localizer = Rc::clone(&localizer);
        ui.on_page_jump_request(move |text: slint::SharedString| {
            with_ui(&ui_weak, |ui| {
                let total = state.borrow().page_count();
                let did_jump = if let Some(page_0based) = parse_page_jump(text.as_str(), total) {
                    let moved = state.borrow_mut().jump_to(page_0based);
                    if moved {
                        refresh(
                            &ui,
                            &state.borrow(),
                            &viewport,
                            localizer.loader(),
                            &pages,
                            ui.as_weak(),
                        );
                        // Belt-and-suspenders: if refresh gains an early-return path,
                        // the field still shows the canonical post-jump page.
                        ui.set_page_jump_text(
                            format!("{}", current_page_1based(&state.borrow())).into(),
                        );
                    }
                    moved
                } else {
                    tracing::debug!(input = %text, "page_jump: invalid input, restoring");
                    false
                };
                if !did_jump {
                    ui.set_page_jump_text(
                        format!("{}", current_page_1based(&state.borrow())).into(),
                    );
                }
                ui.invoke_focus_pages();
            })
        });
    }

    // Page-jump cancel: restore the field to the current page.
    {
        let ui_weak = ui.as_weak();
        let state = Rc::clone(&state);
        ui.on_page_jump_cancel(move || {
            with_ui(&ui_weak, |ui| {
                ui.set_page_jump_text(format!("{}", current_page_1based(&state.borrow())).into());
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
        let ui_weak = ui.as_weak();
        let state = Rc::clone(&state);
        ui.on_scrub_preview(move |frac| {
            with_ui(&ui_weak, |ui| {
                let total = state.borrow().page_count();
                if total == 0 {
                    return;
                }
                // Single source of rounding: resolve the knob fraction to a 0-based page via
                // `scrub_fraction_to_page` (clamp, RTL inversion, round-half-up).
                let lead = scrub_fraction_to_page(frac, total, state.borrow().reading_direction());
                // Resolve the exact spread the commit path would land on through the same
                // pairing authority used by the page body.
                let Some(spread) = state.borrow().preview_spread(lead) else {
                    return;
                };
                ui.set_scrubber_double(spread.trailing.is_some());
                // Pull thumbnail state (image + loaded/failed flags) from the existing model
                // (no decode) so the popover renders the loading/failed placeholder, not blank.
                let model = ui.get_thumbnails();
                let a = thumb_state_at(&model, spread.leading);
                ui.set_scrubber_preview_a(a.image);
                ui.set_scrubber_preview_a_loaded(a.loaded);
                ui.set_scrubber_preview_a_failed(a.failed);
                let b = match spread.trailing {
                    Some(trail) => thumb_state_at(&model, trail),
                    None => ThumbState::loading(),
                };
                ui.set_scrubber_preview_b(b.image);
                ui.set_scrubber_preview_b_loaded(b.loaded);
                ui.set_scrubber_preview_b_failed(b.failed);
                // Keep the chrome visible during the drag.
                ui.invoke_reveal_chrome_now();
            })
        });
    }

    // Commit on release: jump to the spread containing the released page, then
    // refresh (which re-seeds the scrubber + counter to the committed spread).
    {
        let ui_weak = ui.as_weak();
        let state = Rc::clone(&state);
        let viewport = Rc::clone(&viewport);
        let pages = Rc::clone(&pages);
        let localizer = Rc::clone(&localizer);
        ui.on_scrub_commit(move |frac| {
            with_ui(&ui_weak, |ui| {
                // Single source of rounding: resolve the release fraction to a page via
                // `scrub_fraction_to_page` (same helper as preview), then jump.
                let total = state.borrow().page_count();
                let page = scrub_fraction_to_page(frac, total, state.borrow().reading_direction());
                // Refresh unconditionally: unlike the nav handler, a scrub commit always
                // re-seeds the scrubber + counter, even when the jump is a no-op.
                let _moved = state.borrow_mut().jump_to(page);
                refresh(
                    &ui,
                    &state.borrow(),
                    &viewport,
                    localizer.loader(),
                    &pages,
                    ui.as_weak(),
                );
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
/// Panel constraint (#151): explicit handle list IS the dependency list — no AppState bundle.
pub(crate) fn wire_viewport_handlers(ui: &ViewerWindow, viewport: &Rc<RefCell<ViewportState>>) {
    let viewport = Rc::clone(viewport);

    // Zoom/pan callbacks from PageView: update ViewportState, then re-push geometry.
    // Borrow rule: never hold `borrow_mut()` while building `&viewport.borrow()` for apply.
    {
        let ui_weak = ui.as_weak();
        let viewport = Rc::clone(&viewport);
        ui.on_viewport_resized(move |w, h| {
            with_ui(&ui_weak, |ui| {
                viewport.borrow_mut().resize(w, h);
                apply_viewport(&ui, &viewport.borrow());
            })
        });
    }
    {
        let viewport = Rc::clone(&viewport);
        // Drag start: snapshot the current offset; no geometry change yet.
        ui.on_begin_pan(move || {
            viewport.borrow_mut().begin_pan();
        });
    }
    {
        let ui_weak = ui.as_weak();
        let viewport = Rc::clone(&viewport);
        ui.on_pan_to(move |dx, dy| {
            with_ui(&ui_weak, |ui| {
                viewport.borrow_mut().pan_to(dx, dy);
                apply_viewport(&ui, &viewport.borrow());
            })
        });
    }
    {
        let viewport = Rc::clone(&viewport);
        // Pinch start: snapshot the current zoom factor; no geometry change yet
        // (mirrors begin_pan for drag).
        ui.on_begin_pinch(move || {
            viewport.borrow_mut().begin_pinch();
        });
    }
    {
        let ui_weak = ui.as_weak();
        let viewport = Rc::clone(&viewport);
        // `scale` is cumulative (1.0 at start); `x`/`y` are the focal point in viewport
        // coords. NOTE: Slint callback order is (x, y, scale); pinch_to takes (scale, x, y).
        ui.on_pinch_to(move |x, y, scale| {
            with_ui(&ui_weak, |ui| {
                viewport.borrow_mut().pinch_to(scale, x, y);
                apply_viewport(&ui, &viewport.borrow());
            })
        });
    }
    {
        let ui_weak = ui.as_weak();
        let viewport = Rc::clone(&viewport);
        // Two-finger scroll pan while zoomed in. Sign passes straight through from Slint;
        // if inverted on some platform, flip it in the Slint `scroll-pan` call, not here.
        ui.on_scroll_pan(move |dx, dy| {
            with_ui(&ui_weak, |ui| {
                viewport.borrow_mut().pan_by(dx, dy);
                apply_viewport(&ui, &viewport.borrow());
            })
        });
    }
}

/// Registers the keyboard navigation hub and window-resize callbacks onto `ui`.
/// Panel constraint (#151): explicit handle list IS the dependency list — no AppState bundle.
#[allow(clippy::too_many_arguments)]
pub(crate) fn wire_nav_handlers(
    ui: &ViewerWindow,
    state: &Rc<RefCell<ViewerState>>,
    viewport: &Rc<RefCell<ViewportState>>,
    library: &Rc<RefCell<Library>>,
    leave_point: &Rc<LeavePointService>,
    nav: &Rc<RefCell<NavState>>,
    covers: &Rc<cover_loader::CoverController>,
    pages: &Rc<PageController>,
    search: &Rc<RefCell<LibrarySearchState>>,
    selection: &Rc<RefCell<LibrarySelectionState>>,
    localizer: &Rc<i18n::Localizer>,
    library_store: &crate::LibraryStoreHandle,
) {
    let state = Rc::clone(state);
    let viewport = Rc::clone(viewport);
    let library = Rc::clone(library);
    let leave_point = Rc::clone(leave_point);
    let nav = Rc::clone(nav);
    let covers = Rc::clone(covers);
    let pages = Rc::clone(pages);
    let search = Rc::clone(search);
    let selection = Rc::clone(selection);
    let localizer = Rc::clone(localizer);
    let library_store = Rc::clone(library_store);
    // One carousel-refresh bundle for this fn's callbacks; each callback captures a clone.
    let carousel = CarouselRefresh {
        library,
        library_store,
        covers,
        search,
        selection,
        localizer: Rc::clone(&localizer),
    };

    // Keyboard navigation forwarded from the FocusScope.
    {
        let ui_weak = ui.as_weak();
        let state = Rc::clone(&state);
        let viewport = Rc::clone(&viewport);
        let nav = Rc::clone(&nav);
        let pages = Rc::clone(&pages);
        let localizer = Rc::clone(&localizer);
        let leave_point = Rc::clone(&leave_point);
        // The carousel-refresh bundle is captured because the GoToLibrary arm
        // rebuilds the carousel on entry via `go_to_library` / `refresh_library_carousel`.
        let carousel = carousel.clone();
        ui.on_nav(move |token| {
            with_ui(&ui_weak, |ui| {
                let dir = state.borrow().reading_direction();
                let Some(cmd) = map_key(token.as_str(), dir) else {
                    return;
                };
                let started = crate::clock::now();
                match cmd {
                    KeyCommand::Turn(action) => {
                        let moved = state.borrow_mut().apply(action);
                        if moved {
                            refresh(
                                &ui,
                                &state.borrow(),
                                &viewport,
                                localizer.loader(),
                                &pages,
                                ui.as_weak(),
                            );
                        }
                        // Log every page-turn latency (cache hits target <50ms; first visit
                        // to a page includes a synchronous decode). Observe with RUST_LOG=debug.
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
                        if state.borrow_mut().toggle_spread() {
                            refresh(
                                &ui,
                                &state.borrow(),
                                &viewport,
                                localizer.loader(),
                                &pages,
                                ui.as_weak(),
                            );
                        }
                    }
                    KeyCommand::ToggleReadingDirection => {
                        if state.borrow_mut().toggle_reading_direction() {
                            refresh(
                                &ui,
                                &state.borrow(),
                                &viewport,
                                localizer.loader(),
                                &pages,
                                ui.as_weak(),
                            );
                        }
                    }
                    KeyCommand::ToggleCover => {
                        if state.borrow_mut().toggle_cover() {
                            refresh(
                                &ui,
                                &state.borrow(),
                                &viewport,
                                localizer.loader(),
                                &pages,
                                ui.as_weak(),
                            );
                        }
                    }
                    // Zoom/fit mutate ViewportState then push geometry; viewport owns fit_mode
                    // (persisted at leave, zoom/pan session-only). Never hold borrow across apply.
                    KeyCommand::ZoomIn => {
                        viewport.borrow_mut().zoom_step(true);
                        apply_viewport(&ui, &viewport.borrow());
                    }
                    KeyCommand::ZoomOut => {
                        viewport.borrow_mut().zoom_step(false);
                        apply_viewport(&ui, &viewport.borrow());
                    }
                    KeyCommand::ResetView => {
                        viewport.borrow_mut().reset();
                        apply_viewport(&ui, &viewport.borrow());
                    }
                    // Fit changes reset zoom + re-center; the viewport owns fit_mode,
                    // persisted at the next leave (zoom/pan are session-only).
                    KeyCommand::FitActual => {
                        viewport.borrow_mut().set_fit(FitMode::Actual);
                        apply_viewport(&ui, &viewport.borrow());
                    }
                    KeyCommand::CycleFit => {
                        viewport.borrow_mut().cycle_fit();
                        apply_viewport(&ui, &viewport.borrow());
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
                        let leave_save = leave_point.persist(ViewModeRoute::LeaveViewer);
                        // `go_to_library` rebuilds the carousel on entry so the continue-reading
                        // ribbon reflects the `last_opened` just persisted, and snaps focus to it.
                        go_to_library(&ui, &nav, &carousel);
                        if let Err(e) = leave_save {
                            report_save_error(
                                &ui,
                                localizer.loader(),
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
        let ui_weak = ui.as_weak();
        let state = Rc::clone(&state);
        let viewport = Rc::clone(&viewport);
        let pages = Rc::clone(&pages);
        let localizer = Rc::clone(&localizer);
        ui.on_resized(move |w, h| {
            with_ui(&ui_weak, |ui| {
                if state.borrow_mut().set_viewport_size(w, h) {
                    refresh(
                        &ui,
                        &state.borrow(),
                        &viewport,
                        localizer.loader(),
                        &pages,
                        ui.as_weak(),
                    );
                }
            })
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::fake::FakeBackend;
    use gashuu_core::{Language, Settings};

    fn wired_viewer() -> (ViewerWindow, Rc<PageController>, Rc<i18n::Localizer>) {
        let ui = crate::cover_loader::test_window();
        let state = Rc::new(RefCell::new(ViewerState::new()));
        let viewport = Rc::new(RefCell::new(ViewportState::from_settings(
            &Settings::default(),
        )));
        let pages = Rc::new(PageController::new(FakeBackend::new()));
        let localizer = Rc::new(i18n::Localizer::new(Language::En));
        wire_viewer_input_handlers(&ui, &state, &viewport, &pages, &localizer);
        (ui, pages, localizer)
    }

    #[test]
    fn page_decode_error_releases_both_reservations_of_the_spread() {
        let (ui, pages, _) = wired_viewer();
        pages.set_target(4, Some(5), false);
        assert!(pages.reserve_dispatch(4));
        assert!(pages.reserve_dispatch(5));

        ui.invoke_page_decode_error(4, 4, 5);

        let status = pages.reserve_missing_slots(4, false, Some((5, true)));
        assert!(status.trailing_reserved);
        assert!(!status.blocked_by_in_flight);
        assert!(pages.reserve_dispatch(4));
    }

    #[test]
    fn page_decode_error_on_a_single_page_releases_it() {
        let (ui, pages, localizer) = wired_viewer();
        pages.set_target(3, None, true);
        assert!(pages.reserve_dispatch(3));

        ui.invoke_page_decode_error(3, 3, -1);

        assert!(pages.reserve_dispatch(3));
        assert_eq!(
            ui.get_status_text().as_str(),
            i18n::dynamic::page_decode_error(localizer.loader(), 3)
        );
    }
}
