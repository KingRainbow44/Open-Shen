//! Excel time strings such as `"2021-03-16 00:00:00"`, read in the region's time zone.

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::DailyRules;
use open_shen_types::UnixMillis;

/// Blank or unparsable opens at once, as a time of 0 would.
pub(crate) fn has_passed(world: &World, text: &str) -> bool {
    let offset = world
        .get_resource::<DailyRules>()
        .map_or(0, |rules| rules.utc_offset_minutes);
    let now = world.resource::<WallClock>().now();
    parse(text, offset).is_none_or(|at| at <= now)
}

pub(crate) fn parse(text: &str, utc_offset_minutes: i16) -> Option<UnixMillis> {
    let (date, time) = text.trim().split_once(' ')?;
    let mut date = date.split('-').map(str::parse::<u32>);
    let mut time = time.split(':').map(str::parse::<u32>);
    let (year, month, day) = (date.next()?.ok()?, date.next()?.ok()?, date.next()?.ok()?);
    let (hour, minute, second) = (time.next()?.ok()?, time.next()?.ok()?, time.next()?.ok()?);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || minute > 59 {
        return None;
    }

    let days = days_from_civil(i64::from(year), month, day);
    let local = days * 86_400 + i64::from(hour * 3600 + minute * 60 + second);
    let secs = local - i64::from(utc_offset_minutes) * 60;
    u64::try_from(secs).ok().map(|secs| UnixMillis(secs * 1000))
}

/// Days since 1970-01-01 of a proleptic Gregorian date (Howard Hinnant's algorithm).
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let month_from_march = i64::from((month + 9) % 12);
    let day_of_year = (153 * month_from_march + 2) / 5 + i64::from(day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_string_reads_in_the_region_s_offset() {
        let utc = parse("2021-03-16 00:00:00", 0);
        let beijing = parse("2026-06-09 18:00:00", 480);

        assert_eq!(utc, Some(UnixMillis(1_615_852_800_000)));
        assert_eq!(beijing, Some(UnixMillis(1_780_999_200_000)));
    }

    #[test]
    fn a_blank_or_malformed_string_has_no_time() {
        assert_eq!(parse("", 0), None);
        assert_eq!(parse("2021-13-01 00:00:00", 0), None);
        assert_eq!(parse("2021-03-16", 0), None);
    }
}
