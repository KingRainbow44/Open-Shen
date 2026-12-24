//! Which season of a table runs now, and how its seasons go on once the table ends.

use jiff::civil::DateTime;
use jiff::{Timestamp, ToSpan};

use crate::{TimeZone, UnixMillis};

/// 2099-01-01 00:00 on the wall clock: client tables park test seasons from here on.
const PARKED: i64 = 4_070_908_800_000;
/// A shorter step is a broken table, which we don't repeat.
const SHORTEST_STEP: i64 = 86_400_000;
const MINUTE: i64 = 60_000;

/// One season of a table, its window on the region's wall clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SeasonRow {
    pub id: u32,
    pub window: Option<LocalWindow>,
}

/// Begin and exclusive end in wall clock milliseconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalWindow {
    pub begin: i64,
    pub end: i64,
}

/// A running season.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Season {
    pub id: u32,
    /// How often its row ran before, once the table has nothing newer.
    pub repeat: u32,
    pub begin: UnixMillis,
    pub end: UnixMillis,
}

/// The season at `now`: the newest dated row open, else what follows the last one.
///
/// Rows without dates follow in id order, then the newest one repeats, a break between them kept.
pub fn current_season(
    rows: impl IntoIterator<Item = SeasonRow>,
    zone: TimeZone,
    now: UnixMillis,
) -> Option<Season> {
    let table = SeasonTable::of(rows);
    let dated = table
        .dated
        .iter()
        .map(|&(id, window)| in_zone(id, 0, window, zone))
        .filter(|season| season.is_open_at(now))
        .max_by_key(|season| season.id);

    dated.or_else(|| {
        let followed = table.following(zone).take_while(|next| next.begin <= now);

        followed.last().filter(|season| season.is_open_at(now))
    })
}

/// The next season to begin after `now`.
pub fn next_season(
    rows: impl IntoIterator<Item = SeasonRow>,
    zone: TimeZone,
    now: UnixMillis,
) -> Option<Season> {
    let table = SeasonTable::of(rows);
    let dated = table
        .dated
        .iter()
        .map(|&(id, window)| in_zone(id, 0, window, zone))
        .filter(|season| season.begin > now)
        .min_by_key(|season| season.begin);

    dated.or_else(|| table.following(zone).find(|season| season.begin > now))
}

impl Season {
    fn is_open_at(&self, now: UnixMillis) -> bool {
        self.begin <= now && now < self.end
    }
}

fn in_zone(id: u32, repeat: u32, window: LocalWindow, zone: TimeZone) -> Season {
    Season {
        id,
        repeat,
        begin: zone.from_local(window.begin),
        end: zone.from_local(window.end),
    }
}

/// How far one season's begin lies from the next.
#[derive(Clone, Copy, Debug)]
enum Step {
    Months(i32),
    Millis(i64),
}

impl Step {
    /// Whole months when both begin on the same day and hour of theirs.
    fn between(earlier: i64, later: i64) -> Self {
        let (Some(from), Some(to)) = (reading(earlier), reading(later)) else {
            return Self::Millis(later - earlier);
        };
        if (from.day(), from.time()) != (to.day(), to.time()) {
            return Self::Millis(later - earlier);
        }

        let months = |at: DateTime| i32::from(at.year()) * 12 + i32::from(at.month());

        Self::Months(months(to) - months(from))
    }

    /// `local` after `times` steps, `None` past the calendar's end.
    fn apply(self, local: i64, times: u32) -> Option<i64> {
        match self {
            Self::Millis(step) if step >= SHORTEST_STEP => {
                local.checked_add(step.checked_mul(i64::from(times))?)
            }
            Self::Millis(_) => None,
            Self::Months(step) => {
                let months = i32::try_from(times).ok()?.checked_mul(step)?;
                let moved = reading(local)?.checked_add(months.months()).ok()?;

                Some(
                    jiff::tz::TimeZone::UTC
                        .to_timestamp(moved)
                        .ok()?
                        .as_millisecond(),
                )
            }
        }
    }
}

