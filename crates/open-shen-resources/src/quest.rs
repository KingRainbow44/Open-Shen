use std::collections::{BTreeMap, BTreeSet};
use std::mem;

use open_shen_types::{ChapterId, DungeonId, MainQuestId, NpcId, PointId, QuestId, SceneId};
use serde::de::DeserializeOwned;
use tracing::warn;

use crate::binout::coop::read_configs;
use crate::binout::quest::{QuestFile, SubQuestRow};
use crate::error::PackError;
use crate::excel::quest::abyss_war::AbyssWarLevelRow;
use crate::excel::quest::anecdote::{
    AnecdoteAreaRow, AnecdoteConstRow, AnecdoteRow, AnecdoteRules, anecdote_rules,
    guide_parent_quest,
};
use crate::excel::quest::assignment::{AssignmentConstRow, AssignmentRules, AssignmentTables};
use crate::excel::quest::bargain::BargainRow;
use crate::excel::quest::check::{QuestCheckBonusRow, QuestCheckRow};
use crate::excel::quest::coop::{CoopPointRow, CoopTables, MainCoopRow};
use crate::excel::quest::daily_task::DailyTaskTables;
use crate::excel::quest::giving::GivingTables;
use crate::excel::quest::glasses_chat::GlassesChatTables;
use crate::excel::quest::holy_soil::HolySoilRegionRow;
use crate::excel::quest::inference::InferenceTables;
use crate::excel::quest::personal_line::PersonalLineRow;
use crate::excel::quest::place::QuestPlaceRow;
use crate::excel::quest::rand_task::{RandTaskLevelRow, RandTaskTables};
use crate::excel::quest::random::{
    RandomElemRow, RandomEntranceRow, RandomQuestRow, RandomTemplateRow,
};
use crate::excel::quest::scenery::SubSceneryRow;
use crate::excel::quest::schedule::{ScheduleOverallRow, ScheduleTables};
use crate::excel::quest::snezhnaya_journal::{SnezhnayaJournalRow, SnezhnayaJournalTables};
use crate::excel::quest::talk::TalkTables;
use crate::excel::quest::{
    AvatarTopicRow, ChapterRow, LogicType, MainQuestRow, QuestEventArchiveRow,
    QuestEventsGivingRow, QuestEventsRow, QuestExec, QuestGlobalVarRow, QuestResCollectionRow,
    QuickLaunchRow, TeaPartyOverallRow, TeaPartyRow, TribalChapterRow,
};
use crate::excel::quest_type::{QuestCondType, QuestContentType, QuestExecType};
use crate::json::{Presence, read_dir, read_rows};
use crate::mode::mode_or_closed;
use crate::pack::PackDir;
use crate::server::daily_task::attendance::{DailyAttendanceConfig, read_attendance};
use crate::server::daily_task::finish_exec::read_finish_execs;
use crate::server::daily_task::pool::read_pool;
use crate::server::quest::accept::{GainItem, QuestAcceptRow};
use crate::server::quest::coop_point::{
    QUEST_COOP_POINT_OVERLAY, hangout_mains, index_quest_points, keep_whole_hangouts,
};
use crate::server::quest::coop_point_end::{POINT_END_OVERLAY, apply_point_ends};
use crate::server::quest::group_var_writer::{GroupVarWriterRow, group_var_writers};
use crate::server::quest::video_key::attach_video_keys;
use crate::table::{MultiTable, Row, Table};

const MAIN_QUEST_EXCEL: &str = "ExcelBinOutput/MainQuestExcelConfigData.json";
const CHAPTER_EXCEL: &str = "ExcelBinOutput/ChapterExcelConfigData.json";
const TRIBAL_CHAPTER_EXCEL: &str = "ExcelBinOutput/TribalQuestChapterExcelConfigData.json";
const GLOBAL_VAR_EXCEL: &str = "ExcelBinOutput/QuestGlobalVarConfigData.json";
const INFERENCE_PAGE_EXCEL: &str = "ExcelBinOutput/InferencePageExcelConfigData.json";
const INFERENCE_WORD_EXCEL: &str = "ExcelBinOutput/InferenceWordExcelConfigData.json";
const INFERENCE_CONCLUSION_EXCEL: &str = "ExcelBinOutput/InferenceConclusionExcelConfigData.json";
const TALK_EXCEL: &str = "ExcelBinOutput/TalkExcelConfigData.json";
const GIVING_EXCEL: &str = "ExcelBinOutput/GivingExcelConfigData.json";
const GIVING_GROUP_EXCEL: &str = "ExcelBinOutput/GivingGroupExcelConfigData.json";
const BARGAIN_EXCEL: &str = "ExcelBinOutput/BargainExcelConfigData.json";
const DAILY_TASK_EXCEL: &str = "ExcelBinOutput/DailyTaskExcelConfigData.json";
const DAILY_TASK_LEVEL_EXCEL: &str = "ExcelBinOutput/DailyTaskLevelExcelConfigData.json";
const DAILY_TASK_REWARD_EXCEL: &str = "ExcelBinOutput/DailyTaskRewardExcelConfigData.json";
const CITY_TASK_OPEN_EXCEL: &str = "ExcelBinOutput/CityTaskOpenExcelConfigData.json";
const RAND_TASK_EXCEL: &str = "ExcelBinOutput/RandTaskExcelConfigData.json";
const RAND_TASK_REWARD_EXCEL: &str = "ExcelBinOutput/RandTaskRewardConfigData.json";
const RAND_TASK_LEVEL_EXCEL: &str = "ExcelBinOutput/RandTaskLevelConfigData.json";
const MAIN_COOP_EXCEL: &str = "ExcelBinOutput/MainCoopExcelConfigData.json";
const COOP_CHAPTER_EXCEL: &str = "ExcelBinOutput/CoopChapterExcelConfigData.json";
const COOP_POINT_EXCEL: &str = "ExcelBinOutput/CoopPointExcelConfigData.json";
const COOP_REWARD_EXCEL: &str = "ExcelBinOutput/CoopRewardExcelConfigData.json";
const COOP_CG_EXCEL: &str = "ExcelBinOutput/CoopCGExcelConfigData.json";
const PERSONAL_LINE_EXCEL: &str = "ExcelBinOutput/PersonalLineExcelConfigData.json";
const RANDOM_ENTRANCE_EXCEL: &str = "ExcelBinOutput/RandomQuestEntranceExcelConfigData.json";
const RANDOM_MAIN_EXCEL: &str = "ExcelBinOutput/RandomMainQuestExcelConfigData.json";
const RANDOM_QUEST_EXCEL: &str = "ExcelBinOutput/RandomQuestExcelConfigData.json";
const RANDOM_TEMPLATE_EXCEL: &str = "ExcelBinOutput/RandomQuestTemplateExcelConfigData.json";
const RANDOM_ELEM_EXCEL: &str = "ExcelBinOutput/RandomQuestElemPoolExcelConfigData.json";
const SUB_SCENERY_EXCEL: &str = "ExcelBinOutput/QuestSubSceneryExcelConfigData.json";
const HOLY_SOIL_REGION_EXCEL: &str = "ExcelBinOutput/HolySoilMapRegionExcelConfigData.json";
const PLACE_EXCEL: &str = "ExcelBinOutput/QuestPlaceConfigData.json";
const ABYSS_WAR_LEVEL_EXCEL: &str = "ExcelBinOutput/QuestAbyssWarLevelExcelConfigData.json";
const RES_COLLECTION_EXCEL: &str = "ExcelBinOutput/QuestResCollectionExcelConfigData.json";
const ANECDOTE_EXCEL: &str = "ExcelBinOutput/AnecdoteExcelConfigData.json";
const ANECDOTE_AREA_EXCEL: &str = "ExcelBinOutput/AnecdoteAreaExcelConfigData.json";
const ANECDOTE_CONST_EXCEL: &str = "ExcelBinOutput/AnecdoteConstExcelConfigData.json";
const CHECK_EXCEL: &str = "ExcelBinOutput/QuestCheckExcelConfigData.json";
const CHECK_BONUS_EXCEL: &str = "ExcelBinOutput/QuestCheckBonusExcelConfigData.json";
const QUICK_LAUNCH_EXCEL: &str = "ExcelBinOutput/QuestQuickLaunchExcelConfigData.json";
const SCHEDULE_BUFF_EXCEL: &str = "ExcelBinOutput/QuestScheduleBuffExcelConfigData.json";
const SCHEDULE_DAY_EXCEL: &str = "ExcelBinOutput/QuestScheduleDayTypeExcelConfigData.json";
const SCHEDULE_EFFECT_EXCEL: &str = "ExcelBinOutput/QuestScheduleStoryEffectExcelConfigData.json";
const SCHEDULE_ENDING_EXCEL: &str = "ExcelBinOutput/QuestScheduleEndingExcelConfigData.json";
const SCHEDULE_EVENT_EXCEL: &str = "ExcelBinOutput/QuestScheduleEventExcelConfigData.json";
const SCHEDULE_OPERATION_EXCEL: &str = "ExcelBinOutput/QuestScheduleOperationExcelConfigData.json";
const SCHEDULE_OVERALL_EXCEL: &str = "ExcelBinOutput/QuestScheduleOverallExcelConfigData.json";
const SCHEDULE_STORY_EXCEL: &str = "ExcelBinOutput/QuestScheduleStoryExcelConfigData.json";
const ASSIGNMENT_EXCEL: &str = "ExcelBinOutput/ReputationSnezQuestExcelConfigData.json";
const ASSIGNMENT_STAGE_EXCEL: &str = "ExcelBinOutput/ReputationSnezStageExcelConfigData.json";
const ASSIGNMENT_CONST_EXCEL: &str = "ExcelBinOutput/ReputationSnezOverallExcelConfigData.json";
const GLASSES_MESSAGE_EXCEL: &str = "ExcelBinOutput/TpsGlassesChatMessageExcelConfigData.json";
const GLASSES_OPTION_EXCEL: &str = "ExcelBinOutput/TpsGlassesChatOptionExcelConfigData.json";
const SHADOW_REALM_EXCEL: &str = "ExcelBinOutput/SnezBookTheGreyExcelConfigData.json";
const SNEZHNAYA_JOURNAL_EXCEL: &str = "ExcelBinOutput/SnezBookOverallExcelConfigData.json";
const AVATAR_TOPIC_EXCEL: &str = "ExcelBinOutput/AvatarEnhanceTopicExcelConfigData.json";
const TEA_PARTY_EXCEL: &str = "ExcelBinOutput/MarionetteTeaTimeQuestExcelConfigData.json";
const TEA_PARTY_OVERALL_EXCEL: &str = "ExcelBinOutput/MarionetteTeaTimeOverallExcelConfigData.json";
const EVENTS_EXCEL: &str = "ExcelBinOutput/QuestEventsConfigData.json";
const EVENTS_GIVING_EXCEL: &str = "ExcelBinOutput/QuestEventsGivingConfigData.json";
const EVENT_ARCHIVE_EXCEL: &str = "ExcelBinOutput/QuestEventArchiveExcelConfigData.json";
const QUEST_DIR: &str = "BinOutput/Quest";
const ACCEPT_OVERLAY: &str = "Server/QuestAccept.json";
const VIDEO_KEY_OVERLAY: &str = "Server/QuestVideoKey.json";
const GROUP_VAR_WRITER_OVERLAY: &str = "Server/GroupQuestVarWriter.json";

