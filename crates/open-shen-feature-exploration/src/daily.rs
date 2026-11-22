//! Day and week boundaries on 054's daily reset clock.

use open_shen_player_core::basic::daily::DailyRules;
use open_shen_types::UnixMillis;

const DAY_MS: i64 = 86_400_000;
const WEEK_MS: i64 = 7 * DAY_MS;

/// Official `getWeekTime + 604800`: the next Monday at the reset hour, local time.
pub(crate) fn next_week_start(now: UnixMillis, rules: DailyRules) -> UnixMillis {
    let reset = i64::from(rules.reset_hour) * 3_600_000;
    let day = (rules.timezone.to_local(now) - reset).div_euclid(DAY_MS);
    // 1970-01-01 was a Thursday, so day 4 was the first Monday.
    let monday = (day - 4).div_euclid(7) * 7 + 4;

    rules.timezone.from_local(monday * DAY_MS + WEEK_MS + reset)
}

/// Official `getTimeDay`: local days since the epoch, each starting `start` seconds in.
pub(crate) fn day_of(at_secs: u32, start: u32, rules: DailyRules) -> i64 {
    let local = rules
        .timezone
        .to_local(UnixMillis(u64::from(at_secs) * 1000));
    (local - i64::from(start) * 1000).div_euclid(DAY_MS)
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let friday = UnixMillis(MONDAY_RESET.0 - 3 * DAY_MS as u64);
        let sunday_night = UnixMillis(MONDAY_RESET.0 - 1);

        assert_eq!(next_week_start(friday, rules()), MONDAY_RESET);
        assert_eq!(next_week_start(sunday_night, rules()), MONDAY_RESET);
    }

    #[test]
    fn monday_at_the_reset_hour_starts_the_week_after() {
        let next = UnixMillis(MONDAY_RESET.0 + WEEK_MS as u64);

        assert_eq!(next_week_start(MONDAY_RESET, rules()), next);
    }
}
