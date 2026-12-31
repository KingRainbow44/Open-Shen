pub(crate) mod abyss_war;
pub(crate) mod anecdote;
pub(crate) mod assignment;
pub(crate) mod bargain;
pub(crate) mod check;
pub(crate) mod coop;
pub(crate) mod daily_task;
pub(crate) mod giving;
pub(crate) mod glasses_chat;
pub(crate) mod holy_soil;
pub(crate) mod inference;
pub(crate) mod personal_line;
pub(crate) mod place;
pub(crate) mod rand_task;
pub(crate) mod random;
pub(crate) mod scenery;
pub(crate) mod schedule;
pub(crate) mod snezhnaya_journal;
pub(crate) mod talk;

use open_shen_types::{
    AvatarId, ChapterId, GadgetId, MainQuestId, PointId, QuestId, RewardId, SceneId,
};
use serde::{Deserialize, Deserializer};

use crate::binout::quest::QuestShowType;
use crate::excel::quest_type::{QuestCondType, QuestContentType, QuestExecType, TypeName};
use crate::table::Row;

/// Combines one flag per cond or content, in data order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum LogicType {
    #[default]
    #[serde(rename = "LOGIC_NONE")]
    None,
    #[serde(rename = "LOGIC_AND")]
    And,
    #[serde(rename = "LOGIC_OR")]
    Or,
    /// Evaluated as `And`. Nothing is negated.
    #[serde(rename = "LOGIC_NOT")]
    Not,
    #[serde(rename = "LOGIC_A_AND_ETCOR")]
    AAndEtcOr,
    #[serde(rename = "LOGIC_A_AND_B_AND_ETCOR")]
    AAndBAndEtcOr,
    #[serde(rename = "LOGIC_A_OR_ETCAND")]
    AOrEtcAnd,
    #[serde(rename = "LOGIC_A_OR_B_OR_ETCAND")]
    AOrBOrEtcAnd,
    #[serde(rename = "LOGIC_A_AND_B_OR_ETCAND")]
    AAndBOrEtcAnd,
}

impl LogicType {
    pub const fn excel_name(self) -> &'static str {
        match self {
            Self::None => "LOGIC_NONE",
            Self::And => "LOGIC_AND",
            Self::Or => "LOGIC_OR",
            Self::Not => "LOGIC_NOT",
            Self::AAndEtcOr => "LOGIC_A_AND_ETCOR",
            Self::AAndBAndEtcOr => "LOGIC_A_AND_B_AND_ETCOR",
            Self::AOrEtcAnd => "LOGIC_A_OR_ETCAND",
            Self::AOrBOrEtcAnd => "LOGIC_A_OR_B_OR_ETCAND",
            Self::AAndBOrEtcAnd => "LOGIC_A_AND_B_OR_ETCAND",
        }
    }

    /// An empty list holds, whatever the comb.
    pub fn eval(self, holds: &[bool]) -> bool {
        let all = |slice: &[bool]| slice.iter().all(|&held| held);
        let any = |slice: &[bool]| slice.iter().any(|&held| held);

        if holds.is_empty() {
            return true;
        }

        match self {
            Self::Or => any(holds),
            Self::AAndEtcOr if holds.len() == 1 => holds[0],
            Self::AAndEtcOr => holds[0] && any(&holds[1..]),
            Self::AAndBAndEtcOr if holds.len() > 2 => all(&holds[..2]) && any(&holds[2..]),
            Self::AOrEtcAnd if holds.len() == 1 => holds[0],
            Self::AOrEtcAnd => holds[0] || all(&holds[1..]),
            Self::AOrBOrEtcAnd if holds.len() > 2 => any(&holds[..2]) || all(&holds[2..]),
            Self::AOrBOrEtcAnd => any(holds),
            Self::AAndBOrEtcAnd if holds.len() > 2 => all(&holds[..2]) || all(&holds[2..]),
            Self::None | Self::And | Self::Not | Self::AAndBAndEtcOr | Self::AAndBOrEtcAnd => {
                all(holds)
            }
        }
    }
}

