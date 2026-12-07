use open_shen_types::{DungeonId, RewardId, TimeZone, UnixMillis};
use serde::{Deserialize, Deserializer};

use crate::table::Row;

/// A zone-less `"2026-11-16 04:00:00"`: millis since 1970-01-01 00:00 on the same wall clock.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LocalTime(pub i64);

impl LocalTime {
    /// `YYYY-MM-DD HH:MM:SS`, or with `T` between date and time.
    ///
    /// Nothing else.
    pub fn parse(text: &str) -> Option<Self> {
        let bytes = text.as_bytes();
        let separators = [(4, b'-'), (7, b'-'), (13, b':'), (16, b':')];
        if bytes.len() != 19 || !matches!(bytes[10], b' ' | b'T') {
            return None;
        }

        if separators.iter().any(|&(at, byte)| bytes[at] != byte) {
            return None;
        }

        let number = |at: usize, len: usize| -> Option<i64> {
            let digits = &bytes[at..at + len];
            digits.iter().all(u8::is_ascii_digit).then_some(())?;

            Some(
                digits
                    .iter()
                    .fold(0, |sum, digit| sum * 10 + i64::from(digit - b'0')),
            )
        };

        let (year, month, day) = (number(0, 4)?, number(5, 2)?, number(8, 2)?);
        let (hour, minute, second) = (number(11, 2)?, number(14, 2)?, number(17, 2)?);
        if !(1..=12).contains(&month) || day < 1 || day > days_in_month(year, month) {
            return None;
        }

        if hour > 23 || minute > 59 || second > 59 {
            return None;
        }

        let secs = days_from_civil(year, month, day) * 86_400 + hour * 3600 + minute * 60 + second;

        Some(Self(secs * 1000))
    }

    /// The instant this wall clock time names in `zone`.
    pub fn in_zone(self, zone: TimeZone) -> UnixMillis {
        zone.from_local(self.0)
    }
}

fn days_in_month(year: i64, month: i64) -> i64 {
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Howard Hinnant's `days_from_civil`.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let shifted_month = (month + 9) % 12;
    let day_of_year = (153 * shifted_month + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;

    era * 146_097 + day_of_era - 719_468
}

pub(crate) fn local_time<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<LocalTime, D::Error> {
    let text = String::deserialize(deserializer)?;
    LocalTime::parse(&text)
        .ok_or_else(|| serde::de::Error::custom(format!("unparsable time {text:?}")))
}

/// One `schedules[]` entry.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TowerScheduleDetail {
    pub floor_list: Vec<u32>,
    pub open_time: LocalTime,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TowerScheduleRow {
    pub schedule_id: u32,
    pub entrance_floor_id: Vec<u32>,
    /// Padding dropped, in excel order, which is open time order.
    #[serde(deserialize_with = "details")]
    pub schedules: Vec<TowerScheduleDetail>,
    #[serde(deserialize_with = "local_time")]
    pub close_time: LocalTime,
    pub reward_group: u32,
    /// Sent in the tower level's `DungeonDataNotify`.
    pub monthly_level_config_id: u32,
    /// Granted on the next period's first visit.
    ///
    /// 3.4 sets none and 7.2 lacks the column.
    pub commemorative_reward: RewardId,
    /// 1 lets the schedule's first visit skip floors.
    ///
    /// 7.2 sets it from schedule 96 on (inferred).
    #[serde(alias = "CACGKJMEHFE")]
    pub floor_skip: u32,
}

/// The dump pads `schedules` with `{}`.
///
/// A slot with a floor list but no time is an error.
fn details<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<TowerScheduleDetail>, D::Error> {
    #[derive(Default, Deserialize)]
    #[serde(rename_all = "camelCase", default)]
    struct Slot {
        floor_list: Vec<u32>,
        open_time: Option<String>,
    }

    let mut details = Vec::new();
    for slot in Vec::<Slot>::deserialize(deserializer)? {
        let Some(text) = slot.open_time else {
            if slot.floor_list.is_empty() {
                continue;
            }
            return Err(serde::de::Error::custom(
                "schedule detail without an open time",
            ));
        };

        let open_time = LocalTime::parse(&text)
            .ok_or_else(|| serde::de::Error::custom(format!("unparsable time {text:?}")))?;
        details.push(TowerScheduleDetail { floor_list: slot.floor_list, open_time });
    }

    Ok(details)
}

impl Row for TowerScheduleRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.schedule_id
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TowerFloorRow {
    pub floor_id: u32,
    pub floor_index: u32,
    pub level_group_id: u32,
    pub override_monster_level: u32,
    pub team_num: u32,
    /// Stars this floor needs before the next floor opens.
    pub unlock_star_count: u32,
    pub reward_id_three_stars: RewardId,
    pub reward_id_six_stars: RewardId,
    pub reward_id_nine_stars: RewardId,
    /// Sent in the tower level's `DungeonDataNotify`.
    pub floor_level_config_id: u32,
}

impl Row for TowerFloorRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.floor_id
    }
}

