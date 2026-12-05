//! `ReadingProgress`: the one durable fact this app records — how far a reader got
//! in a book — modeled as an immutable core value object.

use std::num::NonZeroUsize;

/// How far a reader got in a book: the last-viewed resume page index
/// and the known total page count (`None` = unknown). The carousel and resume
/// logic use this value to derive the reading fraction and 1-based display page.
/// Each [`crate::Book`] stores this value and persists its components as the
/// flat `last_page` and `page_count` fields.
///
/// Semantics note (load-bearing): `last_viewed` stores the *leading page of the
/// last-viewed spread*, except that a spread containing the final page stores the
/// final page index so completion is representable. Both values resume to the
/// same spread after normalization. This is the reader's resume position, NOT
/// "the furthest page the reader saw", so it can decrease when the reader turns
/// back. Page-count measurements keep the recorded index. Reads clamp it to
/// the final page when the total is known.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ReadingProgress {
    last_viewed: usize,
    total: Option<NonZeroUsize>,
}

impl ReadingProgress {
    /// Store the recorded page index verbatim with the optional total.
    pub fn new(last_viewed: usize, total: Option<NonZeroUsize>) -> Self {
        Self { last_viewed, total }
    }
    /// Replace the total and keep the recorded index.
    pub(crate) fn with_total(self, total: NonZeroUsize) -> Self {
        Self::new(self.last_viewed, Some(total))
    }
    /// Record the reader's page. Writing back the displayed resume page
    /// preserves the original index when the displayed page was clamped.
    pub(crate) fn with_last_viewed(self, page: usize) -> Self {
        if page == self.last_viewed() {
            return self;
        }
        Self::new(page, self.total)
    }
    /// Zero-based resume index, clamped to the final index when the total is known.
    pub fn last_viewed(&self) -> usize {
        self.total.map_or(self.last_viewed, |total| {
            self.last_viewed.min(total.get() - 1)
        })
    }
    /// Recorded index for persistence. It can exceed the final page index.
    pub(crate) fn recorded(&self) -> usize {
        self.last_viewed
    }
    /// Total pages (`None` = unknown).
    pub fn total(&self) -> Option<NonZeroUsize> {
        self.total
    }
    /// 1-based display page (`last_viewed() + 1`, saturating). Always >= 1.
    pub fn current(&self) -> usize {
        self.last_viewed().saturating_add(1)
    }
    /// Position-normalized reading fraction in `0.0..=1.0`.
    ///
    /// Uses the last page index (`total - 1`) as the span so the final page reads
    /// exactly `1.0`. A one-page book yields `1.0` and an unknown total yields `0.0`.
    pub fn fraction(&self) -> f32 {
        match self.total {
            Some(total) if total.get() == 1 => 1.0,
            Some(total) => self.last_viewed() as f32 / (total.get() - 1) as f32,
            None => 0.0,
        }
    }