/// `MainQuestExcelConfigData.type`.
///
/// A row without one is `AQ`, the client's code 0.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum MainQuestType {
    #[default]
    #[serde(rename = "AQ")]
    Archon,
    #[serde(rename = "FQ")]
    Festival,
    #[serde(rename = "LQ")]
    Legend,
    #[serde(rename = "EQ")]
    Event,
    #[serde(rename = "DQ")]
    Daily,
    #[serde(rename = "IQ")]
    Impression,
    #[serde(rename = "VQ")]
    Vice,
    #[serde(rename = "WQ")]
    World,
}

/// `activeMode`.
///
/// A row without one is `PLAY_MODE_ALL`, the client's code 0.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum PlayMode {
    #[default]
    #[serde(rename = "PLAY_MODE_ALL")]
    All,
    #[serde(rename = "PLAY_MODE_SINGLE")]
    Single,
    #[serde(rename = "PLAY_MODE_MULTIPLE")]
    Multiple,
    #[serde(rename = "PLAY_MODE_HOST")]
    Host,
    #[serde(rename = "PLAY_MODE_GUEST")]
    Guest,
}

/// `MainQuestExcelConfigData`: the 7.2 binout writes no `activeMode` for single-mode mains.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MainQuestRow {
    pub id: MainQuestId,
    #[serde(rename = "type")]
    pub kind: MainQuestType,
    pub title_text_map_hash: u32,
    pub desc_text_map_hash: u32,
    /// Hidden mains are internal plumbing the quest book never lists.
    pub show_type: QuestShowType,
    pub active_mode: PlayMode,
    pub repeatable: bool,
    #[serde(deserialize_with = "nonzero_chapter")]
    pub chapter_id: Option<ChapterId>,
    /// The `QuestResCollectionExcelConfigData` row it belongs to, 0 for none.
    pub res_id: u32,
    pub reward_id_list: Vec<RewardId>,
    pub lua_path: Option<Box<str>>,
    pub series: u32,
    /// Stands in for the server-only `activity_type`, which 7.2 mains lack. 0 for none.
    pub activity_id: u32,
    /// Server-only, from `Server/QuestVideoKey.json`. 0 is the default too.
    #[serde(skip)]
    pub video_key: u64,
    /// Server-only, beside `video_key`. Empty unless the main's cutscenes are AES encrypted.
    #[serde(skip)]
    pub aes_key: Box<str>,
}

/// `ChapterExcelConfigData`.
///
/// A chapter without a begin or end quest never changes state there.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChapterRow {
    pub id: ChapterId,
    pub begin_quest_id: QuestId,
    pub end_quest_id: QuestId,
    pub need_player_level: u32,
    /// While it is open the chapter is pre-open. 0 for none.
    pub activity_id: u32,
    /// Replaces `need_player_level` when pre-open.
    pub in_activity_need_player_level: u32,
    /// 0 for none.
    pub city_id: u32,
    /// The "Chapter I: Act I" line.
    pub chapter_num_text_map_hash: u32,
    pub chapter_title_text_map_hash: u32,
    pub chapter_icon: String,
    /// The act sprite, such as `UI_QuestType_Chapter_1`.
    pub chapter_serial_number_icon: String,
    /// The quest book's order, not the id: 7.2's Nod-Krai prelude 1602 sorts before act I 1600.
    #[serde(rename = "NMBFFEPAJDN")]
    pub sort: u32,
}

/// `QuestResCollectionExcelConfigData`: only the id is used.
///
/// The 7.2 rest is scrambled.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct QuestResCollectionRow {
    pub id: u32,
}

/// `TribalQuestChapterExcelConfigData`: a Tribal Chronicles row and the quest chapter it shows.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TribalChapterRow {
    pub id: u32,
    pub chapter_id: ChapterId,
}

