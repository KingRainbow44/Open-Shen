use open_shen_types::{AvatarId, ConfigId, DropId, GroupId, ItemId, SceneId, Vec3};
use serde::{Deserialize, Deserializer};

use crate::excel::watcher::TriggerConfig;
use crate::table::Row;

/// `MatchExcelConfigData`: a general match team's player counts and confirm time.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MatchRow {
    pub id: u32,
    #[serde(alias = "KPJOLGGKMLH")]
    pub min_player_num: u32,
    /// By value, never below the other 7.2 count; AstaPS-Resource names the two the other way.
    #[serde(alias = "JNFFFEJOJCH")]
    pub max_player_num: u32,
    #[serde(rename = "confirmTime")]
    pub confirm_secs: u32,
    /// `MATCH_SUB_TYPE_HIDE` and the other activity names; empty or `_NONE` for none.
    pub match_sub_type: String,
}

/// `MpPlayMatchExcelConfigData`: the mp play's player range, every 7.2 row a past activity.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MpPlayMatchRow {
    pub id: u32,
    pub min_players: u32,
    pub max_players: u32,
    /// Scrambled in 7.2; `NOEINEGEMMC` is set on row 1 alone, as 3.4's flag (unconfirmed).
    #[serde(alias = "NOEINEGEMMC")]
    pub is_match_necessary: bool,
    #[serde(deserialize_with = "mp_play_type")]
    pub play_type: u32,
}

/// `MpPlayGroupExcelConfigData`: a scene play entry's groups, points, area and rewards.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MpPlayGroupRow {
    pub entry_id: u32,
    pub play_id: u32,
    /// The groups' suite revision, as official `loadDynamicGroups` takes it.
    pub revise_id: u32,
    /// Loaded once the play activates; 7.2 scrambles the name, 3.4's column order places it.
    #[serde(alias = "OJHAKMMPOBJ")]
    pub activate_group_list: Vec<GroupId>,
    /// Loaded once the play opens.
    pub group_list: Vec<GroupId>,
    #[serde(alias = "OANMPKICPEL")]
    pub born_group_id: GroupId,
    pub born_config_id: ConfigId,
    #[serde(alias = "CMCEJEONCPF")]
    pub reborn_group_id: GroupId,
    #[serde(alias = "ECOOOMODBFF")]
    pub reborn_config_id: ConfigId,
    #[serde(alias = "AKBCFFPMEOB")]
    pub safe_group_id: GroupId,
    #[serde(alias = "NBKOICAGJNA")]
    pub safe_config_id: ConfigId,
    #[serde(alias = "GGEPGNLMHAO")]
    pub reward_group_id: GroupId,
    #[serde(alias = "LOPLABBJIOO")]
    pub reward_config_id: ConfigId,
    pub general_reward_config_id: ConfigId,
    #[serde(rename = "prepareTime")]
    pub prepare_secs: u32,
    #[serde(rename = "singlePrepareTime")]
    pub single_prepare_secs: u32,
    pub center_pos_list: Vec<f32>,
    pub center_radius: u32,
    /// Where the Crucible activity's page points the player.
    pub target_pos_list: Vec<f32>,
    pub resin_cost: u32,
    pub material_cost_id: ItemId,
    #[serde(alias = "DFDEBDPPKOL")]
    pub material_cost_num: u32,
    pub is_direct_to_bag: bool,
    pub is_disabled: bool,
    /// One per world level from 0, as 3.4's nine numbered reward columns.
    pub reward_vec: Vec<MpPlayReward>,
    /// `MpPlayAbilityGroupExcelConfigData` indices the play's joiners take.
    pub ability_group_list: Vec<u32>,
    /// The groups a battle not cleared runs its `CurScenePlay` ability calls in.
    pub server_lua_call_group_list: Vec<GroupId>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MpPlayReward {
    #[serde(rename = "dropID")]
    pub drop_id: DropId,
    pub reward_preview: u32,
}

impl MpPlayGroupRow {
    pub fn center(&self) -> Option<Vec3> {
        match *self.center_pos_list.as_slice() {
            [x, y, z] => Some(Vec3::new(x, y, z)),
            _ => None,
        }
    }

    pub fn target(&self) -> Option<Vec3> {
        match *self.target_pos_list.as_slice() {
            [x, y, z] => Some(Vec3::new(x, y, z)),
            _ => None,
        }
    }

