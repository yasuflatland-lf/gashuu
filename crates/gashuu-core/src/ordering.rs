//! Numeric-aware ordering for library titles and page paths.
//!
//! The library sorts titles with [`natural_cmp`]. Page sources use
//! [`natural_path_cmp`] to compare each path component in natural order,
//! keeping pages from each folder together.

use std::cmp::Ordering;
use std::iter::Peekable;
use std::str::Chars;

/// Compare two file names in natural order so embedded numbers sort by numeric
/// value (`2.png` < `10.png`). Other characters compare case-insensitively in
/// ASCII; non-ASCII characters compare raw. Equal natural keys use the complete
/// raw strings as a final tie-break, giving a total order.
pub(crate) fn natural_cmp(a: &str, b: &str) -> Ordering {
    natural_key_cmp(a, b).then_with(|| a.cmp(b))
}

/// Compare two page names as paths, folder by folder.
///
/// Both slash styles separate components. Each component is ordered by
/// [`natural_cmp`], and a shorter component sequence sorts before its extensions.
/// Raw strings break ties between paths that differ only in separator spelling.
pub(crate) fn natural_path_cmp(a: &str, b: &str) -> Ordering {
    let mut left = a.split(['/', '\\']);
    let mut right = b.split(['/', '\\']);
    loop {
        match (left.next(), right.next()) {
            (Some(x), Some(y)) => match natural_cmp(x, y) {
                Ordering::Equal => continue,
                order => return order,
            },
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (None, None) => return a.cmp(b),
        }
    }
}

/// Compare natural keys without resolving case or padding differences.
fn natural_key_cmp(a: &str, b: &str) -> Ordering {
    let mut ai = a.chars().peekable();
    let mut bi = b.chars().peekable();
    loop {
        match (ai.peek().copied(), bi.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(ca), Some(cb)) => {
                if ca.is_ascii_digit() && cb.is_ascii_digit() {
                    let run_a = take_digits(&mut ai);
                    let run_b = take_digits(&mut bi);
                    match cmp_numeric(&run_a, &run_b) {
                        Ordering::Equal => continue,
                        ord => return ord,
                    }
                } else {
                    let ord = ca.to_ascii_lowercase().cmp(&cb.to_ascii_lowercase());
                    match ord {
                        Ordering::Equal => {
                            ai.next();
                            bi.next();
                        }
                        other => return other,
                    }
                }
            }
        }
    }
}

/// Consume and return the maximal leading run of ASCII digits.
fn take_digits(it: &mut Peekable<Chars<'_>>) -> String {
    let mut run = String::new();
    while let Some(&c) = it.peek() {
        if c.is_ascii_digit() {
            run.push(c);
            it.next();
        } else {
            break;
        }
    }
    run
}

/// Compare two digit runs by numeric value without integer overflow: strip
/// leading zeros, then compare by length and lexically.
fn cmp_numeric(a: &str, b: &str) -> Ordering {
    let ta = a.trim_start_matches('0');
    let tb = b.trim_start_matches('0');
    ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb))
}

#[cfg(test)]
mod natural_cmp_tests {
    use super::natural_cmp;
    use std::cmp::Ordering;

    #[test]
    fn case_does_not_decide_before_numbers() {
        assert_eq!(natural_cmp("vol 2", "Vol 10"), Ordering::Less);
        assert_eq!(natural_cmp("Vol 10", "vol 2"), Ordering::Greater);
    }

    #[test]
    fn padding_tie_break_runs_after_the_whole_string() {
        assert_eq!(natural_cmp("01 b", "1 a"), Ordering::Greater);
        assert_eq!(natural_cmp("001b", "1a"), Ordering::Greater);
    }

    #[test]
    fn digit_prefix_sorts_before_letter_prefix() {
        // ASCII digits (0x30-0x39) sort below letters (0x41+), so a digit-prefixed
        // string compares less via natural_cmp's case-insensitive char comparison.
        assert_eq!(natural_cmp("1vol", "vol1"), Ordering::Less);
        assert_eq!(natural_cmp("vol1", "1vol"), Ordering::Greater);
    }

    mod props {
        use super::*;
        use proptest::prelude::*;

        fn name() -> impl Strategy<Value = String> {
            prop_oneof![
                4 => "[0-9aAbB_. ]{0,8}",
                2 => "[0-9]{0,4}[a-z]?[0-9]{0,4}",
                1 => ".{0,6}",
                1 => "[0-9Ａ-Ｚａ-ｚ０-９ßİı_]{0,6}",
            ]
        }

