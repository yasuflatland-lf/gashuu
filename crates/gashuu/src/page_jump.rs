//! Pure parser for the viewer page-jump field: maps a 1-based string input to a 0-based page index.

/// Parse a 1-based page-jump string into a 0-based page index.
///
/// ASCII and full-width digits are accepted, including mixed-width input.
///
/// Returns `None` when:
/// - `input` is empty
/// - `input` is not numeric
/// - `input` is all-whitespace (trimmed to empty before parsing)
///
/// For numeric input the value is clamped to `[1, total]` (treating 0 as 1,
/// and a value too large for `usize` as past the end), then converted to a
/// 0-based index by subtracting 1.
pub fn parse_page_jump(input: &str, total: gashuu_core::PageCount) -> Option<usize> {
    if input.is_empty() {
        return None;
    }
    let normalized = to_ascii_digits(input);
    let trimmed = normalized.trim();
    let n: usize = match trimmed.parse::<usize>() {
        Ok(n) => n,
        Err(e)
            if *e.kind() == std::num::IntErrorKind::PosOverflow
                && trimmed
                    .strip_prefix('+')
                    .unwrap_or(trimmed)
                    .bytes()
                    .all(|b| b.is_ascii_digit()) =>
        {
            usize::MAX
        }
        Err(_) => return None,
    };
    // Treat page 0 as page 1 (clamp minimum to 1).
    let clamped = n.max(1).min(total.get());
    Some(crate::page_index::from_display_number(clamped))
}