    /// Official `mp_play_group_map`: the activate and open groups name the play.
    pub fn holds_group(&self, group: GroupId) -> bool {
        self.activate_group_list.contains(&group) || self.group_list.contains(&group)
    }

    /// Official `notify_group_vec`: activate, open, born, reborn and reward groups, deduped.
    pub fn notify_groups(&self) -> Vec<GroupId> {
        let points = [
            self.born_group_id,
            self.reborn_group_id,
            self.reward_group_id,
        ];
        let mut groups: Vec<GroupId> = self
            .activate_group_list
            .iter()
            .chain(&self.group_list)
            .chain(&points)
            .copied()
            .filter(|group| group.0 != 0)
            .collect();
        groups.sort_unstable();
        groups.dedup();
        groups
    }

    /// Official `findMpPlayRewardConfig`: the column of the player's world level.
    pub fn reward_for(&self, world_level: u32) -> Option<MpPlayReward> {
        let index = usize::try_from(world_level).ok()?;
        self.reward_vec.get(index).copied()
    }
}

/// `MpPlayAbilityGroupExcelConfigData`: a group a battle's joiner holds until it leaves.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MpPlayAbilityGroupRow {
    pub index: u32,
    /// Server-only, so empty until the pack seeds 3.4's; an empty name grants nothing.
    pub ability_group_name: String,
    /// 0 for every avatar of the player.
    pub avatar_id: AvatarId,
}

/// `MpPlayWatcherConfigData`: a watcher a battle's joiner holds until it leaves.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MpPlayWatcherRow {
    pub id: u32,
    pub mp_play_id: u32,
    pub trigger_config: TriggerConfig,
    pub progress: u32,
    pub priority: u32,
    pub is_disuse: bool,
}

/// `MpPlayScoreExcelConfigData`: whether a play type scores its wins, `param[0]` the time budget.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MpPlayScoreRow {
    #[serde(deserialize_with = "mp_play_type")]
    pub play_type: u32,
    pub is_calc_score: bool,
    pub param: Vec<u32>,
}

impl MpPlayScoreRow {
    /// False for a name official `MpPlayType` lacks, which would take `MP_PLAY_NONE`'s key 0.
    pub(crate) fn has_known_type(&self) -> bool {
        self.play_type != 0
    }
}

/// Official `data::MpPlayType`, in the order of its name map.
const MP_PLAY_TYPES: [&str; 6] = [
    "MP_PLAY_NONE",
    "MP_PLAY_CRUCIBLE",
    "MP_PLAY_ASTER",
    "MP_PLAY_DRAGON_SPINE",
    "MP_PLAY_WATER_SPRITE",
    "MP_PLAY_WINTER_CAMP",
];

/// An unknown name reads as `MP_PLAY_NONE`, which no watcher or script compares against.
fn mp_play_type<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u32, D::Error> {
    let name = String::deserialize(deserializer)?;
    let code = MP_PLAY_TYPES.iter().position(|known| *known == name);
    Ok(code.map_or(0, |code| code as u32))
}

/// `MatchPunishExcelConfigData`: the ban for a player's `times`-th force quit of a match play.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MatchPunishRow {
    pub times: u32,
    #[serde(rename = "punishTime")]
    pub punish_secs: u32,
}

/// `MatchNewRuleExcelConfigData`: a dungeon sub type's rule for placing newer players.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MatchNewRuleRow {
    /// `DUNGEON_SUB_BOSS` and the other `DungeonRow::sub_type` names.
    #[serde(alias = "BCMOHBGGMOD")]
    pub dungeon_sub_type: String,
    #[serde(alias = "IOIILDAEIBE")]
    pub is_enable: bool,
    pub min_level: u32,
    /// Adventure rank; 55 and 50 in 7.2, above `minLevel`, so a boundary of 5 would split nobody.
    #[serde(alias = "AGHPDAGFGBD")]
    pub player_level_boundary: u32,
    #[serde(rename = "timeBoundary", alias = "LLMLEMBBHAE")]
    pub time_boundary_secs: u32,
}

