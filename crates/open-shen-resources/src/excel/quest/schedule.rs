//! `QuestSchedule*ExcelConfigData`: the two weeks of a dancer the player plans day by day.

use open_shen_types::{MainQuestId, QuestId};
use serde::Deserialize;

use crate::table::{Row, Table};

/// Added to external recognition, self-identity and energy, in that order.
pub type ScheduleChange = [i32; 3];

/// `QuestScheduleOverallExcelConfigData`, a single row.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ScheduleOverallRow {
    /// Its finish opens the first day.
    #[serde(alias = "CAEILKPJKMC")]
    pub start_quest: QuestId,
    #[serde(alias = "HIIKFOKCNLC")]
    pub first_attributes: ScheduleChange,
    #[serde(alias = "EJDNLCOKFAC")]
    pub white_max: u32,
    #[serde(alias = "CKCMCEGBMMB")]
    pub black_max: u32,
    pub energy_max: u32,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ScheduleDayKind {
    TrainingDay,
    TestDay,
    RestDay,
    FinalTestDay,
    #[default]
    #[serde(other)]
    None,
}

/// `QuestScheduleDayTypeExcelConfigData`: a day of the two weeks, counted from 1.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct ScheduleDayRow {
    #[serde(alias = "HOGHKNLIGNO")]
    pub day: u32,
    #[serde(alias = "OLMFAPMKFCI")]
    pub kind: ScheduleDayKind,
    /// The story that fills the day, 0 on a training day.
    #[serde(alias = "LEMJBEMJHAH")]
    pub story: u32,
}

/// `QuestScheduleOperationExcelConfigData`: what a training day can be spent on.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ScheduleOperationRow {
    pub schedule_id: u32,
    pub parent_quest_id: MainQuestId,
    pub start_quest_id: QuestId,
    #[serde(alias = "JADLJNNNCCP")]
    pub success: ScheduleChange,
    #[serde(alias = "OIELKFINONP")]
    pub failure: ScheduleChange,
    /// Missing for a rest, which only ever succeeds.
    #[serde(alias = "LHCJCGIKDPB")]
    pub perfect: Option<ScheduleChange>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ScheduleEffect {
    AlwaysBigSuccess,
    AlwaysFailure,
    NoEnergy,
    EnergyDouble,
    #[default]
    #[serde(other)]
    None,
}

/// `QuestScheduleBuffExcelConfigData`: what waits for the next day of some schedules.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ScheduleBuffRow {
    pub buff_id: u32,
    #[serde(alias = "CMJIFAOBCII")]
    pub schedules: Vec<u32>,
    pub effect_type: ScheduleEffect,
    #[serde(alias = "KELFFKCHPCE")]
    pub uses: u32,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
pub enum ScheduleCondType {
    #[serde(rename = "QUEST_SCHEDULE_COND_BLACK_ATTR_LT")]
    BlackLess,
    #[serde(rename = "QUEST_SCHEDULE_COND_BLACK_ATTR_EQ")]
    BlackEqual,
    #[serde(rename = "QUEST_SCHEDULE_COND_BLACK_ATTR_GT")]
    BlackGreater,
    #[serde(rename = "QUEST_SCHEDULE_COND_WHITE_ATTR_LT")]
    WhiteLess,
    #[serde(rename = "QUEST_SCHEDULE_COND_WHITE_ATTR_EQ")]
    WhiteEqual,
    #[serde(rename = "QUEST_SCHEDULE_COND_WHITE_ATTR_GT")]
    WhiteGreater,
    #[serde(rename = "QUEST_SCHEDULE_COND_ENERGY_LT")]
    EnergyLess,
    #[serde(rename = "QUEST_SCHEDULE_COND_ENERGY_EQ")]
    EnergyEqual,
    #[serde(rename = "QUEST_SCHEDULE_COND_ENERGY_GT")]
    EnergyGreater,
    #[serde(rename = "QUEST_SCHEDULE_COND_DAY_COUNT_GT")]
    DayGreater,
    /// The schedule of the day, not a `ScheduleDayKind`.
    #[serde(rename = "QUEST_SCHEDULE_COND_DAY_TYPE")]
    Schedule,
    #[serde(rename = "QUEST_SCHEDULE_COND_EVENT_FINISHED")]
    EventFinished,
    /// Every story of a comma list.
    #[serde(rename = "QUEST_SCHEDULE_COND_STORY_FINISHED")]
    StoryFinished,
    /// The schedule first, then the days it was picked.
    #[serde(rename = "QUEST_SCHEDULE_COND_SCHEDULE_COUNT_GT")]
    ScheduleCountGreater,
    #[serde(rename = "QUEST_SCHEDULE_COND_NO_BIG_SUCCESS_EFFECT")]
    NoBigSuccess,
    #[default]
    #[serde(other)]
    None,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct ScheduleCond {
    #[serde(rename = "type")]
    pub kind: ScheduleCondType,
    pub param: Vec<String>,
}

/// One answer of an event, the only one of an event without a choice.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ScheduleOption {
    /// A `ScheduleChange`, then the talk that shows it when there is a choice.
    #[serde(alias = "MCKDGIMEPBD")]
    pub change: Vec<i32>,
    pub buff_id: u32,
}

/// `QuestScheduleEventExcelConfigData`: what happens at the end of a scheduled day.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct ScheduleEventRow {
    #[serde(alias = "LOONFBHKLPL")]
    pub id: u32,
    #[serde(alias = "PFIIDPJOOHI")]
    pub conds: Vec<ScheduleCond>,
    #[serde(alias = "ENPAIKGELJI")]
    pub options: Vec<ScheduleOption>,
    /// Drawn only when no other event fits.
    #[serde(alias = "PGCCDIBCLDN")]
    pub is_fallback: bool,
}