/// The quest area: rows plus the lookups built at load.
#[derive(Debug, Default)]
pub struct QuestTables {
    pub mains: Table<MainQuestRow>,
    pub subs: Table<SubQuestRow>,
    pub chapters: Table<ChapterRow>,
    pub tribal_chapters: Table<TribalChapterRow>,
    pub global_vars: Table<QuestGlobalVarRow>,
    pub inference: InferenceTables,
    pub talk: TalkTables,
    pub giving: GivingTables,
    pub bargains: Table<BargainRow>,
    pub daily: DailyTaskTables,
    pub rand_task: RandTaskTables,
    pub coop: CoopTables,
    pub personal_lines: Table<PersonalLineRow>,
    /// An entrance's templates, in file order.
    pub random_entrances: MultiTable<RandomEntranceRow>,
    /// The random templates, keyed by template id.
    pub random_mains: Table<MainQuestRow>,
    pub random_subs: Table<RandomQuestRow>,
    pub random_templates: Table<RandomTemplateRow>,
    pub random_elems: Table<RandomElemRow>,
    /// Keyed by group, in file order. Optional.
    pub group_var_writers: MultiTable<GroupVarWriterRow>,
    pub sub_sceneries: Table<SubSceneryRow>,
    pub holy_soil_regions: Table<HolySoilRegionRow>,
    pub places: Table<QuestPlaceRow>,
    pub abyss_war_levels: Table<AbyssWarLevelRow>,
    pub res_collections: Table<QuestResCollectionRow>,
    pub anecdotes: Table<AnecdoteRow>,
    pub anecdote_areas: Table<AnecdoteAreaRow>,
    /// `ANECDOTE_GUIDE_PARENT_QUEST_ID`: no anecdote opens before this parent quest finishes.
    pub anecdote_guide: Option<MainQuestId>,
    /// `None` closes wishes and the stamp reward.
    pub anecdote_rules: Option<AnecdoteRules>,
    /// Both optional: a pack without them has no quest check.
    pub checks: Table<QuestCheckRow>,
    pub check_bonuses: Table<QuestCheckBonusRow>,
    /// Optional, keyed by the quest the launch accepts.
    pub quick_launches: Table<QuickLaunchRow>,
    /// Optional, keyed by the first step the menu accepts.
    pub avatar_topics: Table<AvatarTopicRow>,
    pub event_archives: Table<QuestEventArchiveRow>,
    pub events: Table<QuestEventsRow>,
    pub schedule: ScheduleTables,
    pub assignments: AssignmentTables,
    pub glasses_chat: GlassesChatTables,
    pub snezhnaya_journal: SnezhnayaJournalTables,
    pub tea_parties: Table<TeaPartyRow>,
    pub tea_party_rules: TeaPartyOverallRow,
    pub events_givings: Table<QuestEventsGivingRow>,
    by_main: BTreeMap<MainQuestId, Vec<QuestId>>,
    by_accept_cond: BTreeMap<(QuestCondType, i64), Vec<QuestId>>,
    post_quests: BTreeMap<QuestId, Vec<QuestId>>,
    quest_var_readers: BTreeMap<MainQuestId, Vec<QuestId>>,
    by_content: BTreeMap<(QuestContentType, i64), Vec<QuestId>>,
    entrances: BTreeMap<MainQuestId, Vec<QuestId>>,
    chapter_begun_by: BTreeMap<MainQuestId, ChapterId>,
    chapter_ended_by: BTreeMap<QuestId, ChapterId>,
    /// Main quests by res collection.
    res_collection_mains: BTreeMap<u32, Vec<MainQuestId>>,
    locked_points: BTreeSet<(SceneId, PointId)>,
    quest_map_layers: BTreeSet<u32>,
    entered_dungeons: BTreeSet<DungeonId>,
    /// Step -> the `(open state, value)` pairs its finish execs write to a lasting state.
    lasting_open_states: BTreeMap<QuestId, Vec<(u32, u32)>>,
    exclusive_npc_quests: BTreeMap<NpcId, BTreeSet<QuestId>>,
    shared_npc_quests: BTreeMap<NpcId, BTreeSet<QuestId>>,
    exclusive_place_quests: BTreeMap<u32, BTreeSet<QuestId>>,
}

impl QuestTables {
    /// Builds every lookup from the rows.
    ///
    /// Sub quests carry their accept data already.
    pub fn new(
        mains: Table<MainQuestRow>,
        subs: Table<SubQuestRow>,
        chapters: Table<ChapterRow>,
        global_vars: Table<QuestGlobalVarRow>,
    ) -> Self {
        let mut tables = Self {
            mains,
            subs,
            chapters,
            global_vars,
            ..Self::default()
        };

        tables.index_subs();
        tables.index_entrances();
        tables.index_chapters();
        tables.index_res_collections();
        tables.index_doors();
        tables.index_map_layers();
        tables.index_occupancy();
        tables.index_lasting_open_states();

        tables
    }

    /// A random template's step rows, lowest id first.
    pub fn random_subs_of(&self, template: MainQuestId) -> Vec<&RandomQuestRow> {
        let of_template = |row: &&RandomQuestRow| row.main == template;
        self.random_subs.iter().filter(of_template).collect()
    }

    /// A pool's sample rows, lowest id first.
    pub fn elem_pool(&self, pool_id: u32) -> Vec<&RandomElemRow> {
        let in_pool = |row: &&RandomElemRow| row.pool_id == pool_id;
        self.random_elems.iter().filter(in_pool).collect()
    }

    /// The main's sub quests, lowest `order` first.
    ///
    /// Empty for an unknown main.
    pub fn subs_of(&self, main: MainQuestId) -> &[QuestId] {
        self.by_main.get(&main).map_or(&[], Vec::as_slice)
    }

    /// Sub quests with an accept cond of `kind` on `param`.
    pub fn accept_candidates(&self, kind: QuestCondType, param: i64) -> &[QuestId] {
        self.by_accept_cond
            .get(&(kind, param))
            .map_or(&[], Vec::as_slice)
    }

    /// Candidates for every type but `PACK_HAVE_ITEM`: any first param.
    pub fn accept_candidates_of(&self, kind: QuestCondType) -> Vec<QuestId> {
        let mut candidates: Vec<QuestId> = self
            .by_accept_cond
            .range((kind, i64::MIN)..=(kind, i64::MAX))
            .flat_map(|(_, quests)| quests.iter().copied())
            .collect();
        candidates.sort_unstable();
        candidates.dedup();

        candidates
    }

    /// Sub quests whose accept cond reads `quest`'s state.
    pub fn post_quests(&self, quest: QuestId) -> &[QuestId] {
        self.post_quests.get(&quest).map_or(&[], Vec::as_slice)
    }

    /// Steps of other mains whose `QUEST_VAR_NOT_EQUAL` accept cond names `main` in `params[2]`.
    pub fn quest_var_readers(&self, main: MainQuestId) -> &[QuestId] {
        self.quest_var_readers.get(&main).map_or(&[], Vec::as_slice)
    }

    /// Steps with a finish or fail content of `kind` on `param`.
    pub fn content_candidates(&self, kind: QuestContentType, param: i64) -> &[QuestId] {
        self.by_content
            .get(&(kind, param))
            .map_or(&[], Vec::as_slice)
    }

    /// The steps a main with no parent record may start from.
    pub fn entrances_of(&self, main: MainQuestId) -> &[QuestId] {
        self.entrances.get(&main).map_or(&[], Vec::as_slice)
    }