/// `DraftExcelConfigData`: a draft's invite rounds, its `exec` and the players' positions.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DraftRow {
    pub id: u32,
    /// `DRAFT_EXEC_GALLERY` and the other official names; 34 in 7.2.
    pub exec: String,
    /// `DRAFT_EXEC_SUB_ISLAND_PARTY` on the autostart galleries, empty elsewhere.
    pub exec_sub_type: String,
    /// Scrambled in 7.2; read from `MMAEHAEJPDE`, set on eight 1001-2004 galleries (unconfirmed).
    #[serde(rename = "isNeedTwiceConfirm", alias = "MMAEHAEJPDE")]
    pub need_twice_confirm: bool,
    pub param: u32,
    pub scene_id: SceneId,
    pub min_player_count: u32,
    #[serde(rename = "confirmCountDown")]
    pub confirm_secs: u32,
    #[serde(rename = "twiceConfirmCountDown")]
    pub twice_confirm_secs: u32,
    #[serde(deserialize_with = "draft_positions")]
    pub transfer_config: Vec<DraftPosition>,
}

/// A group member the draft moves one player to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DraftPosition {
    pub group_id: GroupId,
    pub config_id: u32,
}

/// `transferConfig`, with the `{}` padding most 7.2 rows carry dropped.
fn draft_positions<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<DraftPosition>, D::Error> {
    let positions = Vec::<DraftPosition>::deserialize(deserializer)?;
    Ok(positions
        .into_iter()
        .filter(|position| position.group_id.0 != 0)
        .collect())
}

impl Row for MatchRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

impl Row for MpPlayMatchRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

impl Row for MpPlayGroupRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.entry_id
    }
}

impl Row for MpPlayAbilityGroupRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.index
    }
}

impl Row for MpPlayWatcherRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

impl Row for MpPlayScoreRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.play_type
    }
}

impl Row for MatchPunishRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.times
    }
}

