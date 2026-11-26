//! Goods refresh cycles as official `PlayerShopComp`: passed periods, bought resets, next refresh.

use open_shen_player_core::basic::daily::DailyRules;
use open_shen_resources::ShopRefreshType;
use open_shen_types::UnixMillis;

const DAY_MS: i64 = 86_400_000;

/// A goods row's `refreshType` with its `refreshParam`: days per cycle, week day or month day.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefreshCycle {
    None,
    Daily(u32),
    /// Monday 1 to Sunday 7.
    Weekly(u32),
    /// 1 to 28.
    Monthly(u32),
}

impl RefreshCycle {
    /// An unknown type never refreshes.
    pub fn of(kind: ShopRefreshType, param: u32) -> Self {
        match kind {
            ShopRefreshType::Daily => Self::Daily(param),
            ShopRefreshType::Weekly => Self::Weekly(param),
            ShopRefreshType::Monthly => Self::Monthly(param),
            ShopRefreshType::None | ShopRefreshType::Unknown => Self::None,
        }
    }
}

/// Official `getPassedDays`, `getPassedWeeks` and `getPassedMonths`; 0 when `at <= begin`.
pub fn periods_passed(
    cycle: RefreshCycle,
    begin: UnixMillis,
    at: UnixMillis,
    rules: DailyRules,
) -> u32 {
    if at <= begin {
        return 0;
    }

    let (begin, end) = (Local::of(begin, rules), Local::of(at, rules));
    let passed = match cycle {
        RefreshCycle::None => 0,
        RefreshCycle::Daily(_) => end.day - begin.day,
        RefreshCycle::Weekly(week_day @ 1..=7) => {
            let (from, to) = (begin.week_day, end.week_day);
            let weeks = (end.monday - begin.monday) / 7;
            shift_by_day(weeks, from, to, week_day)
        }
        RefreshCycle::Monthly(month_day @ 1..=28) => {
            let (from, to) = (begin.month_day(), end.month_day());
            shift_by_day(end.month() - begin.month(), from, to, month_day)
        }
        RefreshCycle::Weekly(_) | RefreshCycle::Monthly(_) => 0,
    };
    u32::try_from(passed).unwrap_or(0)
}

/// Whole calendar periods corrected for the refresh day falling between `from` and `to`.
fn shift_by_day(periods: i64, from: u32, to: u32, refresh_day: u32) -> i64 {
    if from < refresh_day && to >= refresh_day {
        periods + 1
    } else if from >= refresh_day && to < refresh_day {
        periods - 1
    } else {
        periods
    }
}

/// Official `refreshAndGetShopGoodsBoughtNum`, but a purchase in a later cycle holds through it.
pub fn still_counts(
    cycle: RefreshCycle,
    begin: UnixMillis,
    last: UnixMillis,
    now: UnixMillis,
    rules: DailyRules,
) -> bool {
    let passed = |at| periods_passed(cycle, begin, at, rules);
    match cycle {
        RefreshCycle::None | RefreshCycle::Daily(0) => true,
        RefreshCycle::Daily(days) => passed(last) / days >= passed(now) / days,
        RefreshCycle::Weekly(_) | RefreshCycle::Monthly(_) => passed(last) >= passed(now),
    }
}

/// Official `getNextRefreshTime`; only a daily cycle counts from `begin`.
pub fn next_refresh(
    cycle: RefreshCycle,
    begin: UnixMillis,
    now: UnixMillis,
    rules: DailyRules,
) -> Option<UnixMillis> {
    let local = Local::of(now, rules);
    let day = match cycle {
        RefreshCycle::None
        | RefreshCycle::Daily(0)
        | RefreshCycle::Weekly(0)
        | RefreshCycle::Monthly(0) => return None,
        RefreshCycle::Daily(days) => {
            let passed = periods_passed(cycle, begin, now, rules);
            local.day + i64::from(days - passed % days)
        }
        RefreshCycle::Weekly(week_day) => {
            let this_week = local.monday + i64::from(week_day - 1);
            if local.week_day >= week_day {
                this_week + 7
            } else {
                this_week
            }
        }
        RefreshCycle::Monthly(month_day) => {
            let today = local.month_day();
            let first = local.day - i64::from(today - 1);
            if today >= month_day {
                first + i64::from(local.days_of_month()) + i64::from(month_day - 1)
            } else {
                first + i64::from(month_day - 1)
            }
        }
    };
    Some(day_start(day, rules))
}