    /// The step an ended event's story starts at.
    pub fn event_story_start(&self, row: &QuestEventArchiveRow) -> Option<QuestId> {
        let main = row.mains.first()?;
        self.subs_of(*main).first().copied()
    }

    /// A page may start this step, whatever its accept conds say.
    pub fn page_start_skips_conds(&self, quest: QuestId) -> bool {
        let mut stories = self.event_archives.iter();
        let is_story = stories.any(|row| self.event_story_start(row) == Some(quest));

        is_story || self.starts_from_party_or_schedule(quest)
    }

    /// Only a character topic, the tea party's menu or the schedule page starts this step.
    ///
    /// Not all of these are in `page_start_skips_conds`: a topic's menu checks the accept conds.
    pub fn starts_only_from_page(&self, quest: QuestId) -> bool {
        self.avatar_topics.contains(quest) || self.starts_from_party_or_schedule(quest)
    }

    fn starts_from_party_or_schedule(&self, quest: QuestId) -> bool {
        let tea_party = self
            .tea_parties
            .iter()
            .any(|row| row.start_quest_id == quest);

        tea_party || self.schedule.starts(quest)
    }

    /// The chapter whose `beginQuestId` belongs to `main`.
    pub fn chapter_begun_by(&self, main: MainQuestId) -> Option<ChapterId> {
        self.chapter_begun_by.get(&main).copied()
    }

    /// Ascending.
    pub fn mains_of_res_collection(&self, collection: u32) -> &[MainQuestId] {
        self.res_collection_mains
            .get(&collection)
            .map_or(&[], Vec::as_slice)
    }

    pub fn chapter_ended_by(&self, quest: QuestId) -> Option<ChapterId> {
        self.chapter_ended_by.get(&quest).copied()
    }

    /// Some step's begin, finish or fail exec is a `QUEST_EXEC_LOCK_POINT` naming the point.
    pub fn locks_point(&self, scene: SceneId, point: PointId) -> bool {
        self.locked_points.contains(&(scene, point))
    }

    /// Some step's begin, finish or fail exec unlocks or relocks the map layer.
    pub fn sets_map_layer(&self, layer: u32) -> bool {
        self.quest_map_layers.contains(&layer)
    }

    /// By step, its finish execs' writes to the states every quest exec gives one non-zero value.
    pub fn lasting_open_states(&self) -> impl Iterator<Item = (QuestId, &[(u32, u32)])> {
        let states = self.lasting_open_states.iter();
        states.map(|(quest, writes)| (*quest, writes.as_slice()))
    }

    /// Empty for a step that writes no lasting open state.
    pub fn lasting_open_states_of(&self, quest: QuestId) -> &[(u32, u32)] {
        self.lasting_open_states
            .get(&quest)
            .map_or(&[], Vec::as_slice)
    }

    /// The lowest `order` of a `finishParent` step whose finish doesn't `ROLLBACK_QUEST`.
    pub fn first_end_order(&self, main: MainQuestId) -> Option<u32> {
        let rolls_back = |row: &SubQuestRow| {
            let rollback =
                |exec: &QuestExec| exec.kind.known() == Some(QuestExecType::RollbackQuest);
            row.finish_exec.iter().any(rollback)
        };

        self.subs_of(main)
            .iter()
            .filter_map(|quest| self.subs.get(*quest))
            .find(|row| row.finish_parent && !rolls_back(row))
            .map(|row| row.order)
    }

    /// The global var a main counts its progress in: the one its steps set to the most values.
    ///
    /// None while no step sets one var to two values.
    pub fn progress_var(&self, main: MainQuestId) -> Option<u32> {
        let mut values: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
        let steps = self.subs_of(main).iter();
        for exec in steps
            .filter_map(|quest| self.subs.get(*quest))
            .flat_map(|row| &row.finish_exec)
        {
            let [vars, set, ..] = exec.params.as_slice() else {
                continue;
            };
            if exec.kind.known() != Some(QuestExecType::SetQuestGlobalVar) {
                continue;
            }

            for (var, value) in vars.split(',').zip(set.split(',')) {
                values.entry(var).or_default().insert(value);
            }
        }

        let (var, values) = values.iter().max_by_key(|(_, values)| values.len())?;

        if values.len() > 1 {
            var.parse().ok()
        } else {
            None
        }
    }

    /// Some step finishes on a `QUEST_CONTENT_ENTER_DUNGEON` of the dungeon.
    pub fn enters_dungeon(&self, dungeon: DungeonId) -> bool {
        self.entered_dungeons.contains(&dungeon)
    }