impl Row for DraftRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_general_match_row_reads_its_scrambled_player_counts() {
        let json = r#"{"JNFFFEJOJCH": 4, "KPJOLGGKMLH": 2, "confirmTime": 10, "id": 103801,
            "matchSubType": "MATCH_SUB_TYPE_FOO"}"#;

        let row: MatchRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.id, 103801);
        assert_eq!((row.min_player_num, row.max_player_num), (2, 4));
        assert_eq!(row.confirm_secs, 10);
        assert_eq!(row.match_sub_type, "MATCH_SUB_TYPE_FOO");
    }

    #[test]
    fn a_general_match_row_reads_the_3_4_names_once_the_name_map_renames_them() {
        let json = r#"{"id": 7, "maxPlayerNum": 4, "minPlayerNum": 2}"#;

        let row: MatchRow = serde_json::from_str(json).unwrap();

        assert_eq!((row.min_player_num, row.max_player_num), (2, 4));
    }

    #[test]
    fn a_new_rule_row_reads_its_scrambled_columns_in_the_3_4_order() {
        let json = r#"{"AGHPDAGFGBD": 55, "BCMOHBGGMOD": "DUNGEON_SUB_BOSS",
            "IOIILDAEIBE": true, "LLMLEMBBHAE": 5, "minLevel": 50}"#;

        let row: MatchNewRuleRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.dungeon_sub_type, "DUNGEON_SUB_BOSS");
        assert!(row.is_enable);
        assert_eq!(row.min_level, 50);
        assert_eq!((row.player_level_boundary, row.time_boundary_secs), (55, 5));
    }

    #[test]
    fn an_mp_play_match_row_reads_its_player_range() {
        let json = r#"{"id": 1, "maxPlayers": 4, "minPlayers": 2, "playType": "MP_PLAY_FOO"}"#;

        let row: MpPlayMatchRow = serde_json::from_str(json).unwrap();

        assert_eq!((row.id, row.min_players, row.max_players), (1, 2, 4));
    }

    #[test]
    fn an_mp_play_match_row_reads_its_scrambled_match_necessary_flag() {
        let necessary = r#"{"LFECPMGMAPB": true, "MPLIFGMLEPE": true, "NOEINEGEMMC": true}"#;
        let optional = r#"{"FEKCEAFLNLG": true, "LFECPMGMAPB": true, "MPLIFGMLEPE": true}"#;

        let necessary: MpPlayMatchRow = serde_json::from_str(necessary).unwrap();
        let optional: MpPlayMatchRow = serde_json::from_str(optional).unwrap();

        assert!(necessary.is_match_necessary);
        assert!(!optional.is_match_necessary);
    }

    #[test]
    fn an_mp_play_match_row_reads_its_play_type_as_the_official_code() {
        let aster = r#"{"id": 2, "playType": "MP_PLAY_ASTER"}"#;
        let unknown = r#"{"id": 9, "playType": "MP_PLAY_FOO"}"#;

        let aster: MpPlayMatchRow = serde_json::from_str(aster).unwrap();
        let unknown: MpPlayMatchRow = serde_json::from_str(unknown).unwrap();

        assert_eq!((aster.play_type, unknown.play_type), (2, 0));
    }

    /// The 7.2 Aster row, trimmed to three rewards.
    const ASTER_GROUP: &str = r#"{"AKBCFFPMEOB": 133001413, "CMCEJEONCPF": 133001413,
        "ECOOOMODBFF": 413074, "GGEPGNLMHAO": 133001413, "NBKOICAGJNA": 413074,
        "OANMPKICPEL": 133001413, "OJHAKMMPOBJ": [133001413], "bornConfigId": 413073,
        "centerPosList": [1883.0, 196.0113, -1553.0], "centerRadius": 250, "entryId": 2,
        "generalRewardConfigId": 413124, "groupList": [133001426, 133001427, 133001498],
        "playId": 2, "prepareTime": 20, "resinCost": 40, "reviseId": 2,
        "rewardVec": [{"dropID": 210020000, "rewardPreview": 9110},
            {"dropID": 210020010, "rewardPreview": 9111},
            {"dropID": 210020020, "rewardPreview": 9112}],
        "serverLuaCallGroupList": [133001413]}"#;

    #[test]
    fn an_mp_play_group_row_reads_its_scrambled_groups_and_points_in_the_3_4_order() {
        let row: MpPlayGroupRow = serde_json::from_str(ASTER_GROUP).unwrap();

        assert_eq!((row.entry_id, row.play_id, row.revise_id), (2, 2, 2));
        assert_eq!(row.activate_group_list, [GroupId(133_001_413)]);
        assert_eq!(row.group_list.len(), 3);
        assert_eq!(
            (row.born_group_id, row.born_config_id),
            (GroupId(133_001_413), ConfigId(413_073))
        );
        assert_eq!(row.reborn_config_id, ConfigId(413_074));
        assert_eq!(
            (row.safe_group_id, row.safe_config_id),
            (GroupId(133_001_413), ConfigId(413_074))
        );
        assert_eq!(
            (row.reward_group_id, row.reward_config_id),
            (GroupId(133_001_413), ConfigId(0))
        );
        assert_eq!(row.general_reward_config_id, ConfigId(413_124));
        assert_eq!((row.prepare_secs, row.single_prepare_secs), (20, 0));
        assert_eq!((row.center_radius, row.resin_cost), (250, 40));
        assert_eq!(row.center(), Some(Vec3::new(1883.0, 196.0113, -1553.0)));
        assert_eq!(row.server_lua_call_group_list, [GroupId(133_001_413)]);
    }

    #[test]
    fn an_mp_play_group_row_reads_its_target_pos_if_it_has_one() {
        let crucible = r#"{"entryId": 1, "targetPosList": [2346.308, 238.784, -1735.868]}"#;

        let crucible: MpPlayGroupRow = serde_json::from_str(crucible).unwrap();
        let aster: MpPlayGroupRow = serde_json::from_str(ASTER_GROUP).unwrap();

        assert_eq!(
            crucible.target(),
            Some(Vec3::new(2346.308, 238.784, -1735.868))
        );
        assert_eq!(aster.target(), None);
    }

    #[test]
    fn an_mp_play_group_row_names_its_play_by_its_activate_and_open_groups_only() {
        let row: MpPlayGroupRow = serde_json::from_str(ASTER_GROUP).unwrap();

        assert!(row.holds_group(GroupId(133_001_413)));
        assert!(row.holds_group(GroupId(133_001_498)));
        assert!(!row.holds_group(GroupId(133_001_414)));
        assert_eq!(
            row.notify_groups(),
            [
                GroupId(133_001_413),
                GroupId(133_001_426),
                GroupId(133_001_427),
                GroupId(133_001_498)
            ]
        );
    }

    #[test]
    fn an_mp_play_group_row_pays_the_reward_column_of_the_world_level() {
        let row: MpPlayGroupRow = serde_json::from_str(ASTER_GROUP).unwrap();

        assert_eq!(
            row.reward_for(0).map(|reward| reward.drop_id),
            Some(DropId(210_020_000))
        );
        assert_eq!(
            row.reward_for(2).map(|reward| reward.reward_preview),
            Some(9112)
        );
        assert_eq!(row.reward_for(3), None);
    }

    #[test]
    fn an_mp_play_group_row_reads_its_ability_group_indices() {
        let json = r#"{"abilityGroupList": [1, 2, 9], "entryId": 4, "playId": 4}"#;

        let row: MpPlayGroupRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.ability_group_list, [1, 2, 9]);
    }

    #[test]
    fn an_mp_play_ability_group_row_reads_its_name_and_any_avatar_as_zero() {
        let one = r#"{"abilityGroupName": "AbilityGroup_Activity_Endora_AvatarUpBuff",
            "avatarId": 10000037, "index": 1}"#;
        let every = r#"{"abilityGroupName": "AbilityGroup_Activity_WinterCampMimik", "index": 10}"#;

        let one: MpPlayAbilityGroupRow = serde_json::from_str(one).unwrap();
        let every: MpPlayAbilityGroupRow = serde_json::from_str(every).unwrap();

        assert_eq!(one.index, 1);
        assert_eq!(
            one.ability_group_name,
            "AbilityGroup_Activity_Endora_AvatarUpBuff"
        );
        assert_eq!(one.avatar_id, AvatarId(10_000_037));
        assert_eq!(every.avatar_id, AvatarId(0));
    }

    #[test]
    fn an_mp_play_watcher_row_reads_its_play_trigger_and_priority() {
        let json = r#"{"challengeDescTextMapHash": 1, "id": 2010104, "isDisuse": true,
            "mpPlayId": 1, "priority": 9, "progress": 5, "triggerConfig": {"paramList":
            ["305001001,133003549", "", ""], "triggerType": "TRIGGER_KILL_GROUP_MONSTER"}}"#;

        let row: MpPlayWatcherRow = serde_json::from_str(json).unwrap();

        assert_eq!((row.id, row.mp_play_id), (2_010_104, 1));
        assert_eq!((row.progress, row.priority), (5, 9));
        assert!(row.is_disuse);
        assert_eq!(&*row.trigger_config.params[0], "305001001,133003549");
    }

    #[test]
    fn an_mp_play_score_row_reads_its_time_budget() {
        let json =
            r#"{"isCalcScore": true, "param": [600, 0, 0], "playType": "MP_PLAY_DRAGON_SPINE"}"#;

        let row: MpPlayScoreRow = serde_json::from_str(json).unwrap();

        assert_eq!((row.play_type, row.is_calc_score), (3, true));
        assert_eq!(row.param, [600, 0, 0]);
    }

    #[test]
    fn a_match_punish_row_reads_its_times_and_seconds() {
        let json = r#"{"punishTime": 180, "times": 2}"#;

        let row: MatchPunishRow = serde_json::from_str(json).unwrap();

        assert_eq!((row.times, row.punish_secs), (2, 180));
    }

    #[test]
    fn a_draft_row_drops_its_padded_positions() {
        let json = r#"{"KBNJFDEMDAD": true, "MMAEHAEJPDE": true, "confirmCountDown": 20,
            "exec": "DRAFT_EXEC_GALLERY", "id": 1001, "minPlayerCount": 2, "param": 1001,
            "sceneId": 3,
            "transferConfig": [{"configId": 788171, "groupId": 133003788}, {}],
            "twiceConfirmCountDown": 15}"#;

        let row: DraftRow = serde_json::from_str(json).unwrap();

        assert_eq!(
            (row.id, row.exec.as_str(), row.param),
            (1001, "DRAFT_EXEC_GALLERY", 1001)
        );
        assert_eq!((row.min_player_count, row.scene_id), (2, SceneId(3)));
        assert_eq!((row.confirm_secs, row.twice_confirm_secs), (20, 15));
        let position = DraftPosition {
            group_id: GroupId(133003788),
            config_id: 788171,
        };
        assert_eq!(row.transfer_config, [position]);
        assert!(row.need_twice_confirm);
    }

    #[test]
    fn a_draft_row_reads_its_exec_sub_type_and_no_second_round_by_default() {
        let json = r#"{"exec": "DRAFT_EXEC_AUTOSTART_GALLERY", "id": 5001,
            "execSubType": "DRAFT_EXEC_SUB_ISLAND_PARTY"}"#;

        let row: DraftRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.exec_sub_type, "DRAFT_EXEC_SUB_ISLAND_PARTY");
        assert!(!row.need_twice_confirm);
    }
}
