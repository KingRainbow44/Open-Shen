pub(crate) mod gallery;
pub(crate) mod matching;
pub(crate) mod multistage;
pub(crate) mod pinball;

use std::collections::{BTreeMap, BTreeSet};

use open_shen_types::{DropId, DungeonId, ItemCount, ItemId, PointId, RewardId, SceneId};
use serde::Deserialize;

use crate::error::PackError;
use crate::excel::item_counts;
use crate::excel::quest::LogicType;
use crate::excel::tower::{LocalTime, local_time};
use crate::table::{Row, Table};

/// The 7.2 export drops zero and false values, so every absent field reads as its default.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DungeonRow {
    pub id: DungeonId,
    pub scene_id: SceneId,
    /// `DUNGEON_FIGHT` and the other dungeon type names.
    #[serde(rename = "type")]
    pub dungeon_type: String,
    pub sub_type: String,
    pub play_type: String,
    pub involve_type: String,
    /// A `DungeonPassExcelConfigData` id. 0 for a dungeon that only a script ends.
    pub pass_cond: u32,
    /// Shared by the instance's players. Absent is 0, no revive.
    pub revive_max_count: u32,
    pub revive_interval_time: u32,
    pub is_ban_die_option_revive_after_settle: bool,
    pub settle_countdown_time: u32,
    pub fail_settle_countdown_time: u32,
    pub quit_settle_countdown_time: u32,
    #[serde(rename = "statueCostID")]
    pub statue_cost_id: ItemId,
    pub statue_cost_count: u32,
    pub statue_drop: DropId,
    pub level_revise: u32,
    pub show_level: u32,
    pub limit_level: u32,
    pub forbidden_restart: bool,
    pub pass_jump_dungeon: DungeonId,
    /// Server-only, absent is 0. 7.2's unnamed `DGINDCCGHIM` may be it, not read yet.
    pub prev_dungeon_id: DungeonId,
    /// `SETTLE_SHOW_TIME_COST` and the other names, padded with `SETTLE_SHOW_NONE`.
    pub settle_shows: Vec<String>,
    pub is_dynamic_level: bool,
    /// Only successes count against it. Nothing refuses an entry past it.
    pub day_enter_count: u32,
    /// `[{}]` padding on every 7.2 row. The 3.4 server never reads it.
    #[serde(deserialize_with = "item_counts")]
    pub enter_cost_items: Vec<ItemCount>,
    /// The client's preview of the first pass reward. On some 7.2 rows, two in the reward table.
    #[serde(rename = "firstPassRewardPreviewID")]
    pub first_pass_reward_preview_id: RewardId,
    /// Server-only 3.4 `first_pass_reward_id`, seeded into the pack. Absent is 0.
    pub first_pass_reward_id: RewardId,
    /// A `DungeonSerialConfigData` id, read on `DUNGEON_BOSS` rows only.
    pub serial_id: u32,
    /// 7.2's `DUNGEON_FORBID_MP_PLOT` or `_ACTIVITY` under a scrambled key. Empty on most rows.
    #[serde(rename = "NLDNHHFINMF")]
    pub forbid_mp_type: String,
    /// 7.3's `DUNGEON_DIFFICULTY_TYPE_REDUCE_1` under a scrambled key. Empty on most rows.
    #[serde(rename = "FMKOFKLLKEI")]
    pub difficulty_type: String,
    /// `DungeonLevelEntityConfigData` ids by weight. One is picked per instance.
    pub level_config_map: BTreeMap<u32, u32>,
}

impl DungeonRow {
    pub const BOSS: &str = "DUNGEON_BOSS";
    const MIRROR: &str = "DUNGEON_BIGWORLD_MIRROR";

    /// The first pass reward, else the client's preview id a pack without it holds.
    pub fn first_pass_reward(&self) -> RewardId {
        if self.first_pass_reward_id.0 != 0 {
            return self.first_pass_reward_id;
        }
        self.first_pass_reward_preview_id
    }

