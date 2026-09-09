//! Story co-op after official `PlayerCoopComp`; 7.2 ships no point graphs, so nothing unlocks.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::props::level;
use open_shen_player_core::item::{ActionReason, Cost, check_cost, check_grant, grant};
use open_shen_player_core::team::facts::WorldFacts;
use open_shen_proto::game::{self as wire, ActionReasonType};
use open_shen_resources::{CoopChapterRow, CoopCond, CoopCondType, QuestCond, QuestExec};
use open_shen_types::{ItemCount, QuestId, Retcode};
use tracing::debug;

use crate::api::{is_quest_finished, parent_state};
use crate::cond::CondCx;
use crate::config_time::has_passed;
use crate::exec::{ExecCx, ExecError};
use crate::notify::{audience, uid};
use crate::ops::{QuestOp, push};
use crate::tables;

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct CoopBook {
    /// Unlocked chapters only, official's `STATE_ACCEPT`.
    pub(crate) chapters: BTreeMap<u32, CoopChapter>,
    pub(crate) viewed: BTreeSet<u32>,
    pub(crate) point: u32,
    /// Official `main_coop_map_[0]`, the running coop.
    pub(crate) main: Option<MainCoop>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct CoopChapter {
    pub finished_ends: BTreeSet<u32>,
    pub taken_rewards: BTreeSet<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MainCoop {
    /// Its chapter's id.
    pub id: u32,
    pub running: bool,
    pub save_points: Vec<u32>,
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

/// Official `checkCoopCond`; a kind it does not know holds.
fn holds(world: &World, player: Entity, cond: &CoopCond) -> bool {
    let arg = |index: usize| cond.args.get(index).copied().unwrap_or(0);
    let chapter = |id| book(world, player).and_then(|book| book.chapters.get(&id));
    match cond.cond_type {
        CoopCondType::FinishQuest => is_quest_finished(world, player, QuestId(arg(0))),
        CoopCondType::PlayerLevel => level(world, player) >= arg(0),
        // Points finish only in a graph, and fetter levels are not built.
        CoopCondType::CoopPointFinish | CoopCondType::AvatarFetterLevel => false,
        CoopCondType::ChapterEndAllFinish => {
            let ends = tables(world).quest().coop.end_count(arg(0));
            chapter(arg(0)).is_some_and(|chapter| chapter.finished_ends.len() as u32 >= ends)
        }
        CoopCondType::ChapterEndFinishCount => {
            chapter(arg(0)).is_some_and(|chapter| chapter.finished_ends.len() as u32 >= arg(1))
        }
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

/// Official `fillInProtoChapter` for an unlocked chapter; points, rewards and CGs need graphs.
fn unlocked_proto(world: &World, id: u32, chapter: &CoopChapter) -> wire::CoopChapter {
    wire::CoopChapter {
        id,
        state: wire::coop_chapter::State::ACCEPT,
        total_end_count: tables(world).quest().coop.end_count(id),
        finished_end_count: chapter.finished_ends.len() as u32,
        ..Default::default()
    }
}

/// Never `COND_MEET`: with no point graph an unlock can't succeed, so the client offers none.
fn opening_proto(world: &World, row: &CoopChapterRow, reasons: Vec<u32>) -> wire::CoopChapter {
    wire::CoopChapter {
        id: row.id,
        state: wire::coop_chapter::State::COND_NOT_MEET,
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
    let (Some(uid), Some(book)) = (uid(world, player), book(world, player)) else {
        return;
    };
    let data = tables(world);
    let locks = opening_locks(world, player);
    let unlocked = book
        .chapters
        .iter()
        .map(|(&id, chapter)| unlocked_proto(world, id, chapter));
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
    use wire::main_coop::Status;

    wire::MainCoop {
        id: main.id,
        status: if main.running {
            Status::RUNNING
        } else {
            Status::FINISHED
        },
        save_point_id_list: main.save_points.clone(),
        ..Default::default()
    }
}

/// Official `refreshChapterConds`: an opening chapter whose lock reasons changed is resent.
pub(crate) fn refresh(world: &mut World, player: Entity) {
    if book(world, player).is_none() {
        return;
    }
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

/// Official `unlockChapter`: the cost is checked, then the missing graph refuses, paying nothing.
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
    check_cost(world, player, &cost, reason).map_err(|code| Retcode(code.0))?;

    debug!("coop chapter {chapter}: no point graph in the pack, unlock refused");
    Err(Retcode::FAIL)
}

/// Official `startCoopPoint`'s checks; the plan answers the graph's absence as locked.
pub fn start_point(world: &mut World, player: Entity, point: u32) -> Result<(), Retcode> {
    if WorldFacts::of(world, player).in_mp() {
        return Err(Retcode::FAIL);
    }
    let data = tables(world);
    let row = data.quest().coop.points.get(point).ok_or(Retcode::FAIL)?;
    if !opening(world, row.chapter_id) {
        return Err(Retcode::COOP_CHAPTER_NOT_OPEN);
    }
    if book(world, player).is_none_or(|book| book.point == point) {
        return Err(Retcode::FAIL);
    }
    Err(Retcode::COOP_POINT_LOCKED)
}

/// Official `cancelCoopTask`: the progress goes, the chapter stays unlocked.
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
    let data = tables(world);
    let point_chapter = data
        .quest()
        .coop
        .points
        .get(point)
        .map_or(0, |row| row.chapter_id);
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
    let (Some(uid), Some(book)) = (audience(world, player), book(world, player)) else {
        return;
    };
    let Some(unlocked) = book.chapters.get(&chapter) else {
        debug!("coop chapter {chapter} is not unlocked, no chapter update");
        return;
    };
    let proto = unlocked_proto(world, chapter, unlocked);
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
    let reason = ActionReason::new(ActionReasonType::TAKE_COOP_REWARD);
    check_grant(world, player, &items, reason).map_err(|code| Retcode(code.0))?;

    grant(world, player, &items, reason);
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

pub(crate) fn main_coop_start(cx: &CondCx, cond: &QuestCond) -> bool {
    let main = live(cx.world, cx.player, param(cond, 0));
    main.is_some_and(|main| main.running)
}

pub(crate) fn main_coop_enter_save_point(cx: &CondCx, cond: &QuestCond) -> bool {
    let main = live(cx.world, cx.player, param(cond, 0));
    main.is_some_and(|main| main.save_points.contains(&param(cond, 1)))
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
    let running = live(cx.world, cx.player, coop).is_some_and(|main| main.running);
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
    wire::StartCoopPointRsp {
        coop_point: req.coop_point,
        retcode: retcode(start_point(world, ctx.player, req.coop_point)),
        ..Default::default()
    }
}

/// Official's first check reads the graph's save points, which the pack lacks.
pub(crate) fn on_save_main_coop(
    _: &mut World,
    _: &HandlerCtx,
    req: wire::SaveMainCoopReq,
) -> wire::SaveMainCoopRsp {
    wire::SaveMainCoopRsp {
        id: req.id,
        retcode: Retcode::FAIL.0,
        ..Default::default()
    }
}

/// Every path past official's first checks needs a running coop, which needs a graph.
pub(crate) fn on_finish_main_coop(
    _: &mut World,
    _: &HandlerCtx,
    req: wire::FinishMainCoopReq,
) -> wire::FinishMainCoopRsp {
    wire::FinishMainCoopRsp {
        id: req.id,
        ending_save_point_id: req.ending_save_point_id,
        retcode: Retcode::FAIL.0,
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

#[cfg(test)]
mod tests {
    use open_shen_player_core::item::count;
    use open_shen_types::ItemId;

    use super::*;
    use crate::gate::Gate;
    use crate::ops::AcceptSource;
    use crate::testing::{
        COOP_CHAPTER, COOP_LATER, COOP_MAIN, COOP_POINT, COOP_QUEST, COOP_REWARD, Harness,
        MATERIAL, QUEST, REWARD_MORA, kinds, of, run_exec,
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
            running: true,
            save_points: vec![5],
        });
    }

    fn unlock_directly(harness: &mut Harness, chapter: u32) {
        let mut book = harness.world.get_mut::<CoopBook>(harness.player).unwrap();
        book.chapters.insert(chapter, CoopChapter::default());
    }

    fn mora(harness: &Harness) -> u32 {
        count(&harness.world, harness.player, ItemId(202))
    }

    #[test]
    fn the_burst_lists_opening_chapters_with_1_based_lock_reasons() {
        use wire::coop_chapter::State;

        let mut harness = Harness::new();

        notify_all(&mut harness.world, harness.player);

        let listed = chapters(&mut harness);
        assert_eq!(listed, [(COOP_CHAPTER, State::COND_NOT_MEET, vec![1, 2])]);
    }

    #[test]
    fn a_chapter_is_resent_when_its_reasons_change_and_stays_unmet_without_a_graph() {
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
            (COOP_CHAPTER, State::COND_NOT_MEET)
        );
        assert!(chapter.lock_reason_list.is_empty());
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn an_unlock_refuses_in_official_order_and_pays_nothing_without_a_graph() {
        let mut harness = Harness::with_live_quest();
        let player = harness.player;

        let later = unlock_chapter(&mut harness.world, player, COOP_LATER);
        let unmet = unlock_chapter(&mut harness.world, player, COOP_CHAPTER);
        harness.push(QuestOp::Finish { quest: QUEST });
        harness.set_level(2);
        let poor = unlock_chapter(&mut harness.world, player, COOP_CHAPTER);
        give_material(&mut harness);
        let graphless = unlock_chapter(&mut harness.world, player, COOP_CHAPTER);

        assert_eq!(later, Err(Retcode::COOP_CHAPTER_NOT_OPEN));
        assert_eq!(unmet, Err(Retcode::COOP_COND_NOT_MEET));
        assert_eq!(poor, Err(Retcode::ITEM_COUNT_NOT_ENOUGH));
        assert_eq!(graphless, Err(Retcode::FAIL));
        assert_eq!(count(&harness.world, player, MATERIAL), 1);
    }

    #[test]
    fn a_point_start_is_answered_locked_once_the_checks_pass() {
        let mut harness = Harness::new();
        let player = harness.player;

        let unknown = start_point(&mut harness.world, player, 1);
        let later = start_point(&mut harness.world, player, 940201);
        let locked = start_point(&mut harness.world, player, COOP_POINT);
        harness.set_players(2);
        let crowded = start_point(&mut harness.world, player, COOP_POINT);

        assert_eq!(unknown, Err(Retcode::FAIL));
        assert_eq!(later, Err(Retcode::COOP_CHAPTER_NOT_OPEN));
        assert_eq!(locked, Err(Retcode::COOP_POINT_LOCKED));
        assert_eq!(crowded, Err(Retcode::FAIL));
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
}
