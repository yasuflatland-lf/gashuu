use crate::{
    backend::BookBackend, dialog_session::DialogSession, viewer_state::ViewerState,
    viewport::ViewportState,
};
use gashuu_core::{ResolvedView, Settings};
use std::{cell::RefCell, rc::Rc};

/// The single read/write path for the runtime view modes. Direction, spread and
/// cover live in `ViewerState`; fit lives in `ViewportState`.
#[derive(Clone)]
pub(crate) struct RuntimeView {
    state: Rc<RefCell<ViewerState>>,
    viewport: Rc<RefCell<ViewportState>>,
}

impl RuntimeView {
    pub(crate) fn new(
        state: Rc<RefCell<ViewerState>>,
        viewport: Rc<RefCell<ViewportState>>,
    ) -> Self {
        Self { state, viewport }
    }

    /// The four modes in effect now.
    pub(crate) fn current(&self) -> ResolvedView {
        let state = self.state.borrow();
        let fit_mode = self.viewport.borrow().fit_mode();
        ResolvedView {
            reading_direction: state.reading_direction(),
            spread_mode: state.spread_mode(),
            cover_mode: state.cover_mode(),
            fit_mode,
        }
    }

    /// Set direction, spread, cover, and fit, resetting zoom. The anchor page
    /// stays unchanged, and the visible spread is derived on read.
    pub(crate) fn apply(&self, view: ResolvedView) {
        self.state.borrow_mut().set_layout_modes(
            view.reading_direction,
            view.spread_mode,
            view.cover_mode,
        );
        self.viewport.borrow_mut().set_fit(view.fit_mode);
    }

    /// Install the global defaults after releasing the settings borrow.
    pub(crate) fn apply_global(&self, settings: &RefCell<Settings>) {
        let view = settings.borrow().view_defaults();
        self.apply(view);
    }

    /// Write the current view into the global defaults.
    pub(crate) fn store_as_global(&self, settings: &mut Settings) {
        settings.set_view_defaults(self.current());
    }

    /// Whether a book is installed in the viewer.
    pub(crate) fn has_open_book(&self) -> bool {
        self.state.borrow().open_book().is_some()
    }