/// `QuestScheduleStoryExcelConfigData`: a quest that fills a day or follows a schedule.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ScheduleStoryRow {
    pub story_id: u32,
    pub parent_quest_id: MainQuestId,
    pub start_quest_id: QuestId,
    /// The lowest of the stories that fit goes first; 0 for one that belongs to a day.
    pub priority: u32,
    #[serde(alias = "PFIIDPJOOHI")]
    pub conds: Vec<ScheduleCond>,
    #[serde(alias = "CGNIKGICBFN")]
    pub can_skip: bool,
    /// What a skipped story brings; a played one goes by its `ScheduleStoryEffectRow`.
    #[serde(alias = "JJKKPDAFGDP")]
    pub change: ScheduleChange,
    #[serde(alias = "EPIDIHGACIM")]
    pub buffs: Vec<u32>,
}

/// `QuestScheduleStoryEffectExcelConfigData`: what a finished step of a story brings.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ScheduleStoryEffectRow {
    pub id: u32,
    pub story_id: u32,
    pub quest_id: QuestId,
    #[serde(alias = "MFKMFCNELIA")]
    pub change: ScheduleChange,
    pub buff_list: Vec<u32>,
}

/// `QuestScheduleEndingExcelConfigData`.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct ScheduleEndingRow {
    #[serde(alias = "LANBKHIAKOJ")]
    pub id: u32,
    /// The lowest of the endings reached is the one told.
    pub priority: u32,
    #[serde(alias = "NPKCCDJOGJO")]
    pub white: u32,
    #[serde(alias = "PECCLEKIKHL")]
    pub black: u32,
    #[serde(alias = "MEHJKKIFIDM")]
    pub stories: Vec<u32>,
    /// The quest variable the last story reads its ending from.
    #[serde(alias = "PBMPMOLNLON")]
    pub global_var: u32,
    #[serde(alias = "GNPCPDONDHO")]
    pub var_value: i32,
}

/// Every table of the schedule page.
#[derive(Debug, Default)]
pub struct ScheduleTables {
    pub overall: ScheduleOverallRow,
    pub days: Table<ScheduleDayRow>,
    pub operations: Table<ScheduleOperationRow>,
    pub buffs: Table<ScheduleBuffRow>,
    pub events: Table<ScheduleEventRow>,
    pub stories: Table<ScheduleStoryRow>,
    pub story_effects: Table<ScheduleStoryEffectRow>,
    pub endings: Table<ScheduleEndingRow>,
}

impl ScheduleTables {
    pub fn starts(&self, quest: QuestId) -> bool {
        self.operations
            .iter()
            .any(|row| row.start_quest_id == quest)
            || self.stories.iter().any(|row| row.start_quest_id == quest)
    }
}

macro_rules! keyed_by_u32 {
    ($($row:ty => $field:ident),* $(,)?) => {
        $(impl Row for $row {
            type Key = u32;
            fn key(&self) -> u32 {
                self.$field
            }
        })*
    };
}

keyed_by_u32! {
    ScheduleDayRow => day,
    ScheduleOperationRow => schedule_id,
    ScheduleBuffRow => buff_id,
    ScheduleEventRow => id,
    ScheduleStoryRow => story_id,
    ScheduleStoryEffectRow => id,
    ScheduleEndingRow => id,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rest_reads_without_a_failure_or_a_perfect_success() {
        let row = r#"{"JADLJNNNCCP": [0, 0, 50], "OBBBCBMJAKC": true, "parentQuestId": 77004,
            "scheduleId": 4, "startQuestId": 7700401}"#;

        let row: ScheduleOperationRow = serde_json::from_str(row).unwrap();

        assert_eq!((row.success, row.perfect), ([0, 0, 50], None));
        assert_eq!(row.start_quest_id, QuestId(7_700_401));
    }

    #[test]
    fn an_event_reads_its_conditions_and_what_each_answer_brings() {
        let row = r#"{"ENPAIKGELJI": [{"MCKDGIMEPBD": [0, 0, 0, 16], "buffId": 12},
            {"MCKDGIMEPBD": [0, 5, 0, 17]}, {}], "LOONFBHKLPL": 20,
            "PFIIDPJOOHI": [{"param": ["2", ""], "type": "QUEST_SCHEDULE_COND_DAY_TYPE"},
            {"param": ["", ""]}], "eventType": "ChoiceEvent", "priority": 8}"#;

        let row: ScheduleEventRow = serde_json::from_str(row).unwrap();

        assert_eq!((row.id, row.is_fallback), (20, false));
        assert_eq!(row.options[0].buff_id, 12);
        assert_eq!(row.options[1].change, [0, 5, 0, 17]);
        let kinds: Vec<_> = row.conds.iter().map(|cond| cond.kind).collect();
        assert_eq!(kinds, [ScheduleCondType::Schedule, ScheduleCondType::None]);
    }

    #[test]
    fn an_ending_reads_its_thresholds_and_its_quest_variable() {
        let row = r#"{"CFDGLLPFMGM": 3, "GNPCPDONDHO": 1, "HDDOLNDBCGA": "70,70", "LANBKHIAKOJ": 4,
            "MEHJKKIFIDM": [6, 8], "NPKCCDJOGJO": 90, "PBMPMOLNLON": 7701301, "PECCLEKIKHL": 90,
            "priority": 1}"#;

        let row: ScheduleEndingRow = serde_json::from_str(row).unwrap();

        assert_eq!((row.id, row.white, row.black), (4, 90, 90));
        assert_eq!(row.stories, [6, 8]);
        assert_eq!((row.global_var, row.var_value), (7_701_301, 1));
    }
}