/// `QuestQuickLaunchExcelConfigData`: a quest the quest menu can launch ahead of its chain.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct QuickLaunchRow {
    pub quest_id: QuestId,
    pub main_quest_id: MainQuestId,
    /// An open state name, such as `OPEN_STATE_QUEST_QUICKLAUNCH_NK`.
    pub open_state: String,
    /// `"3,1340"`: the scene and point the launch moves the player to. Scrambled in 7.2.
    #[serde(alias = "KBKANJBFLHG")]
    pub trans_point: String,
    /// Scrambled in 7.2. Only these rows may enter focus mode.
    #[serde(alias = "NONGFANODMO")]
    pub skips_accept_conds: bool,
}

impl QuickLaunchRow {
    /// None for an empty or malformed point.
    pub fn trans_point(&self) -> Option<(SceneId, PointId)> {
        let (scene, point) = self.trans_point.split_once(',')?;
        let scene = scene.trim().parse().ok()?;
        let point = point.trim().parse().ok()?;

        Some((SceneId(scene), PointId(point)))
    }
}

/// `AvatarEnhanceTopicExcelConfigData`: a character's quest in one of the two Witch menus.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AvatarTopicRow {
    pub quest_id: QuestId,
    pub avatar_id: AvatarId,
    /// Scrambled in 7.2 and 7.3. No default: a renamed column would let any level pass.
    #[serde(alias = "OJCKEJLDJPP", alias = "JJMAPNCNMLH")]
    pub need_avatar_level: u32,
}

/// `MarionetteTeaTimeQuestExcelConfigData`: one of Sandrone's tea parties, a quest of its own.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TeaPartyRow {
    #[serde(alias = "IDLNBPPGIOE")]
    pub id: u32,
    pub parent_quest_id: MainQuestId,
    pub start_quest_id: QuestId,
    /// 0 for a party open from the start.
    #[serde(alias = "CALCHDGEBHK")]
    pub pre_quest: QuestId,
    /// The parties held before it.
    #[serde(alias = "NGFPHJNFLKI")]
    pub pre_parties: Vec<u32>,
    /// The party this one holds again, 0 for a first invitation.
    #[serde(alias = "NGLPMDCNFMO")]
    pub repeats: u32,
}

/// `MarionetteTeaTimeOverallExcelConfigData`, a single row.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TeaPartyOverallRow {
    /// Hours between two first invitations.
    pub cd_time: u32,
    /// The table a party sits down at.
    pub gadget_id: GadgetId,
    /// Each party's step that ends as Sandrone takes her seat.
    #[serde(alias = "ODJACJPEAGN")]
    pub seating_steps: Vec<QuestId>,
}

/// `QuestEventsConfigData`: a trial or case the client keeps a book of clues for.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct QuestEventsRow {
    pub id: u32,
}

/// `QuestEventsGivingConfigData`: a question an event's clue or evidence answers.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct QuestEventsGivingRow {
    pub id: u32,
    #[serde(alias = "LNKIOAONKFC")]
    pub event_id: u32,
    /// Any one of them is right.
    #[serde(alias = "OHDKLGLKHJJ")]
    pub answers: Vec<u32>,
}

/// `QuestEventArchiveExcelConfigData`: an ended event's story, played again from the menu.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct QuestEventArchiveRow {
    #[serde(alias = "PKHLCFGOEDC")]
    pub id: u32,
    /// In story order, each waiting for the one before it.
    #[serde(alias = "FHNODCPKPCF")]
    pub mains: Vec<MainQuestId>,
    pub pre_quest_id_list: Vec<QuestId>,
    #[serde(alias = "FBHIJHFKGIG")]
    pub open_states: Vec<u32>,
}

