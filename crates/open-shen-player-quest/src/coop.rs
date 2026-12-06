//! Story co-op after official `PlayerCoopComp`: chapters, their point graph and the running coop.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::props::level;
use open_shen_player_core::item::{
    ActionReason, Cost, check_and_record_reward, check_cost, check_grant, grant, pay,
};
use open_shen_player_core::team::facts::WorldFacts;
use open_shen_proto::game::{self as wire, ActionReasonType};
use open_shen_resources::{
    CoopCgRow, CoopCgType, CoopChapterRow, CoopCond, CoopCondType, CoopPointRow, CoopPointType,
    CoopRewardRow, CoopTables, MainCoopConfig, QuestCond, QuestCondType, QuestContent, QuestExec,
};
use open_shen_types::{ItemCount, ItemLimitType, MainQuestId, QuestId, Retcode};
use tracing::{debug, warn};

use crate::api::{is_quest_finished, parent_state};
use crate::cond::{CondCx, born_male};
use crate::config_time::has_passed;
use crate::content::{ContentCx, ContentEvent, Step, first_is};
use crate::event::{MainCoopSaved, MainCoopVarSet};
use crate::exec::{ExecCx, ExecError};
use crate::gate::Gate;
use crate::notify::{audience, uid};
use crate::ops::{AcceptSource, QuestOp, RemoveKind, Tell, push, push_all};
use crate::state::{QuestBook, QuestState};
use crate::tables;
use crate::trigger::{accept_by_cond, update};

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct CoopBook {
    /// Unlocked chapters only, official's `STATE_ACCEPT`.
    pub(crate) chapters: BTreeMap<u32, CoopChapter>,
    pub(crate) viewed: BTreeSet<u32>,
    pub(crate) point: u32,
    /// Official `main_coop_map_[0]`, the running coop.
    pub(crate) main: Option<MainCoop>,
    /// Official `main_coop_map`'s quest keys: the running coop as each point quest started.
    pub(crate) snapshots: BTreeMap<QuestId, MainCoop>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct CoopChapter {
    pub points: BTreeMap<u32, CoopPoint>,
    /// Ending save point -> times finished with it.
    pub seen_endings: BTreeMap<u32, u32>,
    pub taken_rewards: BTreeSet<u32>,
    /// Official `cg_set`: the chapter's pictures unlocked.
    pub cgs: BTreeSet<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct CoopPoint {
    pub state: PointState,
    /// The coop starting this point resumes.
    pub start: MainCoop,
}

/// Official `CoopPoint::State`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum PointState {
    #[default]
    Unstarted = 0,
    Started = 1,
    Finished = 2,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct MainCoop {
    /// Its chapter's id.
    pub id: u32,
    pub status: MainCoopStatus,
    pub save_points: Vec<u32>,
    pub self_confidence: u32,
    pub normal_vars: BTreeMap<u32, i32>,
    pub temp_vars: BTreeMap<u32, i32>,
}

/// Official `MainCoop::Status`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum MainCoopStatus {
    #[default]
    Invalid = 0,
    Running = 1,
    Finished = 2,
}

impl PointState {
    pub(crate) const fn code(self) -> u32 {
        self as u32
    }

    pub(crate) fn from_code(code: u32) -> Self {
        match code {
            1 => Self::Started,
            2 => Self::Finished,
            _ => Self::Unstarted,
        }
    }

    fn wire(self) -> wire::coop_point::State {
        use wire::coop_point::State;

        match self {
            Self::Unstarted => State::UNSTARTED,
            Self::Started => State::STARTED,
            Self::Finished => State::FINISHED,
        }
    }
}

impl MainCoopStatus {
    pub(crate) const fn code(self) -> u32 {
        self as u32
    }

    pub(crate) fn from_code(code: u32) -> Self {
        match code {
            1 => Self::Running,
            2 => Self::Finished,
            _ => Self::Invalid,
        }
    }

    fn wire(self) -> wire::main_coop::Status {
        use wire::main_coop::Status;

        match self {
            Self::Invalid => Status::INVALID,
            Self::Running => Status::RUNNING,
            Self::Finished => Status::FINISHED,
        }
    }
}

/// Runtime only: each opening chapter's lock reasons as last sent.
#[derive(Component, Debug, Default)]
pub(crate) struct SentLocks(BTreeMap<u32, Vec<u32>>);

fn book(world: &World, player: Entity) -> Option<&CoopBook> {
    world.get::<CoopBook>(player)
}

/// Official `checkChapterOpen`: the begin time passed.
fn opening(world: &World, chapter: u32) -> bool {
    let data = tables(world);
    let row = data.quest().coop.chapters.get(chapter);
    row.is_some_and(|row| has_passed(world, &row.begin_time_str))
}

/// Official `getCoopPointChapterId`; 0 for no point.
fn point_chapter(coop: &CoopTables, point: u32) -> u32 {
    coop.points.get(point).map_or(0, |row| row.chapter_id)
}

/// Official `findCoopPoint`: the point of an unlocked chapter.
fn find_point(world: &World, player: Entity, point: u32) -> Option<&CoopPoint> {
    let chapter = point_chapter(&tables(world).quest().coop, point);
    book(world, player)?
        .chapters
        .get(&chapter)?
        .points
        .get(&point)
}

/// Official `getCoopChapterEndFinishCount`: the chapter's `POINT_END` points finished.
fn finished_ends(coop: &CoopTables, id: u32, chapter: &CoopChapter) -> u32 {
    let ends = coop
        .chapter_points(id)
        .filter(|row| row.point_type == CoopPointType::End);
    let finished = ends.filter(|row| {
        let point = chapter.points.get(&row.id);
        point.is_some_and(|point| point.state == PointState::Finished)
    });
    finished.count() as u32
}

/// Official `checkCoopCond`; a kind it does not know holds.
fn holds(world: &World, player: Entity, cond: &CoopCond) -> bool {
    let data = tables(world);
    let coop = &data.quest().coop;
    let arg = |index: usize| cond.args.get(index).copied().unwrap_or(0);
    let ends_finished = |id| {
        let chapter = book(world, player).and_then(|book| book.chapters.get(&id));
        chapter.map_or(0, |chapter| finished_ends(coop, id, chapter))
    };
    match cond.cond_type {
        CoopCondType::FinishQuest => is_quest_finished(world, player, QuestId(arg(0))),
        CoopCondType::PlayerLevel => level(world, player) >= arg(0),
        CoopCondType::CoopPointFinish => find_point(world, player, arg(0))
            .is_some_and(|point| point.state == PointState::Finished),
        // Fetter levels are not built.
        CoopCondType::AvatarFetterLevel => false,
        CoopCondType::ChapterEndAllFinish => {
            let (finished, total) = (ends_finished(arg(0)), coop.end_count(arg(0)));
            finished != 0 && total != 0 && finished == total
        }
        CoopCondType::ChapterEndFinishCount => ends_finished(arg(0)) >= arg(1),
        CoopCondType::None | CoopCondType::Unknown => true,
    }
}

/// The 1-based indices of the conds that fail, as official's `lock_reason_list`.
fn lock_reasons(world: &World, player: Entity, conds: &[CoopCond]) -> Vec<u32> {
    let failing = conds
        .iter()
        .enumerate()
        .filter(|(_, cond)| !holds(world, player, cond));
    failing.map(|(index, _)| index as u32 + 1).collect()
}

fn point_proto(id: u32, point: &CoopPoint) -> wire::CoopPoint {
    wire::CoopPoint {
        id,
        state: point.state.wire(),
        self_confidence: point.start.self_confidence,
        ..Default::default()
    }
}

/// Official `fillInProtoChapter`; `catch_up_cgs` runs first, as official unlocks while filling.
fn unlocked_proto(
    world: &World,
    player: Entity,
    id: u32,
    chapter: &CoopChapter,
) -> wire::CoopChapter {
    let data = tables(world);
    let coop = &data.quest().coop;
    let rewards = coop.rewards.iter().filter(|row| row.chapter_id == id);
    let reward = |row: &CoopRewardRow| wire::CoopReward {
        id: row.id,
        state: reward_state(world, player, chapter, row),
        ..Default::default()
    };
    let points = chapter.points.iter();

    wire::CoopChapter {
        id,
        state: wire::coop_chapter::State::ACCEPT,
        coop_cg_list: cg_protos(coop, id, chapter),
        coop_reward_list: rewards.map(reward).collect(),
        coop_point_list: points.map(|(&id, point)| point_proto(id, point)).collect(),
        seen_ending_map: chapter.seen_endings.iter().map(|(&k, &v)| (k, v)).collect(),
        total_end_count: coop.end_count(id),
        finished_end_count: finished_ends(coop, id, chapter),
        ..Default::default()
    }
}

/// The chapter's pictures by id, each with whether it is unlocked.
fn cg_protos(coop: &CoopTables, id: u32, chapter: &CoopChapter) -> Vec<wire::CoopCg> {
    let cg = |row: &CoopCgRow| wire::CoopCg {
        id: row.id,
        is_unlock: chapter.cgs.contains(&row.id),
        ..Default::default()
    };
    coop.chapter_cgs(id).map(cg).collect()
}

/// Official `fillInProtoChapter`'s unlock: pictures whose conds now hold join without a notify.
fn catch_up_cgs(world: &mut World, player: Entity, chapter: u32) -> Vec<u32> {
    let held = newly_held_cgs(world, player, chapter);
    if held.is_empty() {
        return held;
    }
    let mut book = world.get_mut::<CoopBook>(player);
    let unlocked = book
        .as_mut()
        .and_then(|book| book.chapters.get_mut(&chapter));
    if let Some(unlocked) = unlocked {
        unlocked.cgs.extend(held.iter().copied());
    }
    held
}

/// The chapter's locked pictures whose conds hold.
fn newly_held_cgs(world: &World, player: Entity, chapter: u32) -> Vec<u32> {
    let Some(unlocked) = book(world, player).and_then(|book| book.chapters.get(&chapter)) else {
        return Vec::new();
    };
    let data = tables(world);
    let cgs = data.quest().coop.chapter_cgs(chapter);
    let locked = cgs.filter(|row| !unlocked.cgs.contains(&row.id));
    let held = locked.filter(|row| {
        row.unlock_cond
            .iter()
            .all(|cond| holds(world, player, cond))
    });
    held.map(|row| row.id).collect()
}

/// Official `refreshChapterConds`' picture half: one `CoopCgUpdateNotify` per opening chapter.
fn refresh_cgs(world: &mut World, player: Entity) {
    let chapters: Vec<u32> = book(world, player)
        .map(|book| book.chapters.keys().copied().collect())
        .unwrap_or_default();
    for chapter in chapters {
        if !opening(world, chapter) {
            continue;
        }
        let cg_list = catch_up_cgs(world, player, chapter);
        let Some(uid) = audience(world, player).filter(|_| !cg_list.is_empty()) else {
            continue;
        };
        let notify = wire::CoopCgUpdateNotify {
            cg_list,
            ..Default::default()
        };
        send(world, Recipient::Player(uid), notify);
    }
}

/// Official `tryShowCoopCg`: the pictures this point shows, whether unlocked or not.
fn show_cgs(world: &mut World, player: Entity, point: u32) {
    if find_point(world, player, point).is_none() {
        return;
    }
    let data = tables(world);
    let cg_list: Vec<u32> = data
        .quest()
        .coop
        .point_cgs(point)
        .map(|row| row.id)
        .collect();
    let Some(uid) = audience(world, player).filter(|_| !cg_list.is_empty()) else {
        return;
    };
    let notify = wire::CoopCgShowNotify {
        cg_list,
        ..Default::default()
    };

    send(world, Recipient::Player(uid), notify);
}

/// Official `checkPictureValid`: a known picture, the traveller's gender, then unlocked.
pub fn check_picture(world: &World, player: Entity, cg: u32) -> Result<(), Retcode> {
    let data = tables(world);
    let row = data.quest().coop.cgs.get(cg).ok_or(Retcode::FAIL)?;
    let chapter = book(world, player).and_then(|book| book.chapters.get(&row.chapter_id));
    let unlocked = chapter.is_some_and(|chapter| chapter.cgs.contains(&cg));

    picture_fits(row.cg_type, born_male(world, player), unlocked)
}

/// `checkPictureValid` past its row; a player without a born avatar fits neither gender.
fn picture_fits(cg_type: CoopCgType, male: Option<bool>, unlocked: bool) -> Result<(), Retcode> {
    let fits = match cg_type {
        CoopCgType::Male => male == Some(true),
        CoopCgType::Female => male == Some(false),
        CoopCgType::None | CoopCgType::Unknown => true,
    };
    if !fits {
        return Err(Retcode::HOME_PICTURE_FRAME_COOP_CG_GENDER_ERROR);
    }
    let locked = Retcode::HOME_PICTURE_FRAME_COOP_CG_NOT_UNLOCK;
    unlocked.then_some(()).ok_or(locked)
}

fn reward_state(
    world: &World,
    player: Entity,
    chapter: &CoopChapter,
    row: &CoopRewardRow,
) -> wire::coop_reward::State {
    use wire::coop_reward::State;

    if chapter.taken_rewards.contains(&row.id) {
        State::TAKEN
    } else if lock_reasons(world, player, &row.reward_cond).is_empty() {
        State::UNLOCK
    } else {
        State::LOCK
    }
}

/// Official `fillInOpeningProtoChapter`.
fn opening_proto(world: &World, row: &CoopChapterRow, reasons: Vec<u32>) -> wire::CoopChapter {
    use wire::coop_chapter::State;

    let state = if reasons.is_empty() {
        State::COND_MEET
    } else {
        State::COND_NOT_MEET
    };
    wire::CoopChapter {
        id: row.id,
        state,
        lock_reason_list: reasons,
        total_end_count: tables(world).quest().coop.end_count(row.id),
        ..Default::default()
    }
}

/// Opening chapters not unlocked, with their lock reasons, in id order.
fn opening_locks(world: &World, player: Entity) -> Vec<(u32, Vec<u32>)> {
    let data = tables(world);
    let Some(book) = book(world, player) else {
        return Vec::new();
    };
    let rows = data.quest().coop.chapters.iter();
    let waiting = rows.filter(|row| !book.chapters.contains_key(&row.id));
    let open = waiting.filter(|row| has_passed(world, &row.begin_time_str));
    open.map(|row| (row.id, lock_reasons(world, player, &row.unlock_cond)))
        .collect()
}

/// The burst: `CoopDataNotify`, then the running coop when there is one.
pub(crate) fn notify_all(world: &mut World, player: Entity) {
    let unlocked: Vec<u32> = book(world, player)
        .map(|book| book.chapters.keys().copied().collect())
        .unwrap_or_default();
    for chapter in unlocked {
        catch_up_cgs(world, player, chapter);
    }
    let (Some(uid), Some(book)) = (uid(world, player), book(world, player)) else {
        return;
    };
    let data = tables(world);
    let locks = opening_locks(world, player);
    let unlocked = book
        .chapters
        .iter()
        .map(|(&id, chapter)| unlocked_proto(world, player, id, chapter));
    let opening = locks.iter().filter_map(|(id, reasons)| {
        let row = data.quest().coop.chapters.get(*id)?;
        Some(opening_proto(world, row, reasons.clone()))
    });
    let notify = wire::CoopDataNotify {
        chapter_list: unlocked.chain(opening).collect(),
        viewed_chapter_list: book.viewed.iter().copied().collect(),
        cur_coop_point: book.point,
        is_have_progress: book.main.is_some(),
        ..Default::default()
    };
    let main = book.main.as_ref().map(main_proto);

    world
        .entity_mut(player)
        .insert(SentLocks(locks.into_iter().collect()));
    send(world, Recipient::Player(uid), notify);
    if let Some(main) = main {
        let update = wire::MainCoopUpdateNotify {
            main_coop_list: vec![main],
            ..Default::default()
        };
        send(world, Recipient::Player(uid), update);
    }
}

fn main_proto(main: &MainCoop) -> wire::MainCoop {
    wire::MainCoop {
        id: main.id,
        status: main.status.wire(),
        save_point_id_list: main.save_points.clone(),
        self_confidence: main.self_confidence,
        normal_var_map: main.normal_vars.iter().map(|(&k, &v)| (k, v)).collect(),
        temp_var_map: main.temp_vars.iter().map(|(&k, &v)| (k, v)).collect(),
        ..Default::default()
    }
}

/// Official `notifyMainCoop`: the running coop, when there is one.
fn notify_main(world: &mut World, player: Entity) {
    let main = book(world, player).and_then(|book| book.main.as_ref());
    let (Some(uid), Some(main)) = (audience(world, player), main.map(main_proto)) else {
        return;
    };
    let notify = wire::MainCoopUpdateNotify {
        main_coop_list: vec![main],
        ..Default::default()
    };

    send(world, Recipient::Player(uid), notify);
}

/// Official `refreshChapterConds`: an opening chapter whose lock reasons changed is resent.
pub(crate) fn refresh(world: &mut World, player: Entity) {
    if book(world, player).is_none() {
        return;
    }
    refresh_cgs(world, player);
    let locks = opening_locks(world, player);
    let sent = world.get::<SentLocks>(player).map(|sent| sent.0.clone());
    let sent = sent.unwrap_or_default();
    let data = tables(world);
    let changed = locks
        .iter()
        .filter(|(id, reasons)| sent.get(id) != Some(reasons));
    let chapter_list: Vec<wire::CoopChapter> = changed
        .filter_map(|(id, reasons)| {
            let row = data.quest().coop.chapters.get(*id)?;
            Some(opening_proto(world, row, reasons.clone()))
        })
        .collect();

    world
        .entity_mut(player)
        .insert(SentLocks(locks.into_iter().collect()));
    let Some(uid) = audience(world, player).filter(|_| !chapter_list.is_empty()) else {
        return;
    };
    let notify = wire::CoopChapterUpdateNotify {
        chapter_list,
        ..Default::default()
    };
    send(world, Recipient::Player(uid), notify);
}

/// Official `initStartCoopPointConfig`; false without a config or with a default confidence of 0.
pub(crate) fn init_start(main: &mut MainCoop, config: Option<&MainCoopConfig>) -> bool {
    let Some(config) = config.filter(|config| config.default_confidence != 0) else {
        return false;
    };
    main.self_confidence = config.default_confidence;
    for (&key, var) in &config.temp_vars {
        main.temp_vars.insert(key, var.value);
    }

    true
}

/// Official `CoopChapter::initWhenCreate`: every point unstarted but the start point.
fn new_chapter(coop: &CoopTables, chapter: u32) -> Option<CoopChapter> {
    let fresh = |row: &CoopPointRow| {
        let start = MainCoop {
            id: chapter,
            ..MainCoop::default()
        };
        let point = CoopPoint {
            state: PointState::Unstarted,
            start,
        };
        (row.id, point)
    };
    let mut points: BTreeMap<u32, CoopPoint> = coop.chapter_points(chapter).map(fresh).collect();
    if points.is_empty() {
        return None;
    }

    let start = points.get_mut(&coop.start_point(chapter)?)?;
    start.state = PointState::Started;
    if !init_start(&mut start.start, coop.configs.get(&chapter)) {
        return None;
    }

    Some(CoopChapter {
        points,
        ..CoopChapter::default()
    })
}

/// Official `unlockCoopChapter`.
pub fn unlock_chapter(world: &mut World, player: Entity, chapter: u32) -> Result<(), Retcode> {
    if !opening(world, chapter) {
        return Err(Retcode::COOP_CHAPTER_NOT_OPEN);
    }
    let unlocked = book(world, player).is_none_or(|book| book.chapters.contains_key(&chapter));
    let data = tables(world);
    let row = data
        .quest()
        .coop
        .chapters
        .get(chapter)
        .ok_or(Retcode::FAIL)?;
    if unlocked {
        return Err(Retcode::FAIL);
    }
    if !lock_reasons(world, player, &row.unlock_cond).is_empty() {
        return Err(Retcode::COOP_COND_NOT_MEET);
    }
    if row.open_material_id.0 == 0 || row.open_material_num == 0 {
        return Err(Retcode::FAIL);
    }
    let cost = Cost(vec![ItemCount {
        item: row.open_material_id,
        count: row.open_material_num,
    }]);
    let reason = ActionReasonType::UNLOCK_COOP_CHAPTER;
    let token = check_cost(world, player, &cost, reason).map_err(|code| Retcode(code.0))?;
    let Some(state) = new_chapter(&data.quest().coop, chapter) else {
        debug!("coop chapter {chapter}: no start point or start config, unlock refused");
        return Err(Retcode::FAIL);
    };

    if let Some(mut book) = world.get_mut::<CoopBook>(player) {
        book.chapters.insert(chapter, state);
    }
    pay(world, token);
    notify_chapter(world, player, chapter);
    Ok(())
}

/// Official `startCoopPoint` and `internalStartCoopPoint`: the started coop, and whether the
/// point is a start point.
pub fn start_point(
    world: &mut World,
    player: Entity,
    point: u32,
) -> Result<(wire::MainCoop, bool), Retcode> {
    if WorldFacts::of(world, player).in_mp() {
        return Err(Retcode::FAIL);
    }
    let data = tables(world);
    let row = data.quest().coop.points.get(point).ok_or(Retcode::FAIL)?;
    let chapter = row.chapter_id;
    if !opening(world, chapter) {
        return Err(Retcode::COOP_CHAPTER_NOT_OPEN);
    }
    if book(world, player).is_none_or(|book| book.point == point) {
        return Err(Retcode::FAIL);
    }
    let state = find_point(world, player, point).ok_or(Retcode::FAIL)?;
    if state.state == PointState::Unstarted {
        return Err(Retcode::COOP_POINT_LOCKED);
    }
    let quest = row.accept_quest;
    if data.quest().subs.get(quest).is_none() {
        return Err(Retcode::FAIL);
    }
    let mut main = state.start.clone();
    main.status = MainCoopStatus::Running;
    let is_start = row.point_type == CoopPointType::Start;

    if book(world, player).is_some_and(|book| book.main.is_some()) {
        clear_progress(world, player);
    }
    cancel_series(world, player, chapter);
    if let Some(mut book) = world.get_mut::<CoopBook>(player) {
        book.point = point;
        book.main = Some(main.clone());
        book.snapshots.clear();
    }
    notify_main(world, player);
    if is_start {
        accept_by_cond(world, player, QuestCondType::MainCoopStart, None);
    } else {
        let accept = QuestOp::Accept {
            quest,
            source: AcceptSource::Coop,
            gate: Gate::Honour,
        };
        push(world, player, accept);
    }
    notify_progress(world, player);

    Ok((main_proto(&main), is_start))
}

/// Official `saveMainCoop`; the coop's save points after it.
pub fn save_main_coop(
    world: &mut World,
    player: Entity,
    req: &wire::SaveMainCoopReq,
) -> Result<Vec<u32>, Retcode> {
    let data = tables(world);
    let coop = &data.quest().coop;
    let config = coop.configs.get(&req.id);
    let listed = |point| config.is_some_and(|config| config.save_points.contains_key(&point));
    if !listed(req.save_point_id) {
        return Err(Retcode::FAIL);
    }
    if WorldFacts::of(world, player).in_mp() {
        return Err(Retcode::FAIL);
    }
    let book = book(world, player).ok_or(Retcode::FAIL)?;
    if !book.chapters.contains_key(&req.id) || point_chapter(coop, book.point) != req.id {
        return Err(Retcode::FAIL);
    }
    if !opening(world, req.id) {
        return Err(Retcode::COOP_CHAPTER_NOT_OPEN);
    }
    let main = book.main.as_ref().filter(|main| main.id == req.id);
    let main = main.ok_or(Retcode::FAIL)?;
    if main.save_points.contains(&req.save_point_id) {
        return Err(Retcode::FAIL);
    }
    if !main.save_points.iter().all(|&point| listed(point)) {
        return Err(Retcode::FAIL);
    }
    let max = config.map_or(0, |config| config.max_confidence);
    if req.self_confidence > max {
        return Err(Retcode::FAIL);
    }

    let temp_vars: BTreeMap<u32, i32> = req.temp_var_map.iter().map(|(&k, &v)| (k, v)).collect();
    let mut book = world.get_mut::<CoopBook>(player).ok_or(Retcode::FAIL)?;
    let main = book.main.as_mut().ok_or(Retcode::FAIL)?;
    main.save_points.push(req.save_point_id);
    main.self_confidence = req.self_confidence;
    main.normal_vars = req.normal_var_map.iter().map(|(&k, &v)| (k, v)).collect();
    main.temp_vars = temp_vars.clone();
    let save_points = main.save_points.clone();

    if let Some(uid) = uid(world, player) {
        for (key, value) in temp_vars {
            let set = MainCoopVarSet {
                uid,
                coop_id: req.id,
                key,
                value,
            };
            emit(world, set);
        }
    }
    notify_main(world, player);
    reached(world, player, req.id, req.save_point_id);
    Ok(save_points)
}

/// Official `triggerSaveMainCoop`, then `MainCoopSavePointEvent` for the quests.
fn reached(world: &mut World, player: Entity, coop: u32, point: u32) {
    let main = book(world, player).and_then(|book| book.main.as_ref());
    let save_points = main
        .map(|main| main.save_points.clone())
        .unwrap_or_default();
    if let Some(uid) = uid(world, player) {
        let saved = MainCoopSaved {
            uid,
            coop_id: coop,
            save_points,
        };
        emit(world, saved);
    }

    update(world, player, ContentEvent::CoopSavePoint { coop, point });
    accept_by_cond(world, player, QuestCondType::MainCoopEnterSavePoint, None);
}

/// Official `canFinishMainCoopInCurProgress`: an end point, when one is configured, must follow
/// the current point.
fn can_finish(world: &World, player: Entity, coop: &CoopTables, id: u32, ending: u32) -> bool {
    let Some(end) = coop.end_point(id, ending) else {
        return true;
    };
    let current = book(world, player).map_or(0, |book| book.point);
    find_point(world, player, end).is_some() && coop.is_edge(current, end)
}

/// Official `finishMainCoop`.
pub fn finish_main_coop(
    world: &mut World,
    player: Entity,
    id: u32,
    ending: u32,
) -> Result<(), Retcode> {
    let data = tables(world);
    let coop = &data.quest().coop;
    let book = book(world, player).ok_or(Retcode::FAIL)?;
    if book.main.as_ref().is_none_or(|main| main.id != id) {
        return Err(Retcode::FAIL);
    }
    let config = coop.configs.get(&id);
    let is_end = config.and_then(|config| config.save_points.get(&ending));
    if is_end != Some(&true) {
        return Err(Retcode::FAIL);
    }
    if WorldFacts::of(world, player).in_mp() {
        return Err(Retcode::FAIL);
    }
    if !book.chapters.contains_key(&id) || point_chapter(coop, book.point) != id {
        return Err(Retcode::FAIL);
    }
    if !opening(world, id) {
        return Err(Retcode::COOP_CHAPTER_NOT_OPEN);
    }
    if !can_finish(world, player, coop, id, ending) {
        return Err(Retcode::FAIL);
    }

    let mut book = world.get_mut::<CoopBook>(player).ok_or(Retcode::FAIL)?;
    if ending != 0
        && let Some(chapter) = book.chapters.get_mut(&id)
    {
        *chapter.seen_endings.entry(ending).or_default() += 1;
    }
    if let Some(main) = book.main.as_mut() {
        main.save_points.push(ending);
        main.status = MainCoopStatus::Finished;
    }

    notify_main(world, player);
    reached(world, player, id, ending);
    if let Some(end) = coop.end_point(id, ending) {
        finish_point(world, player, end);
        show_cgs(world, player, end);
    }
    clear_progress(world, player);
    notify_progress(world, player);
    notify_chapter(world, player, id);
    Ok(())
}

/// Official `onQuestFinish`'s `tryFinishCoopPoint`: the started, current point naming the quest.
pub(crate) fn on_quest_finished(world: &mut World, player: Entity, quest: QuestId) {
    let Some(point) = tables(world).quest().coop.point_of_end_quest(quest) else {
        return;
    };
    let state = find_point(world, player, point).map(|point| point.state);
    if state.is_none_or(|state| state == PointState::Unstarted) {
        debug!("coop point {point} is not started, quest {quest:?} finishes nothing");
        return;
    }
    if book(world, player).is_none_or(|book| book.point != point) {
        debug!("coop point {point} is not the current one, quest {quest:?} finishes nothing");
        return;
    }

    finish_point(world, player, point);
    // Official shows them again for an already finished point too.
    show_cgs(world, player, point);
}

/// The chain check's hangout entry: `point` reached, then started as `StartCoopPointReq` would.
pub(crate) fn enter_reached_point(world: &mut World, player: Entity, point: u32) {
    let data = tables(world);
    let coop = &data.quest().coop;
    let chapter = point_chapter(coop, point);
    if world.get::<CoopBook>(player).is_none() {
        world.entity_mut(player).insert(CoopBook::default());
    }
    let Some(mut book) = world.get_mut::<CoopBook>(player) else {
        return;
    };
    let chapter_state = match book.chapters.entry(chapter) {
        Entry::Occupied(entry) => entry.into_mut(),
        Entry::Vacant(entry) => {
            let Some(state) = new_chapter(coop, chapter) else {
                return;
            };
            entry.insert(state)
        }
    };
    let reached = chapter_state.points.get_mut(&point);
    if let Some(reached) = reached.filter(|reached| reached.state == PointState::Unstarted) {
        reached.state = PointState::Started;
    }

    if let Err(code) = start_point(world, player, point) {
        debug!("coop point {point} refused its start: {code:?}");
    }
}

/// Official `canAcceptCoopPointNormalQuest`: a quest with coop points waits for one of them.
pub(crate) fn can_accept_quest(world: &World, player: Entity, quest: QuestId) -> bool {
    let data = tables(world);
    let coop = &data.quest().coop;
    let Some(points) = coop.quest_points.get(&quest) else {
        return true;
    };
    let current = book(world, player).map_or(0, |book| book.point);

    match coop.point_of_accept_quest(quest) {
        Some(point) => point == current || coop.is_edge(current, point),
        None => points.contains(&current),
    }
}

/// Official `onQuestStart`'s `processCoopQuestStart`.
pub(crate) fn on_quest_started(world: &mut World, player: Entity, quest: QuestId) {
    let data = tables(world);
    let coop = &data.quest().coop;
    let rewind = data
        .quest()
        .subs
        .get(quest)
        .is_some_and(|row| row.is_rewind);
    let Some(points) = coop.quest_points.get(&quest).filter(|_| rewind) else {
        return;
    };
    let Some(current) = book(world, player)
        .filter(|book| book.main.is_some())
        .map(|book| book.point)
    else {
        debug!("no coop progress, quest {quest} moves no point");
        return;
    };

    let Some(point) = coop.point_of_accept_quest(quest) else {
        if points.contains(&current) {
            restore_or_snapshot(world, player, quest);
        } else {
            warn!("quest {quest} belongs to coop points {points:?}, not to the current {current}");
        }
        return;
    };
    if point == current {
        restore_or_snapshot(world, player, quest);
        return;
    }
    if !coop.is_edge(current, point) || find_point(world, player, point).is_none() {
        warn!("coop point {current} has no edge to {point}, quest {quest} moves nothing");
        return;
    }

    enter_point(world, player, point);
    if let Some(mut book) = world.get_mut::<CoopBook>(player) {
        let running = book.main.clone().unwrap_or_default();
        book.snapshots = BTreeMap::from([(quest, running)]);
    }
    remove_point_quests(world, player, &coop.quests_of_point(current));
}

/// Official `processCoopQuestStart`'s own-point arm: a held snapshot comes back, else one is taken.
fn restore_or_snapshot(world: &mut World, player: Entity, quest: QuestId) {
    let data = tables(world);
    let Some(mut book) = world.get_mut::<CoopBook>(player) else {
        return;
    };
    let Some(running) = book.main.clone() else {
        return;
    };
    let Some(snapshot) = book.snapshots.get(&quest).cloned() else {
        book.snapshots.insert(quest, running);
        return;
    };

    let config = data.quest().coop.configs.get(&snapshot.id);
    let is_coop_var = |var| {
        config
            .and_then(|config| config.temp_vars.get(&var))
            .is_some_and(|var| var.is_coop_var)
    };
    book.main = Some(restored(&running, &snapshot, is_coop_var));

    notify_main(world, player);
}

/// Official `updateCurMainCoop`: the snapshot over the running coop, its coop vars kept.
fn restored(
    running: &MainCoop,
    snapshot: &MainCoop,
    is_coop_var: impl Fn(u32) -> bool,
) -> MainCoop {
    let mut temp_vars: BTreeMap<u32, i32> = running
        .temp_vars
        .iter()
        .filter(|(var, _)| is_coop_var(**var))
        .map(|(&var, &value)| (var, value))
        .collect();
    for (&var, &value) in &snapshot.temp_vars {
        if !is_coop_var(var) {
            temp_vars.insert(var, value);
        }
    }

    MainCoop {
        temp_vars,
        ..snapshot.clone()
    }
}

/// Official `onRollbackRemoveQuest`: the steps after the target lose their snapshots.
pub(crate) fn on_rollback(world: &mut World, player: Entity, main: MainQuestId, to: QuestId) {
    let data = tables(world);
    let Some(mut book) = world.get_mut::<CoopBook>(player) else {
        return;
    };
    let holds = book.point != 0 && book.main.is_some() && book.snapshots.contains_key(&to);
    if !holds {
        return;
    }

    let later = data.quest().subs_of(main).iter().rev();
    for quest in later.take_while(|&&quest| quest != to) {
        book.snapshots.remove(quest);
    }
}

/// Moves a save's current point along the edges whose start quests already ran.
pub(crate) fn repair_point(world: &mut World, player: Entity) {
    let Some(saved) = book(world, player)
        .filter(|book| book.main.is_some())
        .map(|book| book.point)
    else {
        return;
    };

    let mut path = vec![saved];
    let mut point = saved;
    while let Some(next) = ran_post_point(world, player, point) {
        if path.contains(&next) {
            break;
        }
        path.push(next);
        point = next;
    }
    if point == saved {
        return;
    }

    let data = tables(world);
    let Some(mut book) = world.get_mut::<CoopBook>(player) else {
        return;
    };
    let running = book.main.clone().unwrap_or_default();
    for &step in &path[1..] {
        let chapter = point_chapter(&data.quest().coop, step);
        let state = book
            .chapters
            .get_mut(&chapter)
            .and_then(|chapter| chapter.points.get_mut(&step));
        if let Some(state) = state.filter(|state| state.state == PointState::Unstarted) {
            state.state = PointState::Started;
            state.start = running.clone();
        }
    }
    book.point = point;
    book.snapshots.clear();

    warn!("coop point {saved} was saved behind its quests, moved to {point}");
}

/// The post point whose start quest has run, the move official made when it started.
fn ran_post_point(world: &World, player: Entity, point: u32) -> Option<u32> {
    let data = tables(world);
    let quests = data.quest();
    let book = world.get::<QuestBook>(player)?;
    let posts = &quests.coop.points.get(point)?.post_point_list;
    let ran = |next: &u32| {
        let start = quests.coop.points.get(*next).map(|row| row.accept_quest);
        let moves = start.filter(|&quest| {
            let rewind = quests.subs.get(quest).is_some_and(|row| row.is_rewind);
            rewind && quests.coop.quest_points.contains_key(&quest)
        });
        let started = moves
            .and_then(|quest| book.quest(quest))
            .is_some_and(|live| live.state != QuestState::Unstarted);
        started && find_point(world, player, *next).is_some()
    };

    posts.iter().copied().find(ran)
}

/// Starts the point with the running coop as its resume state, then makes it current.
fn enter_point(world: &mut World, player: Entity, point: u32) {
    let chapter = point_chapter(&tables(world).quest().coop, point);
    let Some(mut book) = world.get_mut::<CoopBook>(player) else {
        return;
    };
    let running = book.main.clone().unwrap_or_default();
    let Some(state) = book
        .chapters
        .get_mut(&chapter)
        .and_then(|chapter| chapter.points.get_mut(&point))
    else {
        return;
    };
    if state.state == PointState::Unstarted {
        state.state = PointState::Started;
    }
    state.start = running;
    let proto = point_proto(point, state);
    book.point = point;

    if let Some(uid) = audience(world, player) {
        let notify = wire::CoopPointUpdateNotify {
            coop_point: Some(proto),
            ..Default::default()
        };
        send(world, Recipient::Player(uid), notify);
    }
    notify_progress(world, player);
}

/// Official `tryRemoveCoopPointQuest`: the left point's quests go, their parent's record too.
fn remove_point_quests(world: &mut World, player: Entity, quests: &[QuestId]) {
    let data = tables(world);
    let Some(mut book) = world.get_mut::<QuestBook>(player) else {
        return;
    };
    let mut live = Vec::new();
    for &quest in quests {
        if book.quest(quest).is_some() {
            live.push(quest);
        }
        let main = data.quest().subs.get(quest).map(|row| row.main);
        if let Some(parent) = main.and_then(|main| book.parents.get_mut(&main)) {
            parent.children.remove(&quest);
        }
    }

    let removals = live.into_iter().map(|quest| QuestOp::Remove {
        quest,
        tell: Tell::Client,
        kind: RemoveKind::Rollback,
    });
    push_all(world, player, removals);
}

/// Marks a point finished, tells the client and rechecks the chapter conds that read points.
fn finish_point(world: &mut World, player: Entity, point: u32) {
    let chapter = point_chapter(&tables(world).quest().coop, point);
    let Some(mut book) = world.get_mut::<CoopBook>(player) else {
        return;
    };
    let chapters = &mut book.chapters;
    let state = chapters
        .get_mut(&chapter)
        .and_then(|chapter| chapter.points.get_mut(&point));
    let Some(state) = state.filter(|state| state.state != PointState::Finished) else {
        return;
    };
    state.state = PointState::Finished;
    let proto = point_proto(point, state);

    if let Some(uid) = audience(world, player) {
        let notify = wire::CoopPointUpdateNotify {
            coop_point: Some(proto),
            ..Default::default()
        };
        send(world, Recipient::Player(uid), notify);
    }
    refresh(world, player);
}

/// Official `reloadChapterStartCoopPointConfig`: each start coop follows the current config.
pub(crate) fn on_login(world: &mut World, player: Entity) {
    let data = tables(world);
    let coop = &data.quest().coop;
    let Some(mut book) = world.get_mut::<CoopBook>(player) else {
        return;
    };

    for (&id, chapter) in &mut book.chapters {
        let start = coop.start_point(id);
        let Some(point) = start.and_then(|start| chapter.points.get_mut(&start)) else {
            debug!("coop chapter {id}: its start point is not saved");
            continue;
        };
        if !init_start(&mut point.start, coop.configs.get(&id)) {
            debug!("coop chapter {id}: no start config to reload");
        }
    }
}

/// Official `cancelCookTask`: the progress goes, the chapter stays unlocked.
pub fn cancel_task(world: &mut World, player: Entity, chapter: u32) -> Result<(), Retcode> {
    if WorldFacts::of(world, player).in_mp() {
        return Err(Retcode::FAIL);
    }
    let unlocked = book(world, player).is_some_and(|book| book.chapters.contains_key(&chapter));
    if !unlocked {
        return Err(Retcode::FAIL);
    }
    if !opening(world, chapter) {
        return Err(Retcode::COOP_CHAPTER_NOT_OPEN);
    }

    clear_progress(world, player);
    notify_progress(world, player);
    Ok(())
}

/// Official `clearCoopProgress`: the coop goes out `INVALID`, then its series' quests cancel.
fn clear_progress(world: &mut World, player: Entity) {
    let Some(mut book) = world.get_mut::<CoopBook>(player) else {
        return;
    };
    let point = std::mem::take(&mut book.point);
    let main = book.main.take();
    book.snapshots.clear();
    let data = tables(world);
    let point_chapter = point_chapter(&data.quest().coop, point);
    let main_id = main.as_ref().map_or(0, |main| main.id);

    if let (Some(main), Some(uid)) = (main, audience(world, player)) {
        let mut invalid = main_proto(&main);
        invalid.status = wire::main_coop::Status::INVALID;
        let notify = wire::MainCoopUpdateNotify {
            main_coop_list: vec![invalid],
            ..Default::default()
        };
        send(world, Recipient::Player(uid), notify);
    }
    let chapters = BTreeSet::from([point_chapter, main_id]);
    for chapter in chapters.into_iter().filter(|&chapter| chapter != 0) {
        cancel_series(world, player, chapter);
    }
}

/// Official `clearCoopQuestSeries`: every live parent of the coop's quest series cancels.
fn cancel_series(world: &mut World, player: Entity, chapter: u32) {
    let data = tables(world);
    let Some(series) = data
        .quest()
        .coop
        .mains
        .get(chapter)
        .map(|row| row.main_quest_series)
    else {
        return;
    };
    if series == 0 {
        return;
    }
    let mains = data.quest().mains.iter().filter(|row| row.series == series);

    for main in mains {
        if parent_state(world, player, main.id).is_some() {
            push(world, player, QuestOp::CancelParent { main: main.id });
        }
    }
}

/// Official `notifyCoopProgress`.
fn notify_progress(world: &mut World, player: Entity) {
    let (Some(uid), Some(book)) = (audience(world, player), book(world, player)) else {
        return;
    };
    let notify = wire::CoopProgressUpdateNotify {
        cur_coop_point: book.point,
        is_have_progress: book.main.is_some(),
        ..Default::default()
    };

    send(world, Recipient::Player(uid), notify);
}

/// Official `notifyChapterUpdate`: an unlocked chapter only, else nothing.
fn notify_chapter(world: &mut World, player: Entity, chapter: u32) {
    catch_up_cgs(world, player, chapter);
    let (Some(uid), Some(book)) = (audience(world, player), book(world, player)) else {
        return;
    };
    let Some(unlocked) = book.chapters.get(&chapter) else {
        debug!("coop chapter {chapter} is not unlocked, no chapter update");
        return;
    };
    let proto = unlocked_proto(world, player, chapter, unlocked);
    let notify = wire::CoopChapterUpdateNotify {
        chapter_list: vec![proto],
        ..Default::default()
    };

    send(world, Recipient::Player(uid), notify);
}

/// Official `takeCoopReward`: once per reward, from an unlocked chapter, its conds met.
pub fn take_reward(world: &mut World, player: Entity, reward: u32) -> Result<(), Retcode> {
    let data = tables(world);
    let row = data.quest().coop.rewards.get(reward).ok_or(Retcode::FAIL)?;
    let book = book(world, player).ok_or(Retcode::FAIL)?;
    let chapter = book.chapters.get(&row.chapter_id).ok_or(Retcode::FAIL)?;
    if chapter.taken_rewards.contains(&reward) {
        return Err(Retcode::COOP_REWARD_HAS_TAKEN);
    }
    if !lock_reasons(world, player, &row.reward_cond).is_empty() {
        return Err(Retcode::COOP_COND_NOT_MEET);
    }
    let items = data
        .drops()
        .rewards
        .get(row.reward_id)
        .map(|reward| reward.reward_item_list.clone())
        .unwrap_or_default();
    let reason = ActionReason::limited(
        ActionReasonType::TAKE_COOP_REWARD,
        ItemLimitType::COOP_TASK_REWARD,
    );
    check_grant(world, player, &items, reason).map_err(|code| Retcode(code.0))?;

    if check_and_record_reward(world, player, row.reward_id, reason.item_limit) {
        grant(world, player, &items, reason);
    }
    if let Some(mut book) = world.get_mut::<CoopBook>(player)
        && let Some(chapter) = book.chapters.get_mut(&row.chapter_id)
    {
        chapter.taken_rewards.insert(reward);
    }
    Ok(())
}

/// Official `setChapterViewed`.
pub fn set_viewed(world: &mut World, player: Entity, chapter: u32) -> Result<(), Retcode> {
    if !opening(world, chapter) {
        return Err(Retcode::COOP_CHAPTER_NOT_OPEN);
    }
    let mut book = world.get_mut::<CoopBook>(player).ok_or(Retcode::FAIL)?;
    if !book.viewed.insert(chapter) {
        return Err(Retcode::FAIL);
    }
    Ok(())
}

fn live(world: &World, player: Entity, id: u32) -> Option<&MainCoop> {
    let main = book(world, player)?.main.as_ref()?;
    (main.id == id).then_some(main)
}

fn param(cond: &QuestCond, index: usize) -> u32 {
    let value = cond.params.get(index).copied().unwrap_or(0);
    u32::try_from(value).unwrap_or(0)
}

/// Official `isMainCoopHasSavePoint`.
fn has_save_point(world: &World, player: Entity, id: u32, point: u32) -> bool {
    let main = live(world, player, id);
    main.is_some_and(|main| main.save_points.contains(&point))
}

pub(crate) fn main_coop_start(cx: &CondCx, cond: &QuestCond) -> bool {
    let main = live(cx.world, cx.player, param(cond, 0));
    main.is_some_and(|main| main.status == MainCoopStatus::Running)
}

pub(crate) fn main_coop_enter_save_point(cx: &CondCx, cond: &QuestCond) -> bool {
    has_save_point(cx.world, cx.player, param(cond, 0), param(cond, 1))
}

/// The content's p0 and p1, the coop and its save point; official skips a content with fewer.
fn save_point_params(content: &QuestContent) -> Option<(u32, u32)> {
    let [coop, point, ..] = content.params[..] else {
        return None;
    };
    Some((u32::try_from(coop).ok()?, u32::try_from(point).ok()?))
}

/// Content `MAIN_COOP_ENTER_SAVE_POINT`: p0 the coop, p1 the save point.
pub(crate) fn main_coop_enter_save_point_content(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::CoopSavePoint { coop, point } = *event else {
        return None;
    };
    let matches = save_point_params(content) == Some((coop, point));
    matches.then_some(Step::Set(1))
}

/// Official `Quest::initContentProgress`: already reached when the held coop has the save point.
pub(crate) fn main_coop_enter_save_point_now(
    cx: &ContentCx,
    content: &QuestContent,
) -> Option<u32> {
    let (coop, point) = save_point_params(content)?;
    has_save_point(cx.world, cx.player, coop, point).then_some(1)
}

/// Content `MAIN_COOP_ENTER_ANY_SAVE_POINT`: p0 the coop.
pub(crate) fn main_coop_enter_any_save_point(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::CoopSavePoint { coop, .. } = *event else {
        return None;
    };
    first_is(content, coop).then_some(Step::Add(1))
}

/// Official `tryFailMainCoop`: param 0 is the fail text; the series' running coop fails.
pub(crate) fn fail_maincoop(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let textmap_id = exec
        .params
        .first()
        .ok_or(ExecError::MissingParam { index: 0 })?;
    let data = tables(cx.world);
    let series = data
        .quest()
        .mains
        .get(cx.main)
        .map_or(0, |main| main.series);
    let Some(coop) = data.quest().coop.main_of_series(series).map(|row| row.id) else {
        return Ok(());
    };
    let running =
        live(cx.world, cx.player, coop).is_some_and(|main| main.status == MainCoopStatus::Running);
    if !running {
        debug!("main coop {coop} is not running, nothing to fail");
        return Ok(());
    }

    clear_progress(cx.world, cx.player);
    notify_progress(cx.world, cx.player);
    notify_chapter(cx.world, cx.player, coop);
    let Some(uid) = audience(cx.world, cx.player) else {
        return Ok(());
    };
    let notify = wire::MainCoopFailNotify {
        chapter_id: coop,
        textmap_id: textmap_id.to_string(),
        ..Default::default()
    };
    send(cx.world, Recipient::Player(uid), notify);
    Ok(())
}

fn retcode(result: Result<(), Retcode>) -> i32 {
    result.err().unwrap_or(Retcode::SUCC).0
}

pub(crate) fn on_unlock_chapter(
    world: &mut World,
    ctx: &HandlerCtx,
    req: wire::UnlockCoopChapterReq,
) -> wire::UnlockCoopChapterRsp {
    wire::UnlockCoopChapterRsp {
        chapter_id: req.chapter_id,
        retcode: retcode(unlock_chapter(world, ctx.player, req.chapter_id)),
        ..Default::default()
    }
}

pub(crate) fn on_start_point(
    world: &mut World,
    ctx: &HandlerCtx,
    req: wire::StartCoopPointReq,
) -> wire::StartCoopPointRsp {
    let mut rsp = wire::StartCoopPointRsp {
        coop_point: req.coop_point,
        ..Default::default()
    };
    match start_point(world, ctx.player, req.coop_point) {
        Ok((main, is_start)) => {
            rsp.start_main_coop = Some(main);
            rsp.is_start = is_start;
        }
        Err(code) => rsp.retcode = code.0,
    }

    rsp
}

pub(crate) fn on_save_main_coop(
    world: &mut World,
    ctx: &HandlerCtx,
    req: wire::SaveMainCoopReq,
) -> wire::SaveMainCoopRsp {
    let mut rsp = wire::SaveMainCoopRsp {
        id: req.id,
        ..Default::default()
    };
    match save_main_coop(world, ctx.player, &req) {
        Ok(save_points) => rsp.save_point_id_list = save_points,
        Err(code) => rsp.retcode = code.0,
    }

    rsp
}

pub(crate) fn on_finish_main_coop(
    world: &mut World,
    ctx: &HandlerCtx,
    req: wire::FinishMainCoopReq,
) -> wire::FinishMainCoopRsp {
    let finished = finish_main_coop(world, ctx.player, req.id, req.ending_save_point_id);
    wire::FinishMainCoopRsp {
        id: req.id,
        ending_save_point_id: req.ending_save_point_id,
        retcode: retcode(finished),
        ..Default::default()
    }
}

pub(crate) fn on_cancel_task(
    world: &mut World,
    ctx: &HandlerCtx,
    req: wire::CancelCoopTaskReq,
) -> wire::CancelCoopTaskRsp {
    wire::CancelCoopTaskRsp {
        chapter_id: req.chapter_id,
        retcode: retcode(cancel_task(world, ctx.player, req.chapter_id)),
        ..Default::default()
    }
}

pub(crate) fn on_take_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    req: wire::TakeCoopRewardReq,
) -> wire::TakeCoopRewardRsp {
    wire::TakeCoopRewardRsp {
        reward_config_id: req.reward_config_id,
        retcode: retcode(take_reward(world, ctx.player, req.reward_config_id)),
        ..Default::default()
    }
}