    /// Close the viewer and its backend session, restore globals, and discard
    /// the book's pending reset intent. Returns whether a session was released.
    pub(crate) fn close_open_book(
        &self,
        backend: &dyn BookBackend,
        settings: &RefCell<Settings>,
        dialog_session: &RefCell<DialogSession>,
    ) -> bool {
        let session = self.state.borrow_mut().close();
        if let Some(session) = session {
            backend.close(session);
        }
        self.apply_global(settings);
        dialog_session.borrow_mut().clear_pending_inherit();
        session.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::{
        fake::{Call, FakeBackend},
        OpenedBook,
    };
    use gashuu_core::{BookId, CoverMode, FitMode, ReadingDirection, SpreadMode, ZOOM_MIN};

    const GLOBAL_VIEW: ResolvedView = ResolvedView {
        reading_direction: ReadingDirection::Ltr,
        spread_mode: SpreadMode::Single,
        cover_mode: CoverMode::Standalone,
        fit_mode: FitMode::Whole,
    };
    const BOOK_VIEW: ResolvedView = ResolvedView {
        reading_direction: ReadingDirection::Rtl,
        spread_mode: SpreadMode::Double,
        cover_mode: CoverMode::Paired,
        fit_mode: FitMode::Width,
    };

    fn from_settings(settings: &Settings) -> RuntimeView {
        RuntimeView::new(
            Rc::new(RefCell::new(ViewerState::from_settings(settings))),
            Rc::new(RefCell::new(ViewportState::from_settings(settings))),
        )
    }

    fn fresh_runtime() -> RuntimeView {
        RuntimeView::new(
            Rc::new(RefCell::new(ViewerState::new())),
            Rc::new(RefCell::new(ViewportState::from_settings(
                &Settings::default(),
            ))),
        )
    }

    #[test]
    fn current_reads_all_four_modes() {
        let expected = ResolvedView {
            fit_mode: FitMode::Actual,
            ..BOOK_VIEW
        };
        let mut settings = Settings::default();
        settings.set_view_defaults(expected);
        let runtime = from_settings(&settings);

        assert_eq!(runtime.current(), expected);
    }

    #[test]
    fn apply_installs_the_whole_view_once() {
        let mut settings = Settings::default();
        settings.set_view_defaults(GLOBAL_VIEW);
        let runtime = from_settings(&settings);
        runtime.state.borrow_mut().install_test_book(10);
        assert!(runtime.state.borrow_mut().jump_to(4));

        runtime.apply(BOOK_VIEW);

        assert_eq!(runtime.current(), BOOK_VIEW);
        let state = runtime.state.borrow();
        assert_eq!(state.index(), 4);
        let spread = state.current_spread().unwrap();
        assert!(spread.contains(4));
        assert!(spread.contains(5));
    }

    #[test]
    fn apply_sets_direction_spread_cover() {
        let runtime = fresh_runtime();
        runtime.apply(ResolvedView {
            fit_mode: FitMode::Actual,
            ..BOOK_VIEW
        });

        let s = runtime.state.borrow();
        assert_eq!(s.reading_direction(), ReadingDirection::Rtl);
        assert_eq!(s.spread_mode(), SpreadMode::Double);
        assert_eq!(s.cover_mode(), CoverMode::Paired);
    }

    #[test]
    fn apply_sets_fit_and_resets_zoom() {
        let runtime = fresh_runtime();
        {
            let mut viewport = runtime.viewport.borrow_mut();
            viewport.resize(200.0, 200.0);
            viewport.set_content(200.0, 200.0);
            viewport.zoom_step(true);
            assert!(
                viewport.geometry().2 > 200.0 * ZOOM_MIN,
                "test setup must start zoomed above ZOOM_MIN"
            );
        }

        runtime.apply(ResolvedView {
            fit_mode: FitMode::Actual,
            ..GLOBAL_VIEW
        });

        let viewport = runtime.viewport.borrow();
        assert_eq!(viewport.fit_mode(), FitMode::Actual);
        assert_eq!(
            viewport.geometry().2,
            200.0 * ZOOM_MIN,
            "applying the resolved fit must reset zoom to ZOOM_MIN"
        );
    }

    #[test]
    fn apply_global_installs_view_defaults() {
        let runtime = from_settings(&Settings::default());
        let mut globals = Settings::default();
        globals.set_view_defaults(ResolvedView {
            reading_direction: ReadingDirection::Ltr,
            spread_mode: SpreadMode::Double,
            cover_mode: CoverMode::Paired,
            fit_mode: FitMode::Actual,
        });
        let expected = globals.view_defaults();

        runtime.apply_global(&RefCell::new(globals));

        assert_eq!(runtime.current(), expected);
    }

    #[test]
    fn store_as_global_writes_all_four_fields() {
        let mut settings = Settings::default();
        let runtime = from_settings(&settings);
        let view = ResolvedView {
            reading_direction: ReadingDirection::Ltr,
            spread_mode: SpreadMode::Double,
            cover_mode: CoverMode::Paired,
            fit_mode: FitMode::Actual,
        };
        runtime.apply(view);

        runtime.store_as_global(&mut settings);

        assert_eq!(settings.view_defaults(), view);
    }

    #[test]
    fn close_open_book_releases_the_session_installs_globals_and_clears_pending_inherit() {
        let backend = FakeBackend::new();
        let session = backend.new_session();
        let mut settings = Settings::default();
        settings.set_view_defaults(GLOBAL_VIEW);
        let runtime = from_settings(&settings);
        let settings = RefCell::new(settings);
        let dialog_session = RefCell::new(DialogSession::new());
        let _ = runtime.state.borrow_mut().install_opened(&OpenedBook {
            session,
            id: BookId::new("book.cbz"),
            page_count: gashuu_core::PageCount::new(6),
            skipped: 0,
            listing_truncated: false,
            is_dir: false,
        });
        runtime.apply(BOOK_VIEW);
        dialog_session
            .borrow_mut()
            .reset_to_global(&runtime, &settings);
        assert!(dialog_session.borrow().inherit_pending(runtime.current()));
        runtime.apply(BOOK_VIEW);

        assert!(runtime.close_open_book(backend.as_ref(), &settings, &dialog_session));

        assert_eq!(backend.calls(), [Call::Close(session)]);
        assert_eq!(runtime.state.borrow().session(), None);
        assert_eq!(runtime.current(), GLOBAL_VIEW);
        assert!(!dialog_session.borrow().inherit_pending(runtime.current()));
    }

    #[test]
    fn close_open_book_without_a_session_returns_false() {
        let backend = FakeBackend::new();
        let mut globals = Settings::default();
        globals.set_view_defaults(GLOBAL_VIEW);
        let runtime = fresh_runtime();
        runtime.apply(BOOK_VIEW);
        let settings = RefCell::new(globals);
        let dialog_session = RefCell::new(DialogSession::new());

        assert!(!runtime.close_open_book(backend.as_ref(), &settings, &dialog_session));

        assert_eq!(runtime.current(), GLOBAL_VIEW);
    }
}