/// One star condition.
///
/// 050 reads these when it builds the level.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TowerCond {
    /// `TOWER_COND_CHALLENGE_LEFT_TIME_MORE_THAN` and the other `TowerCondType` names.
    pub tower_cond_type: String,
    pub argument_list: Vec<u32>,
    /// The second half of a mirrored level.
    ///
    /// A left time check falls back to its index.
    pub argument_list_upper: Vec<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TowerLevelRow {
    pub level_id: u32,
    pub level_group_id: u32,
    pub level_index: u32,
    pub dungeon_id: DungeonId,
    pub monster_level: u32,
    pub first_pass_reward_id: RewardId,
    pub conds: Vec<TowerCond>,
    /// One `"4:100,23:100"` list of buff id and weight pairs per level half.
    pub tower_buff_config_str_list: Vec<String>,
}

impl Row for TowerLevelRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.level_id
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct TowerRewardRow {
    #[serde(rename = "rewardGroup")]
    pub reward_group: u32,
    /// The floor index, not the floor id.
    pub floor: u32,
    #[serde(rename = "rewardId3Stars")]
    pub reward_id_3_stars: RewardId,
    #[serde(rename = "rewardId6Stars")]
    pub reward_id_6_stars: RewardId,
    #[serde(rename = "rewardId9Stars")]
    pub reward_id_9_stars: RewardId,
    /// The first pass reward of each level, by level index.
    #[serde(rename = "rewardIdRoom")]
    pub reward_id_room: Vec<RewardId>,
}

impl Row for TowerRewardRow {
    type Key = (u32, u32);

    fn key(&self) -> (u32, u32) {
        (self.reward_group, self.floor)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TowerBuffRow {
    pub tower_buff_id: u32,
    pub buff_id: u32,
    /// `TOWER_BUFF_LASTING_FLOOR` or `TOWER_BUFF_LASTING_LEVEL`.
    pub lasting_type: String,
}

impl Row for TowerBuffRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.tower_buff_id
    }
}

/// Floor indexes, 1 to 12: last period's full star floor to the last floor this period skips.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TowerSkipFloorRow {
    #[serde(alias = "LDKEKEKFOCM")]
    pub prev_level_index: u32,
    #[serde(alias = "HPPGLPGFOKP")]
    pub cur_level_index: u32,
}