    /// Does its die prompt offer Lower Difficulty?
    pub fn can_be_lowered(&self) -> bool {
        self.difficulty_type == "DUNGEON_DIFFICULTY_TYPE_REDUCE_1"
    }

    /// A story copy only a quest leads into: any plot, quest or big world mirror type.
    pub fn is_story(&self) -> bool {
        let kind = self.dungeon_type.as_str();
        kind == Self::MIRROR || kind.contains("PLOT") || kind.contains("QUEST")
    }
}

impl Row for DungeonRow {
    type Key = DungeonId;
    fn key(&self) -> DungeonId {
        self.id
    }
}

/// A `prevDungeonId` naming no dungeon is refused.
pub(crate) fn check_prev_dungeons(
    path: &str,
    rows: Vec<DungeonRow>,
) -> Result<Table<DungeonRow>, PackError> {
    let ids: BTreeSet<DungeonId> = rows.iter().map(|dungeon| dungeon.id).collect();
    for (row, dungeon) in rows.iter().enumerate() {
        let prev = dungeon.prev_dungeon_id;
        if prev == DungeonId(0) || ids.contains(&prev) {
            continue;
        }

        let path = path.to_owned();
        let message = format!("prevDungeonId {} has no dungeon row", prev.0);

        return Err(PackError::Invalid { path, row, message });
    }

    Table::from_rows(path, rows)
}

/// An entrance at a scene point.
///
/// Keyed by its own id.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DungeonEntryRow {
    pub id: u32,
    /// The scene point the entrance stands on.
    pub dungeon_entry_id: PointId,
    pub scene_id: SceneId,
    /// `DUNGEON_ENTRY_TYPE_TRIAL` and the other names. Three 7.2 names spell it `DUNGEN_`.
    #[serde(rename = "type")]
    pub entry_type: String,
    /// On a `DUNGEON_ENTRY_TYPE_TRIAL` entry: the weekly bosses.
    pub cooldown_tips_dungeon_id: Vec<DungeonId>,
    pub is_default_open: bool,
    pub is_daily_refresh: bool,
    /// Listed on the Adventurer's Handbook Domains tab, all in scene 3.
    pub is_show_in_adv_handbook: bool,
    pub cond_comb: LogicType,
    /// `[{}, {}]` padding on the default open rows.
    pub satisfied_cond: Vec<DungeonEntryCond>,
    /// Granted when the entrance's point unlocks. 0 on most rows.
    pub reward_data_id: RewardId,
    /// The adventure rank from which the locked entrance takes a Quick Challenge. 0: never.
    pub quick_open_level: u32,
}

impl DungeonEntryRow {
    pub const TRIAL: &str = "DUNGEON_ENTRY_TYPE_TRIAL";
}

/// One of an entry's explore conditions.
///
/// The padding reads as an empty type.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DungeonEntryCond {
    #[serde(rename = "type")]
    pub cond_type: String,
    pub param1: u32,
}

impl DungeonEntryCond {
    pub const LEVEL: &str = "DUNGEON_ENTRY_CONDITION_LEVEL";
    pub const QUEST: &str = "DUNGEON_ENTRY_CONDITION_QUEST";
}

impl Row for DungeonEntryRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

/// A boss dungeon series: its boss chest claims and their resin.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DungeonSerialRow {
    pub id: u32,
    pub max_take_num: u32,
    /// Original resin a boss chest claim costs. Absent on series that charge none.
    pub take_cost: u32,
}

impl Row for DungeonSerialRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

/// Weekly rotating dungeon pools.
///
/// `cycleType` is not read.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DungeonRosterRow {
    pub id: u32,
    /// Minutes.
    pub cycle_time: u32,
    #[serde(rename = "openTimeStr", deserialize_with = "local_time")]
    pub open_time: LocalTime,
    pub roster_pool: Vec<DungeonRosterPool>,
}

impl Row for DungeonRosterRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DungeonRosterPool {
    pub dungeon_list: Vec<DungeonId>,
}