        /// ASCII-lowercased name with leading zeros stripped from every ASCII digit
        /// run, keeping at least one digit.
        fn natural_key(s: &str) -> String {
            let mut rest = s;
            let mut key = String::new();
            while let Some(c) = rest.chars().next() {
                if c.is_ascii_digit() {
                    let end = rest
                        .find(|c: char| !c.is_ascii_digit())
                        .unwrap_or(rest.len());
                    let digits = rest[..end].trim_start_matches('0');
                    key.push_str(if digits.is_empty() { "0" } else { digits });
                    rest = &rest[end..];
                } else {
                    key.push(c.to_ascii_lowercase());
                    rest = &rest[c.len_utf8()..];
                }
            }
            key
        }

        /// Rebuilds `base`, upper-casing character `i` when bit `i` of `uppercase` is set
        /// and prefixing `padding[i]` zeros to a digit run starting at character `i`.
        fn variant(base: &str, uppercase: u8, padding: [u8; 8]) -> String {
            let mut result = String::new();
            let mut in_number = false;
            for (i, c) in base.chars().enumerate() {
                if c.is_ascii_digit() && !in_number {
                    result.extend(std::iter::repeat_n('0', usize::from(padding[i])));
                }
                in_number = c.is_ascii_digit();
                result.push(if uppercase & (1 << i) != 0 {
                    c.to_ascii_uppercase()
                } else {
                    c
                });
            }
            result
        }

        proptest! {
            /// Swapping names reverses their order, and only identical names compare equal.
            #[test]
            fn prop_natural_cmp_is_antisymmetric_and_consistent_with_equality(a in name(), b in name()) {
                let order = natural_cmp(&a, &b);
                prop_assert_eq!(order, natural_cmp(&b, &a).reverse());
                prop_assert_eq!(order == Ordering::Equal, a == b);
                let lowercase = a.to_ascii_lowercase();
                prop_assert_eq!(natural_cmp(&a, &lowercase) == Ordering::Equal, a == lowercase);
            }

            /// In an ordered triple, the first name also precedes or equals the last.
            #[test]
            fn prop_natural_cmp_is_transitive(a in name(), b in name(), c in name()) {
                let mut names = [a, b, c];
                names.sort_by(|a, b| natural_cmp(a, b));
                let [a, b, c] = &names;
                prop_assert!(!natural_cmp(a, b).is_gt());
                prop_assert!(!natural_cmp(b, c).is_gt());
                prop_assert!(!natural_cmp(a, c).is_gt());
            }

            /// Every earlier name in a sorted list compares at or before every later name.
            #[test]
            fn prop_sorted_names_are_pairwise_ordered(mut names in prop::collection::vec(name(), 0..16)) {
                names.sort_by(|a, b| natural_cmp(a, b));
                for (i, earlier) in names.iter().enumerate() {
                    for later in &names[i + 1..] {
                        prop_assert!(!natural_cmp(earlier, later).is_gt());
                    }
                }
            }

            /// Numbers within otherwise identical names sort by value regardless of padding.
            #[test]
            fn prop_embedded_numbers_compare_by_value(
                prefix in "[a-zA-Z _-]{0,6}",
                suffix in "([.a-z][a-z0-9.]{0,4})?",
                n in any::<u64>(),
                m in any::<u64>(),
                left in 0..3usize,
                right in 0..3usize,
            ) {
                prop_assume!(n != m);
                let a = format!("{prefix}{}{n}{suffix}", "0".repeat(left));
                let b = format!("{prefix}{}{m}{suffix}", "0".repeat(right));
                prop_assert_eq!(natural_cmp(&a, &b), n.cmp(&m));
            }

            /// Lowercasing preserves the order of names with different natural keys.
            #[test]
            fn prop_ascii_case_never_orders_different_names(a in name(), b in name()) {
                prop_assume!(natural_key(&a) != natural_key(&b));
                prop_assert_eq!(
                    natural_cmp(&a, &b),
                    natural_cmp(&a.to_ascii_lowercase(), &b.to_ascii_lowercase())
                );
            }

            /// Raw spelling breaks ties between case and zero-padding variants of a name.
            #[test]
            fn prop_equal_keys_fall_back_to_the_raw_string(
                base in "[0-9a-z_. ]{0,8}",
                masks in any::<[u8; 2]>(),
                left in prop::array::uniform8(0u8..3),
                right in prop::array::uniform8(0u8..3),
            ) {
                let a = variant(&base, masks[0], left);
                let b = variant(&base, masks[1], right);
                prop_assert_eq!(natural_cmp(&a, &b), a.cmp(&b));
            }

            /// The empty name comes before every non-empty name.
            #[test]
            fn prop_empty_name_sorts_first(s in name()) {
                prop_assume!(!s.is_empty());
                prop_assert_eq!(natural_cmp("", &s), Ordering::Less);
            }
        }
    }
}

