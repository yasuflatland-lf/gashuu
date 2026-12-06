//! Throttle logic for the startup update check. `now` is supplied by the caller
//! (the UI reads the wall clock) so this stays pure and testable.

/// Minimum seconds between automatic checks (24 hours).
pub const CHECK_INTERVAL_SECS: i64 = 24 * 60 * 60;

/// True iff an automatic check is due: never checked before, the last stamp is
/// in the future, or at least `min_interval_secs` have elapsed since it.
/// The caller stamps `now` before fetching, so the next launch sees a stamp at
/// or before its clock unless the clock moves back again, with at most one check
/// per launch and no nag loop risking GitHub's 60 requests/hour rate limit.
pub fn should_check(last_check: Option<i64>, now: i64, min_interval_secs: i64) -> bool {
    match last_check {
        None => true,
        Some(last) if last > now => true,
        Some(last) => now.saturating_sub(last) >= min_interval_secs,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_checked_returns_true() {
        assert!(should_check(None, 1_000_000, CHECK_INTERVAL_SECS));
    }

    #[test]
    fn within_interval_returns_false() {
        let now = 1_000_000;
        assert!(!should_check(Some(now - 10), now, CHECK_INTERVAL_SECS));
    }

    #[test]
    fn past_interval_returns_true() {
        let now = 1_000_000;
        assert!(should_check(
            Some(now - CHECK_INTERVAL_SECS),
            now,
            CHECK_INTERVAL_SECS
        ));
    }

    #[test]
    fn clock_moved_back_is_due() {
        assert!(should_check(
            Some(2_000_000),
            1_000_000,
            CHECK_INTERVAL_SECS
        ));
    }

    #[test]
    fn fd12_far_future_last_check_is_due() {
        assert!(should_check(
            Some(70_370_692_959_752),
            1_796_468_000,
            CHECK_INTERVAL_SECS
        ));
    }

    #[test]
    fn last_check_one_second_ahead_is_due() {
        assert!(should_check(
            Some(1_000_001),
            1_000_000,
            CHECK_INTERVAL_SECS
        ));
    }

    #[test]
    fn last_check_equal_to_now_is_not_due() {
        assert!(!should_check(
            Some(1_000_000),
            1_000_000,
            CHECK_INTERVAL_SECS
        ));
    }

    #[test]
    fn extreme_stamps_do_not_overflow() {
        assert!(should_check(Some(i64::MIN), i64::MAX, CHECK_INTERVAL_SECS));
        assert!(should_check(Some(i64::MAX), i64::MIN, CHECK_INTERVAL_SECS));
    }

    mod props {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            /// Any future stamp makes the check due.
            #[test]
            fn prop_future_stamp_is_always_due(last in any::<i64>(), now in any::<i64>()) {
                prop_assume!(last > now);
                prop_assert!(should_check(Some(last), now, CHECK_INTERVAL_SECS));
            }

            /// A check cannot recur within the interval on a monotonic clock.
            #[test]
            fn prop_no_second_check_within_the_interval(now in 0..(1i64 << 40), d in 0..CHECK_INTERVAL_SECS) {
                prop_assert!(!should_check(Some(now), now + d, CHECK_INTERVAL_SECS));
            }

            /// A past stamp is due after one interval has elapsed.
            #[test]
            fn prop_a_past_stamp_is_due_within_one_interval(last in 0..(1i64 << 40), ahead in 0..(1i64 << 30)) {
                prop_assert!(should_check(Some(last), last + ahead + CHECK_INTERVAL_SECS, CHECK_INTERVAL_SECS));
            }
        }
    }
}
