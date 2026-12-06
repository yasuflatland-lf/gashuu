use super::*;
use crate::view_modes::ReadingDirection::{Ltr, Rtl};
use crate::view_modes::{CoverMode, SpreadLayout, SpreadMode};

// ---- helpers -----------------------------------------------------------

fn sp(leading: usize, trailing: Option<usize>) -> Spread {
    Spread { leading, trailing }
}

#[test]
fn free_functions_stay_at_zero_for_an_empty_book() {
    for layout in [SpreadLayout::Single, SpreadLayout::Double] {
        for cover in [CoverMode::Standalone, CoverMode::Paired] {
            assert_eq!(next_leading(0, layout, cover, 0), 0);
            assert_eq!(prev_leading(0, layout, cover, 0), 0);
            assert_eq!(normalize_leading(0, layout, cover, 0), 0);
        }
    }
}

// ---- DOUBLE + Paired ---------------------------------------------------

#[test]
fn double_paired_spread_at_last_partial_when_odd_total() {
    let m = SpreadLayout::Double;
    let c = CoverMode::Paired;
    // total 5: {0,1}{2,3}{4}
    assert_eq!(spread_at(5, m, c, 4), sp(4, None));
    // total 3: {0,1}{2}
    assert_eq!(spread_at(3, m, c, 2), sp(2, None));
    // total 1: {0}
    assert_eq!(spread_at(1, m, c, 0), sp(0, None));
}

// ---- DOUBLE + Standalone ----------------------------------------------

#[test]
fn double_standalone_spread_at_cover_then_pairs() {
    let m = SpreadLayout::Double;
    let c = CoverMode::Standalone;
    // total 6: {0}{1,2}{3,4}{5}
    assert_eq!(spread_at(6, m, c, 0), sp(0, None));
    assert_eq!(spread_at(6, m, c, 1), sp(1, Some(2)));
    assert_eq!(spread_at(6, m, c, 3), sp(3, Some(4)));
    assert_eq!(spread_at(6, m, c, 5), sp(5, None)); // last odd standalone
}

#[test]
fn double_standalone_last_start_values() {
    // last_start_standalone via normalize of a large index.
    let m = SpreadLayout::Double;
    let c = CoverMode::Standalone;
    assert_eq!(normalize_leading(1, m, c, 99), 0); // total<=1 -> 0
    assert_eq!(normalize_leading(2, m, c, 99), 1); // total-1=1 odd -> 1
    assert_eq!(normalize_leading(3, m, c, 99), 1); // total-1=2 even -> 1
    assert_eq!(normalize_leading(4, m, c, 99), 3); // total-1=3 odd -> 3
    assert_eq!(normalize_leading(5, m, c, 99), 3); // total-1=4 even -> 3
    assert_eq!(normalize_leading(6, m, c, 99), 5); // total-1=5 odd -> 5
}

#[test]
fn spread_accessors_report_the_pairing() {
    let ctx = SpreadContext::new(5, SpreadLayout::Double, CoverMode::Paired);
    let pair = ctx.spread_at(2);
    assert_eq!(pair.leading(), 2);
    assert_eq!(pair.trailing(), Some(3));
    assert!(pair.is_double());
    assert!(pair.contains(3));
    assert!(!pair.contains(4));

    let last = ctx.spread_at(4);
    assert_eq!(last.trailing(), None);
    assert!(!last.is_double());
    assert!(last.contains(4));

    let ctx = SpreadContext::new(2, SpreadLayout::Double, CoverMode::Standalone);
    let cover = ctx.spread_at(0);
    assert_eq!(cover.trailing(), None);
    assert!(cover.contains(0));
    assert!(!cover.contains(1));
}

mod props {
    use super::*;
    use proptest::prelude::*;

    fn leadings(total: usize, layout: SpreadLayout, cover: CoverMode) -> Vec<usize> {
        let mut lead = normalize_leading(total, layout, cover, 0);
        let mut pages = vec![lead];
        loop {
            let next = next_leading(total, layout, cover, lead);
            if next == lead {
                return pages;
            }
            assert!(next > lead && pages.len() < total);
            pages.push(next);
            lead = next;
        }
    }

    #[derive(Clone, Copy, Debug)]
    enum ReaderOp {
        Next,
        Prev,
        Jump(usize),
        Spread(SpreadMode),
        Cover(CoverMode),
        Resize(f32, f32),
        Load(Option<PageCount>),
    }

    fn reader_op() -> impl Strategy<Value = ReaderOp> {
        let width = prop_oneof![1.0f32..4000.0, Just(0.0), Just(f32::NAN)];
        let height = prop_oneof![1.0f32..4000.0, Just(0.0)];
        prop_oneof![
            Just(ReaderOp::Next),
            Just(ReaderOp::Prev),
            (0usize..400).prop_map(ReaderOp::Jump),
            spread_mode().prop_map(ReaderOp::Spread),
            cover_mode().prop_map(ReaderOp::Cover),
            (width, height).prop_map(|(w, h)| ReaderOp::Resize(w, h)),
            (0usize..300).prop_map(|n| ReaderOp::Load(PageCount::new(n))),
        ]
    }