/// `QuestGlobalVarConfigData`.
///
/// Most 7.2 rows carry no `defaultValue`, so they start at 0.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct QuestGlobalVarRow {
    pub id: u32,
    pub default_value: i32,
    /// Scene groups whose Lua writes the var. Scrambled in 7.2, so unnamed.
    #[serde(alias = "HHPODGKCNCF")]
    pub groups: Vec<u32>,
}

/// Every accept cond is sized to five params, a blank one 0.
const COND_PARAMS: usize = 5;

/// An accept cond: `{"type": "QUEST_COND_STATE_EQUAL", "param": [35104, 3]}`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct QuestCond {
    #[serde(rename = "type")]
    pub kind: TypeName<QuestCondType>,
    #[serde(
        rename = "param",
        default = "blank_params",
        deserialize_with = "five_params"
    )]
    pub params: Vec<i64>,
    pub param_str: Box<str>,
    pub count: u32,
}

/// A finish or fail content: `{"type": "QUEST_CONTENT_FINISH_PLOT", "param": [35100, 0]}`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct QuestContent {
    #[serde(rename = "type")]
    pub kind: TypeName<QuestContentType>,
    #[serde(rename = "param")]
    pub params: Vec<i64>,
    /// The 7.2 binout scrambles the key. The fan seed's `param_str` values match it.
    #[serde(alias = "BGHPAKBEPND")]
    pub param_str: Box<str>,
    pub count: u32,
}

impl QuestCond {
    /// `params[2]` as the main whose quest vars a post-3.4 quest var cond reads, when non-zero.
    pub fn named_parent(&self) -> Option<MainQuestId> {
        let parent = u32::try_from(*self.params.get(2)?).ok()?;
        (parent != 0).then_some(MainQuestId(parent))
    }
}

impl QuestContent {
    /// A count of 0 needs one step like a count of 1.
    pub fn target(&self) -> u32 {
        self.count.max(1)
    }
}

/// A begin, finish or fail exec: `{"type": "QUEST_EXEC_LOCK_POINT", "param": ["3", "1720"]}`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct QuestExec {
    #[serde(rename = "type")]
    pub kind: TypeName<QuestExecType>,
    #[serde(rename = "param")]
    pub params: Vec<Box<str>>,
}

fn blank_params() -> Vec<i64> {
    vec![0; COND_PARAMS]
}

fn five_params<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<i64>, D::Error> {
    let mut params = Vec::deserialize(deserializer)?;
    if params.len() < COND_PARAMS {
        params.resize(COND_PARAMS, 0);
    }

    Ok(params)
}

fn nonzero_chapter<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<ChapterId>, D::Error> {
    let id = u32::deserialize(deserializer)?;
    Ok((id != 0).then_some(ChapterId(id)))
}

/// Drops the typeless `{}` entries the dump pads cond and exec lists with.
pub(crate) fn drop_padding<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Typed,
{
    let mut entries = Vec::<T>::deserialize(deserializer)?;
    entries.retain(|entry| !entry.is_padding());

    Ok(entries)
}

pub(crate) trait Typed {
    fn is_padding(&self) -> bool;
}

impl Typed for QuestCond {
    fn is_padding(&self) -> bool {
        self.kind.is_blank()
    }
}

impl Typed for QuestContent {
    fn is_padding(&self) -> bool {
        self.kind.is_blank()
    }
}

impl Typed for QuestExec {
    fn is_padding(&self) -> bool {
        self.kind.is_blank()
    }
}

impl Row for MainQuestRow {
    type Key = MainQuestId;
    fn key(&self) -> MainQuestId {
        self.id
    }
}

impl Row for ChapterRow {
    type Key = ChapterId;
    fn key(&self) -> ChapterId {
        self.id
    }
}

impl Row for QuestResCollectionRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

impl Row for TribalChapterRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

impl Row for QuickLaunchRow {
    type Key = QuestId;
    fn key(&self) -> QuestId {
        self.quest_id
    }
}

impl Row for AvatarTopicRow {
    type Key = QuestId;
    fn key(&self) -> QuestId {
        self.quest_id
    }
}