    /// Keep the known-total member with the largest resume index, preferring
    /// the first on ties. With unknown totals, keep the largest recorded index.
    /// An empty iterator yields the default progress.
    pub(crate) fn merged(members: impl IntoIterator<Item = Self>) -> Self {
        let mut known: Option<Self> = None;
        let mut unknown_page = 0;
        for member in members {
            if member.total.is_some() {
                if known.is_none_or(|best| member.last_viewed() > best.last_viewed()) {
                    known = Some(member);
                }
            } else {
                unknown_page = unknown_page.max(member.last_viewed);
            }
        }
        known.unwrap_or(Self::new(unknown_page, None))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::num::NonZeroUsize;

    fn nz(value: usize) -> Option<NonZeroUsize> {
        NonZeroUsize::new(value)
    }

    #[test]
    fn with_total_keeps_the_recorded_position() {
        let progress = ReadingProgress::new(9, nz(10)).with_total(nz(5).unwrap());
        assert_eq!(progress.last_viewed(), 4);
        assert_eq!(progress.total(), NonZeroUsize::new(5));
        assert_eq!(progress.with_total(nz(10).unwrap()).last_viewed(), 9);
    }

    #[test]
    fn with_last_viewed_records_and_reads_clamped() {
        let progress = ReadingProgress::new(2, nz(5)).with_last_viewed(9);
        assert_eq!(progress.last_viewed(), 4);
        assert_eq!(progress.recorded(), 9);
        assert_eq!(progress.total(), NonZeroUsize::new(5));
    }

    #[test]
    fn with_last_viewed_of_the_clamped_read_keeps_the_recorded_index() {
        let original = ReadingProgress::new(9, nz(5));
        let progress = original.with_last_viewed(4);
        assert_eq!(progress.recorded(), 9);
        assert_eq!(progress, original);
    }

    #[test]
    fn with_last_viewed_of_another_page_records_it() {
        let progress = ReadingProgress::new(9, nz(5)).with_last_viewed(3);
        assert_eq!(progress.recorded(), 3);
        assert_eq!(progress.last_viewed(), 3);
    }

    #[test]
    fn with_last_viewed_is_verbatim_when_total_unknown() {
        let progress = ReadingProgress::default().with_last_viewed(9);
        assert_eq!(progress.last_viewed(), 9);
        assert_eq!(progress.total(), None);
    }

    #[test]
    fn default_is_unread_unknown_total() {
        assert_eq!(ReadingProgress::default(), ReadingProgress::new(0, None));
    }

    // --- merged ---

    #[test]
    fn merged_unknown_totals_keep_largest_recorded_index() {
        let higher = ReadingProgress::new(50, None);
        let lower = ReadingProgress::new(3, None);
        for members in [[higher, lower], [lower, higher]] {
            let merged = ReadingProgress::merged(members);
            assert_eq!(merged.recorded(), 50);
            assert_eq!(merged.total(), None);
        }
    }

    #[test]
    fn merged_tie_keeps_first_member() {
        let clamped = ReadingProgress::new(40, nz(5));
        let unclamped = ReadingProgress::new(4, nz(10));
        assert_eq!(ReadingProgress::merged([clamped, unclamped]), clamped);
        assert_eq!(ReadingProgress::merged([unclamped, clamped]), unclamped);
    }

    #[test]
    fn merged_empty_is_default() {
        assert_eq!(
            ReadingProgress::merged(std::iter::empty()),
            ReadingProgress::default()
        );
    }

    #[test]
    fn merged_known_total_beats_larger_unknown_index() {
        let unknown = ReadingProgress::new(50, None);
        let known = ReadingProgress::new(2, nz(10));
        assert_eq!(ReadingProgress::merged([unknown, known]), known);
    }

    // --- fraction ---

    #[test]
    fn fraction_total_none_is_always_zero() {
        let p = ReadingProgress::new(0, None);
        assert_eq!(p.fraction(), 0.0);
        assert!(!p.fraction().is_nan());

        let p2 = ReadingProgress::new(5, None);
        assert_eq!(p2.fraction(), 0.0);
        assert!(!p2.fraction().is_nan());
    }

    #[test]
    fn fraction_unread() {
        let p = ReadingProgress::new(0, nz(10));
        assert_eq!(p.fraction(), 0.0);
    }

    #[test]
    fn fraction_partway() {
        let p = ReadingProgress::new(5, nz(10));
        assert_eq!(p.fraction(), 5.0 / 9.0);
    }

    #[test]
    fn fraction_last_page_is_one() {
        let p = ReadingProgress::new(9, nz(10));
        assert_eq!(p.fraction(), 1.0);
    }

    #[test]
    fn fraction_overshoot_clamps_to_one() {
        let p = ReadingProgress::new(99, nz(10));
        assert_eq!(p.fraction(), 1.0);
    }

    #[test]
    fn fraction_one_page_book_is_complete() {
        let p = ReadingProgress::new(0, nz(1));
        assert_eq!(p.fraction(), 1.0);
    }

    // --- current ---

    #[test]
    fn current_at_zero_is_one() {
        let p = ReadingProgress::new(0, nz(10));
        assert_eq!(p.current(), 1);
    }

    #[test]
    fn current_partway() {
        let p = ReadingProgress::new(5, nz(10));
        assert_eq!(p.current(), 6);
    }

    #[test]
    fn current_saturates_at_usize_max() {
        let p = ReadingProgress::new(usize::MAX, None);
        assert_eq!(p.current(), usize::MAX);
    }

    #[test]
    fn reads_clamp_position_into_the_book() {
        let p = ReadingProgress::new(40, nz(5));
        assert_eq!(p.last_viewed(), 4, "clamped to the last page index");
        assert_eq!(p.current(), 5, "display page cannot exceed the total");
        assert_eq!(p.recorded(), 40);
    }

    #[test]
    fn new_leaves_position_verbatim_when_total_unknown() {
        // An unknown total cannot bound anything, so the position is stored as-is.
        let p = ReadingProgress::new(40, None);
        assert_eq!(p.last_viewed(), 40);
        assert_eq!(p.current(), 41);
    }

    #[test]
    fn current_never_exceeds_total() {
        for total in 1..=8usize {
            for last_viewed in 0..=12usize {
                let p = ReadingProgress::new(last_viewed, nz(total));
                let t = p.total().expect("a Some total stays Some");
                assert!(
                    p.current() <= t.get(),
                    "current {} exceeds total {t} (last_viewed {last_viewed})",
                    p.current()
                );
            }
        }
    }

    // --- getters ---

    #[test]
    fn getters_return_constructed_values() {
        let p = ReadingProgress::new(7, nz(42));
        assert_eq!(p.last_viewed(), 7);
        assert_eq!(p.total(), NonZeroUsize::new(42));
    }
}

#[cfg(test)]
mod props {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn prop_page_count_measurements_never_lower_the_recorded_position(
            page in 0usize..300,
            counts in prop::collection::vec(1usize..=300, 1..=8),
        ) {
            let progress = counts.iter().fold(ReadingProgress::new(page, None), |progress, &count| {
                progress.with_total(NonZeroUsize::new(count).unwrap())
            });
            prop_assert_eq!(progress.last_viewed(), page.min(counts.last().unwrap() - 1));
        }