    proptest! {
        /// Reading from start to finish shows each page exactly once, in book order.
        #[test]
        fn prop_spreads_partition_the_book(
            total in 1usize..=300,
            layout in layout(),
            cover in cover_mode(),
        ) {
            let mut pages = Vec::new();
            for lead in leadings(total, layout, cover) {
                let spread = spread_at(total, layout, cover, lead);
                prop_assert_eq!(spread.leading(), lead);
                let paired = layout == SpreadLayout::Double && lead + 1 < total
                    && !(lead == 0 && cover == CoverMode::Standalone);
                prop_assert_eq!(spread.trailing(), paired.then_some(lead + 1));
                pages.push(lead);
                pages.extend(spread.trailing());
            }
            prop_assert_eq!(pages, (0..total).collect::<Vec<_>>());
        }

        /// Opening a page selects its spread, including the last page for an overshoot.
        #[test]
        fn prop_normalize_selects_the_containing_spread(
            total in 1usize..=300,
            idx in 0usize..400,
            layout in layout(),
            cover in cover_mode(),
        ) {
            let lead = normalize_leading(total, layout, cover, idx);
            prop_assert!(leadings(total, layout, cover).contains(&lead));
            prop_assert!(spread_at(total, layout, cover, lead).contains(idx.min(total - 1)));
            prop_assert_eq!(normalize_leading(total, layout, cover, lead), lead);
            if layout == SpreadLayout::Single {
                prop_assert_eq!(spread_at(total, layout, cover, idx), sp(idx.min(total - 1), None));
            }
        }

        /// Turning a page moves one spread from the requested page and stops at either end.
        #[test]
        fn prop_next_prev_step_one_spread(
            total in 1usize..=300,
            idx in 0usize..400,
            layout in layout(),
            cover in cover_mode(),
        ) {
            let leads = leadings(total, layout, cover);
            let lead = normalize_leading(total, layout, cover, idx);
            let k = leads.iter().position(|&page| page == lead).unwrap();
            prop_assert_eq!(
                next_leading(total, layout, cover, idx),
                leads[(k + 1).min(leads.len() - 1)]
            );
            prop_assert_eq!(
                prev_leading(total, layout, cover, idx),
                leads[k.saturating_sub(1)]
            );
            let prev = |idx| prev_leading(total.max(3), SpreadLayout::Double, CoverMode::Standalone, idx);
            prop_assert_eq!(prev(2), 0);
            if total >= 5 {
                prop_assert_eq!(prev(4), 1);
            }
        }

        /// After any reader action, previewing or resuming the visible spread reopens it.
        #[test]
        fn prop_navigation_model(total in 1usize..=300, ops in prop::collection::vec(reader_op(), 0..60)) {
            let mut nav = navigation_with(total, SpreadMode::Single, CoverMode::Standalone);
            for op in ops {
                let before = nav.index();
                let moved = match op {
                    ReaderOp::Next => Some(nav.next()),
                    ReaderOp::Prev => Some(nav.prev()),
                    ReaderOp::Jump(page) => {
                        let moved = nav.jump_to(page);
                        if let Some(count) = nav.page_count() {
                            prop_assert!(nav.spread().unwrap().contains(page.min(count.last_index())));
                        }
                        Some(moved)
                    }
                    ReaderOp::Spread(mode) => { nav.set_spread_mode(mode); None }
                    ReaderOp::Cover(mode) => { nav.set_cover_mode(mode); None }
                    ReaderOp::Resize(w, h) => { nav.set_viewport_size(w, h); None }
                    ReaderOp::Load(count) => {
                        nav.set_page_count(count);
                        prop_assert_eq!(nav.page_count(), count);
                        None
                    }
                };
                let index = nav.index();
                if let Some(moved) = moved {
                    prop_assert_eq!(moved, before != index);
                }
                if let Some(count) = nav.page_count() {
                    let spread = nav.spread().unwrap();
                    prop_assert_eq!(nav.context().unwrap().normalize(index), index);
                    prop_assert_eq!(spread.leading(), index);
                    prop_assert_eq!(nav.preview_spread(index), Some(spread));
                    let resume = nav.resume_index_to_persist();
                    prop_assert!(resume < count.get());
                    prop_assert_eq!(nav.preview_spread(resume), Some(spread));
                } else {
                    prop_assert_eq!(nav.spread(), None);
                }
            }
        }
    }

