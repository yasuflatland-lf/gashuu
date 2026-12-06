//! Presentation-layer zoom/pan/fit interaction state.
//!
//! `ViewportState` is a thin, testable wrapper holding the mutable zoom factor,
//! pan offset, fit mode, viewport size, and content size. It owns NO geometry:
//! every computation delegates to the pure `gashuu_core::viewport` functions
//! (fit-scale, clamping, cursor-anchored zoom). This mirrors the project pattern
//! of "pure compute in core, state/placement in the UI".
//!
//! Coordinates are logical pixels (`f32`). `zoom` is a factor in
//! `[ZOOM_MIN, ZOOM_MAX]` multiplied onto the fit baseline; the effective scale
//! handed to Slint is `clamp_zoom(zoom) * fit_scale(content, vp, fit_mode)`. The
//! offset is the content's top-left position within the viewport (may be negative
//! when zoomed in).

use gashuu_core::{viewport as vp, FitMode, Settings, ViewPoint, ViewSize};

/// Per-step zoom multiplier for keyboard +/- and one wheel notch.
const ZOOM_STEP: f32 = 1.1;

/// Live zoom/pan/fit + viewport size for the displayed spread. Holds no geometry
/// of its own; all clamping and anchoring go through `gashuu_core::viewport`.
pub struct ViewportState {
    fit_mode: FitMode,
    /// Zoom factor in `[ZOOM_MIN, ZOOM_MAX]`, multiplied onto the fit baseline.
    zoom: f32,
    /// Content top-left position within the viewport.
    offset: ViewPoint,
    /// Latest viewport size pushed from Slint.
    vp_size: ViewSize,
    /// Current content intrinsic px (from the spread).
    content_size: ViewSize,
    /// Offset snapshot captured at drag start (absolute-delta panning).
    pan_origin: ViewPoint,
    /// Zoom factor snapshot captured at pinch-gesture start (the gesture's
    /// cumulative `scale` multiplies this, never the live zoom — non-cumulative).
    pinch_origin_zoom: f32,
}

impl ViewportState {
    /// Construct from persisted settings: adopt `fit_mode`, start at `ZOOM_MIN`
    /// (1.0), zero-initialize offset / viewport size / content size / pan origin.
    pub fn from_settings(settings: &Settings) -> Self {
        Self {
            fit_mode: settings.view_defaults().fit_mode,
            zoom: vp::ZOOM_MIN,
            offset: ViewPoint::default(),
            vp_size: ViewSize::default(),
            content_size: ViewSize::default(),
            pan_origin: ViewPoint::default(),
            pinch_origin_zoom: vp::ZOOM_MIN,
        }
    }

    /// Fit baseline scale for the current content/viewport/fit mode (the zoom
    /// factor 1.0 scale). The effective scale multiplies this by the zoom factor.
    fn fit(&self) -> f32 {
        vp::fit_scale(self.content_size, self.vp_size, self.fit_mode)
    }

    /// Effective scale = clamped zoom factor times the fit baseline.
    fn scale(&self) -> f32 {
        vp::clamp_zoom(self.zoom) * self.fit()
    }

    /// Displayed content box `(content * scale)` for the current scale.
    fn displayed(&self) -> ViewSize {
        self.content_size.scaled(self.scale())
    }

    /// Re-center the offset for the current displayed box, then clamp.
    fn center_and_clamp(&mut self) {
        let displayed = self.displayed();
        let center = vp::centered_offset(displayed, self.vp_size);
        self.offset = vp::clamp_offset(displayed, self.vp_size, center);
    }

    /// Re-clamp the current offset for the current displayed box.
    fn reclamp(&mut self) {
        self.offset = vp::clamp_offset(self.displayed(), self.vp_size, self.offset);
    }

    /// Page turn: update the content size, KEEP `fit_mode` and `zoom`, and reset
    /// the offset to centered (then clamped).
    pub fn set_content(&mut self, w: f32, h: f32) {
        self.content_size = ViewSize::new(w, h);
        self.center_and_clamp();
    }

    /// Viewport resize: update `vp_size`, then re-clamp the current offset so the
    /// existing pan is preserved where the new size still allows it.
    pub fn resize(&mut self, vp_w: f32, vp_h: f32) {
        self.vp_size = ViewSize::new(vp_w, vp_h);
        self.reclamp();
    }

