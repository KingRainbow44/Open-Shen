use open_shen_resources::RoleCombatScheduleRow;
use open_shen_types::{LocalWindow, SeasonRow, TimeZone, UnixMillis, current_season};

use crate::ScheduleId;

/// The season running now.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CurrentSeason {
    pub(crate) schedule: ScheduleId,
    pub(crate) row: RoleCombatScheduleRow,
    pub(crate) end: UnixMillis,
}

/// The table's season at `now`, or its last one running again.
pub(crate) fn season_at<'a>(
    rows: impl IntoIterator<Item = &'a RoleCombatScheduleRow>,
    zone: TimeZone,
    now: UnixMillis,
) -> Option<CurrentSeason> {
    let rows: Vec<&RoleCombatScheduleRow> = rows.into_iter().collect();
    let windows = rows.iter().map(|row| {
        let window = LocalWindow { begin: row.begin_time.0, end: row.end_time.0 };

        SeasonRow { id: row.schedule_id, window: Some(window) }
    });
    let season = current_season(windows, zone, now)?;
    let row = rows.iter().find(|row| row.schedule_id == season.id)?;

    Some(CurrentSeason {
        schedule: ScheduleId { id: season.id, repeat: season.repeat },
        row: (*row).clone(),
        end: season.end,
    })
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
        season_at(&rows, TimeZone::default(), at(now)).map(|season| season.schedule.id)
    }

    #[test]
    fn the_season_whose_window_holds_now_is_current() {
        assert_eq!(current_id("2026-11-28 12:00:00"), Some(31));
        assert_eq!(current_id("2026-10-15 00:00:00"), Some(30));
    }

    #[test]
    fn no_season_is_current_before_the_first() {
        assert_eq!(current_id("2026-09-01 00:00:00"), None);
    }

    #[test]
    fn the_far_future_test_rows_never_match_a_real_date() {
        assert_eq!(current_id("2098-11-15 00:00:00"), Some(31));
    }

    #[test]
    fn past_the_last_row_its_season_runs_again_each_month() {
        let rows = rows();
        let season = |now| season_at(&rows, TimeZone::default(), at(now)).unwrap();

        let december = season("2026-12-15 00:00:00");
        let january = season("2027-01-01 04:00:00");

        assert_eq!(december.schedule, ScheduleId { id: 31, repeat: 1 });
        assert_eq!(december.end, at("2027-01-01 03:59:59"));
        assert_eq!(january.schedule, ScheduleId { id: 31, repeat: 2 });
    }

    #[test]
    fn a_season_opens_on_its_begin_second_and_closes_on_its_end_second() {
        assert_eq!(current_id("2026-11-01 04:00:00"), Some(31));
        assert_eq!(current_id("2026-11-01 03:59:59"), None);
        assert_eq!(current_id("2026-12-01 03:59:58"), Some(31));
        assert_eq!(current_id("2026-12-01 03:59:59"), None);
    }
}