    proptest! {
        #[test]
        fn prop_scrub_rtl_mirrors_ltr(count in 1usize..=5000, f in 0f32..=1.0) {
            let ltr = scrub_fraction_to_page(f, count, Ltr);
            let rtl = scrub_fraction_to_page(f, count, Rtl);
            prop_assert_eq!(ltr + rtl, count - 1);
        }

        #[test]
        fn prop_scrub_rtl_mirrors_ltr_at_half_steps(count in 2usize..=500, k_seed in any::<usize>()) {
            let last = count - 1;
            let k = k_seed % (2 * last + 1);
            let f = k as f32 / (2 * last) as f32;
            let ltr = scrub_fraction_to_page(f, count, Ltr);
            let rtl = scrub_fraction_to_page(f, count, Rtl);
            prop_assert_eq!(ltr + rtl, last);
        }

        /// Scrubbing moves through the book in reading direction and reaches both ends.
        #[test]
        fn prop_scrub_is_monotone_and_reaches_both_ends(
            count in 1usize..=5000,
            a in 0f32..=1.0,
            b in 0f32..=1.0,
        ) {
            let lo = a.min(b);
            let hi = a.max(b);
            let ltr = |f| scrub_fraction_to_page(f, count, Ltr);
            let rtl = |f| scrub_fraction_to_page(f, count, Rtl);
            prop_assert!(ltr(lo) <= ltr(hi));
            prop_assert!(rtl(lo) >= rtl(hi));
            prop_assert!(ltr(hi) < count);
            prop_assert!(rtl(lo) < count);
            prop_assert_eq!(ltr(0.0), 0);
            prop_assert_eq!(ltr(1.0), count - 1);
            prop_assert_eq!(rtl(0.0), count - 1);
            prop_assert_eq!(rtl(1.0), 0);
        }
    }

    #[derive(Debug, Clone, Copy)]
    enum ModeOp {
        SetSpread(SpreadMode),
        SetCover(CoverMode),
        SetModes(SpreadMode, CoverMode),
        Resize(bool),
    }

    impl ModeOp {
        fn apply(self, nav: &mut SpreadNavigation) {
            match self {
                Self::SetSpread(mode) => nav.set_spread_mode(mode),
                Self::SetCover(mode) => nav.set_cover_mode(mode),
                Self::SetModes(spread, cover) => nav.set_modes(spread, cover),
                Self::Resize(true) => nav.set_viewport_size(900.0, 1600.0),
                Self::Resize(false) => nav.set_viewport_size(1600.0, 900.0),
            };
        }
    }

    #[derive(Debug, Clone, Copy)]
    enum NavigationOp {
        Mode(ModeOp),
        Next,
        Prev,
        Jump(usize),
    }

    fn spread_mode() -> impl Strategy<Value = SpreadMode> {
        prop_oneof![
            Just(SpreadMode::Single),
            Just(SpreadMode::Double),
            Just(SpreadMode::Auto),
        ]
    }

    fn cover_mode() -> impl Strategy<Value = CoverMode> {
        prop_oneof![Just(CoverMode::Standalone), Just(CoverMode::Paired)]
    }

    fn layout() -> impl Strategy<Value = SpreadLayout> {
        prop_oneof![Just(SpreadLayout::Single), Just(SpreadLayout::Double)]
    }

    fn mode_op() -> impl Strategy<Value = ModeOp> {
        prop_oneof![
            spread_mode().prop_map(ModeOp::SetSpread),
            cover_mode().prop_map(ModeOp::SetCover),
            (spread_mode(), cover_mode())
                .prop_map(|(spread, cover)| ModeOp::SetModes(spread, cover)),
            any::<bool>().prop_map(ModeOp::Resize),
        ]
    }

    fn navigation_op() -> impl Strategy<Value = NavigationOp> {
        prop_oneof![
            mode_op().prop_map(NavigationOp::Mode),
            Just(NavigationOp::Next),
            Just(NavigationOp::Prev),
            (0usize..40).prop_map(NavigationOp::Jump),
        ]
    }

    proptest! {
        /// Returning to the starting spread mode, cover mode, and viewport
        /// restores the spread the reader was on.
        #[test]
        fn prop_mode_round_trip_restores_the_spread(
            total in 1usize..=40,
            spread in spread_mode(),
            cover in cover_mode(),
            portrait in any::<bool>(),
            page in 0usize..40,
            ops in proptest::collection::vec(mode_op(), 0..=8),
        ) {
            let mut nav = navigation_with(total, spread, cover);
            ModeOp::Resize(portrait).apply(&mut nav);
            nav.jump_to(page);
            let initial_index = nav.index();

            for op in ops {
                op.apply(&mut nav);
            }
            nav.set_modes(spread, cover);
            ModeOp::Resize(portrait).apply(&mut nav);

            prop_assert_eq!(nav.index(), initial_index);
        }

        /// After each navigation or mode change, the visible spread contains
        /// the anchor page and `index()` is a valid leading page.
        #[test]
        fn prop_anchor_stays_on_screen(
            total in 1usize..=40,
            spread in spread_mode(),
            cover in cover_mode(),
            portrait in any::<bool>(),
            page in 0usize..40,
            ops in proptest::collection::vec(navigation_op(), 0..=8),
        ) {
            let mut nav = navigation_with(total, spread, cover);
            ModeOp::Resize(portrait).apply(&mut nav);
            nav.jump_to(page);

            for op in ops {
                match op {
                    NavigationOp::Mode(mode) => mode.apply(&mut nav),
                    NavigationOp::Next => { nav.next(); }
                    NavigationOp::Prev => { nav.prev(); }
                    NavigationOp::Jump(page) => { nav.jump_to(page); }
                }
                prop_assert!(nav.spread().unwrap().contains(nav.anchor));
                prop_assert_eq!(nav.index(), nav.context().unwrap().normalize(nav.index()));
            }
        }
    }

