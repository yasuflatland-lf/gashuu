//! The one place a 0-based page index or a page count is converted for Slint
//! (`int`) or for display (1-based).

use gashuu_core::PageCount;

/// Slint `int` for a 0-based page index; saturates at `i32::MAX`.
pub(crate) fn to_slint(index: usize) -> i32 {
    i32::try_from(index).unwrap_or(i32::MAX)
}

/// Slint `int` for an optional index; `None` is `-1`.
pub(crate) fn optional_to_slint(index: Option<usize>) -> i32 {
    index.map_or(-1, to_slint)
}

/// 0-based index from a Slint `int`; negative values are `None`.
pub(crate) fn from_slint(value: i32) -> Option<usize> {
    usize::try_from(value).ok()
}

/// Slint `int` for a page count; `None` is `0`.
pub(crate) fn count_to_slint(count: Option<PageCount>) -> i32 {
    count.map_or(0, |count| to_slint(count.get()))
}

/// The 1-based page number a reader sees (saturating).
pub(crate) fn display_number(index: usize) -> usize {
    index.saturating_add(1)
}

/// Convert a reader-facing page number to a zero-based index.
pub(crate) fn from_display_number(number: usize) -> usize {
    number.saturating_sub(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn to_slint_saturates() {
        assert_eq!(to_slint(0), 0);
        assert_eq!(to_slint(41), 41);
        assert_eq!(to_slint(usize::MAX), i32::MAX);
    }

    #[test]
    fn optional_to_slint_uses_minus_one_for_none() {
        assert_eq!(optional_to_slint(None), -1);
        assert_eq!(optional_to_slint(Some(3)), 3);
    }

    #[test]
    fn from_slint_rejects_negatives() {
        assert_eq!(from_slint(-1), None);
        assert_eq!(from_slint(i32::MIN), None);
        assert_eq!(from_slint(0), Some(0));
        assert_eq!(from_slint(i32::MAX), Some(2_147_483_647));
    }

    #[test]
    fn count_to_slint_cases() {
        assert_eq!(count_to_slint(None), 0);
        assert_eq!(count_to_slint(PageCount::new(12)), 12);
    }

    #[test]
    fn display_number_is_one_based_and_saturating() {
        assert_eq!(display_number(0), 1);
        assert_eq!(display_number(9), 10);
        assert_eq!(display_number(usize::MAX), usize::MAX);
    }

    mod props {
        use super::*;
        proptest! {
            /// Representable indices survive conversion to Slint and back unchanged.
            #[test]
            fn prop_from_slint_inverts_to_slint(i in 0usize..=i32::MAX as usize) {
                prop_assert_eq!(from_slint(to_slint(i)), Some(i));
            }
        }
    }
}
