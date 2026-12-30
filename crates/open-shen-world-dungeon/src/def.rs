//! A dungeon's excel row joined with its pass row, read when an instance is created.

use std::time::Duration;

use open_shen_ecs::prelude::GameData;
use open_shen_resources::DungeonRow;
use open_shen_types::{DropId, DungeonId, ItemId, SceneId};
use tracing::warn;

use crate::error::DungeonError;
use crate::instance::pass::{PassCond, PassRule};

#[derive(Clone, Debug, PartialEq)]
pub struct DungeonDef {
    pub id: DungeonId,
    pub scene_id: SceneId,
    pub kind: DungeonKind,
    pub sub_kind: SubKind,
    pub play: PlayType,
    pub involve: Involve,
    pub forbid_mp: ForbidMp,
    pub pass: PassRule,
    pub revive: ReviveRule,
    pub countdowns: SettleCountdowns,
    pub statue: Option<StatueDef>,
    pub level_revise: u32,
    pub show_level: u32,
    pub limit_level: u32,
    pub forbid_restart: bool,
    pub pass_jump: Option<DungeonId>,
    pub settle_shows: Vec<SettleShow>,
    /// Groups spawn at the world level the instance was created at.
    pub dynamic_level: bool,
    /// `levelConfigMap`: level config ids by weight, in id order.
    pub level_configs: Vec<(u32, u32)>,
}

/// The special replay types `DungeonKind` keeps as `Other`.
const SPECIAL_REPLAY: [&str; 10] = [
    "DUNGEON_POTION",
    "DUNGEON_CRYSTAL_LINK",
    "DUNGEON_MUQADAS_POTION",
    "DUNGEON_FUNGUS_FIGHTER_TRAINING",
    "DUNGEON_FUNGUS_FIGHTER_PLOT",
    "DUNGEON_EFFIGY_CHALLENGE_V2",
    "DUNGEON_MIST_TRIAL",
    "DUNGEON_TEAM_CHAIN",
    "DUNGEON_BRICK_BREAKER",
    "DUNGEON_DUEL_HEART",
];

/// The `Other` kinds whose candidate team runs the activity check.
const CANDIDATE_ACTIVITY: [&str; 4] = [
    "DUNGEON_FLEUR_FAIR",
    "DUNGEON_CHANNELLER_SLAB_LOOP",
    HACHI,
    "DUNGEON_EFFIGY_CHALLENGE_V2",
];

pub(crate) const HACHI: &str = "DUNGEON_HACHI";

/// The row's `type`.
///
/// The names this crate reads by name, the other 7.2 values as `Other`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DungeonKind {
    Fight,
    DailyFight,
    Plot,
    Boss,
    Tower,
    Activity,
    BlitzRush,
    MiniEldritch,
    SummerV2,
    WindField,
    Chess,
    Dreamland,
    Other(String),
}

impl DungeonKind {
    pub fn from_name(name: &str) -> Self {
        match name {
            "DUNGEON_FIGHT" => Self::Fight,
            "DUNGEON_DAILY_FIGHT" => Self::DailyFight,
            "DUNGEON_PLOT" => Self::Plot,
            "DUNGEON_BOSS" => Self::Boss,
            "DUNGEON_TOWER" => Self::Tower,
            "DUNGEON_ACTIVITY" => Self::Activity,
            "DUNGEON_BLITZ_RUSH" => Self::BlitzRush,
            "DUNGEON_MINI_ELDRITCH" => Self::MiniEldritch,
            "DUNGEON_SUMMER_V2" => Self::SummerV2,
            "DUNGEON_WIND_FIELD" => Self::WindField,
            "DUNGEON_CHESS" => Self::Chess,
            "DUNGEON_DREAMLAND" => Self::Dreamland,
            other => Self::Other(other.to_owned()),
        }
    }

    /// The all-dead prompt's replay is refused.
    pub fn is_special_replay(&self) -> bool {
        match self {
            Self::Tower | Self::SummerV2 | Self::WindField => true,
            Self::Other(name) => SPECIAL_REPLAY.contains(&name.as_str()),
            _ => false,
        }
    }

    /// The quest and Dreamland dungeons, whose checkpoints offer to change the team.
    pub fn has_team_checkpoints(&self) -> bool {
        match self {
            Self::Plot | Self::Dreamland => true,
            Self::Other(name) => name == "DUNGEON_BIGWORLD_MIRROR",
            _ => false,
        }
    }