    /// The fixed quests listing `npc` as exclusive.
    pub fn exclusive_npc_quests(&self, npc: NpcId) -> impl Iterator<Item = QuestId> + '_ {
        self.exclusive_npc_quests
            .get(&npc)
            .into_iter()
            .flatten()
            .copied()
    }

    /// The quests sharing the npc.
    pub fn shared_npc_quests(&self, npc: NpcId) -> impl Iterator<Item = QuestId> + '_ {
        self.shared_npc_quests
            .get(&npc)
            .into_iter()
            .flatten()
            .copied()
    }

    /// The fixed quests listing the place as exclusive.
    pub fn exclusive_place_quests(&self, place: u32) -> impl Iterator<Item = QuestId> + '_ {
        self.exclusive_place_quests
            .get(&place)
            .into_iter()
            .flatten()
            .copied()
    }

    fn index_occupancy(&mut self) {
        for sub in self.subs.iter() {
            for npc in &sub.exclusive_npc_list {
                let quests = self.exclusive_npc_quests.entry(*npc).or_default();
                quests.insert(sub.id);
            }

            for npc in &sub.shared_npc_list {
                self.shared_npc_quests
                    .entry(*npc)
                    .or_default()
                    .insert(sub.id);
            }

            for place in &sub.exclusive_place_list {
                let quests = self.exclusive_place_quests.entry(*place).or_default();
                quests.insert(sub.id);
            }
        }
    }

    /// A post quest needs a state cond with two params.
    fn index_subs(&mut self) {
        let mut by_main: BTreeMap<MainQuestId, Vec<(u32, QuestId)>> = BTreeMap::new();
        for sub in self.subs.iter() {
            by_main
                .entry(sub.main)
                .or_default()
                .push((sub.order, sub.id));
            for content in sub.finish_cond.iter().chain(&sub.fail_cond) {
                let Some(kind) = content.kind.known() else {
                    continue;
                };
                let first = content.params.first().copied().unwrap_or(0);
                self.by_content
                    .entry((kind, first))
                    .or_default()
                    .push(sub.id);
            }

            let Some(accept) = &sub.accept else {
                continue;
            };

            for cond in &accept.conds {
                let Some(kind) = cond.kind.known() else {
                    continue;
                };

                let first = cond.params.first().copied().unwrap_or(0);
                self.by_accept_cond
                    .entry((kind, first))
                    .or_default()
                    .push(sub.id);

                let named = cond.named_parent().filter(|&parent| parent != sub.main);
                if let (QuestCondType::QuestVarNotEqual, Some(parent)) = (kind, named) {
                    self.quest_var_readers
                        .entry(parent)
                        .or_default()
                        .push(sub.id);
                }

                let waits_on_state = reads_state(kind);
                let Ok(before) = u32::try_from(first) else {
                    continue;
                };

                if waits_on_state && cond.params.len() > 1 && self.subs.contains(QuestId(before)) {
                    self.post_quests
                        .entry(QuestId(before))
                        .or_default()
                        .push(sub.id);
                }
            }
        }

        for (main, mut subs) in by_main {
            subs.sort_unstable();
            self.by_main
                .insert(main, subs.into_iter().map(|(_, id)| id).collect());
        }

        for list in self
            .by_accept_cond
            .values_mut()
            .chain(self.post_quests.values_mut())
            .chain(self.quest_var_readers.values_mut())
            .chain(self.by_content.values_mut())
        {
            list.dedup();
        }
    }

    /// A step whose state cond names a sibling is not an entrance.
    ///
    /// One naming another main is.
    fn index_entrances(&mut self) {
        for sub in self.subs.iter() {
            let Some(accept) = &sub.accept else {
                continue;
            };

            let mut driven = false;
            let mut entrance = false;
            for cond in &accept.conds {
                if !cond.kind.known().is_some_and(reads_state) {
                    continue;
                }

                driven = true;

                let before = cond.params.first().copied().unwrap_or(0);
                let before = u32::try_from(before)
                    .ok()
                    .and_then(|id| self.subs.get(QuestId(id)));
                if before.is_some_and(|before| before.main != sub.main) {
                    entrance = true;
                }
            }

            if entrance || !driven {
                self.entrances.entry(sub.main).or_default().push(sub.id);
            }
        }
    }

    /// `LOCK_POINT` params are a scene and a `,` list of its points: `["3", "1286,1287"]`.
    fn index_doors(&mut self) {
        for sub in self.subs.iter() {
            let begin = sub.accept.iter().flat_map(|accept| &accept.begin_exec);
            for exec in sub.finish_exec.iter().chain(&sub.fail_exec).chain(begin) {
                let locks = matches!(exec.kind.known(), Some(QuestExecType::LockPoint));
                let scene = exec.params.first().and_then(|scene| scene.parse().ok());
                let (true, Some(scene), Some(points)) = (locks, scene, exec.params.get(1)) else {
                    continue;
                };

                for point in points.split(',').filter_map(|point| point.parse().ok()) {
                    self.locked_points.insert((SceneId(scene), PointId(point)));
                }
            }

            for content in &sub.finish_cond {
                let enters = matches!(content.kind.known(), Some(QuestContentType::EnterDungeon));
                let dungeon = content.params.first().copied().map(u32::try_from);
                if let (true, Some(Ok(dungeon))) = (enters, dungeon) {
                    self.entered_dungeons.insert(DungeonId(dungeon));
                }
            }
        }
    }

    fn index_lasting_open_states(&mut self) {
        let mut written: BTreeMap<u32, BTreeSet<u32>> = BTreeMap::new();
        for sub in self.subs.iter() {
            let begin = sub.accept.iter().flat_map(|accept| &accept.begin_exec);
            for exec in sub.finish_exec.iter().chain(&sub.fail_exec).chain(begin) {
                for (id, value) in open_state_writes(exec) {
                    written.entry(id).or_default().insert(value);
                }
            }
        }

        let lasting = |id: u32| written[&id].len() == 1 && !written[&id].contains(&0);
        for sub in self.subs.iter() {
            let writes: Vec<_> = sub
                .finish_exec
                .iter()
                .flat_map(open_state_writes)
                .filter(|&(id, _)| lasting(id))
                .collect();
            if !writes.is_empty() {
                self.lasting_open_states.insert(sub.id, writes);
            }
        }
    }

    /// `SET_MAP_LAYER_UNLOCK_STATE` params are a `;` list of layers and the state.
    fn index_map_layers(&mut self) {
        for sub in self.subs.iter() {
            let begin = sub.accept.iter().flat_map(|accept| &accept.begin_exec);
            for exec in sub.finish_exec.iter().chain(&sub.fail_exec).chain(begin) {
                let sets = exec.kind.known() == Some(QuestExecType::SetMapLayerUnlockState);
                let (true, Some(layers)) = (sets, exec.params.first()) else {
                    continue;
                };

                let layers = layers
                    .split(';')
                    .filter_map(|layer| layer.parse::<u32>().ok());
                self.quest_map_layers.extend(layers);
            }
        }
    }

    fn index_res_collections(&mut self) {
        for main in self.mains.iter().filter(|main| main.res_id != 0) {
            self.res_collection_mains
                .entry(main.res_id)
                .or_default()
                .push(main.id);
        }
    }

    fn index_chapters(&mut self) {
        for chapter in self.chapters.iter() {
            if let Some(begin) = self.subs.get(chapter.begin_quest_id) {
                self.chapter_begun_by.insert(begin.main, chapter.id);
            }
            if chapter.end_quest_id.0 != 0 {
                self.chapter_ended_by
                    .insert(chapter.end_quest_id, chapter.id);
            }
        }
    }

    pub(crate) fn load(pack: &PackDir) -> Result<Self, Vec<PackError>> {
        let mut errors = Vec::new();
        let mains = read_mains(pack, &mut errors);
        let chapters = read_table(pack, CHAPTER_EXCEL, &mut errors);
        let tribal_chapters = read_table(pack, TRIBAL_CHAPTER_EXCEL, &mut errors);
        let global_vars = read_table(pack, GLOBAL_VAR_EXCEL, &mut errors);
        let inference = InferenceTables::new(
            read_table(pack, INFERENCE_PAGE_EXCEL, &mut errors),
            read_table(pack, INFERENCE_WORD_EXCEL, &mut errors),
            read_table(pack, INFERENCE_CONCLUSION_EXCEL, &mut errors),
        );
        let talk = TalkTables::new(read_table(pack, TALK_EXCEL, &mut errors));
        let giving = GivingTables {
            givings: read_table(pack, GIVING_EXCEL, &mut errors),
            groups: read_table(pack, GIVING_GROUP_EXCEL, &mut errors),
        };

        let bargains = read_table(pack, BARGAIN_EXCEL, &mut errors);
        let daily = read_daily(pack, &mut errors);
        let rand_task = read_rand_task(pack, &mut errors);
        let mut coop = read_coop(pack, &mut errors);

        let personal_lines = read_table(pack, PERSONAL_LINE_EXCEL, &mut errors);
        let random_entrances = MultiTable::from_rows(
            RANDOM_ENTRANCE_EXCEL,
            read_list(pack, RANDOM_ENTRANCE_EXCEL, &mut errors),
        );
        let random_mains = read_table(pack, RANDOM_MAIN_EXCEL, &mut errors);
        let random_subs = read_table(pack, RANDOM_QUEST_EXCEL, &mut errors);
        let random_templates = read_table(pack, RANDOM_TEMPLATE_EXCEL, &mut errors);
        let random_elems = read_table(pack, RANDOM_ELEM_EXCEL, &mut errors);
        let sub_sceneries = read_table(pack, SUB_SCENERY_EXCEL, &mut errors);
        let holy_soil_regions = read_table(pack, HOLY_SOIL_REGION_EXCEL, &mut errors);
        let places = read_table_as(pack, PLACE_EXCEL, Presence::Optional, &mut errors);
        let abyss_war_levels =
            read_table_as(pack, ABYSS_WAR_LEVEL_EXCEL, Presence::Optional, &mut errors);
        let res_collections =
            read_table_as(pack, RES_COLLECTION_EXCEL, Presence::Optional, &mut errors);
        let anecdotes = read_table_as(pack, ANECDOTE_EXCEL, Presence::Optional, &mut errors);
        let anecdote_areas =
            read_table_as(pack, ANECDOTE_AREA_EXCEL, Presence::Optional, &mut errors);
        let anecdote_consts: Vec<AnecdoteConstRow> =
            read_rows(pack, ANECDOTE_CONST_EXCEL, Presence::Optional).unwrap_or_else(|error| {
                errors.push(error);
                Vec::new()
            });

        let checks = read_table_as(pack, CHECK_EXCEL, Presence::Optional, &mut errors);
        let check_bonuses = read_table_as(pack, CHECK_BONUS_EXCEL, Presence::Optional, &mut errors);
        let schedule = read_mode(pack, "the quest schedule page", read_schedule);
        let assignments = read_mode(pack, "the Tsaritsa's assignments", read_assignments);
        let glasses_chat = read_mode(pack, "the glasses' chat", |pack, errors| {
            GlassesChatTables {
                messages: read_table_as(pack, GLASSES_MESSAGE_EXCEL, Presence::Optional, errors),
                options: read_table_as(pack, GLASSES_OPTION_EXCEL, Presence::Optional, errors),
            }
        });
        let snezhnaya_journal = read_mode(pack, "the Snezhnaya journal", read_journal);
        let (tea_parties, tea_party_rules) = read_mode(pack, "the tea party", read_tea_parties);
        let (events, events_givings, event_archives) =
            read_mode(pack, "the clue and evidence book", |pack, errors| {
                (
                    read_table_as(pack, EVENTS_EXCEL, Presence::Optional, errors),
                    read_table_as(pack, EVENTS_GIVING_EXCEL, Presence::Optional, errors),
                    read_table_as(pack, EVENT_ARCHIVE_EXCEL, Presence::Optional, errors),
                )
            });
        let quick_launches =
            read_table_as(pack, QUICK_LAUNCH_EXCEL, Presence::Optional, &mut errors);
        let avatar_topics =
            read_table_as(pack, AVATAR_TOPIC_EXCEL, Presence::Optional, &mut errors);
        let group_var_writers = read_rows(pack, GROUP_VAR_WRITER_OVERLAY, Presence::Optional)
            .and_then(|rows| group_var_writers(GROUP_VAR_WRITER_OVERLAY, rows))
            .unwrap_or_else(|error| {
                errors.push(error);
                MultiTable::default()
            });

        let subs = read_sub_quests(pack, &mut errors);

        let hangouts = hangout_mains(&mains, &coop.mains);
        keep_whole_hangouts(&mut coop.quest_points, &subs, &hangouts);

        if errors.is_empty() {
            Ok(Self {
                inference,
                talk,
                giving,
                bargains,
                daily,
                rand_task,
                coop,
                personal_lines,
                random_entrances,
                random_mains,
                random_subs,
                random_templates,
                random_elems,
                tribal_chapters,
                group_var_writers,
                sub_sceneries,
                holy_soil_regions,
                places,
                abyss_war_levels,
                res_collections,
                anecdotes,
                anecdote_areas,
                anecdote_guide: guide_parent_quest(&anecdote_consts),
                anecdote_rules: anecdote_rules(&anecdote_consts),
                checks,
                check_bonuses,
                quick_launches,
                avatar_topics,
                event_archives,
                events,
                schedule,
                assignments,
                glasses_chat,
                snezhnaya_journal,
                tea_parties,
                tea_party_rules,
                events_givings,
                ..Self::new(mains, subs, chapters, global_vars)
            })
        } else {
            Err(errors)
        }
    }

    pub(crate) fn row_counts(&self) -> Vec<usize> {
        vec![
            self.mains.len(),
            self.subs.len(),
            self.chapters.len(),
            self.tribal_chapters.len(),
            self.global_vars.len(),
            self.inference.pages.len(),
            self.inference.words.len(),
            self.inference.conclusions.len(),
            self.talk.talks.len(),
            self.giving.givings.len(),
            self.giving.groups.len(),
            self.bargains.len(),
            self.daily.tasks.len(),
            self.daily.levels.len(),
            self.daily.rewards.len(),
            self.daily.cities.len(),
            self.daily.pool.len(),
            self.rand_task.tasks.len(),
            self.rand_task.rewards.len(),
            self.coop.mains.len(),
            self.coop.chapters.len(),
            self.coop.points.len(),
            self.coop.rewards.len(),
            self.coop.cgs.len(),
            self.personal_lines.len(),
            self.random_entrances.len(),
            self.random_mains.len(),
            self.random_subs.len(),
            self.random_templates.len(),
            self.random_elems.len(),
            self.group_var_writers.len(),
            self.sub_sceneries.len(),
            self.holy_soil_regions.len(),
            self.places.len(),
            self.abyss_war_levels.len(),
            self.res_collections.len(),
            self.anecdotes.len(),
            self.anecdote_areas.len(),
            self.checks.len(),
            self.check_bonuses.len(),
            self.quick_launches.len(),
            self.avatar_topics.len(),
            self.event_archives.len(),
            self.events.len(),
            self.schedule.events.len(),
            self.tea_parties.len(),
            self.events_givings.len(),
        ]
    }
}