impl Row for TowerSkipFloorRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.prev_level_index
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_local_time_counts_millis_from_the_zone_less_epoch() {
        let open = LocalTime::parse("2026-11-16 04:00:00").unwrap();

        assert_eq!(open, LocalTime(1_794_801_600_000));
        assert_eq!(
            LocalTime::parse("1970-01-01 00:00:01"),
            Some(LocalTime(1000))
        );
        assert_eq!(LocalTime::parse("2026-11-16T04:00:00"), Some(open));
        assert_eq!(
            LocalTime::parse("2024-02-29 00:00:00"),
            Some(LocalTime(1_709_164_800_000))
        );
    }

    #[test]
    fn a_local_time_east_of_utc_is_an_earlier_instant() {
        let open = LocalTime::parse("2026-11-16 04:00:00").unwrap();

        let zone = |name: &str| name.parse::<TimeZone>().unwrap();
        assert_eq!(open.in_zone(zone("UTC")), UnixMillis(1_794_801_600_000));
        assert_eq!(
            open.in_zone(zone("Asia/Shanghai")),
            UnixMillis(1_794_772_800_000)
        );
        assert_eq!(
            open.in_zone(zone("Etc/GMT+5")),
            UnixMillis(1_794_819_600_000)
        );
    }

    #[test]
    fn a_malformed_or_impossible_time_does_not_parse() {
        for text in [
            "",
            "2026-11-16",
            "2026-11-16 04:00",
            "2026-13-01 00:00:00",
            "2026-02-30 00:00:00",
            "2026-11-16 24:00:00",
            "2026-11-16 04:00:00Z",
            "2026-11-16 04:00:60",
        ] {
            assert_eq!(LocalTime::parse(text), None, "{text:?}");
        }
    }

    #[test]
    fn a_schedule_row_drops_its_padding_and_reads_both_times() {
        let json = r#"{"closeTime": "2027-01-16 03:59:59", "entranceFloorId": [1001, 1002],
            "rewardGroup": 15, "scheduleId": 126, "scheduleRewards": [{"minStarCount": 40}],
            "monthlyLevelConfigId": 2209,
            "schedules": [{"floorList": [1134, 1135], "openTime": "2026-12-16 04:00:00"}, {}, {}],
            "CACGKJMEHFE": 1}"#;

        let row: TowerScheduleRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.schedule_id, 126);
        assert_eq!(row.entrance_floor_id, [1001, 1002]);
        assert_eq!(row.schedules.len(), 1);
        assert_eq!(row.schedules[0].floor_list, [1134, 1135]);
        assert_eq!(
            row.schedules[0].open_time,
            LocalTime::parse("2026-12-16 04:00:00").unwrap()
        );
        assert_eq!(
            row.close_time,
            LocalTime::parse("2027-01-16 03:59:59").unwrap()
        );
        assert_eq!(row.reward_group, 15);
        assert_eq!(row.monthly_level_config_id, 2209);
    }

    #[test]
    fn a_7_2_schedule_row_reads_its_floor_skip_switch() {
        let json = r#"{"scheduleId": 96, "CACGKJMEHFE": 1}"#;

        let row: TowerScheduleRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.floor_skip, 1);
    }

    #[test]
    fn a_schedule_row_with_a_bad_time_is_an_error() {
        let json = r#"{"scheduleId": 1, "closeTime": "soon", "schedules": []}"#;

        let error = serde_json::from_str::<TowerScheduleRow>(json).unwrap_err();

        assert!(error.to_string().contains("unparsable time \"soon\""));
    }

    #[test]
    fn floor_level_and_reward_rows_read_their_7_2_keys() {
        let floor: TowerFloorRow = serde_json::from_str(
            r#"{"floorId": 1145, "floorIndex": 12, "levelGroupId": 145, "teamNum": 2,
                "overrideMonsterLevel": 95, "unlockStarCount": 6, "rewardIdThreeStars": 610012,
                "rewardIdSixStars": 610032, "rewardIdNineStars": 610052, "OHDNBBKBKPH": 2206,
                "floorLevelConfigId": 1313}"#,
        )
        .unwrap();
        let level: TowerLevelRow = serde_json::from_str(
            r#"{"conds": [{"argumentList": [1, 90], "argumentListUpper": [1, 90],
                "towerCondType": "TOWER_COND_CHALLENGE_LEFT_TIME_MORE_THAN"}], "dungeonId": 3310,
                "firstPassRewardId": 621001, "levelGroupId": 1, "levelId": 1, "levelIndex": 1,
                "monsterLevel": 24, "towerBuffConfigStrList": ["4:100,23:100"]}"#,
        )
        .unwrap();
        let reward: TowerRewardRow = serde_json::from_str(
            r#"{"floor": 12, "rewardGroup": 15, "rewardId3Stars": 610012,
                "rewardId6Stars": 610032, "rewardId9Stars": 610056,
                "rewardIdRoom": [626310, 626311, 626312]}"#,
        )
        .unwrap();

        assert_eq!(
            (floor.floor_id, floor.floor_index, floor.team_num),
            (1145, 12, 2)
        );
        assert_eq!(floor.unlock_star_count, 6);
        assert_eq!(floor.reward_id_nine_stars, RewardId(610052));
        assert_eq!(floor.floor_level_config_id, 1313);
        assert_eq!((level.level_group_id, level.level_index), (1, 1));
        assert_eq!(level.dungeon_id, DungeonId(3310));
        assert_eq!(level.conds[0].argument_list, [1, 90]);
        assert_eq!(level.conds[0].argument_list_upper, [1, 90]);
        assert_eq!(reward.key(), (15, 12));
        assert_eq!(reward.reward_id_9_stars, RewardId(610056));
        assert_eq!(reward.reward_id_room[2], RewardId(626312));
    }

    #[test]
    fn a_skip_floor_row_reads_its_7_2_keys_as_the_last_and_the_skipped_floor() {
        let row: TowerSkipFloorRow = serde_json::from_str(
            r#"{"HPPGLPGFOKP": 10, "LDKEKEKFOCM": 12, "descTextMapHash": 290109187}"#,
        )
        .unwrap();

        assert_eq!(row.key(), 12);
        assert_eq!(row.cur_level_index, 10);
    }

    #[test]
    fn a_schedule_row_reads_its_commemorative_reward() {
        let json = r#"{"scheduleId": 1, "closeTime": "2020-07-16 03:59:59", "schedules": [],
            "commemorativeReward": 7001}"#;

        let row: TowerScheduleRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.commemorative_reward, RewardId(7001));
    }
}