    /// Should a retry load the dungeon again, as an entry from outside does?
    ///
    /// The other kinds may hold an activity's run, which ends as its player leaves.
    pub fn retries_anew(&self) -> bool {
        matches!(self, Self::Fight | Self::DailyFight | Self::Boss) || self.has_team_checkpoints()
    }

    /// `DUNGEON_GCG`, the duel table each player is seated in.
    pub fn is_card_game(&self) -> bool {
        matches!(self, Self::Other(name) if name == "DUNGEON_GCG")
    }

    /// Candidate create and invite run the activity check only for these kinds.
    pub fn runs_candidate_activity_check(&self) -> bool {
        match self {
            Self::BlitzRush | Self::Chess | Self::SummerV2 | Self::WindField => true,
            Self::Other(name) => CANDIDATE_ACTIVITY.contains(&name.as_str()),
            _ => false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubKind {
    None,
    Talent,
    Weapon,
    Reliquary,
    Boss,
    LeyLineChallenge,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayType {
    None,
    TrialAvatar,
    MistTrial,
    FoggyMaze,
}

impl PlayType {
    /// Which an `ITEM_USE_ADD_DUNGEON_COND_TIME` item names.
    pub const fn code(self) -> u32 {
        match self {
            Self::None => 0,
            Self::FoggyMaze => 1,
            Self::TrialAvatar => 2,
            Self::MistTrial => 3,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Involve {
    OnlySingle,
    SingleMultiple,
}

/// 7.2's `forbidMpType`.
///
/// 3.4 had none and refused plot types by name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ForbidMp {
    None,
    Plot,
    Activity,
}

/// What the scene waits after settling before it quits everyone, by result.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SettleCountdowns {
    pub success: Duration,
    pub fail: Duration,
    pub quit: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReviveRule {
    /// Shared by every player of the instance, 0 when the row has none.
    pub max: u32,
    pub interval: Duration,
    pub ban_after_settle: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StatueDef {
    pub cost_item: ItemId,
    pub cost_count: u32,
    pub drop: DropId,
}

/// The settle screen's extra lines.
///
/// `SETTLE_SHOW_NONE` padding is dropped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettleShow {
    TimeCost,
    OpenChestCount,
    KillMonsterCount,
    Blackscreen,
}

impl SettleShow {
    /// The key of `DungeonSettleNotify.settle_show`.
    pub const fn code(self) -> u32 {
        match self {
            Self::TimeCost => 1,
            Self::OpenChestCount => 2,
            Self::KillMonsterCount => 3,
            Self::Blackscreen => 4,
        }
    }
}

impl DungeonDef {
    /// A dungeon without a pass row (`passCond` 0 or missing) ends only by script.
    pub fn resolve(data: &GameData, id: DungeonId) -> Result<Self, DungeonError> {
        let tables = data.0.dungeon();
        let row = tables
            .dungeons
            .get(id)
            .ok_or(DungeonError::UnknownDungeon(id))?;
        let pass = tables
            .passes
            .get(row.pass_cond)
            .map(PassRule::from_row)
            .unwrap_or_default();
        for cond in &pass.conds {
            if let PassCond::Unknown(name) = cond {
                warn!("dungeon {id}: pass condition {name} is unknown and never met");
            }
        }

        Ok(Self {
            id,
            scene_id: row.scene_id,
            kind: DungeonKind::from_name(&row.dungeon_type),
            sub_kind: sub_kind(&row.sub_type),
            play: play_type(&row.play_type),
            involve: involve(&row.involve_type),
            forbid_mp: forbid_mp(&row.forbid_mp_type),
            pass,
            revive: ReviveRule {
                max: row.revive_max_count,
                interval: secs(row.revive_interval_time),
                ban_after_settle: row.is_ban_die_option_revive_after_settle,
            },
            countdowns: SettleCountdowns {
                success: secs(row.settle_countdown_time),
                fail: secs(row.fail_settle_countdown_time),
                quit: secs(row.quit_settle_countdown_time),
            },
            statue: statue(row),
            level_revise: row.level_revise,
            show_level: row.show_level,
            limit_level: row.limit_level,
            forbid_restart: row.forbidden_restart,
            pass_jump: (row.pass_jump_dungeon != DungeonId(0)).then_some(row.pass_jump_dungeon),
            settle_shows: row
                .settle_shows
                .iter()
                .filter_map(|name| settle_show(id, name))
                .collect(),
            dynamic_level: row.is_dynamic_level,
            level_configs: row.level_config_map.clone().into_iter().collect(),
        })
    }
}

fn secs(seconds: u32) -> Duration {
    Duration::from_secs(seconds.into())
}

fn sub_kind(name: &str) -> SubKind {
    match name {
        "DUNGEON_SUB_TALENT" => SubKind::Talent,
        "DUNGEON_SUB_WEAPON" => SubKind::Weapon,
        "DUNGEON_SUB_RELIQUARY" => SubKind::Reliquary,
        "DUNGEON_SUB_BOSS" => SubKind::Boss,
        "DUNGEON_SUB_LEY_LINE_CHALLENGE" => SubKind::LeyLineChallenge,
        _ => SubKind::None,
    }
}

fn play_type(name: &str) -> PlayType {
    match name {
        "DUNGEON_PLAY_TYPE_TRIAL_AVATAR" => PlayType::TrialAvatar,
        "DUNGEON_PLAY_TYPE_MIST_TRIAL" => PlayType::MistTrial,
        "DUNGEON_PLAY_TYPE_FOGGY_MAZE" => PlayType::FoggyMaze,
        _ => PlayType::None,
    }
}

/// Every 7.2 row names one of the two.
///
/// Anything else cannot be entered by a team.
fn involve(name: &str) -> Involve {
    match name {
        "INVOLVE_SINGLE_MULTIPLE" => Involve::SingleMultiple,
        _ => Involve::OnlySingle,
    }
}

fn forbid_mp(name: &str) -> ForbidMp {
    match name {
        "DUNGEON_FORBID_MP_PLOT" => ForbidMp::Plot,
        "DUNGEON_FORBID_MP_ACTIVITY" => ForbidMp::Activity,
        _ => ForbidMp::None,
    }
}

fn statue(row: &DungeonRow) -> Option<StatueDef> {
    if row.statue_cost_id == ItemId(0) {
        return None;
    }
    Some(StatueDef {
        cost_item: row.statue_cost_id,
        cost_count: row.statue_cost_count,
        drop: row.statue_drop,
    })
}

fn settle_show(id: DungeonId, name: &str) -> Option<SettleShow> {
    match name {
        "SETTLE_SHOW_TIME_COST" => Some(SettleShow::TimeCost),
        "SETTLE_SHOW_OPEN_CHEST_COUNT" => Some(SettleShow::OpenChestCount),
        "SETTLE_SHOW_KILL_MONSTER_COUNT" => Some(SettleShow::KillMonsterCount),
        "SETTLE_SHOW_BLACKSCREEN" => Some(SettleShow::Blackscreen),
        "SETTLE_SHOW_NONE" => None,
        _ => {
            warn!("dungeon {id}: settle show {name} is unknown and never shown");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_resources::{
        DungeonPassCond, DungeonPassRow, DungeonTables, ResourcePack, Table,
    };
    use open_shen_types::QuestId;

    use super::*;
    use crate::instance::pass::PassLogic;

    fn data(row: DungeonRow) -> GameData {
        let pass = DungeonPassRow {
            id: 21,
            conds: vec![DungeonPassCond {
                cond_type: "DUNGEON_COND_FINISH_QUEST".to_owned(),
                param: vec![99902, 0, 0],
            }],
            ..DungeonPassRow::default()
        };
        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_dungeon(DungeonTables {
            dungeons: Table::from_rows("DungeonExcelConfigData.json", vec![row]).unwrap(),
            passes: Table::from_rows("DungeonPassExcelConfigData.json", vec![pass]).unwrap(),
            ..DungeonTables::default()
        });

        GameData(Arc::new(pack))
    }

    fn row() -> DungeonRow {
        DungeonRow {
            id: DungeonId(6),
            scene_id: SceneId(20007),
            dungeon_type: "DUNGEON_FIGHT".to_owned(),
            involve_type: "INVOLVE_SINGLE_MULTIPLE".to_owned(),
            pass_cond: 21,
            settle_countdown_time: 60,
            quit_settle_countdown_time: 3,
            settle_shows: vec!["SETTLE_SHOW_TIME_COST".into(), "SETTLE_SHOW_NONE".into()],
            ..DungeonRow::default()
        }
    }

    #[test]
    fn resolve_joins_the_pass_row() {
        let def = DungeonDef::resolve(&data(row()), DungeonId(6)).unwrap();

        assert_eq!(def.scene_id, SceneId(20007));
        assert_eq!(def.involve, Involve::SingleMultiple);
        assert_eq!(def.pass.logic, PassLogic::And);
        assert_eq!(
            def.pass.conds,
            [PassCond::FinishQuest { quest: QuestId(99902) }]
        );
        assert_eq!(def.settle_shows, [SettleShow::TimeCost]);
    }

    #[test]
    fn an_absent_revive_count_allows_no_revive() {
        let def = DungeonDef::resolve(&data(row()), DungeonId(6)).unwrap();

        assert_eq!(def.revive.max, 0);
    }

    #[test]
    fn an_absent_countdown_is_zero() {
        let def = DungeonDef::resolve(&data(row()), DungeonId(6)).unwrap();

        assert_eq!(def.countdowns.success, Duration::from_secs(60));
        assert_eq!(def.countdowns.fail, Duration::ZERO);
        assert_eq!(def.countdowns.quit, Duration::from_secs(3));
    }

    #[test]
    fn only_the_duel_table_type_is_a_card_game_dungeon() {
        let kinds = [
            "DUNGEON_GCG",
            "DUNGEON_GCG_REPLAY",
            "DUNGEON_FIGHT",
            "DUNGEON_PLOT",
        ];

        let card_game = kinds.map(|name| DungeonKind::from_name(name).is_card_game());

        assert_eq!(card_game, [true, false, false, false]);
    }

    #[test]
    fn an_unknown_dungeon_type_resolves_to_other() {
        let other = DungeonRow {
            dungeon_type: "DUNGEON_NEW_PLAY".to_owned(),
            ..row()
        };

        let def = DungeonDef::resolve(&data(other), DungeonId(6)).unwrap();

        assert_eq!(def.kind, DungeonKind::Other("DUNGEON_NEW_PLAY".to_owned()));
    }

    #[test]
    fn special_replay_dungeons_are_tower_mist_trial_and_duel_heart() {
        let special = ["DUNGEON_TOWER", "DUNGEON_MIST_TRIAL", "DUNGEON_DUEL_HEART"];
        let plain = ["DUNGEON_FIGHT", "DUNGEON_PLOT", "DUNGEON_DUEL_HEART_PLOT"];

        for name in special {
            assert!(DungeonKind::from_name(name).is_special_replay(), "{name}");
        }

        for name in plain {
            assert!(!DungeonKind::from_name(name).is_special_replay(), "{name}");
        }
    }

    #[test]
    fn the_candidate_activity_check_runs_for_eight_kinds() {
        let checked = [
            "DUNGEON_FLEUR_FAIR",
            "DUNGEON_CHANNELLER_SLAB_LOOP",
            "DUNGEON_BLITZ_RUSH",
            "DUNGEON_CHESS",
            "DUNGEON_HACHI",
            "DUNGEON_SUMMER_V2",
            "DUNGEON_WIND_FIELD",
            "DUNGEON_EFFIGY_CHALLENGE_V2",
        ];
        let unchecked = [
            "DUNGEON_FIGHT",
            "DUNGEON_ACTIVITY",
            "DUNGEON_CHANNELLER_SLAB_ONE_OFF",
            "DUNGEON_THEATRE_MECHANICUS",
        ];

        for name in checked {
            let kind = DungeonKind::from_name(name);
            assert!(kind.runs_candidate_activity_check(), "{name}");
        }

        for name in unchecked {
            let kind = DungeonKind::from_name(name);
            assert!(!kind.runs_candidate_activity_check(), "{name}");
        }
    }

    #[test]
    fn play_type_codes_are_their_wire_values() {
        let codes = [
            PlayType::None,
            PlayType::FoggyMaze,
            PlayType::TrialAvatar,
            PlayType::MistTrial,
        ]
        .map(PlayType::code);

        assert_eq!(codes, [0, 1, 2, 3]);
    }

    #[test]
    fn a_missing_pass_row_leaves_the_rule_empty() {
        let scripted = DungeonRow { pass_cond: 0, ..row() };

        let def = DungeonDef::resolve(&data(scripted), DungeonId(6)).unwrap();

        assert!(def.pass.conds.is_empty());
    }

    #[test]
    fn a_statue_needs_its_cost_item() {
        let statue = DungeonRow {
            statue_cost_id: ItemId(106),
            statue_cost_count: 20,
            statue_drop: DropId(3001),
            ..row()
        };

        let with = DungeonDef::resolve(&data(statue), DungeonId(6)).unwrap();
        let without = DungeonDef::resolve(&data(row()), DungeonId(6)).unwrap();

        assert_eq!(with.statue.map(|statue| statue.cost_count), Some(20));
        assert_eq!(without.statue, None);
    }

    #[test]
    fn an_unknown_dungeon_is_an_error() {
        let resolved = DungeonDef::resolve(&data(row()), DungeonId(7));

        assert!(matches!(
            resolved,
            Err(DungeonError::UnknownDungeon(DungeonId(7)))
        ));
    }
}
