//! The startability gate: which mains the server can start without stranding their player.

pub(crate) mod handler;
mod hold;
pub mod report;

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex, PoisonError, Weak};

use open_shen_ecs::prelude::World;
use open_shen_resources::TalkExecType;
use open_shen_resources::{
    ExhibitionTables, QuestCondType, QuestContent, QuestContentType, QuestExecType, QuestTables,
    ResourcePack, SubQuestRow, TypeName,
};
use open_shen_types::{MainQuestId, QuestId};

use crate::exec::state::SceneryState;
use crate::gate::handler::{Handlers, Needs, UNBUILT_SCENERY_END};
use crate::{plugins, tables};

pub use hold::Hold;

const EXEC_PREFIXES: [&str; 2] = ["QUEST_EXEC_", "TALK_EXEC_"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum HandlerKind {
    Cond(QuestCondType),
    Content(QuestContentType),
    Exec(QuestExecType),
    TalkExec(TalkExecType),
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BlockReason {
    NoSubQuests,
    /// No `Server/QuestAccept.json` row.
    NoAcceptData(QuestId),
    /// No finish content in the binout.
    NoFinishData(QuestId),
    /// No `Server/PlayerExhibition.json` row for the exhibition a content waits on.
    NoExhibitionData(u32),
    /// A type string this build cannot parse.
    UnknownTypeName(Box<str>),
    /// Neither a transcribed nor a recovered handler.
    Unsupported(HandlerKind),
    /// A handler whose plugin is not in this build.
    NeedsPlugin {
        kind: HandlerKind,
        plugin: &'static str,
    },
    /// The main can't get past `step`, and its earlier steps never give `hold` back.
    HoldsPlayer {
        step: QuestId,
        hold: Hold,
    },
}

/// `BlockReason` without its payload, for counting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BlockReasonKind {
    NoSubQuests,
    NoAcceptData,
    NoFinishData,
    NoExhibitionData,
    UnknownTypeName,
    Unsupported,
    NeedsPlugin,
    HoldsPlayer,
}

impl BlockReason {
    /// Whether the gap keeps a main whose first step is `first` from starting at all.
    ///
    /// A step with no finish content finishes as it starts, and an exec with no handler is
    /// skipped, so neither stops a main.
    fn blocks(&self, first: QuestId) -> bool {
        match self {
            Self::NoAcceptData(step) => *step == first,
            Self::NoFinishData(_) => false,
            Self::UnknownTypeName(name) => !EXEC_PREFIXES.iter().any(|exec| name.starts_with(exec)),
            Self::Unsupported(kind) => {
                !matches!(kind, HandlerKind::Exec(_) | HandlerKind::TalkExec(_))
            }
            Self::NoSubQuests
            | Self::NoExhibitionData(_)
            | Self::NeedsPlugin { .. }
            | Self::HoldsPlayer { .. } => true,
        }
    }

    pub fn kind(&self) -> BlockReasonKind {
        match self {
            Self::NoSubQuests => BlockReasonKind::NoSubQuests,
            Self::NoAcceptData(_) => BlockReasonKind::NoAcceptData,
            Self::NoFinishData(_) => BlockReasonKind::NoFinishData,
            Self::NoExhibitionData(_) => BlockReasonKind::NoExhibitionData,
            Self::UnknownTypeName(_) => BlockReasonKind::UnknownTypeName,
            Self::Unsupported(_) => BlockReasonKind::Unsupported,
            Self::NeedsPlugin { .. } => BlockReasonKind::NeedsPlugin,
            Self::HoldsPlayer { .. } => BlockReasonKind::HoldsPlayer,
        }
    }
}

/// Whether a GM accept honours the startability gate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gate {
    Honour,
    Skip,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Startability {
    Startable,
    /// Every gap once, sorted, the ones that alone would not block included.
    Blocked(Vec<BlockReason>),
}

/// Uncached, for the report and the pack tests, as world code reads `Startabilities`.
pub fn startability(pack: &ResourcePack, main: MainQuestId, plugins: &[&str]) -> Startability {
    let exhibitions = exhibitions_of(pack);
    startability_with(pack.quest(), exhibitions, main, plugins, &Handlers::BUILT)
}

pub(crate) fn exhibitions_of(pack: &ResourcePack) -> Option<&ExhibitionTables> {
    pack.try_activity().map(|activity| &activity.exhibition)
}

pub(crate) fn startability_with(
    tables: &QuestTables,
    exhibitions: Option<&ExhibitionTables>,
    main: MainQuestId,
    plugins: &[&str],
    handlers: &Handlers,
) -> Startability {
    let Some(&first) = tables.subs_of(main).first() else {
        return Startability::Blocked(vec![BlockReason::NoSubQuests]);
    };

    let gaps = gaps_with(tables, exhibitions, main, plugins, handlers);

    if gaps.iter().any(|gap| gap.blocks(first)) {
        Startability::Blocked(gaps)
    } else {
        Startability::Startable
    }
}

/// Everything the server lacks for `main`, whether or not it blocks the start, sorted.
pub(crate) fn gaps_with(
    tables: &QuestTables,
    exhibitions: Option<&ExhibitionTables>,
    main: MainQuestId,
    plugins: &[&str],
    handlers: &Handlers,
) -> Vec<BlockReason> {
    let subs = tables.subs_of(main);
    let mut reasons = BTreeSet::new();
    for row in subs.iter().filter_map(|&id| tables.subs.get(id)) {
        if row.accept.is_none() && !tables.page_start_skips_conds(row.id) {
            reasons.insert(BlockReason::NoAcceptData(row.id));
        }
        check_row(row, exhibitions, plugins, handlers, &mut reasons);
    }

    let talks = tables.talk.talks_of(main).iter();
    for talk in talks.filter_map(|&id| tables.talk.talks.get(id)) {
        for exec in &talk.finish_exec {
            let found = type_of(&exec.kind, HandlerKind::TalkExec);
            reasons.extend(block(found, plugins, handlers));
        }
    }

    if let Some((step, holds)) = hold::held_at_gap(tables, main) {
        reasons.extend(
            holds
                .into_iter()
                .map(|hold| BlockReason::HoldsPlayer { step, hold }),
        );
    }

    reasons.into_iter().collect()
}

fn check_row(
    row: &SubQuestRow,
    exhibitions: Option<&ExhibitionTables>,
    plugins: &[&str],
    handlers: &Handlers,
    reasons: &mut BTreeSet<BlockReason>,
) {
    if row.finish_cond.is_empty() && !row.waits_for_arrival() {
        reasons.insert(BlockReason::NoFinishData(row.id));
    }

    each_type(row, |found| {
        if let Some(reason) = block(found, plugins, handlers) {
            reasons.insert(reason);
        }
    });

    if row.fail_cond.iter().any(fails_on_running_scenery) {
        reasons.insert(BlockReason::NeedsPlugin {
            kind: HandlerKind::Content(QuestContentType::SceneryStateEqual),
            plugin: UNBUILT_SCENERY_END,
        });
    }

    for content in row.finish_cond.iter().chain(&row.fail_cond) {
        if let Some(id) = unrecorded_exhibition(content, exhibitions) {
            reasons.insert(BlockReason::NoExhibitionData(id));
        }
    }
}

/// Feature-activity refuses every write to an id with no row, so the content could never move.
fn unrecorded_exhibition(
    content: &QuestContent,
    exhibitions: Option<&ExhibitionTables>,
) -> Option<u32> {
    if content.kind != TypeName::Known(QuestContentType::ExhibitionAccumulateGtEq) {
        return None;
    }

    let id = u32::try_from(*content.params.first()?).ok()?;
    let recorded = exhibitions.is_some_and(|tables| tables.exhibitions.get(id).is_some());

    (!recorded).then_some(id)
}

/// Nothing here moves a scenery on from `RUNNING`, so such a step would fail at every start.
fn fails_on_running_scenery(content: &QuestContent) -> bool {
    let scenery = TypeName::Known(QuestContentType::SceneryStateEqual);
    content.kind == scenery && content.param_str.trim().parse() == Ok(SceneryState::Running.code())
}

/// Each type the row's accept conds, contents and execs name.
///
/// `Err` holds an unparsed name.
pub(crate) fn each_type<'r>(
    row: &'r SubQuestRow,
    mut visit: impl FnMut(Result<HandlerKind, &'r str>),
) {
    let accept = row.accept.as_ref();
    for cond in accept.map_or(&[][..], |accept| &accept.conds) {
        visit(type_of(&cond.kind, HandlerKind::Cond));
    }

    for content in row.finish_cond.iter().chain(&row.fail_cond) {
        visit(type_of(&content.kind, HandlerKind::Content));
    }

    let begin = accept.map_or(&[][..], |accept| &accept.begin_exec);

    for exec in begin.iter().chain(&row.finish_exec).chain(&row.fail_exec) {
        visit(type_of(&exec.kind, HandlerKind::Exec));
    }
}

fn type_of<T: Copy>(name: &TypeName<T>, wrap: fn(T) -> HandlerKind) -> Result<HandlerKind, &str> {
    match name {
        TypeName::Known(kind) => Ok(wrap(*kind)),
        TypeName::Unknown(raw) => Err(raw),
    }
}

fn block(
    found: Result<HandlerKind, &str>,
    plugins: &[&str],
    handlers: &Handlers,
) -> Option<BlockReason> {
    let kind = match found {
        Ok(kind) => kind,
        Err(raw) => return Some(BlockReason::UnknownTypeName(raw.into())),
    };
    match handlers.needs(kind) {
        None => Some(BlockReason::Unsupported(kind)),
        Some(Needs::Plugin(plugin)) if !plugins.contains(&plugin) => {
            Some(BlockReason::NeedsPlugin { kind, plugin })
        }
        Some(_) => None,
    }
}

/// One game's answers: its pack, plugins and handlers stay put while its worlds run.
struct Memo {
    pack: Weak<ResourcePack>,
    plugins: Vec<&'static str>,
    handlers: Handlers,
    by_main: Mutex<HashMap<MainQuestId, Startability>>,
}

impl Memo {
    fn serves(&self, pack: &Arc<ResourcePack>, plugins: &[&str], handlers: &Handlers) -> bool {
        std::ptr::eq(self.pack.as_ptr(), Arc::as_ptr(pack))
            && self.plugins == plugins
            && self.handlers.same(handlers)
    }
}

/// Shared by every world.
///
/// A `Weak` holds a dropped pack's address, so no new pack can reuse it.
static MEMOS: Mutex<Vec<Arc<Memo>>> = Mutex::new(Vec::new());

/// `startability_with` on a world's pack, plugins and handlers, each main worked out once.
pub struct Startabilities {
    pack: Arc<ResourcePack>,
    memo: Arc<Memo>,
}

impl Startabilities {
    pub fn of(world: &World) -> Self {
        let (pack, plugins, handlers) = (tables(world), plugins(world), Handlers::of(world));
        let mut memos = MEMOS.lock().unwrap_or_else(PoisonError::into_inner);
        let found = memos
            .iter()
            .find(|memo| memo.serves(&pack, &plugins, &handlers))
            .cloned();
        let memo = found.unwrap_or_else(|| {
            memos.retain(|memo| memo.pack.strong_count() > 0);
            let memo = Arc::new(Memo {
                pack: Arc::downgrade(&pack),
                plugins,
                handlers,
                by_main: Mutex::default(),
            });
            memos.push(memo.clone());

            memo
        });

        Self { pack, memo }
    }

    pub fn get(&self, main: MainQuestId) -> Startability {
        self.read(main, Startability::clone)
    }

    pub(crate) fn is_startable(&self, main: MainQuestId) -> bool {
        self.read(main, |found| *found == Startability::Startable)
    }

    fn read<T>(&self, main: MainQuestId, look: impl FnOnce(&Startability) -> T) -> T {
        let Memo { plugins, handlers, by_main, .. } = &*self.memo;
        let mut by_main = by_main.lock().unwrap_or_else(PoisonError::into_inner);
        let found = by_main.entry(main).or_insert_with(|| {
            let exhibitions = exhibitions_of(&self.pack);
            startability_with(self.pack.quest(), exhibitions, main, plugins, handlers)
        });

        look(found)
    }
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::GameData;
    use open_shen_resources::{
        AcceptData, AvatarTopicRow, ExhibitionKeyType, OverlaySource, PlayerExhibitionRow,
        QuestCond, QuestContent, QuestExec, QuestGuide, Table,
    };

    use super::*;
    use crate::{
        cond::{CondCx, CondHandler},
        content::CONTENTS,
        content::ContentHandler,
        gate::handler::Provenance,
    };

    const MAIN: MainQuestId = MainQuestId(351);

    fn accepted(id: u32, conds: Vec<QuestCond>) -> SubQuestRow {
        SubQuestRow {
            id: QuestId(id),
            main: MAIN,
            accept: Some(AcceptData {
                cond_comb: Default::default(),
                conds,
                begin_exec: Vec::new(),
                source: OverlaySource::FanSeed,
            }),
            finish_cond: vec![QuestContent {
                kind: TypeName::Known(QuestContentType::FinishPlot),
                ..QuestContent::default()
            }],
            ..SubQuestRow::default()
        }
    }

    fn tables(subs: Vec<SubQuestRow>) -> QuestTables {
        QuestTables::new(
            Table::default(),
            Table::from_rows("subs", subs).unwrap(),
            Table::default(),
            Table::default(),
        )
    }

    fn plot(_: &CondCx, _: &QuestCond) -> bool {
        true
    }

    static TEST_CONDS: &[CondHandler] = &[CondHandler {
        kind: QuestCondType::ActivityOpen,
        needs: Needs::Plugin("feature-activity"),
        provenance: Provenance::Recovered,
        eval: plot,
    }];

    static TEST_CONTENTS: &[ContentHandler] = &[ContentHandler {
        kind: QuestContentType::FinishPlot,
        needs: Needs::Core,
        provenance: Provenance::Official,
        update: |_, _, _| None,
        refresh: None,
    }];

    /// Plot contents are core, activity conds need a leaf, nothing else has a handler.
    const TEST_HANDLERS: Handlers = Handlers {
        conds: TEST_CONDS,
        contents: TEST_CONTENTS,
        execs: &[],
    };

    fn blocked_with(tables: &QuestTables, plugins: &[&str]) -> Vec<BlockReason> {
        match startability_with(tables, None, MAIN, plugins, &TEST_HANDLERS) {
            Startability::Blocked(reasons) => reasons,
            Startability::Startable => Vec::new(),
        }
    }

    fn blocked(tables: &QuestTables) -> Vec<BlockReason> {
        blocked_with(tables, &[])
    }

    #[test]
    fn a_main_quest_without_sub_quests_is_blocked() {
        assert_eq!(blocked(&tables(vec![])), [BlockReason::NoSubQuests]);
    }

    fn exec(kind: QuestExecType, params: &[&str]) -> QuestExec {
        QuestExec {
            kind: TypeName::Known(kind),
            params: params.iter().map(|&param| param.into()).collect(),
        }
    }

    fn gaps(tables: &QuestTables) -> Vec<BlockReason> {
        gaps_with(tables, None, MAIN, &[], &TEST_HANDLERS)
    }

    #[test]
    fn an_exec_the_server_cannot_run_is_a_gap_that_blocks_nothing() {
        let mut sub = accepted(35100, vec![]);
        sub.finish_exec.push(QuestExec {
            kind: TypeName::Unknown("QUEST_EXEC_FROM_A_LATER_CLIENT".into()),
            params: Vec::new(),
        });
        sub.finish_exec
            .push(exec(QuestExecType::AddAlchemySimCrop, &[]));

        let tables = tables(vec![sub]);

        assert!(blocked(&tables).is_empty());
        let unbuilt = HandlerKind::Exec(QuestExecType::AddAlchemySimCrop);
        let unknown = "QUEST_EXEC_FROM_A_LATER_CLIENT".into();
        assert_eq!(
            gaps(&tables),
            [
                BlockReason::UnknownTypeName(unknown),
                BlockReason::Unsupported(unbuilt)
            ]
        );
    }

    #[test]
    fn a_content_of_an_unknown_type_blocks_and_is_named_in_the_reason() {
        let mut sub = accepted(35100, vec![]);
        sub.finish_cond.push(QuestContent {
            kind: TypeName::Unknown("QUEST_CONTENT_FROM_A_LATER_CLIENT".into()),
            ..QuestContent::default()
        });

        let reasons = blocked(&tables(vec![sub]));

        let unknown = "QUEST_CONTENT_FROM_A_LATER_CLIENT".into();
        assert_eq!(reasons, [BlockReason::UnknownTypeName(unknown)]);
    }

    #[test]
    fn a_later_step_lacking_accept_data_blocks_nothing_and_the_first_one_does() {
        let bare = |id| SubQuestRow { accept: None, ..accepted(id, vec![]) };

        let later = tables(vec![accepted(35100, vec![]), bare(35101)]);
        let first = tables(vec![bare(35100), accepted(35101, vec![])]);

        assert!(blocked(&later).is_empty());
        assert_eq!(gaps(&later), [BlockReason::NoAcceptData(QuestId(35101))]);
        assert_eq!(blocked(&first), [BlockReason::NoAcceptData(QuestId(35100))]);
    }

    #[test]
    fn a_character_topic_lacking_accept_data_blocks_as_its_menu_checks_the_conds() {
        let quest = QuestId(35100);
        let bare = SubQuestRow { accept: None, ..accepted(quest.0, vec![]) };
        let topic = AvatarTopicRow { quest_id: quest, ..Default::default() };
        let mut tables = tables(vec![bare]);
        tables.avatar_topics = Table::from_rows("avatar topics", vec![topic]).unwrap();

        assert_eq!(blocked(&tables), [BlockReason::NoAcceptData(quest)]);
    }

    #[test]
    fn a_step_with_no_finish_content_is_a_gap_unless_it_guides_to_a_place() {
        let empty = |kind: &str, param: &str| {
            let guide = QuestGuide {
                kind: kind.into(),
                params: vec![param.into(), "30".into()],
                ..QuestGuide::default()
            };
            let row = accepted(35101, vec![]);
            let step = SubQuestRow { finish_cond: Vec::new(), guide, ..row };
            let tables = tables(vec![accepted(35100, vec![]), step]);
            assert!(blocked(&tables).is_empty());
            gaps(&tables)
        };

        let place = "[3_5663:3030.511,439.557,3351.022]";
        let gap = [BlockReason::NoFinishData(QuestId(35101))];
        assert!(empty("QUEST_GUIDE_LOCATION", place).is_empty());
        assert_eq!(empty("QUEST_GUIDE_NPC", "1409"), gap);
        assert_eq!(empty("QUEST_GUIDE_LOCATION", ""), gap);
    }

    #[test]
    fn a_main_that_strands_its_player_with_something_locked_is_blocked_until_a_step_unlocks_it() {
        let stranded = |execs: Vec<QuestExec>| {
            let first = SubQuestRow { finish_exec: execs, ..accepted(35100, vec![]) };
            let gap = SubQuestRow { accept: None, ..accepted(35101, vec![]) };
            let held = |reason: BlockReason| match reason {
                BlockReason::HoldsPlayer { step, hold } => {
                    assert_eq!(step, QuestId(35101));
                    Some(hold)
                }
                _ => None,
            };
            let reasons = blocked(&tables(vec![first, gap]));

            reasons.into_iter().filter_map(held).collect::<Vec<Hold>>()
        };

        let clock = |locked| exec(QuestExecType::SetIsGameTimeLocked, &[locked]);
        let lend = || exec(QuestExecType::GrantTrialAvatarAndLockTeam, &["50"]);
        let hide = || exec(QuestExecType::HideScenePoint, &["3", "1988,1989"]);
        let show = |points| exec(QuestExecType::UnhideScenePoint, &["3", points]);

        assert_eq!(stranded(vec![clock("1")]), [Hold::GameTime]);
        assert_eq!(stranded(vec![clock("1"), clock("0")]), []);
        assert_eq!(stranded(vec![lend()]), [Hold::Team]);
        let unlock = exec(QuestExecType::UnlockAvatarTeam, &[]);
        assert_eq!(stranded(vec![lend(), unlock]), []);
        let lock = |params| exec(QuestExecType::LockMirrorAvatarTeam, params);
        let dungeon_team = lock(&["10036;10037", "1", "1", "1", "1256"]);
        assert_eq!(stranded(vec![dungeon_team]), [Hold::Team]);
        let shooter_place = lock(&["shooter", "1", "1", "3", "9628,-328,4314,150"]);
        assert_eq!(stranded(vec![shooter_place]), []);
        assert_eq!(stranded(vec![hide(), show("1988")]), [Hold::HiddenWaypoint]);
        assert_eq!(stranded(vec![hide(), show("1988,1989")]), []);
    }

    #[test]
    fn a_leave_scene_range_on_a_named_point_is_startable() {
        let range = |param_str: &str| QuestContent {
            kind: TypeName::Known(QuestContentType::LeaveSceneRange),
            params: vec![3, 420],
            param_str: param_str.into(),
            ..QuestContent::default()
        };

        let mut named = accepted(35100, vec![]);
        named.fail_cond.push(range("Q10101BookRoute2"));
        let mut placed = accepted(35100, vec![]);
        placed
            .fail_cond
            .push(range("[3_14832:2449.336,194.600,-2011.861]"));
        placed.finish_cond.push(range(
            "[3_13678:2384.473,204.613,-1142.478,0.000,106.232,0.000]",
        ));
        let handlers = Handlers { contents: CONTENTS, ..TEST_HANDLERS };

        assert_eq!(
            startability_with(&tables(vec![named]), None, MAIN, &[], &handlers),
            Startability::Startable
        );
        assert_eq!(
            startability_with(&tables(vec![placed]), None, MAIN, &[], &handlers),
            Startability::Startable
        );
    }

    fn with_content(finish: QuestContentType, fail: Option<QuestContent>) -> QuestTables {
        let mut sub = accepted(35100, vec![]);
        sub.finish_cond.push(QuestContent {
            kind: TypeName::Known(finish),
            ..QuestContent::default()
        });
        sub.fail_cond.extend(fail);

        tables(vec![sub])
    }

    #[test]
    fn a_wired_post_3_4_content_opens_with_its_plugin_and_an_unwired_one_never_does() {
        let handlers = Handlers { contents: CONTENTS, ..TEST_HANDLERS };

        let shop = with_content(QuestContentType::ShopSellOut, None);
        let pot = with_content(QuestContentType::FinishAnyFoodCook, None);
        let widget = with_content(QuestContentType::SpecificWidgetAttached, None);
        let level = with_content(QuestContentType::AbyssWarLevelStateEqual, None);
        let region = with_content(QuestContentType::AbyssWarLimitReigonStateEqual, None);
        let loaded = ["feature-craft", "feature-shop", "feature-widget"];
        let needs = |kind, plugin| {
            Startability::Blocked(vec![BlockReason::NeedsPlugin {
                kind: HandlerKind::Content(kind),
                plugin,
            }])
        };

        assert_eq!(
            startability_with(&shop, None, MAIN, &[], &handlers),
            needs(QuestContentType::ShopSellOut, "feature-shop")
        );
        assert_eq!(
            startability_with(&shop, None, MAIN, &loaded, &handlers),
            Startability::Startable
        );
        assert_eq!(
            startability_with(&pot, None, MAIN, &[], &handlers),
            needs(QuestContentType::FinishAnyFoodCook, "feature-craft")
        );
        assert_eq!(
            startability_with(&pot, None, MAIN, &loaded, &handlers),
            Startability::Startable
        );
        assert_eq!(
            startability_with(&widget, None, MAIN, &[], &handlers),
            needs(QuestContentType::SpecificWidgetAttached, "feature-widget")
        );
        assert_eq!(
            startability_with(&widget, None, MAIN, &loaded, &handlers),
            Startability::Startable
        );
        assert_eq!(
            startability_with(&level, None, MAIN, &[], &handlers),
            Startability::Startable
        );
        assert_eq!(
            startability_with(&region, None, MAIN, &[], &handlers),
            Startability::Startable
        );
    }

    #[test]
    fn a_step_waiting_on_an_exhibition_with_no_row_refuses_its_main() {
        let handlers = Handlers { contents: CONTENTS, ..TEST_HANDLERS };

        let row = PlayerExhibitionRow {
            id: 13502001,
            series_id: 13502,
            key_type: ExhibitionKeyType::Lua,
            trigger_key: "Gallery".into(),
            replaceable: 0,
            accumulable: 0,
            is_disuse: false,
            param: Vec::new(),
        };

        let recorded = ExhibitionTables::new(vec![row], vec![], vec![], vec![]).unwrap();
        let empty = ExhibitionTables::default();
        let mut sub = accepted(35100, vec![]);
        sub.finish_cond.push(QuestContent {
            kind: TypeName::Known(QuestContentType::ExhibitionAccumulateGtEq),
            params: vec![13502001, 0],
            ..QuestContent::default()
        });

        let gallery = tables(vec![sub]);
        let plugins = ["feature-activity"];
        let gate =
            |exhibitions| startability_with(&gallery, exhibitions, MAIN, &plugins, &handlers);
        let unrecorded = Startability::Blocked(vec![BlockReason::NoExhibitionData(13502001)]);

        assert_eq!(gate(None), unrecorded);
        assert_eq!(gate(Some(&empty)), unrecorded);
        assert_eq!(gate(Some(&recorded)), Startability::Startable);
    }

    #[test]
    fn a_step_failing_on_a_running_scenery_refuses_its_main_and_one_on_another_state_does_not() {
        let handlers = Handlers { contents: CONTENTS, ..TEST_HANDLERS };

        let scenery = |state: &str| QuestContent {
            kind: TypeName::Known(QuestContentType::SceneryStateEqual),
            params: vec![101001, 0],
            param_str: state.into(),
            ..QuestContent::default()
        };

        let running = with_content(QuestContentType::FinishPlot, Some(scenery("2")));
        let pausing = with_content(QuestContentType::SceneryStateEqual, Some(scenery("1")));

        assert_eq!(
            startability_with(&running, None, MAIN, &[], &handlers),
            Startability::Blocked(vec![BlockReason::NeedsPlugin {
                kind: HandlerKind::Content(QuestContentType::SceneryStateEqual),
                plugin: "unbuilt-scenery-end",
            }])
        );
        assert_eq!(
            startability_with(&pausing, None, MAIN, &[], &handlers),
            Startability::Startable
        );
    }

    #[test]
    fn a_main_quest_whose_types_all_have_handlers_is_startable() {
        let tables = tables(vec![accepted(35100, vec![])]);

        assert_eq!(
            startability_with(&tables, None, MAIN, &[], &TEST_HANDLERS),
            Startability::Startable
        );
    }

    #[test]
    fn a_leaf_cond_blocks_only_when_its_plugin_is_absent() {
        let activity = QuestCond {
            kind: TypeName::Known(QuestCondType::ActivityOpen),
            ..QuestCond::default()
        };
        let tables = tables(vec![accepted(35100, vec![activity])]);

        assert_eq!(
            blocked(&tables),
            [BlockReason::NeedsPlugin {
                kind: HandlerKind::Cond(QuestCondType::ActivityOpen),
                plugin: "feature-activity",
            }]
        );
        assert!(blocked_with(&tables, &["player-quest", "feature-activity"]).is_empty());
    }

    #[test]
    fn a_post_3_4_type_with_a_recovered_handler_does_not_block() {
        let recovered = QuestCond {
            kind: TypeName::Known(QuestCondType::ActivityOpen),
            ..QuestCond::default()
        };

        let tables = tables(vec![accepted(35100, vec![recovered])]);

        let plugins = ["feature-activity"];
        assert_eq!(
            startability_with(&tables, None, MAIN, &plugins, &TEST_HANDLERS),
            Startability::Startable
        );
        assert_eq!(TEST_CONDS[0].provenance, Provenance::Recovered);
    }

    #[test]
    fn a_type_without_a_handler_blocks_once_however_often_it_is_used() {
        let state = QuestCond {
            kind: TypeName::Known(QuestCondType::StateEqual),
            ..QuestCond::default()
        };

        let subs = vec![
            accepted(35100, vec![state.clone(), state.clone()]),
            accepted(35101, vec![state]),
        ];

        let reasons = blocked(&tables(subs));

        let unsupported = BlockReason::Unsupported(HandlerKind::Cond(QuestCondType::StateEqual));
        assert_eq!(
            reasons
                .iter()
                .filter(|reason| **reason == unsupported)
                .count(),
            1
        );
    }

    static CORE_CONDS: &[CondHandler] = &[CondHandler { needs: Needs::Core, ..TEST_CONDS[0] }];

    /// A world over `subs` with the test handlers and no registry, so no plugins.
    fn world_over(subs: Vec<SubQuestRow>) -> World {
        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_quest(tables(subs));
        let mut world = World::new();
        world.insert_resource(GameData(Arc::new(pack)));
        world.insert_resource(TEST_HANDLERS);

        world
    }

    fn activity_quest() -> SubQuestRow {
        let activity = QuestCond {
            kind: TypeName::Known(QuestCondType::ActivityOpen),
            ..QuestCond::default()
        };
        accepted(35100, vec![activity])
    }

    #[test]
    fn a_world_reads_what_the_gate_works_out_on_every_read() {
        let world = world_over(vec![activity_quest()]);
        let direct = startability_with(
            &tables(vec![activity_quest()]),
            None,
            MAIN,
            &[],
            &TEST_HANDLERS,
        );

        let gate = Startabilities::of(&world);

        assert_eq!(gate.get(MAIN), direct);
        assert_eq!(Startabilities::of(&world).get(MAIN), direct);
        assert!(!gate.is_startable(MAIN));
    }

    #[test]
    fn other_handlers_or_another_pack_get_their_own_startability() {
        let mut world = world_over(vec![activity_quest()]);
        assert!(!Startabilities::of(&world).is_startable(MAIN));

        world.insert_resource(Handlers { conds: CORE_CONDS, ..TEST_HANDLERS });
        let core = Startabilities::of(&world).is_startable(MAIN);

        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_quest(tables(Vec::new()));
        world.insert_resource(GameData(Arc::new(pack)));
        let emptied = Startabilities::of(&world).get(MAIN);

        assert!(core);
        assert_eq!(
            emptied,
            Startability::Blocked(vec![BlockReason::NoSubQuests])
        );
    }
}