fn read_table<R: Row + DeserializeOwned>(
    pack: &PackDir,
    path: &str,
    errors: &mut Vec<PackError>,
) -> Table<R> {
    read_table_as(pack, path, Presence::Required, errors)
}

fn read_table_as<R: Row + DeserializeOwned>(
    pack: &PackDir,
    path: &str,
    presence: Presence,
    errors: &mut Vec<PackError>,
) -> Table<R> {
    read_rows(pack, path, presence)
        .and_then(|rows| Table::from_rows(path, rows))
        .unwrap_or_else(|error| {
            errors.push(error);
            Table::default()
        })
}

fn read_daily(pack: &PackDir, errors: &mut Vec<PackError>) -> DailyTaskTables {
    DailyTaskTables {
        tasks: read_table(pack, DAILY_TASK_EXCEL, errors),
        levels: read_table(pack, DAILY_TASK_LEVEL_EXCEL, errors),
        rewards: read_table(pack, DAILY_TASK_REWARD_EXCEL, errors),
        cities: read_list(pack, CITY_TASK_OPEN_EXCEL, errors),
        attendance: read_attendance(pack).unwrap_or_else(|error| {
            errors.push(error);
            DailyAttendanceConfig::default()
        }),
        pool: read_pool(pack).unwrap_or_else(|error| {
            errors.push(error);
            Table::default()
        }),
        finish_execs: read_finish_execs(pack).unwrap_or_else(|error| {
            errors.push(error);
            Table::default()
        }),
    }
}

fn read_rand_task(pack: &PackDir, errors: &mut Vec<PackError>) -> RandTaskTables {
    let mut levels: Vec<RandTaskLevelRow> = read_list(pack, RAND_TASK_LEVEL_EXCEL, errors);
    levels.sort_by_key(|band| band.min_zone_level);

    RandTaskTables {
        tasks: read_table(pack, RAND_TASK_EXCEL, errors),
        rewards: read_table(pack, RAND_TASK_REWARD_EXCEL, errors),
        levels,
    }
}

/// Reads an optional mode's tables, any error of theirs closing the mode alone.
fn read_mode<T: Default>(
    pack: &PackDir,
    mode: &str,
    read: impl FnOnce(&PackDir, &mut Vec<PackError>) -> T,
) -> T {
    let mut errors = Vec::new();
    let tables = read(pack, &mut errors);

    mode_or_closed(pack, mode, tables, &errors)
}

fn read_assignments(pack: &PackDir, errors: &mut Vec<PackError>) -> AssignmentTables {
    let consts: Vec<AssignmentConstRow> =
        read_rows(pack, ASSIGNMENT_CONST_EXCEL, Presence::Optional).unwrap_or_else(|error| {
            errors.push(error);
            Vec::new()
        });

    AssignmentTables {
        quests: read_table_as(pack, ASSIGNMENT_EXCEL, Presence::Optional, errors),
        stages: read_table_as(pack, ASSIGNMENT_STAGE_EXCEL, Presence::Optional, errors),
        rules: AssignmentRules::from_rows(&consts),
    }
}

fn read_journal(pack: &PackDir, errors: &mut Vec<PackError>) -> SnezhnayaJournalTables {
    let overall: Vec<SnezhnayaJournalRow> =
        read_rows(pack, SNEZHNAYA_JOURNAL_EXCEL, Presence::Optional).unwrap_or_else(|error| {
            errors.push(error);
            Vec::new()
        });

    SnezhnayaJournalTables {
        shadow_realms: read_table_as(pack, SHADOW_REALM_EXCEL, Presence::Optional, errors),
        wingdrops: overall.into_iter().flat_map(|row| row.wingdrops).collect(),
    }
}

fn read_tea_parties(
    pack: &PackDir,
    errors: &mut Vec<PackError>,
) -> (Table<TeaPartyRow>, TeaPartyOverallRow) {
    let rules: Vec<TeaPartyOverallRow> =
        read_rows(pack, TEA_PARTY_OVERALL_EXCEL, Presence::Optional).unwrap_or_else(|error| {
            errors.push(error);
            Vec::new()
        });
    let parties = read_table_as(pack, TEA_PARTY_EXCEL, Presence::Optional, errors);

    (parties, rules.into_iter().next().unwrap_or_default())
}

/// A pack without the tables leaves the schedule page shut.
fn read_schedule(pack: &PackDir, errors: &mut Vec<PackError>) -> ScheduleTables {
    let overall: Vec<ScheduleOverallRow> =
        read_rows(pack, SCHEDULE_OVERALL_EXCEL, Presence::Optional).unwrap_or_else(|error| {
            errors.push(error);
            Vec::new()
        });

    ScheduleTables {
        overall: overall.into_iter().next().unwrap_or_default(),
        days: read_table_as(pack, SCHEDULE_DAY_EXCEL, Presence::Optional, errors),
        operations: read_table_as(pack, SCHEDULE_OPERATION_EXCEL, Presence::Optional, errors),
        buffs: read_table_as(pack, SCHEDULE_BUFF_EXCEL, Presence::Optional, errors),
        events: read_table_as(pack, SCHEDULE_EVENT_EXCEL, Presence::Optional, errors),
        stories: read_table_as(pack, SCHEDULE_STORY_EXCEL, Presence::Optional, errors),
        story_effects: read_table_as(pack, SCHEDULE_EFFECT_EXCEL, Presence::Optional, errors),
        endings: read_table_as(pack, SCHEDULE_ENDING_EXCEL, Presence::Optional, errors),
    }
}

fn read_coop(pack: &PackDir, errors: &mut Vec<PackError>) -> CoopTables {
    let mains: Table<MainCoopRow> = read_table(pack, MAIN_COOP_EXCEL, errors);
    let configs = read_configs(pack, mains.iter().map(|main| main.id), errors);
    let points = read_points(pack, errors);

    CoopTables {
        mains,
        chapters: read_table(pack, COOP_CHAPTER_EXCEL, errors),
        quest_points: read_quest_points(pack, &points, errors),
        points,
        rewards: read_table(pack, COOP_REWARD_EXCEL, errors),
        cgs: read_table_as(pack, COOP_CG_EXCEL, Presence::Optional, errors),
        configs,
    }
}

/// Every sub quest under the quest folder, with the accept overlay attached.
fn read_sub_quests(pack: &PackDir, errors: &mut Vec<PackError>) -> Table<SubQuestRow> {
    let mut subs = Vec::new();
    match read_dir::<QuestFile>(pack, QUEST_DIR) {
        Ok(files) => subs.extend(files.into_iter().flat_map(|(_, file)| file.sub_quests)),
        Err(dir_errors) => errors.extend(dir_errors),
    }

    match read_rows(pack, ACCEPT_OVERLAY, Presence::Optional) {
        Ok(rows) => {
            if let Err(error) = attach_accept(&mut subs, rows) {
                errors.push(error);
            }
        }
        Err(error) => errors.push(error),
    }

    Table::from_rows(QUEST_DIR, subs).unwrap_or_else(|error| {
        errors.push(error);
        Table::default()
    })
}

/// The coop point excel with each `Server/CoopPointEnd.json` row's ends written on.
fn read_points(pack: &PackDir, errors: &mut Vec<PackError>) -> Table<CoopPointRow> {
    let merged = read_rows(pack, COOP_POINT_EXCEL, Presence::Required).and_then(|mut points| {
        let ends = read_rows(pack, POINT_END_OVERLAY, Presence::Optional)?;
        apply_point_ends(POINT_END_OVERLAY, &mut points, ends)?;

        Table::from_rows(COOP_POINT_EXCEL, points)
    });

    merged.unwrap_or_else(|error| {
        errors.push(error);
        Table::default()
    })
}

fn read_quest_points(
    pack: &PackDir,
    points: &Table<CoopPointRow>,
    errors: &mut Vec<PackError>,
) -> BTreeMap<QuestId, Vec<u32>> {
    let rows = read_rows(pack, QUEST_COOP_POINT_OVERLAY, Presence::Optional);
    let indexed = rows.and_then(|rows| index_quest_points(QUEST_COOP_POINT_OVERLAY, points, rows));

    indexed.unwrap_or_else(|error| {
        errors.push(error);
        BTreeMap::new()
    })
}

/// The main quest excel with each `Server/QuestVideoKey.json` key written onto its row.
fn read_mains(pack: &PackDir, errors: &mut Vec<PackError>) -> Table<MainQuestRow> {
    let mut mains: Vec<MainQuestRow> = read_list(pack, MAIN_QUEST_EXCEL, errors);
    let keyed = read_rows(pack, VIDEO_KEY_OVERLAY, Presence::Optional)
        .and_then(|rows| attach_video_keys(VIDEO_KEY_OVERLAY, &mut mains, rows));
    errors.extend(keyed.err());

    Table::from_rows(MAIN_QUEST_EXCEL, mains).unwrap_or_else(|error| {
        errors.push(error);
        Table::default()
    })
}