        #[test]
        fn prop_merged_progress_is_one_members_progress(
            entries in prop::collection::vec((0usize..300, prop::option::of(1usize..=300)), 1..=5),
        ) {
            let members: Vec<_> = entries.into_iter().map(|(page, total)| {
                ReadingProgress::new(page, total.and_then(NonZeroUsize::new))
            }).collect();
            let merged = ReadingProgress::merged(members.iter().copied());
            if members.iter().any(|member| member.total().is_some()) {
                prop_assert!(members.contains(&merged));
            }
            let max_fraction = members.iter().map(ReadingProgress::fraction).fold(0.0, f32::max);
            prop_assert!(merged.fraction() <= max_fraction);

            let mut known_winner: Option<ReadingProgress> = None;
            for member in members.iter().filter(|member| member.total().is_some()) {
                match known_winner {
                    Some(best) if best.last_viewed() >= member.last_viewed() => {}
                    _ => known_winner = Some(*member),
                }
            }
            let expected = known_winner.unwrap_or_else(|| {
                let largest_recorded = members.iter().map(ReadingProgress::recorded).max().unwrap();
                ReadingProgress::new(largest_recorded, None)
            });
            prop_assert_eq!(merged, expected);
        }

        #[test]
        fn prop_fraction_is_one_exactly_on_the_final_page(
            total in 1usize..=300,
            page in 0usize..400,
        ) {
            let progress = ReadingProgress::new(page, NonZeroUsize::new(total));
            prop_assert_eq!(progress.fraction() == 1.0, page >= total - 1);
        }
    }
}