fn to_ascii_digits(input: &str) -> String {
    input
        .chars()
        .map(|c| match c {
            '\u{FF10}'..='\u{FF19}' => char::from(b'0' + (c as u32 - 0xFF10) as u8),
            _ => c,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overflowing_number_clamps_to_the_last_page() {
        assert_eq!(
            parse_page_jump(
                "20000000000000000000",
                gashuu_core::PageCount::new(1).unwrap()
            ),
            Some(0)
        );
    }

    #[test]
    fn thirty_digit_number_clamps_to_the_last_page() {
        assert_eq!(
            parse_page_jump(
                "999999999999999999999999999999",
                gashuu_core::PageCount::new(10).unwrap()
            ),
            Some(9)
        );
    }

    #[test]
    fn full_width_overflow_clamps_to_the_last_page() {
        assert_eq!(
            parse_page_jump(
                &format!("２{}", "０".repeat(20)),
                gashuu_core::PageCount::new(10).unwrap()
            ),
            Some(9)
        );
    }

    #[test]
    fn padded_overflow_clamps_to_the_last_page() {
        assert_eq!(
            parse_page_jump(
                "\u{3000}18446744073709551616\u{3000}",
                gashuu_core::PageCount::new(7).unwrap()
            ),
            Some(6)
        );
    }

    #[test]
    fn usize_max_is_not_an_overflow() {
        assert_eq!(
            parse_page_jump(
                &usize::MAX.to_string(),
                gashuu_core::PageCount::new(3).unwrap()
            ),
            Some(2)
        );
    }

    #[test]
    fn overflowing_input_with_non_digit_suffix_is_rejected() {
        assert_eq!(
            parse_page_jump(
                "999999999999999999999999999999x",
                gashuu_core::PageCount::new(10).unwrap()
            ),
            None
        );
    }

    #[test]
    fn plus_prefixed_overflow_clamps_to_the_last_page() {
        assert_eq!(
            parse_page_jump(
                "+999999999999999999999999999999",
                gashuu_core::PageCount::new(10).unwrap()
            ),
            Some(9)
        );
    }

    #[test]
    fn negative_overflow_is_rejected() {
        assert_eq!(
            parse_page_jump(
                "-999999999999999999999999999999",
                gashuu_core::PageCount::new(10).unwrap()
            ),
            None
        );
    }

    #[test]
    fn plus_prefixed_in_range_number_parses_normally() {
        assert_eq!(
            parse_page_jump("+5", gashuu_core::PageCount::new(10).unwrap()),
            Some(4)
        );
    }

    mod props {
        use super::*;
        use proptest::prelude::*;

        fn to_full_width(s: &str, mask: u64) -> String {
            s.chars()
                .enumerate()
                .map(|(i, c)| {
                    if mask & (1 << i) != 0 {
                        char::from_u32('０' as u32 + (c as u32 - '0' as u32)).unwrap()
                    } else {
                        c
                    }
                })
                .collect()
        }

        proptest! {
            /// Decimal page numbers, including mixed-width digits, stay within the book.
            #[test]
            fn prop_page_jump_clamps_any_decimal(
                digits in "[0-9]{1,30}",
                total in 1usize..5000,
                mask in any::<u64>(),
                pad in "[ \u{3000}]{0,2}",
            ) {
                let n = digits.parse::<u128>().unwrap();
                let expected = (n.max(1).min(total as u128) - 1) as usize;
                let input = format!("{pad}{}{pad}", to_full_width(&digits, mask));
                prop_assert_eq!(parse_page_jump(&input, gashuu_core::PageCount::new(total).unwrap()), Some(expected));
            }
        }
    }

    #[test]
    fn valid_page_within_range() {
        assert_eq!(
            parse_page_jump("5", gashuu_core::PageCount::new(10).unwrap()),
            Some(4)
        );
    }

    #[test]
    fn clamp_above_total() {
        assert_eq!(
            parse_page_jump("15", gashuu_core::PageCount::new(10).unwrap()),
            Some(9)
        );
    }

    #[test]
    fn clamp_below_zero_treated_as_page_one() {
        assert_eq!(
            parse_page_jump("0", gashuu_core::PageCount::new(10).unwrap()),
            Some(0)
        );
    }

    #[test]
    fn empty_input_returns_none() {
        assert_eq!(
            parse_page_jump("", gashuu_core::PageCount::new(10).unwrap()),
            None
        );
    }

    #[test]
    fn non_numeric_input_returns_none() {
        assert_eq!(
            parse_page_jump("abc", gashuu_core::PageCount::new(10).unwrap()),
            None
        );
    }

    #[test]
    fn first_page() {
        assert_eq!(
            parse_page_jump("1", gashuu_core::PageCount::new(1).unwrap()),
            Some(0)
        );
    }

    #[test]
    fn last_page() {
        assert_eq!(
            parse_page_jump("10", gashuu_core::PageCount::new(10).unwrap()),
            Some(9)
        );
    }

    #[test]
    fn whitespace_trimmed_numeric() {
        assert_eq!(
            parse_page_jump(" 3 ", gashuu_core::PageCount::new(10).unwrap()),
            Some(2)
        );
    }

    #[test]
    fn single_page_book_clamps_correctly() {
        assert_eq!(
            parse_page_jump("99", gashuu_core::PageCount::new(1).unwrap()),
            Some(0)
        );
    }

    #[test]
    fn negative_input_returns_none() {
        assert_eq!(
            parse_page_jump("-1", gashuu_core::PageCount::new(10).unwrap()),
            None
        );
    }

    #[test]
    fn whitespace_only_returns_none() {
        assert_eq!(
            parse_page_jump("   ", gashuu_core::PageCount::new(10).unwrap()),
            None
        );
    }

    #[test]
    fn full_width_digits_are_accepted() {
        assert_eq!(
            parse_page_jump("１", gashuu_core::PageCount::new(1).unwrap()),
            Some(0)
        );
        assert_eq!(
            parse_page_jump("１２", gashuu_core::PageCount::new(20).unwrap()),
            Some(11)
        );
    }

    #[test]
    fn mixed_width_digits_are_accepted() {
        assert_eq!(
            parse_page_jump("1２", gashuu_core::PageCount::new(20).unwrap()),
            Some(11)
        );
    }

    #[test]
    fn full_width_input_is_clamped_like_ascii() {
        assert_eq!(
            parse_page_jump("９９", gashuu_core::PageCount::new(10).unwrap()),
            Some(9)
        );
        assert_eq!(
            parse_page_jump("０", gashuu_core::PageCount::new(10).unwrap()),
            Some(0)
        );
    }

    #[test]
    fn ideographic_space_is_trimmed() {
        assert_eq!(
            parse_page_jump(
                "\u{3000}３\u{3000}",
                gashuu_core::PageCount::new(10).unwrap()
            ),
            Some(2)
        );
    }

    #[test]
    fn full_width_non_digits_are_rejected() {
        assert_eq!(
            parse_page_jump("ａｂ", gashuu_core::PageCount::new(10).unwrap()),
            None
        );
        assert_eq!(
            parse_page_jump("－１", gashuu_core::PageCount::new(10).unwrap()),
            None
        );
    }
}
