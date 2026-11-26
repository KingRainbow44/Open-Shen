//! Day and week boundaries on 054's daily reset clock.

use open_shen_player_core::basic::daily::DailyRules;
use open_shen_types::UnixMillis;

/// Official `getWeekTime + 604800`: the next Monday at the reset hour, local time.
pub(crate) fn next_week_start(now: UnixMillis, rules: DailyRules) -> UnixMillis {
    let reset = i64::from(rules.reset_hour) * 3_600_000;
    let monday = rules.timezone.monday(now, reset);
    rules.timezone.day_start(monday + 7, reset)
}

/// A week turned since `last`; a `last` in a later week (a rewound clock) holds through it.
pub(crate) fn new_week(last: UnixMillis, now: UnixMillis, rules: DailyRules) -> bool {
    next_week_start(last, rules) <= now
}

/// Official `getTimeDay`: local days since the epoch, each starting `start` seconds in.
pub(crate) fn day_of(at_secs: u32, start: u32, rules: DailyRules) -> i64 {
    let at = UnixMillis(u64::from(at_secs) * 1000);
    rules.timezone.local_day(at, i64::from(start) * 1000)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY_MS: u64 = 86_400_000;

    fn rules() -> DailyRules {
        DailyRules {
            reset_hour: 4,
            timezone: "Asia/Shanghai".parse().unwrap(),
        }
    }

    /// 2026-11-23 04:00 at UTC+8, a Monday.
    const MONDAY_RESET: UnixMillis = UnixMillis(1_795_377_600_000);

    #[test]
    fn a_day_starts_at_its_start_time_in_local_time() {
        let reset = (MONDAY_RESET.0 / 1000) as u32;
        let start = 4 * 3600;

        assert_eq!(
            day_of(reset, start, rules()),
            day_of(reset - 1, start, rules()) + 1
        );
        assert_eq!(
            day_of(reset + 86_399, start, rules()),
            day_of(reset, start, rules())
        );
    }

    #[test]
    fn the_next_week_starts_on_monday_at_the_reset_hour() {
        let friday = UnixMillis(MONDAY_RESET.0 - 3 * DAY_MS);
        let sunday_night = UnixMillis(MONDAY_RESET.0 - 1);

        assert_eq!(next_week_start(friday, rules()), MONDAY_RESET);
        assert_eq!(next_week_start(sunday_night, rules()), MONDAY_RESET);
    }

    #[test]
    fn monday_at_the_reset_hour_starts_the_week_after() {
        let next = UnixMillis(MONDAY_RESET.0 + 7 * DAY_MS);

        assert_eq!(next_week_start(MONDAY_RESET, rules()), next);
    }

    #[test]
    fn a_week_turns_at_monday() {
        let tuesday = UnixMillis(MONDAY_RESET.0 + DAY_MS);
        let wednesday = UnixMillis(MONDAY_RESET.0 + 2 * DAY_MS);
        let friday_before = UnixMillis(MONDAY_RESET.0 - 3 * DAY_MS);

        assert!(new_week(friday_before, tuesday, rules()));
        assert!(!new_week(MONDAY_RESET, tuesday, rules()));
        assert!(!new_week(wednesday, tuesday, rules()));
    }

    #[test]
    fn a_stamp_in_a_later_week_holds_until_that_week_has_passed() {
        let tuesday = UnixMillis(MONDAY_RESET.0 + DAY_MS);
        let next_tuesday = UnixMillis(tuesday.0 + 7 * DAY_MS);
        let monday_after = UnixMillis(MONDAY_RESET.0 + 14 * DAY_MS);
        let just_before = UnixMillis(monday_after.0 - 1);

        assert!(!new_week(next_tuesday, tuesday, rules()));
        assert!(!new_week(next_tuesday, just_before, rules()));
        assert!(new_week(next_tuesday, monday_after, rules()));
    }
}