impl Row for TeaPartyRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

impl Row for QuestEventsRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

impl Row for QuestEventsGivingRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

impl Row for QuestEventArchiveRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

impl Row for QuestGlobalVarRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::excel::quest_type::QuestExecType;

    const T: bool = true;
    const F: bool = false;

    #[test]
    fn an_avatar_topic_reads_its_quest_and_its_scrambled_level() {
        let row = r#"{"LFHPNLONGMK": "Hexenzirkel", "OJCKEJLDJPP": 70, "avatarId": 10000131,
            "questId": 7615901}"#;
        let row: AvatarTopicRow = serde_json::from_str(row).unwrap();

        assert_eq!(row.quest_id, QuestId(7615901));
        assert_eq!(
            (row.avatar_id, row.need_avatar_level),
            (AvatarId(10000131), 70)
        );
    }

    #[test]
    fn an_avatar_topic_reads_the_level_of_a_released_7_2_pack() {
        let row = r#"{"JJMAPNCNMLH": 70, "avatarId": 10000131, "questId": 7615901}"#;
        let row: AvatarTopicRow = serde_json::from_str(row).unwrap();

        assert_eq!(row.need_avatar_level, 70);
    }

    #[test]
    fn an_avatar_topic_without_its_level_is_refused() {
        let row = r#"{"avatarId": 10000131, "questId": 7615901}"#;

        assert!(serde_json::from_str::<AvatarTopicRow>(row).is_err());
    }

    #[test]
    fn a_tea_party_reads_what_comes_before_it_and_what_it_repeats() {
        let row = r#"{"CALCHDGEBHK": 4024501, "IDLNBPPGIOE": 2, "NGFPHJNFLKI": [1],
            "parentQuestId": 76182, "startQuestId": 7618201}"#;
        let repeat = r#"{"IDLNBPPGIOE": 32, "NGLPMDCNFMO": 2, "parentQuestId": 76225,
            "startQuestId": 7622501}"#;
        let row: TeaPartyRow = serde_json::from_str(row).unwrap();
        let repeat: TeaPartyRow = serde_json::from_str(repeat).unwrap();

        assert_eq!((row.id, row.start_quest_id), (2, QuestId(7618201)));
        assert_eq!(
            (row.pre_quest, row.pre_parties),
            (QuestId(4024501), vec![1])
        );
        assert_eq!((row.repeats, repeat.repeats), (0, 2));
    }

    #[test]
    fn the_tea_party_rules_read_their_table_and_the_steps_it_is_used_at() {
        let row = r#"{"ODJACJPEAGN": [7618003, 7011402], "cdTime": 20, "gadgetId": 73177007,
            "itemId": 220132}"#;
        let row: TeaPartyOverallRow = serde_json::from_str(row).unwrap();

        assert_eq!((row.cd_time, row.gadget_id), (20, GadgetId(73177007)));
        assert_eq!(row.seating_steps, [QuestId(7618003), QuestId(7011402)]);
    }

    #[test]
    fn an_events_giving_reads_its_event_and_answers() {
        let row = r#"{"IIANEGCODJI": "Clues", "ILAEKPELLAA": 400201, "JPBNJGGPLBO": [10111, 10108],
            "KMBGCFBJLNP": 400225, "LNKIOAONKFC": 4001, "OHDKLGLKHJJ": [10110, 10111],
            "id": 400201}"#;
        let row: QuestEventsGivingRow = serde_json::from_str(row).unwrap();

        assert_eq!((row.id, row.event_id), (400201, 4001));
        assert_eq!(row.answers, [10110, 10111]);
    }

    #[test]
    fn an_event_archive_reads_its_scrambled_columns() {
        let row = r#"{"FBHIJHFKGIG": [6017], "FHNODCPKPCF": [40222, 40223, 40224, 71162],
            "PKHLCFGOEDC": 101002, "preQuestIdList": [39604]}"#;
        let row: QuestEventArchiveRow = serde_json::from_str(row).unwrap();

        assert_eq!((row.id, row.mains[0]), (101002, MainQuestId(40222)));
        assert_eq!(row.pre_quest_id_list, [QuestId(39604)]);
        assert_eq!(row.open_states, [6017]);
    }

    #[test]
    fn logic_none_reads_as_and() {
        for comb in [LogicType::None, LogicType::And, LogicType::Not] {
            assert!(comb.eval(&[T, T, T]), "{comb:?}");
            assert!(!comb.eval(&[T, F, T]), "{comb:?}");
        }
    }

    #[test]
    fn every_logic_type_matches_the_truth_table() {
        let cases: &[(LogicType, &[bool], bool)] = &[
            (LogicType::Or, &[F, F], false),
            (LogicType::Or, &[F, T], true),
            (LogicType::AAndEtcOr, &[T], true),
            (LogicType::AAndEtcOr, &[T, F, F], false),
            (LogicType::AAndEtcOr, &[T, F, T], true),
            (LogicType::AAndEtcOr, &[F, T, T], false),
            (LogicType::AAndBAndEtcOr, &[T, T], true),
            (LogicType::AAndBAndEtcOr, &[T, F], false),
            (LogicType::AAndBAndEtcOr, &[T, T, F, T], true),
            (LogicType::AAndBAndEtcOr, &[T, T, F, F], false),
            (LogicType::AAndBAndEtcOr, &[T, F, T, T], false),
            (LogicType::AOrEtcAnd, &[F], false),
            (LogicType::AOrEtcAnd, &[T, F, F], true),
            (LogicType::AOrEtcAnd, &[F, T, T], true),
            (LogicType::AOrEtcAnd, &[F, T, F], false),
            (LogicType::AOrBOrEtcAnd, &[F, T], true),
            (LogicType::AOrBOrEtcAnd, &[F, F], false),
            (LogicType::AOrBOrEtcAnd, &[F, T, F], true),
            (LogicType::AOrBOrEtcAnd, &[F, F, T, T], true),
            (LogicType::AOrBOrEtcAnd, &[F, F, T, F], false),
            (LogicType::AAndBOrEtcAnd, &[T, F], false),
            (LogicType::AAndBOrEtcAnd, &[T, T, F], true),
            (LogicType::AAndBOrEtcAnd, &[T, F, T, T], true),
            (LogicType::AAndBOrEtcAnd, &[T, F, T, F], false),
        ];

        for &(comb, holds, expected) in cases {
            assert_eq!(comb.eval(holds), expected, "{comb:?} over {holds:?}");
        }

        for comb in [
            LogicType::Or,
            LogicType::AOrEtcAnd,
            LogicType::AAndBOrEtcAnd,
        ] {
            assert!(comb.eval(&[]), "{comb:?} over nothing");
        }
    }

    #[test]
    fn a_content_with_count_zero_needs_one() {
        let content = |count| QuestContent { count, ..QuestContent::default() };

        assert_eq!(content(0).target(), 1);
        assert_eq!(content(1).target(), 1);
        assert_eq!(content(3).target(), 3);
    }

    #[test]
    fn a_7_2_main_quest_row_parses_with_its_defaults() {
        let rows: Vec<MainQuestRow> = serde_json::from_str(
            r#"[{"LPNFODKFOAF": [{}], "activeMode": "PLAY_MODE_SINGLE", "id": 351,
                 "luaPath": "Actor/Quest/AQ351", "rewardIdList": [100351], "series": 1001,
                 "chapterId": 1001, "activityId": 5051},
                {"id": 347, "type": "WQ", "repeatable": true}]"#,
        )
        .unwrap();

        assert_eq!(rows[0].kind, MainQuestType::Archon);
        assert_eq!(rows[0].active_mode, PlayMode::Single);
        assert_eq!(rows[0].chapter_id, Some(ChapterId(1001)));
        assert_eq!(rows[0].reward_id_list, [RewardId(100351)]);
        assert_eq!(rows[0].activity_id, 5051);
        assert_eq!(rows[1].kind, MainQuestType::World);
        assert_eq!(rows[1].active_mode, PlayMode::All);
        assert_eq!(rows[1].chapter_id, None);
        assert!(rows[1].repeatable);
    }

    #[test]
    fn a_content_reads_the_scrambled_param_str_and_keeps_an_unknown_type() {
        let contents: Vec<QuestContent> = serde_json::from_str(
            r#"[{"BGHPAKBEPND": "0,24", "param": [2, 0], "type": "QUEST_CONTENT_GAME_TIME_TICK"},
                {"param": [1], "type": "QUEST_CONTENT_FROM_A_LATER_CLIENT", "count": 2}]"#,
        )
        .unwrap();

        assert_eq!(
            contents[0].kind,
            TypeName::Known(QuestContentType::GameTimeTick)
        );
        assert_eq!(&*contents[0].param_str, "0,24");
        assert_eq!(
            contents[1].kind,
            TypeName::Unknown("QUEST_CONTENT_FROM_A_LATER_CLIENT".into())
        );
        assert_eq!(contents[1].target(), 2);
    }

    #[test]
    fn a_7_2_global_var_row_reads_its_groups_from_the_scrambled_key() {
        let rows: Vec<QuestGlobalVarRow> = serde_json::from_str(
            r#"[{"GNFAJBDAJNI": 70067, "HHPODGKCNCF": [610301006], "id": 7006702},
                {"defaultValue": -3, "id": 1002}]"#,
        )
        .unwrap();

        assert_eq!(rows[0].groups, [610301006]);
        assert!(rows[1].groups.is_empty());
        assert_eq!(rows[1].default_value, -3);
    }

    #[test]
    fn a_chapter_row_reads_its_activity_and_the_level_it_needs_while_that_is_open() {
        let json = r#"{"activityId": 2005, "beginQuestId": 1020003, "endQuestId": 1020204,
            "id": 2009, "inActivityNeedPlayerLevel": 21, "needPlayerLevel": 32}"#;

        let row: ChapterRow = serde_json::from_str(json).unwrap();

        assert_eq!(
            (row.activity_id, row.in_activity_need_player_level),
            (2005, 21)
        );
        assert_eq!(row.need_player_level, 32);
    }

    #[test]
    fn a_quick_launch_row_reads_its_scrambled_point_as_scene_and_point() {
        let json = r#"{"questId": 500001, "mainQuestId": 5000, "KBKANJBFLHG": "3,1340"}"#;
        let row: QuickLaunchRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.trans_point(), Some((SceneId(3), PointId(1340))));

        let json = r#"{"questId": 600020, "mainQuestId": 6000}"#;
        let row: QuickLaunchRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.trans_point(), None);
    }

    #[test]
    fn a_quick_launch_row_reads_its_scrambled_cond_skip_flag() {
        let json = r#"{"questId": 600020, "mainQuestId": 6000, "NONGFANODMO": true}"#;
        let flagged: QuickLaunchRow = serde_json::from_str(json).unwrap();
        let json = r#"{"questId": 1600001, "mainQuestId": 16000}"#;
        let plain: QuickLaunchRow = serde_json::from_str(json).unwrap();

        assert!(flagged.skips_accept_conds);
        assert!(!plain.skips_accept_conds);
    }

    #[test]
    fn every_logic_type_s_excel_name_reads_back_as_itself() {
        let all = [
            LogicType::None,
            LogicType::And,
            LogicType::Or,
            LogicType::Not,
            LogicType::AAndEtcOr,
            LogicType::AAndBAndEtcOr,
            LogicType::AOrEtcAnd,
            LogicType::AOrBOrEtcAnd,
            LogicType::AAndBOrEtcAnd,
        ];

        for comb in all {
            let read: LogicType = serde_json::from_value(comb.excel_name().into()).unwrap();
            assert_eq!(read, comb);
        }
    }

    #[test]
    fn a_7_2_chapter_row_reads_its_texts_icons_and_city() {
        let json = r#"{"FOGHOPGBDML": "CHAPTER_STYLE_TYPE_AQ", "beginQuestId": 36301,
            "chapterIcon": "UI_ChapterIcon_Mengde", "chapterNumTextMapHash": 988250,
            "chapterSerialNumberIcon": "UI_QuestType_Chapter_1",
            "chapterTitleTextMapHash": 4069653889, "cityId": 1, "endQuestId": 31101, "id": 1001}"#;

        let row: ChapterRow = serde_json::from_str(json).unwrap();

        assert_eq!(
            (
                row.chapter_num_text_map_hash,
                row.chapter_title_text_map_hash
            ),
            (988250, 4069653889)
        );
        assert_eq!(
            (
                row.chapter_icon.as_str(),
                row.chapter_serial_number_icon.as_str()
            ),
            ("UI_ChapterIcon_Mengde", "UI_QuestType_Chapter_1")
        );
        assert_eq!(row.city_id, 1);
    }

    #[test]
    fn a_main_row_reads_its_title_and_description_hashes() {
        let json = r#"{"descTextMapHash": 4068818431, "id": 347, "titleTextMapHash": 2825689497,
            "unlockDescTextMapHash": 1346977019}"#;

        let row: MainQuestRow = serde_json::from_str(json).unwrap();

        assert_eq!(
            (row.title_text_map_hash, row.desc_text_map_hash),
            (2825689497, 4068818431)
        );
    }

    #[test]
    fn a_main_row_reads_its_resource_collection_and_none_reads_0() {
        let main = |json| serde_json::from_str::<MainQuestRow>(json).unwrap().res_id;

        assert_eq!(main(r#"{"id": 351, "resId": 1001}"#), 1001);
        assert_eq!(main(r#"{"id": 352}"#), 0);
    }

    #[test]
    fn a_resource_collection_row_reads_its_id() {
        let json = r#"{"BONNOIPDHIO": 2001001, "KLMGMHCFGFF": 1001001, "NKMCHBAKIMA": true,
            "id": 1001}"#;

        let row: QuestResCollectionRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.key(), 1001);
    }

    #[test]
    fn an_accept_cond_reads_its_blank_params_as_zero() {
        let params = |json| serde_json::from_str::<QuestCond>(json).unwrap().params;

        assert_eq!(
            params(r#"{"param": [73101], "type": "QUEST_COND_QUEST_GLOBAL_VAR_EQUAL"}"#),
            [73101, 0, 0, 0, 0]
        );
        assert_eq!(params(r#"{"type": "QUEST_COND_QUEST_VAR_EQUAL"}"#), [0; 5]);
        assert_eq!(
            params(r#"{"param": [1, 2, 3, 4, 5, 6], "type": "QUEST_COND_UNKNOWN"}"#),
            [1, 2, 3, 4, 5, 6]
        );
    }

    #[test]
    fn exec_padding_without_a_type_is_dropped() {
        #[derive(Deserialize)]
        struct Execs {
            #[serde(deserialize_with = "drop_padding")]
            execs: Vec<QuestExec>,
        }

        let parsed: Execs = serde_json::from_str(
            r#"{"execs": [{"param": [], "param_str": ""},
                          {"param": ["7722201", "1"], "type": "QUEST_EXEC_SET_QUEST_GLOBAL_VAR"}]}"#,
        )
        .unwrap();

        assert_eq!(parsed.execs.len(), 1);
        assert_eq!(
            parsed.execs[0].kind,
            TypeName::Known(QuestExecType::SetQuestGlobalVar)
        );
        assert_eq!(&*parsed.execs[0].params[1], "1");
    }
}