fn read_list<R: DeserializeOwned>(
    pack: &PackDir,
    path: &str,
    errors: &mut Vec<PackError>,
) -> Vec<R> {
    read_rows(pack, path, Presence::Required).unwrap_or_else(|error| {
        errors.push(error);
        Vec::new()
    })
}

/// A repeated `subId` fails the load.
///
/// A row for a sub quest the binout lacks only warns.
fn attach_accept(subs: &mut [SubQuestRow], rows: Vec<QuestAcceptRow>) -> Result<(), PackError> {
    let mut by_id: BTreeMap<QuestId, usize> = BTreeMap::new();
    for (index, sub) in subs.iter().enumerate() {
        by_id.insert(sub.id, index);
    }

    let mut seen = BTreeSet::new();
    let mut orphans = 0;
    for (row, mut accept) in rows.into_iter().enumerate() {
        let (finish_comb, fail_comb) = (accept.finish_cond_comb, accept.fail_cond_comb);
        let refresh_single_mode_only = accept.is_refresh_single_mode_only;
        let gain_items = accept.gain_items.iter().map(GainItem::to_count).collect();
        let finish_exec = mem::take(&mut accept.finish_exec);

        if let Some(&index) = by_id.get(&accept.sub_id) {
            fill_npc_lists(&mut subs[index], &accept);
        }

        let (id, data) = accept.into_data();
        if !seen.insert(id) {
            return Err(PackError::DuplicateKey {
                path: ACCEPT_OVERLAY.to_owned(),
                row,
                key: id.to_string(),
            });
        }

        let Some(&index) = by_id.get(&id) else {
            orphans += 1;
            continue;
        };

        let sub = &mut subs[index];
        sub.accept = Some(data);
        sub.is_refresh_single_mode_only = refresh_single_mode_only;
        if sub.gain_items.is_empty() {
            sub.gain_items = gain_items;
        }

        fill_comb(&mut sub.finish_cond_comb, finish_comb);
        fill_comb(&mut sub.fail_cond_comb, fail_comb);
        append_finish_execs(&mut sub.finish_exec, finish_exec);
    }

    if orphans > 0 {
        warn!("{ACCEPT_OVERLAY}: {orphans} rows name sub quests the binout lacks");
    }

    Ok(())
}

/// The overlay's lists and priority land together, only on a sub quest listing no NPC or place.
fn fill_npc_lists(sub: &mut SubQuestRow, overlay: &QuestAcceptRow) {
    let listed = !sub.exclusive_npc_list.is_empty()
        || !sub.shared_npc_list.is_empty()
        || !sub.exclusive_place_list.is_empty();
    if listed {
        return;
    }

    sub.exclusive_npc_list
        .clone_from(&overlay.exclusive_npc_list);
    sub.shared_npc_list.clone_from(&overlay.shared_npc_list);
    sub.exclusive_place_list
        .clone_from(&overlay.exclusive_place_list);
    sub.exclusive_npc_priority = overlay.exclusive_npc_priority;
}

/// `["2", "1"]` for one state, `["6310,6309", "1,0"]` for a batch; a bad exec writes nothing.
fn open_state_writes(exec: &QuestExec) -> Vec<(u32, u32)> {
    let opens = matches!(
        exec.kind.known(),
        Some(
            QuestExecType::SetOpenState
                | QuestExecType::SetOpenStateV2
                | QuestExecType::BatchSetOpenState
        )
    );
    let list = |index: usize| -> Option<Vec<u32>> {
        let raw = exec.params.get(index)?;
        raw.split(',').map(|piece| piece.parse().ok()).collect()
    };

    match (opens, list(0), list(1)) {
        (true, Some(ids), Some(values)) if ids.len() == values.len() => {
            ids.into_iter().zip(values).collect()
        }
        _ => Vec::new(),
    }
}

/// After the binout's own, minus any it holds already, so a restated list never runs twice.
fn append_finish_execs(own: &mut Vec<QuestExec>, overlay: Vec<QuestExec>) {
    let binout = own.len();
    for exec in overlay {
        if !own[..binout].contains(&exec) {
            own.push(exec);
        }
    }
}

/// A cond whose first param is a quest it waits on the state of.
fn reads_state(kind: QuestCondType) -> bool {
    matches!(
        kind,
        QuestCondType::StateEqual
            | QuestCondType::StateNotEqual
            | QuestCondType::QuestStateNotEqual
            | QuestCondType::StateInterval
    )
}

fn fill_comb(comb: &mut LogicType, seeded: LogicType) {
    if *comb == LogicType::None {
        *comb = seeded;
    }
}

#[cfg(test)]
mod tests {
    use open_shen_types::{ItemCount, ItemId, QuestId};
    use serde::de::IgnoredAny;

    use super::*;
    use crate::excel::quest::{QuestCond, QuestContent};
    use crate::excel::quest_type::TypeName;
    use crate::server::quest::accept::{AcceptData, OverlaySource};

    fn cond(kind: QuestCondType, params: &[i64]) -> QuestCond {
        QuestCond {
            kind: TypeName::Known(kind),
            params: params.to_vec(),
            ..QuestCond::default()
        }
    }

    fn sub(id: u32, main: u32, order: u32, conds: Vec<QuestCond>) -> SubQuestRow {
        SubQuestRow {
            id: QuestId(id),
            main: MainQuestId(main),
            order,
            accept: Some(AcceptData {
                cond_comb: Default::default(),
                conds,
                begin_exec: Vec::new(),
                source: OverlaySource::FanSeed,
            }),
            ..SubQuestRow::default()
        }
    }

    fn tables(subs: Vec<SubQuestRow>, chapters: Vec<ChapterRow>) -> QuestTables {
        QuestTables::new(
            Table::default(),
            Table::from_rows("subs", subs).unwrap(),
            Table::from_rows("chapters", chapters).unwrap(),
            Table::default(),
        )
    }

    #[test]
    fn subs_of_lists_a_main_by_order() {
        let tables = tables(
            vec![
                sub(35101, 351, 4, vec![]),
                sub(35104, 351, 1, vec![]),
                sub(35100, 351, 2, vec![]),
                sub(35200, 352, 1, vec![]),
            ],
            vec![],
        );

        assert_eq!(
            tables.subs_of(MainQuestId(351)),
            [QuestId(35104), QuestId(35100), QuestId(35101)]
        );
        assert!(tables.subs_of(MainQuestId(999)).is_empty());
    }

    fn exec(kind: QuestExecType, params: [&str; 2]) -> QuestExec {
        QuestExec {
            kind: TypeName::Known(kind),
            params: params.map(Into::into).to_vec(),
        }
    }

    #[test]
    fn a_lasting_open_state_is_one_every_quest_exec_writes_with_the_same_non_zero_value() {
        let mut opens = sub(100, 1, 1, vec![]);
        opens.finish_exec = vec![
            exec(QuestExecType::SetOpenState, ["1", "1"]),
            exec(QuestExecType::BatchSetOpenState, ["2,6303,6001", "1,1,1"]),
            exec(QuestExecType::SetOpenStateV2, ["7", "0"]),
        ];

        let mut again = sub(101, 1, 2, vec![]);
        again.finish_exec = vec![exec(QuestExecType::SetOpenStateV2, ["2", "1"])];
        again.fail_exec = vec![exec(QuestExecType::SetOpenStateV2, ["6303", "0"])];

        let mut other_value = sub(200, 2, 1, vec![]);
        other_value.finish_exec = vec![exec(QuestExecType::SetOpenStateV2, ["6001", "2"])];

        let tables = tables(vec![opens, again, other_value], vec![]);

        let lasting: Vec<_> = tables.lasting_open_states().collect();
        let first: &[(u32, u32)] = &[(1, 1), (2, 1)];
        assert_eq!(
            lasting,
            [(QuestId(100), first), (QuestId(101), &[(2, 1)][..])]
        );
        assert!(tables.lasting_open_states_of(QuestId(200)).is_empty());
    }

    #[test]
    fn a_main_counts_its_progress_in_the_global_var_its_steps_set_most() {
        let sets = |id, main, vars, values| {
            let mut step = sub(id, main, 1, vec![]);
            step.finish_exec = vec![exec(QuestExecType::SetQuestGlobalVar, [vars, values])];

            step
        };
        let steps = vec![
            sets(100, 1, "9001", "2"),
            sets(101, 1, "9002,9001", "1,3"),
            sets(102, 1, "9002", "0"),
            sets(103, 1, "9001", "4"),
            sets(200, 2, "9003", "1"),
        ];

        let tables = tables(steps, vec![]);

        assert_eq!(tables.progress_var(MainQuestId(1)), Some(9001));
        assert_eq!(tables.progress_var(MainQuestId(2)), None);
    }

    #[test]
    fn the_first_end_of_a_main_skips_an_end_whose_finish_rolls_back() {
        let mut rolls_back = sub(100, 1, 1, vec![]);
        rolls_back.finish_parent = true;
        rolls_back.finish_exec = vec![exec(QuestExecType::RollbackQuest, ["100", ""])];
        let mut end = sub(101, 1, 3, vec![]);
        end.finish_parent = true;
        let mut later = sub(102, 1, 5, vec![]);
        later.finish_parent = true;

        let steps = vec![rolls_back, end, later, sub(103, 1, 2, vec![])];
        let tables = tables(steps, vec![]);

        assert_eq!(tables.first_end_order(MainQuestId(1)), Some(3));
        assert_eq!(tables.first_end_order(MainQuestId(2)), None);
    }