/// An instant as official `TimeUtils` sees it: local days turning at the reset hour.
#[derive(Clone, Copy, Debug)]
struct Local {
    day: i64,
    /// Monday 1 to Sunday 7.
    week_day: u32,
    /// The local day of the Monday that opens this week.
    monday: i64,
}

impl Local {
    fn of(at: UnixMillis, rules: DailyRules) -> Self {
        let (zone, reset) = (rules.timezone, reset_ms(rules));
        Self {
            day: zone.local_day(at, reset),
            week_day: zone.week_day(at, reset),
            monday: zone.monday(at, reset),
        }
    }

    /// Months since year 0, `year * 12 + month - 1`.
    fn month(self) -> i64 {
        let (year, month, _) = civil_from_days(self.day);
        year * 12 + i64::from(month) - 1
    }

    fn month_day(self) -> u32 {
        civil_from_days(self.day).2
    }

    fn days_of_month(self) -> u32 {
        let (year, month, _) = civil_from_days(self.day);
        let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
        match month {
            2 if leap => 29,
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        }
    }
}

/// Official `getTimeDay`: days since the epoch, turning at the reset hour.
pub(crate) fn day_index(at: UnixMillis, rules: DailyRules) -> i64 {
    Local::of(at, rules).day
}

/// Official `getWeekTime`: the reset that opens the Monday of `at`'s week.
pub(crate) fn week_start(at: UnixMillis, rules: DailyRules) -> UnixMillis {
    day_start(Local::of(at, rules).monday, rules)
}

/// Official `getCycleBeginTime`: back to the Monday of `at`'s week, keeping the time of day.
pub(crate) fn back_to_monday(at: UnixMillis, rules: DailyRules) -> UnixMillis {
    let days = i64::from(Local::of(at, rules).week_day - 1);
    rules
        .timezone
        .from_local(rules.timezone.to_local(at) - days * DAY_MS)
}

/// Official `getStrByTime`: `YYYY-MM-DD HH:MM:SS` on the region's wall clock.
pub(crate) fn wall_clock_text(at: UnixMillis, rules: DailyRules) -> String {
    let local = rules.timezone.to_local(at);
    let (year, month, day) = civil_from_days(rules.timezone.local_day(at, 0));
    let secs = local.rem_euclid(DAY_MS) / 1000;
    let (hour, minute, second) = (secs / 3600, secs / 60 % 60, secs % 60);
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}")
}

/// Official `getDailyStartTime`: the reset instant that opens local day `day`.
fn day_start(day: i64, rules: DailyRules) -> UnixMillis {
    rules.timezone.day_start(day, reset_ms(rules))
}

fn reset_ms(rules: DailyRules) -> i64 {
    i64::from(rules.reset_hour) * 3_600_000
}

