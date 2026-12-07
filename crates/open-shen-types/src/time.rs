use std::str::FromStr;
use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use jiff::Timestamp;
use jiff::tz::AmbiguousOffset;

/// Wall-clock milliseconds since the Unix epoch, as saves and the wire carry them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(transparent))]
pub struct UnixMillis(pub u64);

impl UnixMillis {
    /// A clock set before 1970 reads as 0.
    pub fn now() -> Self {
        let elapsed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        Self(saturating_millis(elapsed))
    }

    pub const fn saturating_add(self, duration: Duration) -> Self {
        Self(self.0.saturating_add(saturating_millis(duration)))
    }

    pub const fn saturating_sub(self, duration: Duration) -> Self {
        Self(self.0.saturating_sub(saturating_millis(duration)))
    }

    pub const fn saturating_since(self, earlier: Self) -> Duration {
        Duration::from_millis(self.0.saturating_sub(earlier.0))
    }

    pub const fn as_secs(self) -> u64 {
        self.0 / 1000
    }
}

const fn saturating_millis(duration: Duration) -> u64 {
    let millis = duration.as_millis();
    if millis > u64::MAX as u128 {
        u64::MAX
    } else {
        millis as u64
    }
}

/// A region's IANA time zone, from the tz database `jiff` bundles.
///
/// `Default` is UTC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(try_from = "String"))]
pub struct TimeZone(&'static jiff::tz::TimeZone);

#[derive(Debug, thiserror::Error)]
#[error("unknown time zone `{0}`: use an IANA name such as `Asia/Shanghai` or `Etc/GMT+5`")]
pub struct UnknownTimeZone(pub String);

impl TimeZone {
    /// The host's zone (`TZ`, else `/etc/localtime`), read once.
    ///
    /// UTC when neither names one.
    pub fn host() -> Self {
        static HOST: OnceLock<jiff::tz::TimeZone> = OnceLock::new();
        let zone = HOST
            .get_or_init(|| jiff::tz::TimeZone::try_system().unwrap_or(jiff::tz::TimeZone::UTC));

        Self(zone)
    }

    /// Wall clock milliseconds since the local epoch, at the offset in force at `at`.
    pub fn to_local(self, at: UnixMillis) -> i64 {
        let millis = i64::try_from(at.0).unwrap_or(i64::MAX);
        let instant = Timestamp::from_millisecond(millis).unwrap_or(Timestamp::MAX);
        let offset = self.0.to_offset(instant);

        millis.saturating_add(i64::from(offset.seconds()) * 1000)
    }

    /// The instant a local wall clock reading names.
    ///
    /// A skipped hour reads as after the jump.
    pub fn from_local(self, local: i64) -> UnixMillis {
        let bound = if local < 0 {
            Timestamp::MIN
        } else {
            Timestamp::MAX
        };

        let reading = Timestamp::from_millisecond(local).unwrap_or(bound);
        let wall = jiff::tz::TimeZone::UTC.to_datetime(reading);
        let offset = match self.0.to_ambiguous_timestamp(wall).offset() {
            AmbiguousOffset::Unambiguous { offset } => offset,
            AmbiguousOffset::Gap { before, .. } | AmbiguousOffset::Fold { before, .. } => before,
        };

        let instant = local.saturating_sub(i64::from(offset.seconds()) * 1000);

        UnixMillis(u64::try_from(instant).unwrap_or(0))
    }

    /// Local days since the epoch, each turning `day_start_ms` past local midnight.
    pub fn local_day(self, at: UnixMillis, day_start_ms: i64) -> i64 {
        (self.to_local(at) - day_start_ms).div_euclid(DAY_MS)
    }

    /// Monday 1 to Sunday 7 of `at`'s local day, days turning `day_start_ms` past midnight.
    pub fn week_day(self, at: UnixMillis, day_start_ms: i64) -> u32 {
        // 1970-01-01 was a Thursday, three days after a Monday.
        (self.local_day(at, day_start_ms) + 3).rem_euclid(7) as u32 + 1
    }

    /// The local day of the Monday that opens `at`'s week.
    pub fn monday(self, at: UnixMillis, day_start_ms: i64) -> i64 {
        self.local_day(at, day_start_ms) - i64::from(self.week_day(at, day_start_ms) - 1)
    }

    /// The instant local day `day` turns, `day_start_ms` past its midnight.
    pub fn day_start(self, day: i64, day_start_ms: i64) -> UnixMillis {
        self.from_local(day.saturating_mul(DAY_MS).saturating_add(day_start_ms))
    }

    /// `2026-11-21 20:05:09` on this zone's wall clock.
    pub fn wall_clock_text(self, at: UnixMillis) -> String {
        let millis = i64::try_from(at.0).unwrap_or(i64::MAX);
        let instant = Timestamp::from_millisecond(millis).unwrap_or(Timestamp::MAX);

        self.0
            .to_datetime(instant)
            .strftime("%Y-%m-%d %H:%M:%S")
            .to_string()
    }
}

const DAY_MS: i64 = 86_400_000;

static UTC: jiff::tz::TimeZone = jiff::tz::TimeZone::UTC;

impl Default for TimeZone {
    fn default() -> Self {
        Self(&UTC)
    }
}

impl FromStr for TimeZone {
    type Err = UnknownTimeZone;

    /// Leaks the parsed zone so `TimeZone` stays `Copy`.
    ///
    /// Config parses it once per process.
    fn from_str(name: &str) -> Result<Self, Self::Err> {
        let zone = jiff::tz::TimeZone::get(name).map_err(|_| UnknownTimeZone(name.to_owned()))?;
        Ok(Self(Box::leak(Box::new(zone))))
    }
}

impl TryFrom<String> for TimeZone {
    type Error = UnknownTimeZone;

    fn try_from(name: String) -> Result<Self, Self::Error> {
        name.parse()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unix_millis_saturates_instead_of_wrapping() {
        let late = UnixMillis(u64::MAX - 1);
        assert_eq!(
            late.saturating_add(Duration::from_millis(5)),
            UnixMillis(u64::MAX)
        );
        assert_eq!(late.saturating_add(Duration::MAX), UnixMillis(u64::MAX));
        assert_eq!(
            UnixMillis(5).saturating_sub(Duration::from_millis(10)),
            UnixMillis(0)
        );
        assert_eq!(
            UnixMillis(5).saturating_since(UnixMillis(10)),
            Duration::ZERO
        );
        assert_eq!(
            UnixMillis(1500).saturating_since(UnixMillis(500)),
            Duration::from_secs(1)
        );
    }

    #[test]
    fn as_secs_truncates_the_milliseconds() {
        assert_eq!(UnixMillis(1999).as_secs(), 1);
    }

    const HOUR: i64 = 3_600_000;

    fn zone(name: &str) -> TimeZone {
        name.parse().unwrap()
    }

    /// `y-m-d h:00` as wall clock milliseconds, the way `to_local` counts them.
    fn local(year: i16, month: i8, day: i8, hour: i8) -> i64 {
        let at = jiff::civil::date(year, month, day).at(hour, 0, 0, 0);
        jiff::tz::TimeZone::UTC
            .to_timestamp(at)
            .unwrap()
            .as_millisecond()
    }

    #[test]
    fn utc_is_the_default_and_leaves_instants_alone() {
        let utc = TimeZone::default();
        let at = UnixMillis(1_795_003_200_000);
        assert_eq!(utc, zone("UTC"));
        assert_eq!(utc.to_local(at), at.0 as i64);
        assert_eq!(utc.from_local(at.0 as i64), at);
    }

    #[test]
    fn a_fixed_zone_reads_the_old_minus_300_offset() {
        let east_america = zone("Etc/GMT+5");
        let at = UnixMillis(1_795_003_200_000);
        assert_eq!(east_america.to_local(at), at.0 as i64 - 5 * HOUR);
        assert_eq!(east_america.from_local(at.0 as i64 - 5 * HOUR), at);
    }

    #[test]
    fn a_four_am_reading_keeps_its_wall_clock_across_both_dst_changes() {
        let new_york = zone("America/New_York");
        let before_spring = new_york.from_local(local(2026, 3, 7, 4));
        let after_spring = new_york.from_local(local(2026, 3, 8, 4));
        let after_fall = new_york.from_local(local(2026, 11, 1, 4));

        assert_eq!(before_spring.0 as i64, local(2026, 3, 7, 9));
        assert_eq!(after_spring.0 as i64, local(2026, 3, 8, 8));
        assert_eq!(after_fall.0 as i64, local(2026, 11, 1, 9));
        assert_eq!(new_york.to_local(after_spring), local(2026, 3, 8, 4));
        assert_eq!(new_york.to_local(after_fall), local(2026, 11, 1, 4));
    }

    #[test]
    fn a_skipped_hour_reads_after_the_jump_and_a_repeated_one_reads_first() {
        let new_york = zone("America/New_York");
        let skipped = new_york.from_local(local(2026, 3, 8, 2) + HOUR / 2);
        let repeated = new_york.from_local(local(2026, 11, 1, 1) + HOUR / 2);
        assert_eq!(skipped.0 as i64, local(2026, 3, 8, 7) + HOUR / 2);
        assert_eq!(repeated.0 as i64, local(2026, 11, 1, 5) + HOUR / 2);
    }

    const FOUR_AM: i64 = 4 * HOUR;

    #[test]
    fn a_local_day_turns_at_its_start_in_the_zone() {
        let shanghai = zone("Asia/Shanghai");
        let reset = shanghai.from_local(local(2026, 11, 23, 4));
        let day = shanghai.local_day(reset, FOUR_AM);

        assert_eq!(day, local(2026, 11, 23, 0) / (24 * HOUR));
        assert_eq!(
            shanghai.local_day(UnixMillis(reset.0 - 1), FOUR_AM),
            day - 1
        );
        assert_eq!(shanghai.day_start(day, FOUR_AM), reset);
    }

    #[test]
    fn a_day_start_stays_at_four_local_across_both_dst_changes() {
        let new_york = zone("America/New_York");
        let spring = local(2026, 3, 8, 0) / (24 * HOUR);
        let fall = local(2026, 11, 1, 0) / (24 * HOUR);

        assert_eq!(
            new_york.day_start(spring - 1, FOUR_AM).0 as i64,
            local(2026, 3, 7, 9)
        );
        assert_eq!(
            new_york.day_start(spring, FOUR_AM).0 as i64,
            local(2026, 3, 8, 8)
        );
        assert_eq!(
            new_york.day_start(fall - 1, FOUR_AM).0 as i64,
            local(2026, 10, 31, 8)
        );
        assert_eq!(
            new_york.day_start(fall, FOUR_AM).0 as i64,
            local(2026, 11, 1, 9)
        );

        let after_fall = UnixMillis(local(2026, 11, 1, 9) as u64);
        assert_eq!(new_york.local_day(after_fall, FOUR_AM), fall);
        assert_eq!(
            new_york.local_day(UnixMillis(after_fall.0 - 1), FOUR_AM),
            fall - 1
        );
    }

    #[test]
    fn a_week_runs_monday_to_sunday_from_the_day_start() {
        let shanghai = zone("Asia/Shanghai");
        let monday = shanghai.from_local(local(2026, 11, 23, 4));
        let sunday_night = UnixMillis(monday.0 - 1);
        let sunday = shanghai.from_local(local(2026, 11, 29, 12));

        assert_eq!(shanghai.week_day(monday, FOUR_AM), 1);
        assert_eq!(shanghai.week_day(sunday_night, FOUR_AM), 7);
        assert_eq!(shanghai.week_day(sunday, FOUR_AM), 7);
        assert_eq!(shanghai.week_day(sunday, 0), 7);

        let monday_day = shanghai.local_day(monday, FOUR_AM);
        assert_eq!(shanghai.monday(sunday, FOUR_AM), monday_day);
        assert_eq!(shanghai.monday(sunday_night, FOUR_AM), monday_day - 7);
    }

    #[test]
    fn a_fixed_zone_counts_days_as_the_old_minus_300_offset() {
        let east_america = zone("Etc/GMT+5");
        let at = UnixMillis(1_795_003_200_000);
        let old_day = (at.0 as i64 - 5 * HOUR - FOUR_AM).div_euclid(24 * HOUR);

        assert_eq!(east_america.local_day(at, FOUR_AM), old_day);
        assert_eq!(
            east_america.day_start(old_day, FOUR_AM).0 as i64,
            old_day * 24 * HOUR + FOUR_AM + 5 * HOUR
        );
    }

    #[test]
    fn a_reading_before_the_epoch_clamps_to_zero() {
        assert_eq!(zone("Asia/Shanghai").from_local(HOUR), UnixMillis(0));
    }

    #[test]
    fn the_wall_clock_text_reads_the_zones_local_time() {
        let at = UnixMillis(1_795_003_200_000);

        assert_eq!(
            TimeZone::default().wall_clock_text(at),
            "2026-11-18 12:00:00"
        );
        assert_eq!(
            zone("Asia/Shanghai").wall_clock_text(UnixMillis(at.0 + 9_000)),
            "2026-11-18 20:00:09"
        );
    }

    #[test]
    fn an_unknown_name_is_refused() {
        let error = "Mars/Olympus_Mons".parse::<TimeZone>().unwrap_err();
        assert!(error.to_string().contains("`Mars/Olympus_Mons`"));
    }
}