    #[test]
    fn a_step_is_listed_under_each_finish_and_fail_content_by_its_first_param() {
        let state_of_7 = QuestContent {
            kind: TypeName::Known(QuestContentType::QuestStateEqual),
            params: vec![7, 3],
            ..QuestContent::default()
        };

        let no_param = QuestContent {
            kind: TypeName::Known(QuestContentType::QuestVarLess),
            ..QuestContent::default()
        };

        let mut step = sub(100, 1, 1, vec![]);
        step.finish_cond = vec![state_of_7.clone()];
        step.fail_cond = vec![no_param];

        let mut twice = sub(101, 1, 2, vec![]);
        twice.finish_cond = vec![state_of_7.clone(), state_of_7];

        let tables = tables(vec![step, twice, sub(102, 1, 3, vec![])], vec![]);

        let state_equal = QuestContentType::QuestStateEqual;
        assert_eq!(
            tables.content_candidates(state_equal, 7),
            [QuestId(100), QuestId(101)]
        );
        assert_eq!(
            tables.content_candidates(QuestContentType::QuestVarLess, 0),
            [QuestId(100)]
        );
        assert!(tables.content_candidates(state_equal, 8).is_empty());
    }

    #[test]
    fn post_quest_index_lists_quests_waiting_on_a_state_equal() {
        let tables = tables(
            vec![
                sub(
                    100,
                    1,
                    1,
                    vec![cond(QuestCondType::PlayerLevelEqualGreater, &[1])],
                ),
                sub(101, 1, 2, vec![cond(QuestCondType::StateEqual, &[100, 3])]),
                sub(
                    102,
                    1,
                    3,
                    vec![cond(QuestCondType::StateNotEqual, &[100, 2])],
                ),
                sub(103, 1, 4, vec![cond(QuestCondType::StateEqual, &[100])]),
                sub(104, 1, 5, vec![cond(QuestCondType::StateEqual, &[999, 3])]),
            ],
            vec![],
        );

        assert_eq!(
            tables.post_quests(QuestId(100)),
            [QuestId(101), QuestId(102)]
        );
        assert!(tables.post_quests(QuestId(999)).is_empty());
        assert_eq!(
            tables.accept_candidates(QuestCondType::StateEqual, 100),
            [QuestId(101), QuestId(103)]
        );
        assert_eq!(
            tables.accept_candidates(QuestCondType::PlayerLevelEqualGreater, 1),
            [QuestId(100)]
        );
    }

    #[test]
    fn post_quest_index_and_entrances_read_the_post_3_4_state_conds() {
        let tables = tables(
            vec![
                sub(
                    100,
                    1,
                    1,
                    vec![cond(QuestCondType::PlayerLevelEqualGreater, &[1])],
                ),
                sub(
                    101,
                    1,
                    2,
                    vec![cond(QuestCondType::QuestStateNotEqual, &[100, 3])],
                ),
                sub(
                    102,
                    1,
                    3,
                    vec![cond(QuestCondType::StateInterval, &[100, 101])],
                ),
            ],
            vec![],
        );

        assert_eq!(
            tables.post_quests(QuestId(100)),
            [QuestId(101), QuestId(102)]
        );
        assert!(tables.post_quests(QuestId(101)).is_empty());
        assert_eq!(tables.entrances_of(MainQuestId(1)), [QuestId(100)]);
    }

    #[test]
    fn quest_var_readers_list_steps_naming_another_main_s_vars() {
        let not_equal = |parent| cond(QuestCondType::QuestVarNotEqual, &[0, 1, parent]);
        let equal = cond(QuestCondType::QuestVarEqual, &[0, 1, 2]);
        let unnamed = cond(QuestCondType::QuestVarNotEqual, &[0, 1]);
        let tables = tables(
            vec![
                sub(100, 1, 1, vec![not_equal(2)]),
                sub(101, 1, 2, vec![not_equal(1)]),
                sub(102, 1, 3, vec![not_equal(0)]),
                sub(103, 1, 4, vec![equal]),
                sub(104, 1, 5, vec![unnamed]),
            ],
            vec![],
        );

        assert_eq!(tables.quest_var_readers(MainQuestId(2)), [QuestId(100)]);
        assert!(tables.quest_var_readers(MainQuestId(1)).is_empty());
        assert!(tables.quest_var_readers(MainQuestId(0)).is_empty());
    }

    #[test]
    fn candidates_of_a_kind_take_every_first_param_once_each() {
        let level = |at| cond(QuestCondType::PlayerLevelEqualGreater, &[at]);
        let tables = tables(
            vec![
                sub(100, 1, 1, vec![level(5)]),
                sub(101, 1, 2, vec![level(1), level(3)]),
                sub(102, 1, 3, vec![cond(QuestCondType::StateEqual, &[100, 3])]),
                sub(103, 1, 4, vec![level(1)]),
            ],
            vec![],
        );

        assert_eq!(
            tables.accept_candidates_of(QuestCondType::PlayerLevelEqualGreater),
            [QuestId(100), QuestId(101), QuestId(103)]
        );
        assert!(
            tables
                .accept_candidates_of(QuestCondType::OpenStateEqual)
                .is_empty()
        );
    }

    #[test]
    fn entrances_are_the_steps_no_sibling_state_cond_drives() {
        let tables = tables(
            vec![
                sub(100, 1, 1, vec![]),
                sub(101, 1, 2, vec![cond(QuestCondType::StateEqual, &[100, 3])]),
                sub(
                    102,
                    1,
                    3,
                    vec![cond(QuestCondType::StateNotEqual, &[100, 2])],
                ),
                sub(200, 2, 1, vec![cond(QuestCondType::StateEqual, &[101, 3])]),
                sub(
                    201,
                    2,
                    2,
                    vec![cond(QuestCondType::PlayerLevelEqualGreater, &[5])],
                ),
            ],
            vec![],
        );

        assert_eq!(tables.entrances_of(MainQuestId(1)), [QuestId(100)]);
        assert_eq!(
            tables.entrances_of(MainQuestId(2)),
            [QuestId(200), QuestId(201)]
        );
        assert!(tables.entrances_of(MainQuestId(9)).is_empty());
    }

    #[test]
    fn a_resource_collection_lists_the_mains_naming_it() {
        let main = |id, res_id| MainQuestRow {
            id: MainQuestId(id),
            res_id,
            ..MainQuestRow::default()
        };

        let mains = vec![main(351, 1001), main(352, 1001), main(353, 0)];
        let tables = QuestTables::new(
            Table::from_rows("mains", mains).unwrap(),
            Table::default(),
            Table::default(),
            Table::default(),
        );

        assert_eq!(
            tables.mains_of_res_collection(1001),
            [MainQuestId(351), MainQuestId(352)]
        );
        assert!(tables.mains_of_res_collection(0).is_empty());
        assert!(tables.mains_of_res_collection(1002).is_empty());
    }

    #[test]
    fn chapters_are_found_by_their_begin_main_and_end_quest() {
        let chapter = ChapterRow {
            id: ChapterId(1001),
            begin_quest_id: QuestId(35104),
            end_quest_id: QuestId(35200),
            ..ChapterRow::default()
        };

        let tables = tables(
            vec![sub(35104, 351, 1, vec![]), sub(35200, 352, 1, vec![])],
            vec![chapter],
        );

        assert_eq!(
            tables.chapter_begun_by(MainQuestId(351)),
            Some(ChapterId(1001))
        );
        assert_eq!(tables.chapter_begun_by(MainQuestId(352)), None);
        assert_eq!(
            tables.chapter_ended_by(QuestId(35200)),
            Some(ChapterId(1001))
        );
        assert_eq!(tables.chapter_ended_by(QuestId(35104)), None);
    }

    #[test]
    fn door_lookups_take_every_lock_point_list_and_enter_dungeon_goal() {
        let exec = |kind, params: &[&str]| QuestExec {
            kind: TypeName::Known(kind),
            params: params.iter().map(|&param| param.into()).collect(),
        };

        let enter = QuestContent {
            kind: TypeName::Known(QuestContentType::EnterDungeon),
            params: vec![1116, 262],
            ..QuestContent::default()
        };

        let finished = SubQuestRow {
            finish_cond: vec![enter],
            finish_exec: vec![exec(QuestExecType::LockPoint, &["3", "1286,1287"])],
            fail_exec: vec![exec(QuestExecType::UnlockPoint, &["3", "113"])],
            ..sub(1012204, 10122, 1, vec![])
        };

        let mut begun = sub(37706, 377, 1, vec![]);
        let lock = exec(QuestExecType::LockPoint, &["9", "11"]);
        begun.accept.as_mut().unwrap().begin_exec = vec![lock];

        let tables = tables(vec![finished, begun], vec![]);

        for (scene, point) in [(3, 1286), (3, 1287), (9, 11)] {
            let locked = tables.locks_point(SceneId(scene), PointId(point));
            assert!(locked, "point {point} of scene {scene}");
        }

        assert!(!tables.locks_point(SceneId(3), PointId(113)));
        assert!(tables.enters_dungeon(DungeonId(1116)));
        assert!(!tables.enters_dungeon(DungeonId(262)));
    }