    /// Wheel zoom anchored at `(anchor_x, anchor_y)`. `raw_delta` is normalized by
    /// SIGN ONLY so the step is platform-independent (raw wheel magnitudes differ
    /// wildly across OSes/devices).
    ///
    /// Sign convention: `raw_delta > 0` zooms IN, `< 0` zooms OUT, `0` is a no-op.
    /// Manual testing may need to flip this per platform (some backends report a
    /// downward wheel as positive); the flip belongs in the Slint callback, not
    /// here, so this pure step stays deterministic.
    pub fn zoom_at(&mut self, anchor_x: f32, anchor_y: f32, raw_delta: f32) {
        let step = if raw_delta > 0.0 {
            ZOOM_STEP
        } else if raw_delta < 0.0 {
            1.0 / ZOOM_STEP
        } else {
            1.0
        };
        self.zoom_to(ViewPoint::new(anchor_x, anchor_y), self.zoom * step);
    }

    fn zoom_to(&mut self, anchor: ViewPoint, zoom: f32) {
        let old_scale = self.scale();
        self.zoom = vp::clamp_zoom(zoom);
        self.offset = vp::anchored_zoom(anchor, old_scale, self.scale(), self.offset);
        self.reclamp();
    }

    /// Keyboard +/- zoom, anchored at the viewport center. Equivalent to a wheel
    /// step at `(vp_w/2, vp_h/2)`.
    pub fn zoom_step(&mut self, zoom_in: bool) {
        let delta = if zoom_in { 1.0 } else { -1.0 };
        self.zoom_at(self.vp_size.width / 2.0, self.vp_size.height / 2.0, delta);
    }

    /// Reset zoom to 1.0 (`ZOOM_MIN`) and re-center the offset.
    pub fn reset(&mut self) {
        self.zoom = vp::ZOOM_MIN;
        self.center_and_clamp();
    }

    /// Adopt a new fit mode as the baseline: reset zoom to 1.0 and re-center.
    pub fn set_fit(&mut self, mode: FitMode) {
        self.fit_mode = mode;
        self.zoom = vp::ZOOM_MIN;
        self.center_and_clamp();
    }

    /// Cycle the fit mode Whole -> Width -> Actual -> Whole, then behave like
    /// `set_fit` (reset zoom + center).
    pub fn cycle_fit(&mut self) {
        let next = match self.fit_mode {
            FitMode::Whole => FitMode::Width,
            FitMode::Width => FitMode::Actual,
            FitMode::Actual => FitMode::Whole,
        };
        self.set_fit(next);
    }

    /// Current fit mode (the UI reflects this into the in-memory `Settings` for
    /// save-on-exit).
    pub fn fit_mode(&self) -> FitMode {
        self.fit_mode
    }

    /// Snapshot the current offset as the pan origin (called at drag start).
    pub fn begin_pan(&mut self) {
        self.pan_origin = self.offset;
    }

    /// Pan by an ABSOLUTE delta from the press point (no cumulative drift): the
    /// new offset is `pan_origin + total`, then clamped.
    pub fn pan_to(&mut self, total_dx: f32, total_dy: f32) {
        self.offset = self.pan_origin.offset_by(total_dx, total_dy);
        self.reclamp();
    }

    /// Pan by an INCREMENTAL delta (trackpad/wheel scroll): the new offset is
    /// `offset + (dx, dy)`, then clamped. Unlike `pan_to` (absolute from a drag
    /// press point), each call accumulates onto the live offset, so a stream of
    /// scroll events scrolls continuously.
    pub fn pan_by(&mut self, dx: f32, dy: f32) {
        self.offset = self.offset.offset_by(dx, dy);
        self.reclamp();
    }

    /// Snapshot the current zoom factor as the pinch origin (called at gesture
    /// start). The gesture's cumulative `scale` multiplies this snapshot, so the
    /// zoom is `base * scale` rather than a per-event accumulation.
    pub fn begin_pinch(&mut self) {
        self.pinch_origin_zoom = self.zoom;
    }

    /// Continuous pinch zoom anchored at `(anchor_x, anchor_y)`. `scale` is the
    /// gesture's cumulative factor (1.0 at gesture start, `> 1` zoom in, `< 1`
    /// zoom out); the target zoom is `pinch_origin_zoom * scale`, clamped to
    /// `[ZOOM_MIN, ZOOM_MAX]`. Non-finite or non-positive `scale` is a no-op
    /// (defensive — a degenerate gesture frame must not corrupt the offset).
    pub fn pinch_to(&mut self, scale: f32, anchor_x: f32, anchor_y: f32) {
        if !scale.is_finite() || scale <= 0.0 {
            return;
        }
        self.zoom_to(
            ViewPoint::new(anchor_x, anchor_y),
            self.pinch_origin_zoom * scale,
        );
    }