/// The calendar reading of wall clock milliseconds.
fn reading(local: i64) -> Option<DateTime> {
    let at = Timestamp::from_millisecond(local).ok()?;

    Some(jiff::tz::TimeZone::UTC.to_datetime(at))
}

struct SeasonTable {
    /// By begin, then id.
    dated: Vec<(u32, LocalWindow)>,
    /// Newer than the last dated row, by id.
    undated: Vec<u32>,
}

impl SeasonTable {
    fn of(rows: impl IntoIterator<Item = SeasonRow>) -> Self {
        let mut dated = Vec::new();
        let mut undated = Vec::new();
        for row in rows {
            match row.window {
                Some(window) if window.begin < PARKED && window.begin < window.end => {
                    dated.push((row.id, window));
                }
                Some(_) => {}
                None => undated.push(row.id),
            }
        }

        dated.sort_by_key(|&(id, window)| (window.begin, id));
        let newest = dated.last().map_or(0, |&(id, _)| id);
        undated.retain(|id| *id > newest);
        undated.sort_unstable();

        Self { dated, undated }
    }

    /// Every season after the last dated one, in order and without an end.
    fn following(&self, zone: TimeZone) -> impl Iterator<Item = Season> {
        let last = self.dated.last().copied();
        let step = last.map(|(_, window)| {
            let earlier = self
                .dated
                .iter()
                .rev()
                .map(|(_, other)| other.begin)
                .find(|begin| *begin < window.begin);

            // Client tables list an end one second early, 03:59:59 for 04:00.
            let length = (window.end - window.begin + MINUTE - 1) / MINUTE * MINUTE;

            earlier.map_or(Step::Millis(length), |begin| {
                Step::between(begin, window.begin)
            })
        });

        (1..).map_while(move |times| {
            let ((last_id, window), step) = (last?, step?);
            let window = LocalWindow {
                begin: step.apply(window.begin, times)?,
                end: step.apply(window.end, times)?,
            };
            let undated = u32::try_from(self.undated.len()).ok()?;
            let newest = self.undated.last().copied().unwrap_or(last_id);
            let id = usize::try_from(times - 1)
                .ok()
                .and_then(|index| self.undated.get(index))
                .copied()
                .unwrap_or(newest);

            Some(in_zone(id, times.saturating_sub(undated), window, zone))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const UTC_PLUS_8: &str = "Asia/Shanghai";

    fn local(text: &str) -> i64 {
        let at: DateTime = text.parse().unwrap();

        jiff::tz::TimeZone::UTC
            .to_timestamp(at)
            .unwrap()
            .as_millisecond()
    }

    fn dated(id: u32, begin: &str, end: &str) -> SeasonRow {
        let window = LocalWindow { begin: local(begin), end: local(end) };

        SeasonRow { id, window: Some(window) }
    }

    fn undated(id: u32) -> SeasonRow {
        SeasonRow { id, window: None }
    }

    fn zone() -> TimeZone {
        TimeZone::try_from(UTC_PLUS_8.to_owned()).unwrap()
    }

    /// Id, repeat and begin of the season at `now`, a wall clock text.
    fn at(rows: &[SeasonRow], now: &str) -> Option<(u32, u32, String)> {
        let now = zone().from_local(local(now));

        current_season(rows.iter().copied(), zone(), now).map(told)
    }

    fn after(rows: &[SeasonRow], now: &str) -> Option<(u32, u32, String)> {
        let now = zone().from_local(local(now));

        next_season(rows.iter().copied(), zone(), now).map(told)
    }

    fn told(season: Season) -> (u32, u32, String) {
        (
            season.id,
            season.repeat,
            zone().wall_clock_text(season.begin),
        )
    }

    fn season(id: u32, repeat: u32, begin: &str) -> Option<(u32, u32, String)> {
        Some((id, repeat, begin.to_owned()))
    }

    fn monthly() -> Vec<SeasonRow> {
        vec![
            dated(32, "2026-12-01T04:00:00", "2027-01-01T03:59:59"),
            dated(33, "2027-01-01T04:00:00", "2027-02-01T03:59:59"),
            dated(101, "2099-11-01T04:00:00", "2099-12-01T03:59:59"),
        ]
    }

    /// Six weeks from begin to begin, with a break of two days before each.
    fn six_weekly() -> Vec<SeasonRow> {
        vec![
            dated(7100, "2026-09-23T04:00:00", "2026-11-02T04:00:00"),
            dated(7200, "2026-11-04T04:00:00", "2026-12-14T04:00:00"),
            undated(7000),
            undated(7300),
            undated(7400),
        ]
    }

    #[test]
    fn a_dated_season_runs_in_its_own_window() {
        assert_eq!(
            at(&monthly(), "2026-12-24T12:00:00"),
            season(32, 0, "2026-12-01 04:00:00")
        );
        assert_eq!(
            at(&monthly(), "2027-01-31T12:00:00"),
            season(33, 0, "2027-01-01 04:00:00")
        );
        assert_eq!(at(&monthly(), "2026-11-30T12:00:00"), None);
    }

    #[test]
    fn past_the_last_row_a_monthly_season_repeats_from_month_to_month() {
        assert_eq!(
            at(&monthly(), "2027-02-01T04:00:00"),
            season(33, 1, "2027-02-01 04:00:00")
        );
        assert_eq!(
            at(&monthly(), "2027-03-01T03:59:58"),
            season(33, 1, "2027-02-01 04:00:00")
        );
        assert_eq!(
            at(&monthly(), "2028-03-01T04:00:00"),
            season(33, 14, "2028-03-01 04:00:00")
        );
    }

    #[test]
    fn rows_without_dates_follow_the_last_dated_one_then_the_newest_repeats() {
        let rows = six_weekly();

        assert_eq!(
            at(&rows, "2026-12-16T04:00:00"),
            season(7300, 0, "2026-12-16 04:00:00")
        );
        assert_eq!(
            at(&rows, "2027-02-01T12:00:00"),
            season(7400, 0, "2027-01-27 04:00:00")
        );
        assert_eq!(
            at(&rows, "2027-03-10T12:00:00"),
            season(7400, 1, "2027-03-10 04:00:00")
        );
    }

    #[test]
    fn the_usual_break_between_two_seasons_stays() {
        let rows = six_weekly();

        assert_eq!(at(&rows, "2026-12-14T04:00:00"), None);
        assert_eq!(at(&rows, "2027-01-26T12:00:00"), None);
        assert_eq!(
            after(&rows, "2026-12-14T04:00:00"),
            season(7300, 0, "2026-12-16 04:00:00")
        );
    }

    #[test]
    fn the_next_season_is_a_dated_row_first_then_the_one_that_follows() {
        assert_eq!(
            after(&monthly(), "2026-12-24T12:00:00"),
            season(33, 0, "2027-01-01 04:00:00")
        );
        assert_eq!(
            after(&monthly(), "2027-01-02T12:00:00"),
            season(33, 1, "2027-02-01 04:00:00")
        );
        assert_eq!(
            after(&monthly(), "2027-02-02T12:00:00"),
            season(33, 2, "2027-03-01 04:00:00")
        );
    }

    #[test]
    fn a_single_dated_row_repeats_by_its_own_length() {
        let rows = [dated(1, "2026-12-01T04:00:00", "2026-12-08T03:59:59")];

        assert_eq!(
            at(&rows, "2026-12-09T04:00:00"),
            season(1, 1, "2026-12-08 04:00:00")
        );
    }

    #[test]
    fn a_table_without_a_real_date_has_no_season() {
        let parked = dated(101, "2099-11-01T04:00:00", "2099-12-01T03:59:59");

        for rows in [vec![], vec![undated(7300)], vec![parked]] {
            assert_eq!(at(&rows, "2026-12-24T12:00:00"), None);
            assert_eq!(after(&rows, "2026-12-24T12:00:00"), None);
        }
    }

    #[test]
    fn a_new_row_in_the_table_ends_the_repeats() {
        let mut rows = monthly();
        rows.push(dated(34, "2027-02-01T04:00:00", "2027-03-01T03:59:59"));

        assert_eq!(
            at(&rows, "2027-02-10T12:00:00"),
            season(34, 0, "2027-02-01 04:00:00")
        );
    }
}