pub(crate) fn on_set_viewed(
    world: &mut World,
    ctx: &HandlerCtx,
    req: wire::SetCoopChapterViewedReq,
) -> wire::SetCoopChapterViewedRsp {
    wire::SetCoopChapterViewedRsp {
        chapter_id: req.chapter_id,
        retcode: retcode(set_viewed(world, ctx.player, req.chapter_id)),
        ..Default::default()
    }
}

/// Official `onSaveCoopDialogReq`: both ids echoed with 0; 3.4's `saveCoopDialog` stores nothing.
pub(crate) fn on_save_dialog(
    _: &mut World,
    _: &HandlerCtx,
    req: wire::SaveCoopDialogReq,
) -> wire::SaveCoopDialogRsp {
    wire::SaveCoopDialogRsp {
        main_coop_id: req.main_coop_id,
        dialog_id: req.dialog_id,
        retcode: Retcode::SUCC.0,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::item::{RewardCounts, count};
    use open_shen_proto::MessageKind;
    use open_shen_resources::{CoopTempVar, QuestContentType};
    use open_shen_types::ItemId;

    use super::*;
    use crate::gate::Gate;
    use crate::ops::AcceptSource;
    use crate::state::{ParentQuestState, QuestState};
    use crate::testing::{
        COOP_CG, COOP_CHAPTER, COOP_CONFIDENCE, COOP_END, COOP_ENDING, COOP_FOLLOW, COOP_LATER,
        COOP_LOOSE_ENDING, COOP_MAIN, COOP_MAX_CONFIDENCE, COOP_MIDDLE, COOP_MIDDLE_QUEST,
        COOP_OPENING, COOP_POINT, COOP_QUEST, COOP_REWARD, COOP_REWARD_ITEMS, COOP_SAVE, Harness,
        MATERIAL, QUEST, REWARD_MORA, content, kinds, of, run_exec,
    };

    fn chapters(harness: &mut Harness) -> Vec<(u32, wire::coop_chapter::State, Vec<u32>)> {
        let data = harness.only_sent::<wire::CoopDataNotify>();
        let chapters = data.chapter_list.into_iter();
        chapters
            .map(|chapter| (chapter.id, chapter.state, chapter.lock_reason_list))
            .collect()
    }

    fn give_material(harness: &mut Harness) {
        let items = [ItemCount {
            item: MATERIAL,
            count: 1,
        }];
        let reason = ActionReason::new(ActionReasonType::TAKE_COOP_REWARD);
        grant(&mut harness.world, harness.player, &items, reason);
    }

    fn running(harness: &mut Harness) {
        let mut book = harness.world.get_mut::<CoopBook>(harness.player).unwrap();
        book.point = COOP_POINT;
        book.main = Some(MainCoop {
            id: COOP_CHAPTER,
            status: MainCoopStatus::Running,
            save_points: vec![5],
            ..MainCoop::default()
        });
    }

    fn unlock_directly(harness: &mut Harness, chapter: u32) {
        let mut book = harness.world.get_mut::<CoopBook>(harness.player).unwrap();
        book.chapters.insert(chapter, CoopChapter::default());
    }

    /// `COOP_CHAPTER` unlocked through the request, its packets dropped.
    fn unlocked() -> Harness {
        let mut harness = Harness::with_live_quest();
        harness.push(QuestOp::Finish { quest: QUEST });
        harness.set_level(2);
        give_material(&mut harness);
        unlock_chapter(&mut harness.world, harness.player, COOP_CHAPTER).unwrap();
        harness.settle();
        harness.sent();
        harness.clear_events();
        harness
    }

    /// `unlocked` with the start point running.
    fn started() -> Harness {
        let mut harness = unlocked();
        start_point(&mut harness.world, harness.player, COOP_POINT).unwrap();
        harness.settle();
        harness.sent();
        harness.clear_events();
        harness
    }

    fn set_point(harness: &mut Harness, point: u32, state: PointState) {
        let mut book = harness.world.get_mut::<CoopBook>(harness.player).unwrap();
        let chapter = book.chapters.get_mut(&COOP_CHAPTER).unwrap();
        chapter.points.get_mut(&point).unwrap().state = state;
    }

    fn coop_book(harness: &Harness) -> &CoopBook {
        harness.world.get::<CoopBook>(harness.player).unwrap()
    }

    fn coop_book_mut(harness: &mut Harness) -> Mut<'_, CoopBook> {
        harness.world.get_mut::<CoopBook>(harness.player).unwrap()
    }

    fn save(point: u32, self_confidence: u32) -> wire::SaveMainCoopReq {
        wire::SaveMainCoopReq {
            id: COOP_CHAPTER,
            save_point_id: point,
            self_confidence,
            ..Default::default()
        }
    }

    fn mora(harness: &Harness) -> u32 {
        count(&harness.world, harness.player, ItemId(202))
    }

    fn quest_state(harness: &Harness, quest: QuestId) -> Option<QuestState> {
        harness.book().quest(quest).map(|quest| quest.state)
    }

    #[test]
    fn the_burst_lists_opening_chapters_with_1_based_lock_reasons() {
        use wire::coop_chapter::State;

        let mut harness = Harness::new();

        notify_all(&mut harness.world, harness.player);

        let listed = chapters(&mut harness);
        assert_eq!(listed, [(COOP_CHAPTER, State::COND_NOT_MEET, vec![1, 2])]);
    }

    fn cgs_of(chapter: &wire::CoopChapter) -> Vec<(u32, bool)> {
        let cgs = chapter.coop_cg_list.iter();
        cgs.map(|cg| (cg.id, cg.is_unlock)).collect()
    }

    fn holds_cg(harness: &Harness) -> bool {
        let chapter = coop_book(harness).chapters.get(&COOP_CHAPTER);
        chapter.is_some_and(|chapter| chapter.cgs.contains(&COOP_CG))
    }

    fn burst_chapter(harness: &mut Harness) -> wire::CoopChapter {
        notify_all(&mut harness.world, harness.player);
        let data = harness.only_sent::<wire::CoopDataNotify>();
        let mut chapters = data.chapter_list.into_iter();
        chapters.find(|chapter| chapter.id == COOP_CHAPTER).unwrap()
    }

    #[test]
    fn an_unlocked_chapter_lists_its_pictures_locked_until_their_conds_hold() {
        let mut harness = unlocked();

        let chapter = burst_chapter(&mut harness);

        assert_eq!(cgs_of(&chapter), [(COOP_CG, false)]);
        assert!(!holds_cg(&harness));
    }

    #[test]
    fn a_picture_whose_conds_already_hold_is_listed_unlocked_and_kept() {
        let mut harness = unlocked();
        coop_book_mut(&mut harness)
            .chapters
            .get_mut(&COOP_CHAPTER)
            .unwrap()
            .points
            .insert(COOP_END, CoopPoint::default());
        set_point(&mut harness, COOP_END, PointState::Finished);

        let chapter = burst_chapter(&mut harness);

        assert_eq!(cgs_of(&chapter), [(COOP_CG, true)]);
        assert!(holds_cg(&harness));
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn finishing_the_pictures_point_unlocks_then_shows_it() {
        let mut harness = started();
        let player = harness.player;
        set_point(&mut harness, COOP_MIDDLE, PointState::Started);
        start_point(&mut harness.world, player, COOP_MIDDLE).unwrap();
        harness.sent();

        finish_main_coop(&mut harness.world, player, COOP_CHAPTER, COOP_ENDING).unwrap();

        let sent = harness.sent();
        let sent_kinds = kinds(&sent);
        let unlocked = of::<wire::CoopCgUpdateNotify>(&sent);
        let shown = of::<wire::CoopCgShowNotify>(&sent);
        assert_eq!(unlocked[0].cg_list, [COOP_CG]);
        assert_eq!(shown[0].cg_list, [COOP_CG]);
        let at = |kind| sent_kinds.iter().position(|&sent| sent == kind).unwrap();
        let (update, show) = (
            MessageKind::CoopCgUpdateNotify,
            MessageKind::CoopCgShowNotify,
        );
        assert!(at(update) < at(show), "{sent_kinds:?}");
        assert!(holds_cg(&harness));
    }

    #[test]
    fn a_frame_picture_needs_a_known_row_and_a_born_traveller_of_its_gender() {
        let harness = unlocked();
        let (world, player) = (&harness.world, harness.player);

        assert_eq!(check_picture(world, player, 404), Err(Retcode::FAIL));
        assert_eq!(
            check_picture(world, player, COOP_CG),
            Err(Retcode::HOME_PICTURE_FRAME_COOP_CG_GENDER_ERROR)
        );
    }

    #[test]
    fn a_frame_picture_fits_its_gender_before_it_must_be_unlocked() {
        let gender = Err(Retcode::HOME_PICTURE_FRAME_COOP_CG_GENDER_ERROR);
        let locked = Err(Retcode::HOME_PICTURE_FRAME_COOP_CG_NOT_UNLOCK);

        assert_eq!(picture_fits(CoopCgType::Male, Some(false), false), gender);
        assert_eq!(picture_fits(CoopCgType::Female, None, true), gender);
        assert_eq!(picture_fits(CoopCgType::Female, Some(false), false), locked);
        assert_eq!(picture_fits(CoopCgType::None, None, false), locked);
        assert_eq!(picture_fits(CoopCgType::Male, Some(true), true), Ok(()));
        assert_eq!(picture_fits(CoopCgType::None, Some(false), true), Ok(()));
    }

    #[test]
    fn a_chapter_is_resent_when_its_reasons_change_and_meets_once_they_hold() {
        use wire::coop_chapter::State;

        let mut harness = Harness::with_live_quest();
        notify_all(&mut harness.world, harness.player);
        harness.sent();

        harness.push(QuestOp::Finish { quest: QUEST });
        let after_quest = of::<wire::CoopChapterUpdateNotify>(&harness.sent());
        harness.set_level(2);
        refresh(&mut harness.world, harness.player);
        let after_level = harness.only_sent::<wire::CoopChapterUpdateNotify>();
        refresh(&mut harness.world, harness.player);

        assert_eq!(after_quest[0].chapter_list[0].lock_reason_list, [2]);
        let chapter = &after_level.chapter_list[0];
        assert_eq!(
            (chapter.id, chapter.state),
            (COOP_CHAPTER, State::COND_MEET)
        );
        assert!(chapter.lock_reason_list.is_empty());
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn an_unlock_refuses_in_official_order_then_pays_and_starts_the_chapter() {
        use wire::coop_point::State;

        let mut harness = Harness::with_live_quest();
        let player = harness.player;

        let later = unlock_chapter(&mut harness.world, player, COOP_LATER);
        let unmet = unlock_chapter(&mut harness.world, player, COOP_CHAPTER);
        harness.push(QuestOp::Finish { quest: QUEST });
        harness.set_level(2);
        let poor = unlock_chapter(&mut harness.world, player, COOP_CHAPTER);
        give_material(&mut harness);
        harness.sent();
        let unlocked = unlock_chapter(&mut harness.world, player, COOP_CHAPTER);
        let again = unlock_chapter(&mut harness.world, player, COOP_CHAPTER);

        assert_eq!(later, Err(Retcode::COOP_CHAPTER_NOT_OPEN));
        assert_eq!(unmet, Err(Retcode::COOP_COND_NOT_MEET));
        assert_eq!(poor, Err(Retcode::ITEM_COUNT_NOT_ENOUGH));
        assert_eq!((unlocked, again), (Ok(()), Err(Retcode::FAIL)));
        assert_eq!(count(&harness.world, player, MATERIAL), 0);
        let update = harness.only_sent::<wire::CoopChapterUpdateNotify>();
        let chapter = &update.chapter_list[0];
        assert_eq!(chapter.state, wire::coop_chapter::State::ACCEPT);
        let points: Vec<_> = chapter
            .coop_point_list
            .iter()
            .map(|point| (point.id, point.state, point.self_confidence))
            .collect();
        assert_eq!(
            points,
            [
                (COOP_POINT, State::STARTED, COOP_CONFIDENCE),
                (COOP_MIDDLE, State::UNSTARTED, 0),
                (COOP_END, State::UNSTARTED, 0),
            ]
        );
        let reward = &chapter.coop_reward_list[0];
        assert_eq!(
            (reward.id, reward.state),
            (COOP_REWARD, wire::coop_reward::State::UNLOCK)
        );
    }

    #[test]
    fn the_start_coop_takes_the_config_and_needs_a_default_confidence() {
        let config = MainCoopConfig {
            default_confidence: 3,
            max_confidence: 5,
            save_points: BTreeMap::new(),
            temp_vars: BTreeMap::from([(
                1,
                CoopTempVar {
                    is_coop_var: false,
                    value: 2,
                },
            )]),
        };
        let zero = MainCoopConfig {
            default_confidence: 0,
            ..config.clone()
        };
        let mut main = MainCoop {
            temp_vars: BTreeMap::from([(9, 9)]),
            ..MainCoop::default()
        };

        assert!(!init_start(&mut main.clone(), None));
        assert!(!init_start(&mut main.clone(), Some(&zero)));
        assert!(init_start(&mut main, Some(&config)));
        assert_eq!(main.self_confidence, 3);
        assert_eq!(main.temp_vars, BTreeMap::from([(1, 2), (9, 9)]));
    }

    #[test]
    fn a_point_start_refuses_in_official_order() {
        let mut harness = unlocked();
        let player = harness.player;

        let unknown = start_point(&mut harness.world, player, 1);
        let later = start_point(&mut harness.world, player, 940201);
        let unstarted = start_point(&mut harness.world, player, COOP_MIDDLE);
        harness.set_players(2);
        let crowded = start_point(&mut harness.world, player, COOP_POINT);
        harness.set_players(1);
        let started = start_point(&mut harness.world, player, COOP_POINT);
        let again = start_point(&mut harness.world, player, COOP_POINT);

        assert_eq!((unknown, crowded), (Err(Retcode::FAIL), Err(Retcode::FAIL)));
        assert_eq!(later, Err(Retcode::COOP_CHAPTER_NOT_OPEN));
        assert_eq!(unstarted, Err(Retcode::COOP_POINT_LOCKED));
        assert!(started.is_ok());
        assert_eq!(again, Err(Retcode::FAIL));
    }

    #[test]
    fn a_point_of_a_locked_chapter_cannot_start() {
        let mut harness = Harness::new();

        let locked = start_point(&mut harness.world, harness.player, COOP_POINT);

        assert_eq!(locked, Err(Retcode::FAIL));
    }

    #[test]
    fn starting_the_start_point_runs_its_coop_and_raises_main_coop_start() {
        use wire::main_coop::Status;

        let mut harness = unlocked();

        let (main, is_start) = start_point(&mut harness.world, harness.player, COOP_POINT).unwrap();
        harness.settle();

        assert!(is_start);
        assert_eq!(main.status, Status::RUNNING);
        assert_eq!(main.self_confidence, COOP_CONFIDENCE);
        let book = coop_book(&harness);
        assert_eq!(book.point, COOP_POINT);
        let held = book.main.as_ref().unwrap();
        assert_eq!(held.temp_vars, BTreeMap::from([(1, 2)]));
        assert_eq!(
            quest_state(&harness, COOP_OPENING),
            Some(QuestState::Unfinished)
        );
        assert_eq!(quest_state(&harness, COOP_QUEST), None);
        let sent = harness.sent();
        let update = of::<wire::MainCoopUpdateNotify>(&sent);
        assert_eq!(update[0].main_coop_list[0].status, Status::RUNNING);
        let progress = of::<wire::CoopProgressUpdateNotify>(&sent);
        assert_eq!(progress[0].cur_coop_point, COOP_POINT);
        assert!(progress[0].is_have_progress);
    }

    #[test]
    fn starting_another_point_accepts_its_quest_past_its_conds() {
        let mut harness = started();
        set_point(&mut harness, COOP_MIDDLE, PointState::Started);

        let (_, is_start) = start_point(&mut harness.world, harness.player, COOP_MIDDLE).unwrap();
        harness.settle();

        assert!(!is_start);
        assert_eq!(coop_book(&harness).point, COOP_MIDDLE);
        assert_eq!(
            quest_state(&harness, COOP_MIDDLE_QUEST),
            Some(QuestState::Unfinished)
        );
        let cancelled = (COOP_MAIN, ParentQuestState::Canceled);
        assert!(harness.parent_states().contains(&cancelled));
        assert_eq!(quest_state(&harness, COOP_OPENING), None);
    }

    #[test]
    fn a_save_refuses_in_official_order() {
        let mut harness = unlocked();
        let player = harness.player;

        let unlisted = save_main_coop(&mut harness.world, player, &save(999, 1));
        let idle = save_main_coop(&mut harness.world, player, &save(COOP_SAVE, 1));
        start_point(&mut harness.world, player, COOP_POINT).unwrap();
        let bold = save(COOP_SAVE, COOP_MAX_CONFIDENCE + 1);
        let too_sure = save_main_coop(&mut harness.world, player, &bold);
        let saved = save_main_coop(&mut harness.world, player, &save(COOP_SAVE, 1));
        let twice = save_main_coop(&mut harness.world, player, &save(COOP_SAVE, 1));

        assert_eq!((unlisted, idle), (Err(Retcode::FAIL), Err(Retcode::FAIL)));
        assert_eq!(too_sure, Err(Retcode::FAIL));
        assert_eq!(saved, Ok(vec![COOP_SAVE]));
        assert_eq!(twice, Err(Retcode::FAIL));
    }

    #[test]
    fn a_save_replaces_the_coop_and_moves_the_watchers_and_quests() {
        let mut harness = started();
        let mut req = save(COOP_SAVE, 4);
        req.temp_var_map = [(1, 7)].into_iter().collect();
        req.normal_var_map = [(2, -1)].into_iter().collect();

        save_main_coop(&mut harness.world, harness.player, &req).unwrap();
        harness.settle();

        let main = coop_book(&harness).main.clone().unwrap();
        assert_eq!(main.save_points, [COOP_SAVE]);
        assert_eq!(main.self_confidence, 4);
        assert_eq!(main.temp_vars, BTreeMap::from([(1, 7)]));
        assert_eq!(main.normal_vars, BTreeMap::from([(2, -1)]));
        let saves = harness.coop_saves();
        assert_eq!(saves[0].save_points, [COOP_SAVE]);
        let vars = harness.coop_vars();
        assert_eq!((vars[0].key, vars[0].value), (1, 7));
        assert_eq!(
            quest_state(&harness, COOP_OPENING),
            Some(QuestState::Finished)
        );
        let sent = harness.sent();
        let update = of::<wire::MainCoopUpdateNotify>(&sent);
        assert_eq!(update[0].main_coop_list[0].save_point_id_list, [COOP_SAVE]);
    }

    #[test]
    fn the_save_point_content_counts_a_save_reached_before_the_quest() {
        let mut harness = started();
        save_main_coop(&mut harness.world, harness.player, &save(COOP_SAVE, 1)).unwrap();
        let cx = ContentCx {
            world: &harness.world,
            player: harness.player,
            quest: COOP_OPENING,
            main: COOP_MAIN,
            start_game_minutes: 0,
        };
        let entered = content(
            QuestContentType::MainCoopEnterSavePoint,
            &[i64::from(COOP_CHAPTER), i64::from(COOP_SAVE)],
        );
        let other = content(
            QuestContentType::MainCoopEnterSavePoint,
            &[i64::from(COOP_CHAPTER), 202],
        );
        let any = content(
            QuestContentType::MainCoopEnterAnySavePoint,
            &[i64::from(COOP_CHAPTER)],
        );
        let event = ContentEvent::CoopSavePoint {
            coop: COOP_CHAPTER,
            point: 202,
        };

        assert_eq!(main_coop_enter_save_point_now(&cx, &entered), Some(1));
        assert_eq!(main_coop_enter_save_point_now(&cx, &other), None);
        assert_eq!(
            main_coop_enter_save_point_content(&cx, &other, &event),
            Some(Step::Set(1))
        );
        assert_eq!(
            main_coop_enter_save_point_content(&cx, &entered, &event),
            None
        );
        assert_eq!(
            main_coop_enter_any_save_point(&cx, &any, &event),
            Some(Step::Add(1))
        );
    }

    #[test]
    fn finishing_needs_an_end_save_point_reached_from_the_current_point() {
        let mut harness = started();
        let player = harness.player;

        let not_end = finish_main_coop(&mut harness.world, player, COOP_CHAPTER, COOP_SAVE);
        let off_path = finish_main_coop(&mut harness.world, player, COOP_CHAPTER, COOP_ENDING);
        set_point(&mut harness, COOP_MIDDLE, PointState::Started);
        start_point(&mut harness.world, player, COOP_MIDDLE).unwrap();
        harness.sent();
        let finished = finish_main_coop(&mut harness.world, player, COOP_CHAPTER, COOP_ENDING);
        harness.settle();
        let again = finish_main_coop(&mut harness.world, player, COOP_CHAPTER, COOP_ENDING);

        assert_eq!(
            (not_end, off_path),
            (Err(Retcode::FAIL), Err(Retcode::FAIL))
        );
        assert_eq!((finished, again), (Ok(()), Err(Retcode::FAIL)));
        let book = coop_book(&harness);
        assert_eq!((book.point, book.main.is_none()), (0, true));
        let chapter = &book.chapters[&COOP_CHAPTER];
        assert_eq!(chapter.seen_endings, BTreeMap::from([(COOP_ENDING, 1)]));
        assert_eq!(chapter.points[&COOP_END].state, PointState::Finished);
        let sent = harness.sent();
        let point = of::<wire::CoopPointUpdateNotify>(&sent);
        assert_eq!(point[0].coop_point.as_ref().unwrap().id, COOP_END);
        let update = of::<wire::CoopChapterUpdateNotify>(&sent);
        let last = &update.last().unwrap().chapter_list[0];
        assert_eq!((last.finished_end_count, last.total_end_count), (1, 1));
        assert_eq!(harness.coop_saves()[0].save_points, [COOP_ENDING]);
    }

    #[test]
    fn an_ending_without_an_end_point_finishes_the_coop_alone() {
        let mut harness = started();

        let finished = finish_main_coop(
            &mut harness.world,
            harness.player,
            COOP_CHAPTER,
            COOP_LOOSE_ENDING,
        );

        assert_eq!(finished, Ok(()));
        let chapter = &coop_book(&harness).chapters[&COOP_CHAPTER];
        assert_eq!(chapter.points[&COOP_END].state, PointState::Unstarted);
        assert_eq!(chapter.seen_endings[&COOP_LOOSE_ENDING], 1);
    }

    #[test]
    fn a_finished_end_quest_finishes_its_point_only_while_current() {
        let mut harness = started();
        let player = harness.player;
        set_point(&mut harness, COOP_MIDDLE, PointState::Started);

        on_quest_finished(&mut harness.world, player, COOP_MIDDLE_QUEST);
        let while_elsewhere =
            coop_book(&harness).chapters[&COOP_CHAPTER].points[&COOP_MIDDLE].state;
        start_point(&mut harness.world, player, COOP_MIDDLE).unwrap();
        harness.sent();
        on_quest_finished(&mut harness.world, player, COOP_MIDDLE_QUEST);

        assert_eq!(while_elsewhere, PointState::Started);
        let chapter = &coop_book(&harness).chapters[&COOP_CHAPTER];
        assert_eq!(chapter.points[&COOP_MIDDLE].state, PointState::Finished);
        let point = harness.only_sent::<wire::CoopPointUpdateNotify>();
        let point = point.coop_point.unwrap();
        assert_eq!(
            (point.id, point.state),
            (COOP_MIDDLE, wire::coop_point::State::FINISHED)
        );
    }

    #[test]
    fn a_point_s_start_quest_moves_the_current_point_along_an_edge() {
        use wire::coop_point::State;

        let mut harness = started();
        let running = coop_book(&harness).main.clone().unwrap();
        let accept = QuestOp::Accept {
            quest: COOP_MIDDLE_QUEST,
            source: AcceptSource::Gm,
            gate: Gate::Honour,
        };

        harness.push(accept);

        let book = coop_book(&harness);
        assert_eq!(book.point, COOP_MIDDLE);
        let middle = &book.chapters[&COOP_CHAPTER].points[&COOP_MIDDLE];
        assert_eq!(middle.state, PointState::Started);
        assert_eq!(middle.start, running);
        assert_eq!(quest_state(&harness, COOP_OPENING), None);
        let sent = harness.sent();
        let point = of::<wire::CoopPointUpdateNotify>(&sent)[0]
            .coop_point
            .clone();
        let point = point.unwrap();
        assert_eq!((point.id, point.state), (COOP_MIDDLE, State::STARTED));
        let progress = of::<wire::CoopProgressUpdateNotify>(&sent);
        assert_eq!(progress[0].cur_coop_point, COOP_MIDDLE);
        let deleted = of::<wire::QuestDelNotify>(&sent);
        assert_eq!(deleted[0].quest_id, COOP_OPENING.0);
    }

    fn coop_with(temp_vars: &[(u32, i32)], self_confidence: u32) -> MainCoop {
        MainCoop {
            id: COOP_CHAPTER,
            status: MainCoopStatus::Running,
            save_points: vec![self_confidence],
            self_confidence,
            normal_vars: BTreeMap::from([(1, -1)]),
            temp_vars: temp_vars.iter().copied().collect(),
        }
    }

    #[test]
    fn a_restored_coop_takes_the_snapshot_but_keeps_the_running_coop_vars() {
        let running = coop_with(&[(1, 10), (2, 20), (3, 30)], 4);
        let mut snapshot = coop_with(&[(1, 11), (2, 21), (4, 41)], 2);
        snapshot.normal_vars.clear();

        let restored = restored(&running, &snapshot, |var| var == 2);

        let expected = MainCoop {
            temp_vars: BTreeMap::from([(1, 11), (2, 20), (4, 41)]),
            ..snapshot
        };
        assert_eq!(restored, expected);
    }

    #[test]
    fn a_point_move_snapshots_its_start_quest_and_drops_the_older_snapshots() {
        let mut harness = started();
        let running = coop_book(&harness).main.clone().unwrap();
        let stale = coop_with(&[], 1);
        coop_book_mut(&mut harness)
            .snapshots
            .insert(COOP_QUEST, stale);
        let accept = QuestOp::Accept {
            quest: COOP_MIDDLE_QUEST,
            source: AcceptSource::Gm,
            gate: Gate::Honour,
        };

        harness.push(accept);

        let snapshots = &coop_book(&harness).snapshots;
        assert_eq!(snapshots.get(&COOP_QUEST), None);
        assert_eq!(snapshots.get(&COOP_MIDDLE_QUEST), Some(&running));
        assert_eq!(snapshots.get(&COOP_FOLLOW), Some(&running));
    }

    #[test]
    fn a_quest_of_the_current_point_starting_again_restores_its_snapshot() {
        let mut harness = started();
        let player = harness.player;
        harness.push(QuestOp::Accept {
            quest: COOP_MIDDLE_QUEST,
            source: AcceptSource::Gm,
            gate: Gate::Honour,
        });
        let snapshot = coop_book(&harness).snapshots[&COOP_FOLLOW].clone();
        coop_book_mut(&mut harness).main = Some(coop_with(&[(1, 9)], 5));
        harness.sent();

        on_quest_started(&mut harness.world, player, COOP_FOLLOW);

        assert_eq!(coop_book(&harness).main.as_ref(), Some(&snapshot));
        let update = harness.only_sent::<wire::MainCoopUpdateNotify>();
        assert_eq!(
            update.main_coop_list[0].self_confidence,
            snapshot.self_confidence
        );
    }

    #[test]
    fn a_rollback_drops_the_snapshots_of_the_steps_after_its_target_only_when_it_holds_one() {
        let mut harness = started();
        let player = harness.player;
        let held = coop_with(&[], 1);
        let snapshots = BTreeMap::from([
            (COOP_QUEST, held.clone()),
            (COOP_MIDDLE_QUEST, held.clone()),
            (COOP_FOLLOW, held.clone()),
        ]);
        coop_book_mut(&mut harness).snapshots = snapshots.clone();

        on_rollback(&mut harness.world, player, COOP_MAIN, COOP_OPENING);
        let without_own = coop_book(&harness).snapshots.clone();
        on_rollback(&mut harness.world, player, COOP_MAIN, COOP_MIDDLE_QUEST);

        assert_eq!(without_own, snapshots);
        let kept: Vec<QuestId> = coop_book(&harness).snapshots.keys().copied().collect();
        assert_eq!(kept, [COOP_QUEST, COOP_MIDDLE_QUEST]);
    }

    #[test]
    fn a_start_quest_off_the_current_point_s_edges_moves_nothing() {
        let mut harness = started();
        coop_book_mut(&mut harness).point = COOP_END;
        let accept = QuestOp::Accept {
            quest: COOP_MIDDLE_QUEST,
            source: AcceptSource::Gm,
            gate: Gate::Honour,
        };

        harness.push(accept);

        let book = coop_book(&harness);
        assert_eq!(book.point, COOP_END);
        let middle = &book.chapters[&COOP_CHAPTER].points[&COOP_MIDDLE];
        assert_eq!(middle.state, PointState::Unstarted);
        assert_eq!(
            quest_state(&harness, COOP_OPENING),
            Some(QuestState::Unfinished)
        );
    }

    #[test]
    fn a_coop_quest_is_accepted_only_under_its_points() {
        let mut harness = started();
        let player = harness.player;
        let before = [COOP_OPENING, COOP_MIDDLE_QUEST, QUEST]
            .map(|quest| can_accept_quest(&harness.world, player, quest));
        coop_book_mut(&mut harness).point = COOP_MIDDLE;

        let after = [COOP_OPENING, COOP_MIDDLE_QUEST, QUEST]
            .map(|quest| can_accept_quest(&harness.world, player, quest));
        let refused = crate::lifecycle::check_accept(
            &harness.world,
            player,
            COOP_QUEST,
            AcceptSource::PostQuest,
            Gate::Honour,
        );

        assert_eq!(before, [true, true, true]);
        assert_eq!(after, [false, true, true]);
        assert!(matches!(
            refused,
            Err(crate::error::QuestError::CoopPoint(_))
        ));
    }

    #[test]
    fn a_quest_waiting_on_a_point_s_start_quest_is_accepted_under_the_new_point() {
        let mut harness = started();
        let accept = QuestOp::Accept {
            quest: COOP_MIDDLE_QUEST,
            source: AcceptSource::Gm,
            gate: Gate::Honour,
        };

        harness.push(accept);

        assert_eq!(coop_book(&harness).point, COOP_MIDDLE);
        assert_eq!(
            quest_state(&harness, COOP_FOLLOW),
            Some(QuestState::Unfinished)
        );
    }

    #[test]
    fn login_moves_a_saved_point_left_behind_to_the_point_its_quests_run_under() {
        let mut harness = started();
        let accept = QuestOp::Accept {
            quest: COOP_MIDDLE_QUEST,
            source: AcceptSource::Gm,
            gate: Gate::Honour,
        };
        harness.push(accept);
        coop_book_mut(&mut harness).point = COOP_POINT;
        set_point(&mut harness, COOP_MIDDLE, PointState::Unstarted);

        harness.login();

        assert_eq!(
            quest_state(&harness, COOP_FOLLOW),
            Some(QuestState::Unfinished)
        );
        let book = coop_book(&harness);
        assert_eq!(book.point, COOP_MIDDLE);
        let middle = &book.chapters[&COOP_CHAPTER].points[&COOP_MIDDLE];
        assert_eq!(middle.state, PointState::Started);
    }

    #[test]
    fn login_repairing_a_saved_point_drops_the_old_point_s_snapshots() {
        let mut harness = started();
        harness.push(QuestOp::Accept {
            quest: COOP_MIDDLE_QUEST,
            source: AcceptSource::Gm,
            gate: Gate::Honour,
        });
        let stale = coop_with(&[], 1);
        let mut book = coop_book_mut(&mut harness);
        book.point = COOP_POINT;
        book.snapshots = BTreeMap::from([(COOP_QUEST, stale.clone())]);
        set_point(&mut harness, COOP_MIDDLE, PointState::Unstarted);

        harness.login();

        let book = coop_book(&harness);
        assert_eq!(book.point, COOP_MIDDLE);
        assert_eq!(book.snapshots.get(&COOP_QUEST), None);
    }

    #[test]
    fn the_point_and_end_conds_read_the_points() {
        let mut harness = unlocked();
        let cond = |cond_type, args: &[u32]| CoopCond {
            cond_type,
            args: args.to_vec(),
        };
        let point_done = cond(CoopCondType::CoopPointFinish, &[COOP_END]);
        let one_end = cond(CoopCondType::ChapterEndFinishCount, &[COOP_CHAPTER, 1]);
        let all_ends = cond(CoopCondType::ChapterEndAllFinish, &[COOP_CHAPTER]);
        let check = |harness: &Harness| {
            let (world, player) = (&harness.world, harness.player);
            [&point_done, &one_end, &all_ends].map(|cond| holds(world, player, cond))
        };

        let before = check(&harness);
        set_point(&mut harness, COOP_END, PointState::Finished);

        assert_eq!(before, [false; 3]);
        assert_eq!(check(&harness), [true; 3]);
    }

    #[test]
    fn login_reloads_the_start_coop_from_the_config() {
        let mut harness = unlocked();
        let mut book = harness.world.get_mut::<CoopBook>(harness.player).unwrap();
        let start = &mut book.chapters.get_mut(&COOP_CHAPTER).unwrap().points;
        let start = &mut start.get_mut(&COOP_POINT).unwrap().start;
        start.self_confidence = 9;
        start.temp_vars.clear();

        on_login(&mut harness.world, harness.player);

        let chapter = &coop_book(&harness).chapters[&COOP_CHAPTER];
        let start = &chapter.points[&COOP_POINT].start;
        assert_eq!(start.self_confidence, COOP_CONFIDENCE);
        assert_eq!(start.temp_vars, BTreeMap::from([(1, 2)]));
    }

    #[test]
    fn a_chapter_is_viewed_once_and_only_when_open() {
        let mut harness = Harness::new();
        let player = harness.player;

        let later = set_viewed(&mut harness.world, player, COOP_LATER);
        let first = set_viewed(&mut harness.world, player, COOP_CHAPTER);
        let again = set_viewed(&mut harness.world, player, COOP_CHAPTER);
        notify_all(&mut harness.world, player);

        assert_eq!(later, Err(Retcode::COOP_CHAPTER_NOT_OPEN));
        assert_eq!((first, again), (Ok(()), Err(Retcode::FAIL)));
        let data = harness.only_sent::<wire::CoopDataNotify>();
        assert_eq!(data.viewed_chapter_list, [COOP_CHAPTER]);
    }

    #[test]
    fn the_coop_conds_read_the_running_coop() {
        let mut harness = Harness::new();
        running(&mut harness);
        let cx = CondCx {
            world: &harness.world,
            player: harness.player,
            quest: QUEST,
            main: COOP_MAIN,
        };
        let cond = |params: &[i64]| QuestCond {
            params: params.to_vec(),
            ..QuestCond::default()
        };
        let chapter = i64::from(COOP_CHAPTER);

        assert!(main_coop_start(&cx, &cond(&[chapter])));
        assert!(!main_coop_start(&cx, &cond(&[1])));
        assert!(main_coop_enter_save_point(&cx, &cond(&[chapter, 5])));
        assert!(!main_coop_enter_save_point(&cx, &cond(&[chapter, 6])));
    }

    #[test]
    fn fail_maincoop_without_a_textmap_param_does_nothing() {
        let mut harness = Harness::new();
        running(&mut harness);

        let failed = run_exec(&mut harness, QUEST, COOP_MAIN, fail_maincoop, &[]);

        assert!(matches!(failed, Err(ExecError::MissingParam { index: 0 })));
        assert!(main_coop_start(
            &CondCx {
                world: &harness.world,
                player: harness.player,
                quest: QUEST,
                main: COOP_MAIN,
            },
            &QuestCond {
                params: vec![i64::from(COOP_CHAPTER)],
                ..QuestCond::default()
            }
        ));
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn fail_maincoop_ends_the_series_coop_and_tells_the_client() {
        use wire::main_coop::Status;

        let mut harness = Harness::new();
        harness.push(QuestOp::Accept {
            quest: COOP_QUEST,
            source: AcceptSource::Gm,
            gate: Gate::Skip,
        });
        running(&mut harness);
        unlock_directly(&mut harness, COOP_CHAPTER);
        harness.sent();

        run_exec(&mut harness, QUEST, COOP_MAIN, fail_maincoop, &["7001"]).unwrap();

        let book = harness.world.get::<CoopBook>(harness.player).unwrap();
        assert_eq!((book.point, book.main.clone()), (0, None));
        assert!(harness.book().quest(COOP_QUEST).is_none());
        let sent = harness.sent();
        let coop_kinds: Vec<_> = kinds(&sent)
            .into_iter()
            .filter(|kind| format!("{kind:?}").contains("Coop"))
            .collect();
        assert_eq!(coop_kinds.len(), 4, "{coop_kinds:?}");
        let invalid = of::<wire::MainCoopUpdateNotify>(&sent);
        assert_eq!(invalid[0].main_coop_list[0].status, Status::INVALID);
        let progress = of::<wire::CoopProgressUpdateNotify>(&sent);
        assert!(!progress[0].is_have_progress);
        let chapter = of::<wire::CoopChapterUpdateNotify>(&sent);
        assert_eq!(chapter[0].chapter_list[0].id, COOP_CHAPTER);
        let failed = of::<wire::MainCoopFailNotify>(&sent);
        assert_eq!(failed[0].chapter_id, COOP_CHAPTER);
        assert_eq!(failed[0].textmap_id, "7001");
        assert!(wire::MainCoopFailNotify::try_from(sent.last().unwrap().clone()).is_ok());
    }

    #[test]
    fn fail_maincoop_sends_no_chapter_update_for_a_locked_chapter() {
        let mut harness = Harness::new();
        running(&mut harness);
        harness.sent();

        run_exec(&mut harness, QUEST, COOP_MAIN, fail_maincoop, &["7001"]).unwrap();

        let sent = harness.sent();
        assert!(of::<wire::CoopChapterUpdateNotify>(&sent).is_empty());
        assert_eq!(of::<wire::MainCoopFailNotify>(&sent).len(), 1);
    }

    #[test]
    fn the_burst_reports_progress_by_the_running_coop() {
        let mut harness = Harness::new();
        running(&mut harness);
        harness
            .world
            .get_mut::<CoopBook>(harness.player)
            .unwrap()
            .point = 0;

        notify_all(&mut harness.world, harness.player);

        let sent = harness.sent();
        assert!(of::<wire::CoopDataNotify>(&sent)[0].is_have_progress);
    }

    #[test]
    fn a_coop_reward_is_granted_once() {
        let mut harness = Harness::new();
        let player = harness.player;

        let locked = take_reward(&mut harness.world, player, COOP_REWARD);
        unlock_directly(&mut harness, COOP_CHAPTER);
        let unknown = take_reward(&mut harness.world, player, 1);
        let taken = take_reward(&mut harness.world, player, COOP_REWARD);
        let again = take_reward(&mut harness.world, player, COOP_REWARD);

        assert_eq!((locked, unknown), (Err(Retcode::FAIL), Err(Retcode::FAIL)));
        assert_eq!(taken, Ok(()));
        assert_eq!(again, Err(Retcode::COOP_REWARD_HAS_TAKEN));
        assert_eq!(mora(&harness), REWARD_MORA);
    }

    #[test]
    fn a_coop_reward_its_counts_refuse_is_taken_without_its_items() {
        let mut harness = Harness::new();
        let player = harness.player;
        let granted = RewardCounts {
            history: [(COOP_REWARD_ITEMS, 1)].into(),
            ..RewardCounts::default()
        };
        harness.world.entity_mut(player).insert(granted);
        unlock_directly(&mut harness, COOP_CHAPTER);

        let taken = take_reward(&mut harness.world, player, COOP_REWARD);
        let again = take_reward(&mut harness.world, player, COOP_REWARD);

        assert_eq!(taken, Ok(()));
        assert_eq!(again, Err(Retcode::COOP_REWARD_HAS_TAKEN));
        assert_eq!(mora(&harness), 0);
    }

    #[test]
    fn a_cancel_refuses_in_official_order_then_clears_the_progress() {
        let mut harness = Harness::new();
        let player = harness.player;
        running(&mut harness);
        unlock_directly(&mut harness, COOP_LATER);

        let locked = cancel_task(&mut harness.world, player, COOP_CHAPTER);
        let later = cancel_task(&mut harness.world, player, COOP_LATER);
        unlock_directly(&mut harness, COOP_CHAPTER);
        harness.set_players(2);
        let crowded = cancel_task(&mut harness.world, player, COOP_CHAPTER);
        harness.set_players(1);
        harness.sent();
        let cancelled = cancel_task(&mut harness.world, player, COOP_CHAPTER);

        assert_eq!((locked, crowded), (Err(Retcode::FAIL), Err(Retcode::FAIL)));
        assert_eq!(later, Err(Retcode::COOP_CHAPTER_NOT_OPEN));
        assert_eq!(cancelled, Ok(()));
        let book = harness.world.get::<CoopBook>(player).unwrap();
        assert_eq!((book.point, book.main.is_none()), (0, true));
        assert!(book.chapters.contains_key(&COOP_CHAPTER));
        let progress = harness.last_sent::<wire::CoopProgressUpdateNotify>();
        assert!(!progress.is_have_progress);
    }

    #[test]
    fn a_dialog_save_echoes_both_ids_with_success_and_stores_nothing() {
        let mut harness = started();
        let before = coop_book(&harness).clone();
        let ctx = harness.ctx();
        let req = wire::SaveCoopDialogReq {
            main_coop_id: COOP_CHAPTER,
            dialog_id: 7,
            ..Default::default()
        };

        let rsp = on_save_dialog(&mut harness.world, &ctx, req);

        assert_eq!((rsp.main_coop_id, rsp.dialog_id), (COOP_CHAPTER, 7));
        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!(coop_book(&harness), &before);
    }
}