    /// Slint render geometry: `(content_x, content_y, content_w, content_h)`.
    /// The offset is re-clamped here so the returned position is always valid even
    /// if state mutated without an explicit clamp.
    pub fn geometry(&self) -> (f32, f32, f32, f32) {
        let displayed = self.displayed();
        let offset = vp::clamp_offset(displayed, self.vp_size, self.offset);
        (offset.x, offset.y, displayed.width, displayed.height)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gashuu_core::ResolvedView;

    mod props {
        use super::*;
        use proptest::prelude::*;

        #[derive(Clone, Debug)]
        enum Op {
            Content(f32, f32),
            Resize(f32, f32),
            Wheel(f32, f32, f32),
            Step(bool),
            Reset,
            Fit(FitMode),
            CycleFit,
            Drag(f32, f32),
            Scroll(f32, f32),
            Pinch(f32, f32, f32),
        }

        fn fit_modes() -> impl Strategy<Value = FitMode> {
            prop_oneof![
                Just(FitMode::Whole),
                Just(FitMode::Width),
                Just(FitMode::Actual)
            ]
        }

        fn wheel_deltas() -> impl Strategy<Value = f32> {
            prop_oneof![1 => Just(0.0), 8 => -5.0..5.0f32]
        }

        // Gesture and size strategies generate only finite inputs. The example
        // tests cover invalid inputs.
        fn operations() -> impl Strategy<Value = Op> {
            prop_oneof![
                (1.0..4000.0f32, 1.0..4000.0f32).prop_map(|(w, h)| Op::Content(w, h)),
                (1.0..4000.0f32, 1.0..4000.0f32).prop_map(|(w, h)| Op::Resize(w, h)),
                (-100.0..4100.0f32, -100.0..4100.0f32, wheel_deltas())
                    .prop_map(|(x, y, delta)| Op::Wheel(x, y, delta)),
                any::<bool>().prop_map(Op::Step),
                Just(Op::Reset),
                fit_modes().prop_map(Op::Fit),
                Just(Op::CycleFit),
                (-5000.0..5000.0f32, -5000.0..5000.0f32).prop_map(|(dx, dy)| Op::Drag(dx, dy)),
                (-5000.0..5000.0f32, -5000.0..5000.0f32).prop_map(|(dx, dy)| Op::Scroll(dx, dy)),
                (0.1..10.0f32, -100.0..4100.0f32, -100.0..4100.0f32)
                    .prop_map(|(factor, x, y)| Op::Pinch(factor, x, y)),
            ]
        }

        fn wheel_factor(delta: f32) -> f32 {
            if delta > 0.0 {
                ZOOM_STEP
            } else if delta < 0.0 {
                1.0 / ZOOM_STEP
            } else {
                1.0
            }
        }

        impl Op {
            /// Apply the interaction and return its requested zoom before clamping.
            fn apply(&self, state: &mut ViewportState) -> f32 {
                let zoom = state.zoom;
                match *self {
                    Self::Content(w, h) => {
                        state.set_content(w, h);
                        zoom
                    }
                    Self::Resize(w, h) => {
                        state.resize(w, h);
                        zoom
                    }
                    Self::Wheel(x, y, delta) => {
                        state.zoom_at(x, y, delta);
                        zoom * wheel_factor(delta)
                    }
                    Self::Step(zoom_in) => {
                        state.zoom_step(zoom_in);
                        zoom * if zoom_in { ZOOM_STEP } else { 1.0 / ZOOM_STEP }
                    }
                    Self::Reset => {
                        state.reset();
                        vp::ZOOM_MIN
                    }
                    Self::Fit(mode) => {
                        state.set_fit(mode);
                        vp::ZOOM_MIN
                    }
                    Self::CycleFit => {
                        state.cycle_fit();
                        vp::ZOOM_MIN
                    }
                    Self::Drag(dx, dy) => {
                        state.begin_pan();
                        state.pan_to(dx, dy);
                        zoom
                    }
                    Self::Scroll(dx, dy) => {
                        state.pan_by(dx, dy);
                        zoom
                    }
                    Self::Pinch(factor, x, y) => {
                        state.begin_pinch();
                        state.pinch_to(factor, x, y);
                        zoom * factor
                    }
                }
            }
        }

        proptest! {
            /// After each interaction, zoom is bounded and content covers or centers on each axis.
            #[test]
            fn prop_viewport_geometry_stays_valid(
                start_zoom in prop_oneof![Just(vp::ZOOM_MIN), Just(vp::ZOOM_MAX), vp::ZOOM_MIN..vp::ZOOM_MAX],
                ops in prop::collection::vec(operations(), 0..40),
            ) {
                let mut state = state_with(FitMode::Whole);
                state.begin_pinch();
                state.pinch_to(start_zoom, 100.0, 100.0);
                for op in ops {
                    let pan_target = match op {
                        Op::Drag(dx, dy) | Op::Scroll(dx, dy) => Some(state.offset.offset_by(dx, dy)),
                        _ => None,
                    };
                    let requested = op.apply(&mut state);
                    prop_assert_eq!(state.zoom, requested.clamp(vp::ZOOM_MIN, vp::ZOOM_MAX), "{:?}", op);
                    let (x, y, w, h) = state.geometry();
                    prop_assert!([x, y, w, h].iter().all(|v| v.is_finite()));
                    for (offset, displayed, viewport) in [
                        (x, w, state.vp_size.width),
                        (y, h, state.vp_size.height),
                    ] {
                        let edge = viewport - displayed;
                        if displayed > viewport {
                            prop_assert!((edge..=0.0).contains(&offset), "{:?}", op);
                        } else {
                            prop_assert_eq!(offset, edge * 0.5, "{:?}", op);
                        }
                    }
                    prop_assert_eq!(
                        state.offset,
                        vp::clamp_offset(state.displayed(), state.vp_size, state.offset),
                        "{:?}", op
                    );
                    if let Some(target) = pan_target {
                        prop_assert_eq!(
                            state.offset,
                            vp::clamp_offset(state.displayed(), state.vp_size, target),
                            "{:?}", op
                        );
                    }
                }
            }

            /// Wheel, pinch, and keyboard zoom preserve the content point on each
            /// unclamped axis when the requested zoom is inside the zoom limits.
            #[test]
            fn prop_anchored_zoom_keeps_the_content_point_under_the_anchor(
                viewport in (1.0..4000.0f32, 1.0..4000.0f32),
                content in (1.0..4000.0f32, 1.0..4000.0f32),
                fit in fit_modes(),
                zoom in vp::ZOOM_MIN..=vp::ZOOM_MAX,
                pan in (-5000.0..5000.0f32, -5000.0..5000.0f32),
                anchor in (0.0..=1.0f32, 0.0..=1.0f32),
                delta in wheel_deltas(),
                pinch in 0.1..10.0f32,
            ) {
                let (ax, ay) = (anchor.0 * viewport.0, anchor.1 * viewport.1);
                let center = (viewport.0 / 2.0, viewport.1 / 2.0);
                for (op, (ax, ay)) in [
                    (Op::Wheel(ax, ay, delta), (ax, ay)),
                    (Op::Pinch(pinch, ax, ay), (ax, ay)),
                    (Op::Step(true), center),
                    (Op::Step(false), center),
                ] {
                    let mut state = state_with(fit);
                    state.resize(viewport.0, viewport.1);
                    state.set_content(content.0, content.1);
                    state.begin_pinch();
                    state.pinch_to(zoom, ax, ay);
                    state.pan_by(pan.0, pan.1);

                    let before = state.offset;
                    let old_scale = f64::from(state.scale());
                    let fit_scale = state.fit();
                    let requested = op.apply(&mut state);
                    prop_assert_eq!(state.scale(), fit_scale * requested.clamp(vp::ZOOM_MIN, vp::ZOOM_MAX));
                    if requested <= vp::ZOOM_MIN || requested >= vp::ZOOM_MAX {
                        continue;
                    }

                    let new_scale = f64::from(state.scale());
                    let (x, y, w, h) = state.geometry();
                    for (anchor, old_offset, new_offset, displayed, viewport) in [
                        (ax, before.x, x, w, viewport.0),
                        (ay, before.y, y, h, viewport.1),
                    ] {
                        let anchor = f64::from(anchor);
                        let point_before = (anchor - f64::from(old_offset)) / old_scale;
                        // Project the original point independently of the offset returned
                        // by the operation, so a broken anchor correction cannot skip the check.
                        let ideal_offset = anchor - point_before * new_scale;
                        if displayed > viewport && (f64::from(viewport - displayed)..=0.0).contains(&ideal_offset) {
                            let point_after = (anchor - f64::from(new_offset)) / new_scale;
                            prop_assert!((point_before - point_after).abs() < 1e-2,
                                "{:?}: content point moved from {} to {}", op, point_before, point_after);
                        }
                    }
                }
            }

            /// An unclipped zoom step in followed by a step out restores zoom, scale, and offset.
            #[test]
            fn prop_zoom_in_then_out_round_trips(
                viewport in (1.0..4000.0f32, 1.0..4000.0f32),
                content in (1.0..4000.0f32, 1.0..4000.0f32),
                fit in fit_modes(),
                zoom in vp::ZOOM_MIN..=vp::ZOOM_MAX,
                pan in (-5000.0..5000.0f32, -5000.0..5000.0f32),
            ) {
                prop_assume!(zoom * ZOOM_STEP <= vp::ZOOM_MAX);
                let (cx, cy) = (viewport.0 / 2.0, viewport.1 / 2.0);
                let mut state = state_with(fit);
                state.resize(viewport.0, viewport.1);
                state.set_content(content.0, content.1);
                state.begin_pinch();
                state.pinch_to(zoom, cx, cy);
                state.pan_by(pan.0, pan.1);

                let scale = state.scale();
                let before = state.offset;
                state.zoom_step(true);
                let peak = state.offset;
                let new_scale = f64::from(state.scale());
                let displayed = state.displayed();
                for (anchor, start, peak, size, extent) in [
                    (cx, before.x, peak.x, displayed.width, viewport.0),
                    (cy, before.y, peak.y, displayed.height, viewport.1),
                ] {
                    let anchor = f64::from(anchor);
                    let point_before = (anchor - f64::from(start)) / f64::from(scale);
                    let ideal_offset = anchor - point_before * new_scale;
                    if size > extent && (f64::from(extent - size)..=0.0).contains(&ideal_offset) {
                        let point_after = (anchor - f64::from(peak)) / new_scale;
                        // Allow for f32 rounding in the scale ratio and offset arithmetic.
                        // The peak offset is rounded at the magnitude of the anchor too,
                        // so scale the bound by it, not only by the content point.
                        let magnitude = point_before.abs() + anchor.abs() / new_scale;
                        let tolerance = 8.0 * f64::from(f32::EPSILON) * magnitude;
                        prop_assert!((point_after - point_before).abs() <= tolerance,
                            "center content point moved from {} to {} (tolerance {})",
                            point_before, point_after, tolerance);
                    }
                }
                state.zoom_step(false);

                // Allow four f32 epsilons of relative error in zoom and scale.
                for (expected, actual) in [(zoom, state.zoom), (scale, state.scale())] {
                    prop_assert!((actual - expected).abs() <= 4.0 * f32::EPSILON * expected,
                        "expected {}, got {}", expected, actual);
                }

                // #920: The round trip is exact in exact arithmetic, but each step computes
                // anchor - (anchor - offset) * ratio in f32, so rounding error scales with the
                // largest magnitude involved (`m`). A sweep saw at most 3 ulps of `m`; 8 leaves
                // margin, and the original 1e-3 is the floor for small offsets. Keep the full
                // domain: real webtoon strips under Width fit reach offsets above 32768.
                for (start, peak, end, anchor) in [
                    (before.x, peak.x, state.offset.x, cx),
                    (before.y, peak.y, state.offset.y, cy),
                ] {
                    let m = start.abs().max(peak.abs()).max(anchor.abs());
                    let tolerance = 1e-3 + 8.0 * (m.next_up() - m);
                    prop_assert!((end - start).abs() <= tolerance,
                        "offset moved from {} to {} via {} (tolerance {})", start, end, peak, tolerance);
                }
            }

            /// Drag deltas remain relative to the press. Each scroll event adds
            /// its delta and clamps the result. On each axis that never clamps,
            /// the sequence matches a single scroll by the sum of the raw deltas.
            #[test]
            fn prop_pan_to_is_absolute_from_the_press_and_pan_by_accumulates(
                viewport in (1..4000u16, 1..4000u16),
                content in (1..4000u16, 1..4000u16),
                deltas in prop::collection::vec(
                    prop_oneof![(-20..20i16, -20..20i16), (-5000..5000i16, -5000..5000i16)],
                    2..20,
                ),
            ) {
                // Actual fit and integral dimensions/deltas keep the sums exact,
                // including the half-pixel offsets from centering odd sizes.
                let fitted = || {
                    let mut state = state_with(FitMode::Actual);
                    state.resize(f32::from(viewport.0), f32::from(viewport.1));
                    state.set_content(f32::from(content.0), f32::from(content.1));
                    state
                };
                let mut drag = fitted();
                let mut last_drag = fitted();
                drag.begin_pan();
                last_drag.begin_pan();
                let mut scroll = fitted();
                let mut summed_scroll = fitted();
                let start = scroll.offset;
                let displayed = scroll.displayed();
                let mut expected_scroll = start;
                let (mut sum_dx, mut sum_dy) = (0.0, 0.0);
                let (mut clamped_x, mut clamped_y) = (false, false);
                for &(dx, dy) in &deltas {
                    let (dx, dy) = (f32::from(dx), f32::from(dy));
                    drag.pan_to(dx, dy);
                    let drag_target = ViewPoint::new(start.x + dx, start.y + dy);
                    let expected_drag = vp::clamp_offset(displayed, drag.vp_size, drag_target);
                    prop_assert_eq!(drag.offset, expected_drag);

                    scroll.pan_by(dx, dy);
                    let scroll_target = ViewPoint::new(expected_scroll.x + dx, expected_scroll.y + dy);
                    expected_scroll = vp::clamp_offset(displayed, scroll.vp_size, scroll_target);
                    clamped_x |= expected_scroll.x != scroll_target.x;
                    clamped_y |= expected_scroll.y != scroll_target.y;
                    sum_dx += dx;
                    sum_dy += dy;
                    prop_assert_eq!(scroll.offset, expected_scroll);
                }

                let &(last_dx, last_dy) = deltas.last().expect("at least two drag deltas");
                last_drag.pan_to(f32::from(last_dx), f32::from(last_dy));
                prop_assert_eq!(drag.geometry(), last_drag.geometry());

                summed_scroll.pan_by(sum_dx, sum_dy);
                if !clamped_x {
                    prop_assert_eq!(scroll.offset.x, summed_scroll.offset.x);
                }
                if !clamped_y {
                    prop_assert_eq!(scroll.offset.y, summed_scroll.offset.y);
                }
            }
        }
    }

    /// Float comparison tolerance for geometry assertions.
    fn approx(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    /// A state with a fixed viewport and content, ready for interaction tests.
    /// 400x300 content into a 200x200 viewport (Whole fit): width ratio 0.5 <
    /// height ratio ~0.667, so the fit baseline is 0.5 and the page fits.
    fn state_with(fit: FitMode) -> ViewportState {
        let mut settings = Settings::default();
        settings.set_view_defaults(ResolvedView {
            fit_mode: fit,
            ..Default::default()
        });
        let mut s = ViewportState::from_settings(&settings);
        s.resize(200.0, 200.0);
        s.set_content(400.0, 300.0);
        s
    }

    /// A square-content state that overflows the viewport on BOTH axes once
    /// zoomed in. 600x600 content into 200x200 (Whole fit, pinned explicitly so
    /// the fixture is independent of the `Settings` default) -> baseline 1/3, so
    /// it fits EXACTLY at zoom 1.0; any zoom-in overflows both axes symmetrically.
    /// This isolates anchor/clamp assertions from the centering branch (which
    /// fires only when a displayed axis is `<=` the viewport).
    fn square_state() -> ViewportState {
        let mut settings = Settings::default();
        settings.set_view_defaults(ResolvedView {
            fit_mode: FitMode::Whole,
            ..Default::default()
        });
        let mut s = ViewportState::from_settings(&settings);
        s.resize(200.0, 200.0);
        s.set_content(600.0, 600.0);
        s
    }

    // ---- from_settings -----------------------------------------------------

    #[test]
    fn from_settings_adopts_fit_mode_and_starts_at_zoom_min() {
        // Whole is a NON-default variant (default is Width), so this proves the
        // setting is adopted rather than re-defaulted.
        let mut settings = Settings::default();
        settings.set_view_defaults(ResolvedView {
            fit_mode: FitMode::Whole,
            ..Default::default()
        });
        let s = ViewportState::from_settings(&settings);
        assert_eq!(s.fit_mode(), FitMode::Whole);
        assert!(approx(s.zoom, vp::ZOOM_MIN));
        assert_eq!(s.offset, ViewPoint::new(0.0, 0.0));
        assert_eq!(s.vp_size, ViewSize::new(0.0, 0.0));
        assert_eq!(s.content_size, ViewSize::new(0.0, 0.0));
        assert_eq!(s.pan_origin, ViewPoint::new(0.0, 0.0));
        assert!(approx(s.pinch_origin_zoom, vp::ZOOM_MIN));
    }

    // ---- set_content -------------------------------------------------------

    #[test]
    fn set_content_centers_offset_and_preserves_fit_and_zoom() {
        let mut s = state_with(FitMode::Whole);
        // Whole fit of 400x300 into 200x200 -> scale 0.5, displayed 200x150,
        // centered offset (0, 25).
        let (ox, oy, dw, dh) = s.geometry();
        assert!(approx(dw, 200.0));
        assert!(approx(dh, 150.0));
        assert!(approx(ox, 0.0)); // (200-200)/2
        assert!(approx(oy, 25.0)); // (200-150)/2
        assert_eq!(s.fit_mode(), FitMode::Whole);
        assert!(approx(s.zoom, vp::ZOOM_MIN));

        // A second content set keeps fit + zoom and re-centers for the new size.
        s.zoom = 2.0; // pretend the user had zoomed
        s.set_content(100.0, 100.0);
        assert!(
            approx(s.zoom, 2.0),
            "zoom must be preserved across set_content"
        );
        assert_eq!(s.fit_mode(), FitMode::Whole);
    }

    // ---- resize ------------------------------------------------------------

    #[test]
    fn resize_to_nan_does_not_panic_and_geometry_is_finite() {
        let mut state = state_with(FitMode::Whole);
        state.resize(f32::NAN, 200.0);
        assert_eq!(state.geometry(), (0.0, 0.0, 400.0, 300.0));
    }

    // ---- zoom_step / zoom_at -----------------------------------------------

    #[test]
    fn zoom_at_zero_delta_is_noop() {
        let mut s = state_with(FitMode::Whole);
        let before = s.geometry();
        let zoom_before = s.zoom;
        s.zoom_at(100.0, 100.0, 0.0);
        assert!(approx(s.zoom, zoom_before));
        let after = s.geometry();
        assert!(approx(before.0, after.0) && approx(before.1, after.1));
    }

    #[test]
    fn zoom_in_at_max_leaves_offset_unchanged() {
        // Square content that overflows once zoomed, so the offset is anchored and
        // not overridden by the centering branch.
        let mut s = square_state();
        for _ in 0..100 {
            s.zoom_step(true);
        }
        assert!(
            approx(s.zoom, vp::ZOOM_MAX),
            "precondition: zoom at ZOOM_MAX"
        );
        let before = s.geometry();
        let offset_before = s.offset;
        // A further zoom-in clamps new_zoom back to ZOOM_MAX (no change), so scale
        // is unchanged, anchored_zoom is identity, and the offset cannot drift.
        s.zoom_at(s.vp_size.width / 2.0, s.vp_size.height / 2.0, 1.0);
        assert!(approx(s.zoom, vp::ZOOM_MAX), "zoom stays at ZOOM_MAX");
        assert!(
            approx(s.offset.x, offset_before.x) && approx(s.offset.y, offset_before.y),
            "offset must not drift after a no-op zoom-in: {offset_before:?} vs {:?}",
            s.offset
        );
        let after = s.geometry();
        assert!(
            approx(before.0, after.0)
                && approx(before.1, after.1)
                && approx(before.2, after.2)
                && approx(before.3, after.3),
            "geometry must be unchanged: {before:?} vs {after:?}"
        );
    }

    // ---- Width fit vertical overflow ---------------------------------------

    /// A tall page under Width fit: 200x600 content in a 200x200 viewport. Width
    /// fit baseline = vp_w/c_w = 200/200 = 1.0, so displayed = 200x600. The x axis
    /// fits exactly (centered to 0); the y axis overflows by 400 and is pannable
    /// in `[vp - disp, 0] = [-400, 0]`.
    fn tall_width_state() -> ViewportState {
        let mut settings = Settings::default();
        settings.set_view_defaults(ResolvedView {
            fit_mode: FitMode::Width,
            ..Default::default()
        });
        let mut s = ViewportState::from_settings(&settings);
        s.resize(200.0, 200.0);
        s.set_content(200.0, 600.0);
        s
    }

    #[test]
    fn width_fit_tall_page_initial_geometry_centers_x_and_clamps_y() {
        let s = tall_width_state();
        let (ox, oy, dw, dh) = s.geometry();
        assert!(approx(dw, 200.0)); // 200 * 1.0
        assert!(approx(dh, 600.0)); // 600 * 1.0
                                    // x fits (200 <= 200) -> centered (200-200)/2 = 0.
        assert!(approx(ox, 0.0));
        // y overflows (600 > 200): centered_offset gives (200-600)/2 = -200, which
        // is inside [-400, 0] so clamp keeps it.
        assert!(approx(oy, -200.0));
    }

    // ---- reset -------------------------------------------------------------

    #[test]
    fn reset_restores_zoom_one_and_centers() {
        let mut s = state_with(FitMode::Whole);
        s.zoom_step(true);
        s.zoom_step(true);
        s.begin_pan();
        s.pan_to(-30.0, -20.0);
        s.reset();
        assert!(approx(s.zoom, vp::ZOOM_MIN));
        // Centered: Whole fit 400x300 into 200x200 -> displayed 200x150, offset
        // (0, 25).
        let (ox, oy, _, _) = s.geometry();
        assert!(approx(ox, 0.0));
        assert!(approx(oy, 25.0));
    }

    // ---- set_fit / cycle_fit -----------------------------------------------

    #[test]
    fn set_fit_resets_zoom_and_centers() {
        let mut s = state_with(FitMode::Whole);
        s.zoom_step(true);
        s.set_fit(FitMode::Actual);
        assert_eq!(s.fit_mode(), FitMode::Actual);
        assert!(approx(s.zoom, vp::ZOOM_MIN));
        // Actual fit -> scale 1.0, displayed 400x300; both axes overflow so the
        // centered offset ((200-400)/2, (200-300)/2) = (-100, -50) clamps in range.
        let (ox, oy, dw, dh) = s.geometry();
        assert!(approx(dw, 400.0));
        assert!(approx(dh, 300.0));
        assert!(approx(ox, -100.0));
        assert!(approx(oy, -50.0));
    }

    #[test]
    fn cycle_fit_transitions_whole_width_actual_whole() {
        let mut s = state_with(FitMode::Whole);
        assert_eq!(s.fit_mode(), FitMode::Whole);
        s.cycle_fit();
        assert_eq!(s.fit_mode(), FitMode::Width);
        s.cycle_fit();
        assert_eq!(s.fit_mode(), FitMode::Actual);
        s.cycle_fit();
        assert_eq!(s.fit_mode(), FitMode::Whole);
    }

    #[test]
    fn cycle_fit_resets_zoom_and_centers() {
        let mut s = state_with(FitMode::Whole);
        s.zoom_step(true);
        s.zoom_step(true);
        s.cycle_fit();
        assert!(
            approx(s.zoom, vp::ZOOM_MIN),
            "cycle_fit must reset zoom to 1.0"
        );
    }

    // ---- begin_pinch / pinch_to --------------------------------------------

    #[test]
    fn pinch_to_is_relative_to_origin_snapshot_not_cumulative() {
        let mut s = square_state();
        s.zoom_step(true); // base zoom 1.1 (in [1, 8], so base*1.5 won't clamp)
        s.begin_pinch();
        s.pinch_to(1.5, 100.0, 100.0);
        let zoom_first = s.zoom;
        // Same gesture scale again: still relative to the begin_pinch snapshot, so
        // the zoom must NOT change (base * 1.5 both times), unlike a cumulative model.
        s.pinch_to(1.5, 100.0, 100.0);
        assert!(
            approx(s.zoom, zoom_first),
            "pinch_to must be base*scale from the snapshot, not cumulative: {zoom_first} vs {}",
            s.zoom
        );
    }

    #[test]
    fn pinch_to_invalid_scale_is_noop() {
        let mut s = square_state();
        s.zoom_step(true);
        s.begin_pinch();
        let zoom_before = s.zoom;
        let offset_before = s.offset;
        for bad in [0.0_f32, -1.0, f32::NAN, f32::INFINITY] {
            s.pinch_to(bad, 100.0, 100.0);
            assert!(
                approx(s.zoom, zoom_before),
                "scale {bad} must be a no-op (zoom)"
            );
            assert!(
                approx(s.offset.x, offset_before.x) && approx(s.offset.y, offset_before.y),
                "scale {bad} must be a no-op (offset)"
            );
        }
    }
}