#[cfg(test)]
mod natural_path_cmp_tests {
    use super::{natural_cmp, natural_path_cmp};
    use std::cmp::Ordering;

    fn assert_order(mut paths: [&str; 3], expected: [&str; 3]) {
        paths.sort_by(|a, b| natural_path_cmp(a, b));
        assert_eq!(paths, expected);
    }

    #[test]
    fn fc15_padded_folders_stay_contiguous() {
        assert_order(
            ["1/c.jpg", "01/b.jpg", "1/a.jpg"],
            ["01/b.jpg", "1/a.jpg", "1/c.jpg"],
        );
    }

    #[test]
    fn nc6_lean_witness_stays_contiguous() {
        assert_order(["0/a", "00/a", "0/b"], ["0/a", "0/b", "00/a"]);
    }

    #[test]
    fn case_variant_folders_stay_contiguous() {
        assert_order(
            ["Ch1/b.jpg", "ch1/a.jpg", "Ch1/a.jpg"],
            ["Ch1/a.jpg", "Ch1/b.jpg", "ch1/a.jpg"],
        );
    }

    #[test]
    fn folders_still_sort_numerically() {
        assert_order(
            ["ch10/1.png", "ch2/1.png", "ch1/9.png"],
            ["ch1/9.png", "ch2/1.png", "ch10/1.png"],
        );
    }

    #[test]
    fn backslash_separates_like_slash() {
        assert_order(
            ["1\\c.jpg", "01\\b.jpg", "1\\a.jpg"],
            ["01\\b.jpg", "1\\a.jpg", "1\\c.jpg"],
        );
    }

    #[test]
    fn prefix_component_list_sorts_first() {
        assert_eq!(natural_path_cmp("a/1.png", "a.png"), Ordering::Less);
        assert_eq!(natural_path_cmp("a", "a/1.png"), Ordering::Less);
    }

    #[test]
    fn raw_paths_break_separator_ties() {
        assert_eq!(natural_path_cmp("a/b", "a\\b"), Ordering::Less);
    }

    #[test]
    fn single_component_agrees_with_natural_cmp() {
        for (a, b) in [
            ("2.png", "10.png"),
            ("A.png", "a.png"),
            ("001.png", "1.png"),
        ] {
            assert_eq!(natural_path_cmp(a, b), natural_cmp(a, b));
        }
    }
}

#[cfg(test)]
mod props {
    use super::natural_path_cmp;
    use proptest::prelude::*;
    use std::collections::HashSet;

    fn path() -> impl Strategy<Value = String> {
        prop_oneof!["[01cC]{1,2}/[abc]", ".{0,12}"]
    }

    proptest! {
        #[test]
        fn prop_natural_path_cmp_is_a_total_order(a in path(), b in path(), c in path()) {
            let ab = natural_path_cmp(&a, &b);
            prop_assert!(natural_path_cmp(&a, &a).is_eq());
            prop_assert_eq!(ab.is_eq(), a == b);
            prop_assert_eq!(ab, natural_path_cmp(&b, &a).reverse());
            if ab.is_le() && natural_path_cmp(&b, &c).is_le() {
                prop_assert!(natural_path_cmp(&a, &c).is_le());
            }
        }

        #[test]
        fn prop_folders_stay_contiguous(mut paths in prop::collection::vec("[01cC]{1,2}/[abc]", 1..=8)) {
            paths.sort_by(|a, b| natural_path_cmp(a, b));
            let mut seen = HashSet::new();
            let mut previous = None;
            for path in &paths {
                let (folder, _) = path.split_once('/').unwrap();
                if previous != Some(folder) {
                    prop_assert!(seen.insert(folder));
                    previous = Some(folder);
                }
            }
        }
    }
}