/// An element trial dungeon.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DungeonElementChallengeRow {
    pub dungeon_id: DungeonId,
    /// The `TrialAvatarExcelConfigData` ids it lends as the team, the first on the field.
    pub trial_avatar_id: Vec<u32>,
}

impl Row for DungeonElementChallengeRow {
    type Key = DungeonId;
    fn key(&self) -> DungeonId {
        self.dungeon_id
    }
}

/// A daily domain's dungeons by weekday, keyed by the ids an entrance's `dungeonRandomList` names.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DailyDungeonRow {
    pub id: u32,
    pub monday: Vec<DungeonId>,
    pub tuesday: Vec<DungeonId>,
    pub wednesday: Vec<DungeonId>,
    pub thursday: Vec<DungeonId>,
    pub friday: Vec<DungeonId>,
    /// 7.2 keeps it as `CHGDPBMNDEF`, the one key equal to `wednesday` on every row.
    #[serde(alias = "CHGDPBMNDEF")]
    pub saturday: Vec<DungeonId>,
    pub sunday: Vec<DungeonId>,
}

impl DailyDungeonRow {
    /// Monday 1 to Sunday 7.
    ///
    /// Any other day lists nothing.
    pub fn on(&self, week_day: u32) -> &[DungeonId] {
        match week_day {
            1 => &self.monday,
            2 => &self.tuesday,
            3 => &self.wednesday,
            4 => &self.thursday,
            5 => &self.friday,
            6 => &self.saturday,
            7 => &self.sunday,
            _ => &[],
        }
    }
}

impl Row for DailyDungeonRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

/// `logicType` is absent (read as no logic) on all but a few 7.2 rows.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DungeonPassRow {
    pub id: u32,
    pub logic_type: String,
    /// Padded to four with rows carrying no `condType`.
    pub conds: Vec<DungeonPassCond>,
}

impl Row for DungeonPassRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DungeonPassCond {
    /// `DUNGEON_COND_KILL_MONSTER` and the other names. Empty on padding.
    pub cond_type: String,
    pub param: Vec<u32>,
}

/// 7.2 has no 3.4 settle or hide column.
///
/// The pack seeds the settle flag, the hide flag reads false.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DungeonChallengeRow {
    pub id: u32,
    /// `CHALLENGE_KILL_COUNT` and the other `ChallengeType` names. Empty on a few rows.
    pub challenge_type: String,
    /// `CHALLENGE_RECORD_TYPE_IN_TIME`, or empty for none.
    pub record_type: String,
    pub is_success_when_not_settled: bool,
    pub is_settle_when_all_related_player_exit_sight_as_child: bool,
    pub is_hide_unrelated_player_as_father: bool,
    /// `INTERRUPT_BUTTON_TYPE_HOST` or `_ALL`. Empty for none.
    pub interrupt_button_type: String,
    pub is_trans_back_when_interrupt: bool,
    pub team_ability_group_list: Vec<String>,
}

impl Row for DungeonChallengeRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

/// `DungeonLevelEntityConfigData`: one level entity config of a level config id.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DungeonLevelEntityRow {
    pub id: u32,
    /// A `BinOutput/LevelEntity` config name. Some 7.2 rows hide the key.
    #[serde(alias = "OGIFHDANOBP")]
    pub level_config_name: String,
}

impl Row for DungeonLevelEntityRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dungeon_with_the_reduced_difficulty_type_can_be_lowered() {
        let row = |json: &str| serde_json::from_str::<DungeonRow>(json).unwrap();

        let story = row(r#"{"FMKOFKLLKEI": "DUNGEON_DIFFICULTY_TYPE_REDUCE_1", "id": 2140}"#);
        let domain = row(r#"{"id": 5021}"#);

        assert_eq!(
            (story.can_be_lowered(), domain.can_be_lowered()),
            (true, false)
        );
    }

    #[test]
    fn an_element_trial_reads_its_lent_team_in_order() {
        let json =
            r#"{"dungeonId": 4028, "trialAvatarId": [5004, 5000, 5002], "tutorialId": 1006}"#;

        let row: DungeonElementChallengeRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.dungeon_id, DungeonId(4028));
        assert_eq!(row.trial_avatar_id, [5004, 5000, 5002]);
    }