    #[test]
    fn the_npc_and_place_indexes_list_every_quest_naming_each() {
        let npcs = |ids: &[u32]| ids.iter().map(|id| NpcId(*id)).collect();
        let listed = |id, exclusive: &[u32], shared: &[u32], places: &[u32]| SubQuestRow {
            exclusive_npc_list: npcs(exclusive),
            shared_npc_list: npcs(shared),
            exclusive_place_list: places.to_vec(),
            ..sub(id, id / 100, 1, Vec::new())
        };

        let subs = vec![
            listed(37001, &[1006, 1604], &[], &[]),
            listed(37901, &[1006], &[1604], &[39]),
            listed(38301, &[], &[1006], &[39]),
        ];
        let tables = tables(subs, Vec::new());
        let ids =
            |quests: &mut dyn Iterator<Item = QuestId>| quests.map(|id| id.0).collect::<Vec<_>>();

        assert_eq!(
            ids(&mut tables.exclusive_npc_quests(NpcId(1006))),
            [37001, 37901]
        );
        assert_eq!(ids(&mut tables.shared_npc_quests(NpcId(1006))), [38301]);
        assert_eq!(ids(&mut tables.shared_npc_quests(NpcId(1604))), [37901]);
        assert_eq!(ids(&mut tables.exclusive_place_quests(39)), [37901, 38301]);
        assert!(tables.exclusive_npc_quests(NpcId(2)).next().is_none());
    }

    #[test]
    fn an_accept_row_fills_the_npc_lists_and_priority_only_of_a_sub_quest_listing_none() {
        let rows: Vec<QuestAcceptRow> = serde_json::from_str(
            r#"[{"subId": 2, "exclusiveNpcList": [1009, 1218], "sharedNpcList": [2004],
                 "exclusivePlaceList": [7], "exclusiveNpcPriority": 1100, "source": "Extracted"},
                {"subId": 3, "exclusiveNpcList": [1009], "exclusiveNpcPriority": 900,
                 "source": "Extracted"},
                {"subId": 4, "exclusiveNpcPriority": 800, "source": "Extracted"}]"#,
        )
        .unwrap();
        let own = SubQuestRow {
            id: QuestId(3),
            shared_npc_list: vec![NpcId(2202)],
            exclusive_npc_priority: 1000,
            ..SubQuestRow::default()
        };

        let own_unranked = SubQuestRow {
            id: QuestId(4),
            exclusive_place_list: vec![9],
            ..SubQuestRow::default()
        };

        let mut subs = vec![
            SubQuestRow { id: QuestId(2), ..SubQuestRow::default() },
            own,
            own_unranked,
        ];

        attach_accept(&mut subs, rows).unwrap();

        let [seeded, kept, unranked] = &subs[..] else {
            panic!("three sub quests");
        };

        assert_eq!(unranked.exclusive_npc_priority, 0);
        assert_eq!(seeded.exclusive_npc_list, [NpcId(1009), NpcId(1218)]);
        assert_eq!(seeded.shared_npc_list, [NpcId(2004)]);
        assert_eq!(
            (
                &seeded.exclusive_place_list[..],
                seeded.exclusive_npc_priority
            ),
            (&[7][..], 1100)
        );

        assert!(kept.exclusive_npc_list.is_empty());
        assert_eq!(kept.shared_npc_list, [NpcId(2202)]);
        assert_eq!(kept.exclusive_npc_priority, 1000);
    }

    #[test]
    fn an_accept_row_attaches_to_its_sub_quest_and_a_repeat_fails() {
        let row = |sub_id| QuestAcceptRow {
            sub_id: QuestId(sub_id),
            accept_cond_comb: Default::default(),
            accept_cond: vec![cond(QuestCondType::StateEqual, &[1, 3])],
            begin_exec: Vec::new(),
            finish_exec: Vec::new(),
            finish_cond_comb: Default::default(),
            fail_cond_comb: Default::default(),
            gain_items: vec![GainItem { item_id: ItemId(1021), count: 1 }],
            is_refresh_single_mode_only: false,
            exclusive_npc_list: Vec::new(),
            shared_npc_list: Vec::new(),
            exclusive_place_list: Vec::new(),
            exclusive_npc_priority: 0,
            source: OverlaySource::FanSeed,
            _seeded_from: IgnoredAny,
        };

        let mut subs = vec![SubQuestRow { id: QuestId(2), ..SubQuestRow::default() }];

        attach_accept(&mut subs, vec![row(2), row(3)]).unwrap();
        assert_eq!(subs[0].accept.as_ref().unwrap().conds[0].params, [1, 3]);
        assert_eq!(
            subs[0].gain_items,
            [ItemCount { item: ItemId(1021), count: 1 }]
        );

        let error = attach_accept(&mut subs, vec![row(2), row(2)]).unwrap_err();
        assert_eq!(
            error.to_string(),
            "Server/QuestAccept.json: row 1: duplicate key 2"
        );
    }

    #[test]
    fn an_accept_row_never_replaces_the_gain_items_the_binout_carries() {
        let own = ItemCount { item: ItemId(100502), count: 1 };
        let row = QuestAcceptRow {
            sub_id: QuestId(2),
            accept_cond_comb: Default::default(),
            accept_cond: Vec::new(),
            begin_exec: Vec::new(),
            finish_exec: Vec::new(),
            finish_cond_comb: Default::default(),
            fail_cond_comb: Default::default(),
            gain_items: vec![GainItem { item_id: ItemId(1021), count: 1 }],
            is_refresh_single_mode_only: false,
            exclusive_npc_list: Vec::new(),
            shared_npc_list: Vec::new(),
            exclusive_place_list: Vec::new(),
            exclusive_npc_priority: 0,
            source: OverlaySource::FanSeed,
            _seeded_from: IgnoredAny,
        };

        let mut subs = vec![SubQuestRow {
            id: QuestId(2),
            gain_items: vec![own],
            ..SubQuestRow::default()
        }];

        attach_accept(&mut subs, vec![row]).unwrap();

        assert_eq!(subs[0].gain_items, [own]);
    }

    #[test]
    fn an_accept_row_fills_only_the_combs_the_binout_left_none() {
        let row = QuestAcceptRow {
            sub_id: QuestId(2),
            accept_cond_comb: Default::default(),
            accept_cond: Vec::new(),
            begin_exec: Vec::new(),
            finish_exec: Vec::new(),
            finish_cond_comb: LogicType::Or,
            fail_cond_comb: LogicType::Or,
            gain_items: Vec::new(),
            is_refresh_single_mode_only: false,
            exclusive_npc_list: Vec::new(),
            shared_npc_list: Vec::new(),
            exclusive_place_list: Vec::new(),
            exclusive_npc_priority: 0,
            source: OverlaySource::FanSeed,
            _seeded_from: IgnoredAny,
        };

        let mut subs = vec![SubQuestRow {
            id: QuestId(2),
            fail_cond_comb: LogicType::And,
            ..SubQuestRow::default()
        }];

        attach_accept(&mut subs, vec![row]).unwrap();

        assert_eq!(subs[0].finish_cond_comb, LogicType::Or);
        assert_eq!(subs[0].fail_cond_comb, LogicType::And);
    }

    #[test]
    fn an_accept_row_marks_its_sub_quest_refreshed_in_single_mode_only() {
        let row = |sub_id, is_refresh_single_mode_only| QuestAcceptRow {
            sub_id: QuestId(sub_id),
            accept_cond_comb: Default::default(),
            accept_cond: Vec::new(),
            begin_exec: Vec::new(),
            finish_exec: Vec::new(),
            finish_cond_comb: Default::default(),
            fail_cond_comb: Default::default(),
            gain_items: Vec::new(),
            is_refresh_single_mode_only,
            exclusive_npc_list: Vec::new(),
            shared_npc_list: Vec::new(),
            exclusive_place_list: Vec::new(),
            exclusive_npc_priority: 0,
            source: OverlaySource::FanSeed,
            _seeded_from: IgnoredAny,
        };

        let sub = |id| SubQuestRow { id: QuestId(id), ..SubQuestRow::default() };
        let mut subs = vec![sub(2), sub(3)];

        attach_accept(&mut subs, vec![row(2, true), row(3, false)]).unwrap();

        assert!(subs[0].is_refresh_single_mode_only);
        assert!(!subs[1].is_refresh_single_mode_only);
    }

    #[test]
    fn an_accept_row_s_finish_execs_follow_the_binout_s_own_and_skip_its_repeats() {
        let set = |var: &str| QuestExec {
            kind: TypeName::Known(QuestExecType::SetQuestGlobalVar),
            params: vec![var.into(), "1".into()],
        };

        let row = QuestAcceptRow {
            sub_id: QuestId(2),
            accept_cond_comb: Default::default(),
            accept_cond: Vec::new(),
            begin_exec: Vec::new(),
            finish_exec: vec![set("9001"), set("9002"), set("9003"), set("9003")],
            finish_cond_comb: Default::default(),
            fail_cond_comb: Default::default(),
            gain_items: Vec::new(),
            is_refresh_single_mode_only: false,
            exclusive_npc_list: Vec::new(),
            shared_npc_list: Vec::new(),
            exclusive_place_list: Vec::new(),
            exclusive_npc_priority: 0,
            source: OverlaySource::Inferred,
            _seeded_from: IgnoredAny,
        };

        let mut subs = vec![SubQuestRow {
            id: QuestId(2),
            finish_exec: vec![set("9002"), set("9001")],
            ..SubQuestRow::default()
        }];

        attach_accept(&mut subs, vec![row]).unwrap();

        let expected = [set("9002"), set("9001"), set("9003"), set("9003")];
        assert_eq!(subs[0].finish_exec, expected);
    }
}