/// Howard Hinnant's `civil_from_days`: year, month 1 to 12, day 1 to 31.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * shifted_month + 2) / 5 + 1) as u32;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    } as u32;
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use open_shen_resources::LocalTime;
    use open_shen_types::TimeZone;

    use super::*;

    fn at(text: &str) -> UnixMillis {
        LocalTime::parse(text).unwrap().in_zone(TimeZone::default())
    }

    fn utc() -> DailyRules {
        DailyRules::default()
    }

    const BEGIN: &str = "2020-10-01 04:00:01";

    #[test]
    fn the_cycle_reads_its_type_and_param() {
        assert_eq!(
            RefreshCycle::of(ShopRefreshType::Weekly, 4),
            RefreshCycle::Weekly(4)
        );
        assert_eq!(
            RefreshCycle::of(ShopRefreshType::Unknown, 1),
            RefreshCycle::None
        );
    }

    #[test]
    fn a_daily_cycle_starts_at_the_reset_hour() {
        let (begin, cycle) = (at(BEGIN), RefreshCycle::Daily(1));
        let before = at("2026-11-20 03:59:59");
        let reset = at("2026-11-20 04:00:00");
        let evening = at("2026-11-20 23:00:00");

        assert!(!still_counts(cycle, begin, before, reset, utc()));
        assert!(still_counts(cycle, begin, reset, evening, utc()));
    }

    #[test]
    fn a_three_day_cycle_counts_from_the_row_begin() {
        let begin = at("2026-11-01 05:00:00");
        let cycle = RefreshCycle::Daily(3);
        let second_day = at("2026-11-02 12:00:00");
        let third_day = at("2026-11-03 12:00:00");
        let fourth_day = at("2026-11-04 12:00:00");

        assert!(still_counts(cycle, begin, second_day, third_day, utc()));
        assert!(!still_counts(cycle, begin, third_day, fourth_day, utc()));
        assert_eq!(
            next_refresh(cycle, begin, second_day, utc()),
            Some(at("2026-11-04 04:00:00"))
        );
    }

    #[test]
    fn a_weekly_cycle_starts_on_its_week_day_at_the_reset_hour() {
        let begin = at(BEGIN);
        let monday = RefreshCycle::Weekly(1);
        let thursday = RefreshCycle::Weekly(4);
        let sunday = at("2026-11-22 12:00:00");
        let monday_reset = at("2026-11-23 04:00:00");
        let wednesday = at("2026-11-25 12:00:00");

        assert!(!still_counts(monday, begin, sunday, monday_reset, utc()));
        assert!(still_counts(monday, begin, monday_reset, wednesday, utc()));
        assert!(still_counts(thursday, begin, sunday, wednesday, utc()));
        assert!(!still_counts(
            thursday,
            begin,
            wednesday,
            at("2026-11-26 04:00:00"),
            utc()
        ));
    }

    #[test]
    fn a_monthly_cycle_starts_on_its_month_day_at_the_reset_hour() {
        let (begin, cycle) = (at(BEGIN), RefreshCycle::Monthly(1));
        let last_day = at("2026-11-30 23:00:00");
        let first_early = at("2026-12-01 03:59:59");
        let first_reset = at("2026-12-01 04:00:00");

        assert!(still_counts(cycle, begin, last_day, first_early, utc()));
        assert!(!still_counts(cycle, begin, first_early, first_reset, utc()));
    }

    #[test]
    fn a_purchase_in_a_later_cycle_holds_through_that_cycle_after_a_rewind() {
        let begin = at("2026-11-01 05:00:00");
        let held = |cycle, last, now| still_counts(cycle, begin, at(last), at(now), utc());

        let days = RefreshCycle::Daily(3);
        assert!(held(days, "2026-11-04 12:00:00", "2026-11-02 12:00:00"));
        assert!(!held(days, "2026-11-04 12:00:00", "2026-11-07 12:00:00"));
        let monday = RefreshCycle::Weekly(1);
        assert!(held(monday, "2026-11-24 12:00:00", "2026-11-20 12:00:00"));
        assert!(!held(monday, "2026-11-24 12:00:00", "2026-11-30 04:00:00"));
        let first = RefreshCycle::Monthly(1);
        assert!(held(first, "2026-12-02 12:00:00", "2026-11-20 12:00:00"));
        assert!(!held(first, "2026-12-02 12:00:00", "2027-01-01 04:00:00"));
    }

    #[test]
    fn no_cycle_never_refreshes() {
        let begin = at(BEGIN);
        let then = at("2021-01-01 00:00:00");
        let now = at("2026-11-21 12:00:00");

        assert!(still_counts(RefreshCycle::None, begin, then, now, utc()));
        assert_eq!(next_refresh(RefreshCycle::None, begin, now, utc()), None);
    }

    #[test]
    fn periods_passed_matches_the_official_day_week_and_month_counts() {
        let begin = at(BEGIN);
        let now = at("2026-11-21 12:00:00");

        assert_eq!(
            periods_passed(RefreshCycle::Monthly(1), begin, now, utc()),
            73
        );
        assert_eq!(
            periods_passed(RefreshCycle::Weekly(1), begin, now, utc()),
            320
        );
        assert_eq!(
            periods_passed(RefreshCycle::Daily(1), begin, now, utc()),
            2242
        );
        assert_eq!(
            periods_passed(RefreshCycle::Monthly(1), now, begin, utc()),
            0
        );
        assert_eq!(
            periods_passed(RefreshCycle::Monthly(29), begin, now, utc()),
            0
        );
        assert_eq!(
            periods_passed(RefreshCycle::Weekly(8), begin, now, utc()),
            0
        );
    }

    #[test]
    fn the_next_refresh_is_the_next_reset_on_the_cycle_s_day() {
        let begin = at(BEGIN);
        let saturday = at("2026-11-21 12:00:00");

        let next = |cycle| next_refresh(cycle, begin, saturday, utc());
        assert_eq!(
            next(RefreshCycle::Daily(1)),
            Some(at("2026-11-22 04:00:00"))
        );
        assert_eq!(
            next(RefreshCycle::Weekly(1)),
            Some(at("2026-11-23 04:00:00"))
        );
        assert_eq!(
            next(RefreshCycle::Weekly(6)),
            Some(at("2026-11-28 04:00:00"))
        );
        assert_eq!(
            next(RefreshCycle::Weekly(7)),
            Some(at("2026-11-22 04:00:00"))
        );
        assert_eq!(
            next(RefreshCycle::Monthly(1)),
            Some(at("2026-12-01 04:00:00"))
        );
        assert_eq!(
            next(RefreshCycle::Monthly(25)),
            Some(at("2026-11-25 04:00:00"))
        );
    }

    #[test]
    fn a_region_east_of_utc_resets_earlier() {
        let east = DailyRules {
            reset_hour: 4,
            timezone: "Asia/Shanghai".parse().unwrap(),
        };
        let begin = at(BEGIN);
        let saturday = at("2026-11-21 12:00:00");

        let next = next_refresh(RefreshCycle::Daily(1), begin, saturday, east);
        assert_eq!(next, Some(at("2026-11-21 20:00:00")));
    }

    #[test]
    fn days_and_weeks_turn_at_the_reset_hour() {
        let saturday = at("2026-11-21 12:00:00");

        let day = |text| day_index(at(text), utc());
        assert_eq!(day("2026-11-21 04:00:00"), day("2026-11-22 03:59:59"));
        assert_eq!(day("2026-11-21 03:59:59") + 1, day("2026-11-21 04:00:00"));
        assert_eq!(week_start(saturday, utc()), at("2026-11-16 04:00:00"));
        assert_eq!(
            week_start(at("2026-11-16 03:00:00"), utc()),
            at("2026-11-09 04:00:00")
        );
        assert_eq!(back_to_monday(saturday, utc()), at("2026-11-16 12:00:00"));
    }

    #[test]
    fn the_wall_clock_text_is_on_the_region_time_zone() {
        let east = DailyRules {
            reset_hour: 4,
            timezone: "Asia/Shanghai".parse().unwrap(),
        };

        let text = wall_clock_text(at("2026-11-21 20:05:09"), east);

        assert_eq!(text, "2026-11-22 04:05:09");
    }
}