    #[test]
    fn a_challenge_row_reads_its_type_and_record_type_names() {
        let rows: Vec<DungeonChallengeRow> = serde_json::from_str(
            r#"[{"challengeType": "CHALLENGE_KILL_COUNT_IN_TIME", "id": 2010014,
                "recordType": "CHALLENGE_RECORD_TYPE_IN_TIME", "isSuccessWhenNotSettled": true,
                "interruptButtonType": "INTERRUPT_BUTTON_TYPE_HOST",
                "isTransBackWhenInterrupt": true,
                "teamAbilityGroupList": ["ActivityAbility_ContinuousTrampoline"],
                "progressTextTemplateTextMapHash": 434127622}]"#,
        )
        .unwrap();
        let row = &rows[0];
        assert_eq!(row.key(), 2010014);
        assert_eq!(row.challenge_type, "CHALLENGE_KILL_COUNT_IN_TIME");
        assert_eq!(row.record_type, "CHALLENGE_RECORD_TYPE_IN_TIME");
        assert!(row.is_success_when_not_settled);
        assert!(!row.is_settle_when_all_related_player_exit_sight_as_child);
        assert_eq!(row.interrupt_button_type, "INTERRUPT_BUTTON_TYPE_HOST");
        assert!(row.is_trans_back_when_interrupt);
        assert_eq!(
            row.team_ability_group_list,
            ["ActivityAbility_ContinuousTrampoline"]
        );
    }

    #[test]
    fn a_challenge_row_reads_the_exit_sight_settle_flag_under_its_3_4_name() {
        let rows: Vec<DungeonChallengeRow> = serde_json::from_str(
            r#"[{"id": 235, "isSettleWhenAllRelatedPlayerExitSightAsChild": true}]"#,
        )
        .unwrap();

        assert!(rows[0].is_settle_when_all_related_player_exit_sight_as_child);
    }

    #[test]
    fn story_dungeons_are_the_plot_quest_and_mirror_types() {
        let row = |kind: &str| DungeonRow {
            dungeon_type: kind.to_owned(),
            ..DungeonRow::default()
        };

        let story = [
            "DUNGEON_PLOT",
            "DUNGEON_SORUSH_PLOT",
            "DUNGEON_PLOT_NEFER_CHESS",
            "DUNGEON_QUEST_BOMBER",
            "DUNGEON_VINE_MAN_RUN_QUEST",
            "DUNGEON_BIGWORLD_MIRROR",
        ];
        let open = [
            "DUNGEON_FIGHT",
            "DUNGEON_DAILY_FIGHT",
            "DUNGEON_BOSS",
            "DUNGEON_DREAMLAND",
        ];

        for kind in story {
            assert!(row(kind).is_story(), "{kind}");
        }

        for kind in open {
            assert!(!row(kind).is_story(), "{kind}");
        }
    }

    #[test]
    fn a_dungeon_row_reads_its_forbid_mp_type_from_the_scrambled_key() {
        let rows: Vec<DungeonRow> = serde_json::from_str(
            r#"[{"id": 149, "sceneId": 48001, "type": "DUNGEON_ROLE_COMBAT",
                "NLDNHHFINMF": "DUNGEON_FORBID_MP_ACTIVITY"}, {"id": 6}]"#,
        )
        .unwrap();

        assert_eq!(rows[0].forbid_mp_type, "DUNGEON_FORBID_MP_ACTIVITY");
        assert_eq!(rows[1].forbid_mp_type, "");
    }

    #[test]
    fn a_dungeon_row_reads_absent_fields_as_their_defaults() {
        let rows: Vec<DungeonRow> = serde_json::from_str(
            r#"[{"id": 6, "sceneId": 20007, "type": "DUNGEON_FIGHT", "passCond": 21,
                "involveType": "INVOLVE_ONLY_SINGLE", "reviveMaxCount": 5,
                "settleCountdownTime": 60, "statueCostID": 106, "statueDrop": 3001,
                "settleShows": ["SETTLE_SHOW_TIME_COST", "SETTLE_SHOW_NONE"]}]"#,
        )
        .unwrap();
        let row = &rows[0];
        assert_eq!(row.key(), DungeonId(6));
        assert_eq!(row.scene_id, SceneId(20007));
        assert_eq!(row.dungeon_type, "DUNGEON_FIGHT");
        assert_eq!(row.revive_max_count, 5);
        assert_eq!(row.fail_settle_countdown_time, 0);
        assert_eq!(row.statue_cost_id, ItemId(106));
        assert_eq!(row.statue_drop, DropId(3001));
        assert_eq!(row.pass_jump_dungeon, DungeonId(0));
        assert_eq!(row.prev_dungeon_id, DungeonId(0));
        assert!(!row.is_dynamic_level);
    }

    #[test]
    fn a_dungeon_row_reads_its_previous_dungeon() {
        let rows: Vec<DungeonRow> =
            serde_json::from_str(r#"[{"id": 5009, "prevDungeonId": 5008}]"#).unwrap();

        assert_eq!(rows[0].prev_dungeon_id, DungeonId(5008));
    }

    #[test]
    fn a_previous_dungeon_must_name_a_dungeon_row() {
        let rows = |json| serde_json::from_str::<Vec<DungeonRow>>(json).unwrap();
        let known = rows(r#"[{"id": 5009, "prevDungeonId": 5008}, {"id": 5008}]"#);
        let missing = rows(r#"[{"id": 5008}, {"id": 5009, "prevDungeonId": 404}]"#);

        let known = check_prev_dungeons("dungeons", known).unwrap();
        let missing = check_prev_dungeons("dungeons", missing).unwrap_err();

        assert_eq!(known.len(), 2);

        assert!(matches!(missing, PackError::Invalid { row: 1, .. }));
    }

    #[test]
    fn a_dungeon_row_reads_its_enter_and_first_pass_fields() {
        let rows: Vec<DungeonRow> = serde_json::from_str(
            r#"[{"id": 4044, "dayEnterCount": 1, "enterCostItems": [{}, {"id": 106, "count": 20}],
                "firstPassRewardPreviewID": 10311}, {"id": 5, "enterCostItems": [{}]}]"#,
        )
        .unwrap();
        let [first_pass, plain] = &rows[..] else {
            panic!("two rows");
        };

        assert_eq!(first_pass.day_enter_count, 1);

        let resin = ItemCount { item: ItemId(106), count: 20 };
        assert_eq!(first_pass.enter_cost_items, [resin]);
        assert_eq!(first_pass.first_pass_reward_preview_id, RewardId(10311));
        assert_eq!(plain.day_enter_count, 0);
        assert!(plain.enter_cost_items.is_empty());
        assert_eq!(plain.first_pass_reward_preview_id, RewardId(0));
    }

    #[test]
    fn the_server_first_pass_reward_wins_over_the_preview_and_the_preview_stands_in() {
        let rows: Vec<DungeonRow> = serde_json::from_str(
            r#"[{"id": 4011, "firstPassRewardId": 230002, "firstPassRewardPreviewID": 10102},
                {"id": 4061, "firstPassRewardPreviewID": 10317}, {"id": 1008,
                "firstPassRewardId": 230013}]"#,
        )
        .unwrap();

        let rewards: Vec<RewardId> = rows.iter().map(DungeonRow::first_pass_reward).collect();

        assert_eq!(
            rewards,
            [RewardId(230002), RewardId(10317), RewardId(230013)]
        );
    }

    #[test]
    fn an_entry_row_reads_its_point_type_and_weekly_boss_dungeons() {
        let rows: Vec<DungeonEntryRow> = serde_json::from_str(
            r#"[{"cooldownTipsDungeonId": [103, 104], "dungeonEntryId": 218, "id": 1016,
                "isDefaultOpen": true, "isShowInAdvHandbook": true, "sceneId": 3,
                "quickOpenLevel": 40,
                "type": "DUNGEON_ENTRY_TYPE_TRIAL", "satisfiedCond": [{}, {}],
                "HPPLFMIGPAN": 456002}]"#,
        )
        .unwrap();
        let row = &rows[0];
        assert_eq!(row.key(), 1016);
        assert_eq!(
            (row.scene_id, row.dungeon_entry_id),
            (SceneId(3), PointId(218))
        );
        assert_eq!(row.entry_type, DungeonEntryRow::TRIAL);
        assert_eq!(
            row.cooldown_tips_dungeon_id,
            [DungeonId(103), DungeonId(104)]
        );
        assert!(row.is_default_open);
        assert!(row.is_show_in_adv_handbook);
        assert_eq!(row.quick_open_level, 40);
        assert!(!row.is_daily_refresh);
        assert_eq!(row.cond_comb, LogicType::None);
        assert!(
            row.satisfied_cond
                .iter()
                .all(|cond| cond.cond_type.is_empty())
        );
    }

    #[test]
    fn an_entry_row_reads_its_explore_conditions_and_their_comb() {
        let rows: Vec<DungeonEntryRow> = serde_json::from_str(
            r#"[{"condComb": "LOGIC_OR", "dungeonEntryId": 50, "id": 2,
                "satisfiedCond": [{"param1": 10, "type": "DUNGEON_ENTRY_CONDITION_LEVEL"},
                    {"param1": 35802, "type": "DUNGEON_ENTRY_CONDITION_QUEST"}]}]"#,
        )
        .unwrap();
        let row = &rows[0];

        assert_eq!(row.cond_comb, LogicType::Or);

        let conds: Vec<(&str, u32)> = row
            .satisfied_cond
            .iter()
            .map(|cond| (cond.cond_type.as_str(), cond.param1))
            .collect();
        assert_eq!(
            conds,
            [
                (DungeonEntryCond::LEVEL, 10),
                (DungeonEntryCond::QUEST, 35802)
            ]
        );
    }

    #[test]
    fn a_boss_row_reads_its_serial_and_a_serial_row_its_claims_and_cost() {
        let dungeons: Vec<DungeonRow> = serde_json::from_str(
            r#"[{"id": 103, "type": "DUNGEON_BOSS", "serialId": 1003}, {"id": 5}]"#,
        )
        .unwrap();
        let serials: Vec<DungeonSerialRow> = serde_json::from_str(
            r#"[{"id": 1003, "maxTakeNum": 1, "takeCost": 60}, {"id": 1002, "maxTakeNum": 5}]"#,
        )
        .unwrap();

        assert_eq!(dungeons[0].dungeon_type, DungeonRow::BOSS);
        assert_eq!((dungeons[0].serial_id, dungeons[1].serial_id), (1003, 0));
        assert_eq!(serials[0].key(), 1003);
        assert_eq!((serials[0].max_take_num, serials[0].take_cost), (1, 60));
        assert_eq!((serials[1].max_take_num, serials[1].take_cost), (5, 0));
    }

    #[test]
    fn a_7_2_roster_row_reads_its_open_time_cycle_and_pools() {
        let rows: Vec<DungeonRosterRow> = serde_json::from_str(
            r#"[{"cycleTime": 10080, "cycleType": "DUNGEON_ROSTER_CYCLE_TYPE_BY_ORDER", "id": 1,
                "openTimeStr": "2021-02-22 04:00:00",
                "rosterPool": [{"dungeonList": [110, 111]}, {"dungeonList": []}]}]"#,
        )
        .unwrap();
        let row = &rows[0];

        assert_eq!(row.key(), 1);
        assert_eq!(row.cycle_time, 10080);
        assert_eq!(
            row.open_time,
            LocalTime::parse("2021-02-22 04:00:00").unwrap()
        );
        assert_eq!(row.roster_pool.len(), 2);
        assert_eq!(
            row.roster_pool[0].dungeon_list,
            [DungeonId(110), DungeonId(111)]
        );
        assert!(row.roster_pool[1].dungeon_list.is_empty());
    }

    #[test]
    fn a_7_2_daily_dungeon_row_reads_saturday_from_its_obfuscated_key() {
        let rows: Vec<DailyDungeonRow> = serde_json::from_str(
            r#"[{"BKPGBKOFMOJ": [5254, 5255, 5256, 5257], "BMAGHBNPNNM": [5254, 5255, 5256, 5257],
                "CHGDPBMNDEF": [5262], "JAENLHGBHJO": [5254, 5255, 5256, 5257], "friday": [5258],
                "id": 17, "monday": [5254], "sunday": [5254, 5255, 5256, 5257],
                "thursday": [5254], "tuesday": [5258], "wednesday": [5262]}]"#,
        )
        .unwrap();
        let row = &rows[0];

        assert_eq!(row.key(), 17);
        assert_eq!(row.saturday, [DungeonId(5262)]);
        assert_eq!(row.sunday.len(), 4);
    }

    #[test]
    fn each_week_day_lists_its_own_dungeons_and_no_other_day_lists_any() {
        let day = |id| vec![DungeonId(id)];
        let row = DailyDungeonRow {
            id: 17,
            monday: day(1),
            tuesday: day(2),
            wednesday: day(3),
            thursday: day(4),
            friday: day(5),
            saturday: day(6),
            sunday: day(7),
        };

        for week_day in 1..=7 {
            assert_eq!(row.on(week_day), [DungeonId(week_day)]);
        }

        assert!(row.on(0).is_empty());
        assert!(row.on(8).is_empty());
    }

    #[test]
    fn a_pass_row_keeps_its_padding_conds_without_a_type() {
        let rows: Vec<DungeonPassRow> = serde_json::from_str(
            r#"[{"conds": [{"condType": "DUNGEON_COND_KILL_TYPE_MONSTER", "param": [2, 2, 0]},
                {"param": [0, 0, 0]}], "id": 4, "logicType": "LOGIC_OR"}]"#,
        )
        .unwrap();
        let row = &rows[0];
        assert_eq!(row.key(), 4);
        assert_eq!(row.logic_type, "LOGIC_OR");
        assert_eq!(row.conds[0].cond_type, "DUNGEON_COND_KILL_TYPE_MONSTER");
        assert_eq!(row.conds[0].param, [2, 2, 0]);
        assert!(row.conds[1].cond_type.is_empty());
    }

    #[test]
    fn a_dungeon_row_reads_its_level_config_weights() {
        let rows: Vec<DungeonRow> = serde_json::from_str(
            r#"[{"id": 2, "levelConfigMap": {"1000": 100, "1001": 100, "1002": 50}}]"#,
        )
        .unwrap();

        let weights: Vec<(u32, u32)> = rows[0].level_config_map.clone().into_iter().collect();
        assert_eq!(weights, [(1000, 100), (1001, 100), (1002, 50)]);
    }

    #[test]
    fn a_level_entity_row_reads_its_name_under_either_7_2_key() {
        let rows: Vec<DungeonLevelEntityRow> = serde_json::from_str(
            r#"[{"clientId": 10000, "id": 1, "levelConfigName": "Level_Avatar_DefenseDown",
                "show": true},
                {"OGIFHDANOBP": "LevelBuff_TowerBuff_TestFor53_3", "id": 2036}]"#,
        )
        .unwrap();

        assert_eq!(rows[0].key(), 1);
        assert_eq!(rows[0].level_config_name, "Level_Avatar_DefenseDown");
        assert_eq!(rows[1].level_config_name, "LevelBuff_TowerBuff_TestFor53_3");
    }
}