    #[test]
    fn prop_every_spread_keeps_its_partner_invariant() {
        for total in 1usize..=64 {
            for layout in [SpreadLayout::Single, SpreadLayout::Double] {
                for cover in [CoverMode::Standalone, CoverMode::Paired] {
                    let ctx = SpreadContext::new(total, layout, cover);
                    for page in 0usize..80 {
                        let spread = ctx.spread_at(ctx.normalize(page));
                        assert!(spread
                            .trailing()
                            .is_none_or(|t| t == spread.leading() + 1 && t < total));
                        assert!(spread.leading() < total);
                        assert!(spread.contains(page.min(total - 1)));
                    }
                }
            }
        }
    }
}

// ---- SpreadNavigation -------------------------------------------------

#[test]
fn set_page_count_none_is_the_empty_book() {
    let mut nav = SpreadNavigation::new(SpreadMode::Double, CoverMode::Paired);
    nav.set_page_count(PageCount::new(5));
    assert!(nav.jump_to(3));
    assert_eq!(nav.index(), 2);

    nav.set_page_count(None);

    assert_eq!(nav.total(), 0);
    assert_eq!(nav.page_count(), None);
    assert_eq!(nav.index(), 0);
    assert_eq!(nav.spread(), None);
    assert_eq!(nav.preview_spread(0), None);
    assert!(!nav.jump_to(3));
    assert!(!nav.next());
    assert!(!nav.prev());
    assert_eq!(nav.resume_index_to_persist(), 0);
}

