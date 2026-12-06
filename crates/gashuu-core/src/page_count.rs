use std::{fmt, num::NonZeroUsize};

/// The number of pages in a book. An unknown count or an empty source is
/// represented by `Option<PageCount>::None`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PageCount(NonZeroUsize);

impl PageCount {
    pub const ONE: Self = Self(NonZeroUsize::MIN);

    /// Returns `None` for zero pages.
    pub fn new(count: usize) -> Option<Self> {
        NonZeroUsize::new(count).map(Self)
    }

    pub fn get(self) -> usize {
        self.0.get()
    }

    /// Zero-based index of the final page.
    pub fn last_index(self) -> usize {
        self.get() - 1
    }

    /// Clamp a page index to this book's range.
    pub fn clamp_index(self, index: usize) -> usize {
        index.min(self.last_index())
    }
}

impl From<NonZeroUsize> for PageCount {
    fn from(count: NonZeroUsize) -> Self {
        Self(count)
    }
}

impl From<PageCount> for NonZeroUsize {
    fn from(count: PageCount) -> Self {
        count.0
    }
}

impl fmt::Display for PageCount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_rejects_zero() {
        assert_eq!(PageCount::new(0), None);
        assert_eq!(PageCount::new(1), Some(PageCount::ONE));
    }

    #[test]
    fn last_index_and_clamp() {
        let count = PageCount::new(5).unwrap();
        assert_eq!(count.get(), 5);
        assert_eq!(count.last_index(), 4);
        assert_eq!(count.clamp_index(2), 2);
        assert_eq!(count.clamp_index(9), 4);
        assert_eq!(PageCount::ONE.last_index(), 0);
        assert_eq!(PageCount::ONE.clamp_index(7), 0);
    }

    #[test]
    fn converts_losslessly_with_non_zero_usize() {
        let seven = NonZeroUsize::new(7).unwrap();
        assert_eq!(NonZeroUsize::from(PageCount::from(seven)).get(), 7);
    }

    mod props {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            #[test]
            fn prop_clamp_index_is_in_range_and_idempotent(n in 1usize..=100_000, i in any::<usize>()) {
                let count = PageCount::new(n).unwrap();
                let clamped = count.clamp_index(i);
                prop_assert!(clamped <= count.last_index());
                prop_assert_eq!(count.clamp_index(clamped), clamped);
                if i <= count.last_index() {
                    prop_assert_eq!(clamped, i);
                }
            }
        }
    }
}
