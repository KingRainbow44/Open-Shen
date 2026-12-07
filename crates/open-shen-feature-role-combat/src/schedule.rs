use open_shen_resources::RoleCombatScheduleRow;
use open_shen_types::{TimeZone, UnixMillis};

/// The row whose window holds `now`, end exclusive as the tower's.
///
/// The 2099 rows never match.
pub(crate) fn current_schedule<'a>(
    rows: impl IntoIterator<Item = &'a RoleCombatScheduleRow>,
    zone: TimeZone,
    now: UnixMillis,
) -> Option<&'a RoleCombatScheduleRow> {
    rows.into_iter()
        .filter(|row| row.begin_time.in_zone(zone) <= now && now < row.end_time.in_zone(zone))
        .max_by_key(|row| row.schedule_id)
}

#[cfg(test)]
mod tests {
    use open_shen_resources::LocalTime;

    use super::*;

    fn row(schedule_id: u32, begin: &str, end: &str) -> RoleCombatScheduleRow {
        RoleCombatScheduleRow {
            schedule_id,
            begin_time: LocalTime::parse(begin).unwrap(),
            end_time: LocalTime::parse(end).unwrap(),
            ..RoleCombatScheduleRow::default()
        }
    }

    fn rows() -> Vec<RoleCombatScheduleRow> {
        vec![
            row(30, "2026-10-01 04:00:00", "2026-11-01 03:59:59"),
            row(31, "2026-11-01 04:00:00", "2026-12-01 03:59:59"),
            row(101, "2099-11-01 04:00:00", "2099-12-01 03:59:59"),
        ]
    }

    fn at(text: &str) -> UnixMillis {
        LocalTime::parse(text).unwrap().in_zone(TimeZone::default())
    }

    fn current_id(now: &str) -> Option<u32> {
        let rows = rows();
        current_schedule(&rows, TimeZone::default(), at(now)).map(|row| row.schedule_id)
    }

    #[test]
    fn the_season_whose_window_holds_now_is_current() {
        assert_eq!(current_id("2026-11-28 12:00:00"), Some(31));
        assert_eq!(current_id("2026-10-15 00:00:00"), Some(30));
    }

    #[test]
    fn no_season_is_current_outside_every_window() {
        assert_eq!(current_id("2026-09-01 00:00:00"), None);
        assert_eq!(current_id("2027-06-01 00:00:00"), None);
    }

    #[test]
    fn the_far_future_test_rows_never_match_a_real_date() {
        assert_eq!(current_id("2026-12-15 00:00:00"), None);
        assert_eq!(current_id("2099-11-15 00:00:00"), Some(101));
    }

    #[test]
    fn a_season_opens_on_its_begin_second_and_closes_on_its_end_second() {
        assert_eq!(current_id("2026-11-01 04:00:00"), Some(31));
        assert_eq!(current_id("2026-11-01 03:59:59"), None);
        assert_eq!(current_id("2026-12-01 03:59:58"), Some(31));
        assert_eq!(current_id("2026-12-01 03:59:59"), None);
    }
}