#[test]
fn mode_change_then_jump_lands_on_the_containing_spread() {
    let cases = [
        (
            SpreadMode::Single,
            CoverMode::Standalone,
            SpreadMode::Double,
            CoverMode::Paired,
            5,
            2,
            2,
        ),
        (
            SpreadMode::Single,
            CoverMode::Paired,
            SpreadMode::Double,
            CoverMode::Standalone,
            6,
            3,
            3,
        ),
        (
            SpreadMode::Double,
            CoverMode::Standalone,
            SpreadMode::Single,
            CoverMode::Standalone,
            5,
            2,
            2,
        ),
        (
            SpreadMode::Double,
            CoverMode::Standalone,
            SpreadMode::Single,
            CoverMode::Paired,
            5,
            2,
            2,
        ),
        (
            SpreadMode::Double,
            CoverMode::Standalone,
            SpreadMode::Double,
            CoverMode::Paired,
            6,
            2,
            2,
        ),
        (
            SpreadMode::Double,
            CoverMode::Paired,
            SpreadMode::Single,
            CoverMode::Standalone,
            3,
            1,
            1,
        ),
        (
            SpreadMode::Double,
            CoverMode::Paired,
            SpreadMode::Single,
            CoverMode::Paired,
            3,
            1,
            1,
        ),
        (
            SpreadMode::Double,
            CoverMode::Paired,
            SpreadMode::Double,
            CoverMode::Standalone,
            7,
            3,
            3,
        ),
    ];
    let mut failures = Vec::new();

    for (before_spread, before_cover, book_spread, book_cover, total, resume, expected) in cases {
        let mut nav = SpreadNavigation::new(before_spread, before_cover);
        nav.set_page_count(PageCount::new(total));
        nav.set_spread_mode(book_spread);
        nav.set_cover_mode(book_cover);
        nav.jump_to(resume);

        let spread = nav.spread();
        let contains = spread
            .is_some_and(|spread| spread.leading == resume || spread.trailing == Some(resume));
        if nav.index() != expected || !contains {
            failures.push(format!(
                    "resume {resume} of {total}: {before_spread:?}/{before_cover:?} -> \
                     {book_spread:?}/{book_cover:?}; index={}, spread={spread:?}, expected={expected}",
                    nav.index()
                ));
        }
    }

    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn set_viewport_size_returns_true_only_when_the_effective_layout_flips() {
    let cases = [
        ("landscape to portrait", 1600.0, 900.0, 900.0, 1200.0, true),
        ("portrait to landscape", 900.0, 1200.0, 1600.0, 900.0, true),
        (
            "landscape to landscape",
            1600.0,
            900.0,
            1200.0,
            900.0,
            false,
        ),
        ("portrait to portrait", 900.0, 1200.0, 600.0, 1000.0, false),
        ("square to zero", 1.0, 1.0, 0.0, 0.0, false),
        ("portrait to zero", 900.0, 1200.0, 0.0, 0.0, true),
        ("square to NaN", 1.0, 1.0, f32::NAN, f32::NAN, false),
        (
            "portrait to infinity",
            900.0,
            1200.0,
            f32::INFINITY,
            1.0,
            true,
        ),
        ("square to negative", 1.0, 1.0, -1.0, 1.0, false),
    ];
    let mut failures = Vec::new();

    for (label, before_width, before_height, width, height, expected) in cases {
        let mut nav = SpreadNavigation::new(SpreadMode::Auto, CoverMode::Standalone);
        nav.set_viewport_size(before_width, before_height);
        let actual = nav.set_viewport_size(width, height);
        if actual != expected {
            failures.push(format!("{label}: expected {expected}, got {actual}"));
        }
    }

    for spread_mode in [SpreadMode::Single, SpreadMode::Double] {
        let mut nav = SpreadNavigation::new(spread_mode, CoverMode::Standalone);
        nav.set_viewport_size(900.0, 1200.0);
        if nav.set_viewport_size(1600.0, 900.0) {
            failures.push(format!(
                "fixed {spread_mode:?} reported an effective-layout flip"
            ));
        }
    }

    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn set_page_count_resets_the_index() {
    let mut nav = SpreadNavigation::new(SpreadMode::Single, CoverMode::Standalone);
    nav.set_page_count(PageCount::new(5));
    assert!(nav.jump_to(3));

    nav.set_page_count(PageCount::new(7));

    assert_eq!(nav.total(), 7);
    assert_eq!(nav.index(), 0);
}

#[test]
fn next_prev_are_no_ops_at_zero_total() {
    let mut nav = SpreadNavigation::new(SpreadMode::Double, CoverMode::Paired);

    assert!(!nav.next());
    assert!(!nav.prev());
    assert_eq!(nav.index(), 0);
    assert_eq!(nav.spread(), None);
}

fn navigation_with(
    total: usize,
    spread_mode: SpreadMode,
    cover_mode: CoverMode,
) -> SpreadNavigation {
    let mut nav = SpreadNavigation::new(spread_mode, cover_mode);
    nav.set_page_count(PageCount::new(total));
    nav
}

#[test]
fn navigation_resume_index_to_persist_cases() {
    let empty = SpreadNavigation::new(SpreadMode::Single, CoverMode::Standalone);
    assert_eq!(empty.resume_index_to_persist(), 0);

    let mut single_mid = navigation_with(10, SpreadMode::Single, CoverMode::Standalone);
    assert!(single_mid.jump_to(5));
    assert_eq!(single_mid.resume_index_to_persist(), 5);

    let mut single_final = navigation_with(10, SpreadMode::Single, CoverMode::Standalone);
    assert!(single_final.jump_to(9));
    assert_eq!(single_final.resume_index_to_persist(), 9);

    let mut paired_final = navigation_with(10, SpreadMode::Double, CoverMode::Paired);
    assert!(paired_final.jump_to(8));
    assert_eq!(paired_final.index(), 8);
    assert_eq!(paired_final.resume_index_to_persist(), 9);

    let mut paired_mid = navigation_with(10, SpreadMode::Double, CoverMode::Paired);
    assert!(paired_mid.jump_to(2));
    assert_eq!(paired_mid.index(), 2);
    assert_eq!(paired_mid.resume_index_to_persist(), 2);

    let mut standalone_mid = navigation_with(10, SpreadMode::Single, CoverMode::Standalone);
    assert!(standalone_mid.jump_to(4));
    assert!(standalone_mid.set_spread_mode(SpreadMode::Double));
    assert_eq!(standalone_mid.index(), 3);
    assert_eq!(standalone_mid.resume_index_to_persist(), 3);

    let standalone_cover = navigation_with(2, SpreadMode::Double, CoverMode::Standalone);
    assert_eq!(standalone_cover.index(), 0);
    assert_eq!(standalone_cover.resume_index_to_persist(), 0);
}

#[test]
fn navigation_single_next_prev_and_clamping() {
    let mut nav = navigation_with(3, SpreadMode::Single, CoverMode::Standalone);
    assert!(nav.next());
    assert_eq!(nav.index(), 1);
    assert!(nav.next());
    assert_eq!(nav.index(), 2);
    assert!(!nav.next());
    assert_eq!(nav.index(), 2);
    assert!(nav.prev());
    assert_eq!(nav.index(), 1);
    assert!(nav.prev());
    assert_eq!(nav.index(), 0);
    assert!(!nav.prev());

    let mut one_page = navigation_with(1, SpreadMode::Single, CoverMode::Standalone);
    assert!(!one_page.next());
    assert!(!one_page.prev());
    assert_eq!(one_page.index(), 0);
}

#[test]
fn navigation_double_standalone_advances_by_spread() {
    let mut nav = navigation_with(6, SpreadMode::Double, CoverMode::Standalone);
    assert_eq!(nav.index(), 0);
    assert!(nav.next());
    assert_eq!(nav.index(), 1);
    assert!(nav.next());
    assert_eq!(nav.index(), 3);
    assert!(nav.next());
    assert_eq!(nav.index(), 5);
    assert!(!nav.next());
    assert_eq!(nav.index(), 5);
    assert!(nav.prev());
    assert_eq!(nav.index(), 3);
    assert!(nav.prev());
    assert_eq!(nav.index(), 1);
    assert!(nav.prev());
    assert_eq!(nav.index(), 0);
    assert!(!nav.prev());
}

#[test]
fn navigation_double_paired_advances_by_spread() {
    let mut nav = navigation_with(5, SpreadMode::Double, CoverMode::Paired);
    assert_eq!(nav.index(), 0);
    assert!(nav.next());
    assert_eq!(nav.index(), 2);
    assert!(nav.next());
    assert_eq!(nav.index(), 4);
    assert!(!nav.next());
    assert_eq!(nav.index(), 4);
    assert!(nav.prev());
    assert_eq!(nav.index(), 2);
    assert!(nav.prev());
    assert_eq!(nav.index(), 0);
    assert!(!nav.prev());
}

#[test]
fn navigation_jump_to_cases() {
    let mut empty = SpreadNavigation::new(SpreadMode::Single, CoverMode::Standalone);
    assert!(!empty.jump_to(0));
    assert_eq!(empty.index(), 0);

    let mut single = navigation_with(6, SpreadMode::Single, CoverMode::Standalone);
    assert!(!single.jump_to(0));
    assert!(single.jump_to(4));
    assert_eq!(single.index(), 4);
    assert!(single.jump_to(99));
    assert_eq!(single.index(), 5);

    let mut standalone = navigation_with(6, SpreadMode::Double, CoverMode::Standalone);
    assert!(standalone.jump_to(2));
    assert_eq!(standalone.index(), 1);
    assert!(standalone.jump_to(4));
    assert_eq!(standalone.index(), 3);

    let mut paired = navigation_with(6, SpreadMode::Double, CoverMode::Paired);
    assert!(!paired.jump_to(1));
    assert_eq!(paired.index(), 0);
    assert!(paired.jump_to(3));
    assert_eq!(paired.index(), 2);
    assert!(paired.jump_to(5));
    assert_eq!(paired.index(), 4);
}

#[test]
fn navigation_preview_spread_cases() {
    let paired = navigation_with(10, SpreadMode::Double, CoverMode::Paired);
    assert_eq!(paired.preview_spread(3), Some(sp(2, Some(3))));

    let paired_tail = navigation_with(2, SpreadMode::Double, CoverMode::Paired);
    assert_eq!(paired_tail.preview_spread(1), Some(sp(0, Some(1))));

    let standalone = navigation_with(10, SpreadMode::Double, CoverMode::Standalone);
    assert_eq!(standalone.preview_spread(0), Some(sp(0, None)));

    let single = navigation_with(10, SpreadMode::Single, CoverMode::Standalone);
    assert_eq!(single.preview_spread(3), Some(sp(3, None)));

    let empty = SpreadNavigation::new(SpreadMode::Single, CoverMode::Standalone);
    assert_eq!(empty.preview_spread(3), None);
}

#[test]
fn navigation_preview_is_double_cases() {
    let standalone = navigation_with(6, SpreadMode::Double, CoverMode::Standalone);
    assert!(!standalone.preview_is_double(0));
    assert!(standalone.preview_is_double(1));
    assert!(standalone.preview_is_double(2));
    assert!(standalone.preview_is_double(3));
    assert!(!standalone.preview_is_double(5));
    assert_eq!(standalone.index(), 0, "preview must not move the index");

    let empty = SpreadNavigation::new(SpreadMode::Single, CoverMode::Standalone);
    assert!(!empty.preview_is_double(0));

    let single = navigation_with(6, SpreadMode::Single, CoverMode::Standalone);
    assert!(!single.preview_is_double(0));
    assert!(!single.preview_is_double(3));

    let paired = navigation_with(6, SpreadMode::Double, CoverMode::Paired);
    assert!(paired.preview_is_double(0));
    assert!(paired.preview_is_double(1));
    assert!(paired.preview_is_double(4));
    assert_eq!(paired.index(), 0, "preview must not move the index");

    let paired_odd = navigation_with(5, SpreadMode::Double, CoverMode::Paired);
    assert!(paired_odd.preview_is_double(0));
    assert!(!paired_odd.preview_is_double(4));
}

#[test]
fn navigation_mode_setters_are_idempotent_and_follow_the_anchor() {
    let mut spread = navigation_with(6, SpreadMode::Single, CoverMode::Standalone);
    assert!(spread.jump_to(2));
    assert!(!spread.set_spread_mode(SpreadMode::Single));
    assert_eq!(spread.index(), 2);
    assert!(spread.set_spread_mode(SpreadMode::Double));
    assert_eq!(spread.index(), 1);

    let mut cover = navigation_with(6, SpreadMode::Double, CoverMode::Standalone);
    assert!(cover.jump_to(5));
    assert!(!cover.set_cover_mode(CoverMode::Standalone));
    assert_eq!(cover.index(), 5);
    assert!(cover.set_cover_mode(CoverMode::Paired));
    assert_eq!(cover.index(), 4);
    assert!(cover.set_cover_mode(CoverMode::Standalone));
    assert_eq!(cover.index(), 5);
}

#[test]
fn cover_toggle_twice_returns_to_the_same_spread() {
    let mut nav = navigation_with(8, SpreadMode::Double, CoverMode::Paired);
    assert!(nav.jump_to(6));

    assert!(nav.set_cover_mode(CoverMode::Standalone));
    assert_eq!(nav.index(), 5);
    assert_eq!(nav.spread(), Some(sp(5, Some(6))));

    assert!(nav.set_cover_mode(CoverMode::Paired));
    assert_eq!(nav.index(), 6);
}

#[test]
fn set_modes_keeps_the_anchor_page_on_screen() {
    let mut nav = navigation_with(10, SpreadMode::Single, CoverMode::Standalone);
    assert!(nav.jump_to(4));
    assert!(nav.set_modes(SpreadMode::Double, CoverMode::Paired));
    assert_eq!(nav.index(), 4);
    assert_eq!(nav.spread(), Some(sp(4, Some(5))));
    assert!(!nav.set_modes(SpreadMode::Double, CoverMode::Paired));

    let mut sequential = navigation_with(10, SpreadMode::Single, CoverMode::Standalone);
    assert!(sequential.jump_to(4));
    assert!(sequential.set_spread_mode(SpreadMode::Double));
    assert!(sequential.set_cover_mode(CoverMode::Paired));
    assert_eq!(sequential.index(), 4);
}

#[test]
fn auto_resize_round_trip_keeps_the_position() {
    let mut nav = navigation_with(10, SpreadMode::Auto, CoverMode::Standalone);
    nav.set_viewport_size(1600.0, 900.0);
    assert!(nav.jump_to(4));

    assert!(nav.set_viewport_size(900.0, 1600.0));
    assert_eq!(nav.index(), 3);
    assert!(nav.spread().unwrap().contains(4));

    assert!(nav.set_viewport_size(1600.0, 900.0));
    assert_eq!(nav.index(), 4);
}

#[test]
fn navigation_moves_the_anchor() {
    let mut nav = navigation_with(10, SpreadMode::Double, CoverMode::Standalone);
    assert!(nav.next());
    assert!(nav.next());
    assert_eq!(nav.index(), 3);

    assert!(nav.set_spread_mode(SpreadMode::Single));
    assert_eq!(nav.index(), 3);
    assert!(nav.next());
    assert_eq!(nav.index(), 4);

    assert!(nav.set_spread_mode(SpreadMode::Double));
    assert_eq!(nav.index(), 3);
    assert_eq!(nav.spread(), Some(sp(3, Some(4))));

    assert!(nav.set_spread_mode(SpreadMode::Single));
    assert_eq!(nav.index(), 4);
}

#[test]
fn jump_to_a_visible_page_re_anchors() {
    let mut nav = navigation_with(10, SpreadMode::Single, CoverMode::Standalone);
    assert!(nav.jump_to(6));
    assert!(nav.set_spread_mode(SpreadMode::Double));
    assert_eq!(nav.index(), 5);

    assert!(!nav.jump_to(5));
    assert!(nav.set_spread_mode(SpreadMode::Single));
    assert_eq!(nav.index(), 5);
}

#[test]
fn no_op_next_at_the_end_keeps_the_anchor() {
    let mut nav = navigation_with(4, SpreadMode::Single, CoverMode::Paired);
    assert!(nav.jump_to(3));
    assert!(nav.set_spread_mode(SpreadMode::Double));
    assert_eq!(nav.index(), 2);
    assert_eq!(nav.spread(), Some(sp(2, Some(3))));

    assert!(!nav.next());
    assert!(nav.set_spread_mode(SpreadMode::Single));
    assert_eq!(nav.index(), 3);
}

#[test]
fn navigation_auto_resolves_from_viewport() {
    let mut portrait = navigation_with(6, SpreadMode::Auto, CoverMode::Standalone);
    assert!(portrait.set_viewport_size(900.0, 1200.0));
    assert_eq!(portrait.spread(), Some(sp(0, None)));
    assert!(portrait.next());
    assert_eq!(portrait.index(), 1);
    assert_eq!(portrait.spread(), Some(sp(1, Some(2))));
    assert!(portrait.next());
    assert_eq!(portrait.index(), 3);
    assert!(portrait.next());
    assert_eq!(portrait.index(), 5);
    assert_eq!(portrait.spread(), Some(sp(5, None)));

    let mut landscape = navigation_with(5, SpreadMode::Auto, CoverMode::Standalone);
    assert!(!landscape.set_viewport_size(1600.0, 900.0));
    assert!(landscape.next());
    assert_eq!(landscape.index(), 1);
    assert_eq!(landscape.spread(), Some(sp(1, None)));
    assert!(landscape.next());
    assert_eq!(landscape.index(), 2);
    assert_eq!(landscape.spread(), Some(sp(2, None)));
}

#[test]
fn navigation_auto_portrait_with_paired_cover_advances_by_spread() {
    let mut nav = navigation_with(5, SpreadMode::Auto, CoverMode::Paired);
    assert!(nav.set_viewport_size(900.0, 1200.0));
    assert_eq!(nav.spread(), Some(sp(0, Some(1))));
    assert!(nav.next());
    assert_eq!(nav.index(), 2);
    assert_eq!(nav.spread(), Some(sp(2, Some(3))));
    assert!(nav.next());
    assert_eq!(nav.index(), 4);
    assert_eq!(nav.spread(), Some(sp(4, None)));
    assert!(!nav.next());
    assert_eq!(nav.index(), 4);
}

#[test]
fn navigation_viewport_flip_renormalizes_and_fixed_modes_ignore_aspect() {
    let mut auto_paired = navigation_with(6, SpreadMode::Auto, CoverMode::Paired);
    assert!(!auto_paired.set_viewport_size(1600.0, 900.0));
    assert!(auto_paired.next());
    assert_eq!(auto_paired.index(), 1);
    assert!(auto_paired.set_viewport_size(900.0, 1200.0));
    assert_eq!(auto_paired.index(), 0);

    let mut fixed = navigation_with(6, SpreadMode::Double, CoverMode::Standalone);
    assert!(fixed.next());
    let before = fixed.index();
    assert!(!fixed.set_viewport_size(900.0, 1200.0));
    assert_eq!(fixed.index(), before);
    assert!(!fixed.set_viewport_size(1600.0, 900.0));
    assert_eq!(fixed.index(), before);
}

#[test]
fn navigation_set_auto_uses_current_viewport() {
    let mut portrait = navigation_with(6, SpreadMode::Single, CoverMode::Standalone);
    assert!(portrait.jump_to(2));
    portrait.set_viewport_size(900.0, 1200.0);
    assert!(portrait.set_spread_mode(SpreadMode::Auto));
    assert_eq!(portrait.spread_mode(), SpreadMode::Auto);
    assert_eq!(portrait.index(), 1);

    let mut landscape = navigation_with(6, SpreadMode::Single, CoverMode::Standalone);
    assert!(landscape.jump_to(2));
    landscape.set_viewport_size(1600.0, 900.0);
    assert!(landscape.set_spread_mode(SpreadMode::Auto));
    assert_eq!(landscape.spread_mode(), SpreadMode::Auto);
    assert_eq!(landscape.index(), 2);
}

#[test]
fn scrub_rtl_mirrors_ltr_at_the_half_step_of_two_pages() {
    assert_eq!(scrub_fraction_to_page(0.5, 2, Ltr), 1);
    assert_eq!(scrub_fraction_to_page(0.5, 2, Rtl), 0);
}

#[test]
fn scrub_fraction_zero_count_is_zero_guard() {
    assert_eq!(scrub_fraction_to_page(0.0, 0, Ltr), 0);
    assert_eq!(scrub_fraction_to_page(0.5, 0, Ltr), 0);
    assert_eq!(scrub_fraction_to_page(1.0, 0, Rtl), 0);
}

#[test]
fn scrub_fraction_ltr_maps_ends_and_midpoint() {
    assert_eq!(scrub_fraction_to_page(0.0, 10, Ltr), 0);
    assert_eq!(scrub_fraction_to_page(1.0, 10, Ltr), 9);
    assert_eq!(scrub_fraction_to_page(0.5, 10, Ltr), 5);
}

#[test]
fn scrub_fraction_rtl_mirrors_the_track() {
    assert_eq!(scrub_fraction_to_page(0.0, 10, Rtl), 9);
    assert_eq!(scrub_fraction_to_page(1.0, 10, Rtl), 0);
    assert_eq!(scrub_fraction_to_page(0.5, 10, Rtl), 4);
}

#[test]
fn scrub_fraction_clamps_out_of_range_input() {
    assert_eq!(scrub_fraction_to_page(-0.4, 5, Ltr), 0);
    assert_eq!(scrub_fraction_to_page(1.7, 5, Ltr), 4);
    assert_eq!(scrub_fraction_to_page(-0.4, 5, Rtl), 4);
    assert_eq!(scrub_fraction_to_page(1.7, 5, Rtl), 0);
}

#[test]
fn scrub_fraction_ties_go_to_the_screen_right_page() {
    assert_eq!(scrub_fraction_to_page(0.125, 5, Ltr), 1);
    assert_eq!(scrub_fraction_to_page(0.375, 5, Ltr), 2);
    assert_eq!(scrub_fraction_to_page(0.124, 5, Ltr), 0);
    assert_eq!(scrub_fraction_to_page(0.875, 5, Rtl), 0);
    assert_eq!(scrub_fraction_to_page(0.625, 5, Rtl), 1);
}

#[test]
fn scrub_fraction_non_finite_single_page_is_zero() {
    assert_eq!(scrub_fraction_to_page(f32::NAN, 1, Rtl), 0);
    assert_eq!(scrub_fraction_to_page(f32::INFINITY, 1, Ltr), 0);
}

#[test]
fn scrub_fraction_odd_span_rtl_half_step_mirrors_ltr() {
    assert_eq!(scrub_fraction_to_page(0.5, 4, Ltr), 2);
    assert_eq!(scrub_fraction_to_page(0.5, 4, Rtl), 1);
}

#[test]
fn scrub_fraction_is_total_function_no_nan_panic() {
    let page = scrub_fraction_to_page(f32::NAN, 8, Ltr);
    assert_eq!(page, 0);
    let rtl_page = scrub_fraction_to_page(f32::INFINITY, 8, Rtl);
    assert_eq!(rtl_page, 7);
}

#[test]
fn scrub_commit_path_jumps_via_jump_to() {
    let mut nav = navigation_with(8, SpreadMode::Single, CoverMode::Standalone);
    let page = scrub_fraction_to_page(1.0, nav.total(), Ltr);
    assert_eq!(page, 7);
    assert!(nav.jump_to(page));
    assert_eq!(nav.index(), 7);

    let mut rtl_nav = navigation_with(8, SpreadMode::Single, CoverMode::Standalone);
    let page = scrub_fraction_to_page(0.0, rtl_nav.total(), Rtl);
    assert_eq!(page, 7);
    assert!(rtl_nav.jump_to(page));
    assert_eq!(rtl_nav.index(), 7);
}
