//! Accept, start, finish, fail, remove, parent ends and rollback, in the official order.

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::cond::CondKind;
use open_shen_player_core::basic::open_state;
use open_shen_player_core::team::facts::WorldFacts;
use open_shen_resources::{LogicType, PlayMode, QuestContent, SubQuestRow};
use open_shen_types::{MainQuestId, QuestId};
use tracing::{debug, warn};

use crate::chapter;
use crate::cond::{CondCx, eval_conds};
use crate::error::QuestError;
use crate::event::{ParentQuestStateChanged, QuestStateChanged};
use crate::exec::run_execs;
use crate::gate::{Gate, Startability, startability_with};
use crate::handler::Handlers;
use crate::notify;
use crate::ops::{AcceptSource, QuestOp, Tell, push};
use crate::state::{ChapterState, ParentQuest, ParentQuestState, QuestBook, QuestState, SubQuest};
use crate::{plugins, tables};

/// What official `Quest::checkAndUpdateState` does once the counters moved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Settle {
    Finish,
    Fail,
    Stay,
}

pub(crate) fn run(world: &mut World, player: Entity, op: QuestOp) {
    let result = match op {
        QuestOp::Accept {
            quest,
            source,
            gate,
        } => accept(world, player, quest, source, gate),
        QuestOp::Finish { quest } => end(world, player, quest, QuestState::Finished),
        QuestOp::Fail { quest } => end(world, player, quest, QuestState::Failed),
        QuestOp::Remove { quest, tell } => remove(world, player, quest, tell),
        QuestOp::FinishParent { main } => {
            end_parent(world, player, main, ParentQuestState::Finished)
        }
        QuestOp::FailParent { main } => end_parent(world, player, main, ParentQuestState::Failed),
        QuestOp::CancelParent { main } => {
            end_parent(world, player, main, ParentQuestState::Canceled)
        }
        QuestOp::RollbackParent { main, to } => rollback_parent(world, player, main, to),
    };
    if let Err(error) = result {
        debug!("quest op {op:?} refused: {error}");
    }
}

/// Official `canAcceptQuest`, also run before an accept is queued so a caller hears why.
pub(crate) fn check_accept(
    world: &World,
    player: Entity,
    quest: QuestId,
    source: AcceptSource,
    gate: Gate,
) -> Result<(), QuestError> {
    let book = world
        .get::<QuestBook>(player)
        .ok_or(QuestError::NotLive(quest))?;
    if book.quest(quest).is_some() {
        return Err(QuestError::Exists(quest));
    }
    let data = tables(world);
    let row = data
        .quest()
        .subs
        .get(quest)
        .ok_or(QuestError::UnknownQuest(quest))?;
    let main = data
        .quest()
        .mains
        .get(row.main)
        .ok_or(QuestError::UnknownQuest(quest))?;

    if gate == Gate::Honour
        && let Startability::Blocked(reasons) = startability_with(
            data.quest(),
            row.main,
            &plugins(world),
            &Handlers::of(world),
        )
    {
        return Err(QuestError::Blocked(row.main, reasons));
    }
    let ended = book
        .parent(row.main)
        .is_some_and(|parent| parent.state != ParentQuestState::None);
    if ended && !main.repeatable {
        return Err(QuestError::ParentDone(row.main));
    }
    if main.active_mode == PlayMode::Single && players(world, player) > 1 {
        return Err(QuestError::SingleMode(quest));
    }
    if source == AcceptSource::Gm {
        return Ok(());
    }

    let Some(accept) = &row.accept else {
        return Err(QuestError::CondsNotMet(quest));
    };
    let cx = CondCx {
        world,
        player,
        main: row.main,
    };
    if eval_conds(&cx, accept.cond_comb, &accept.conds) {
        Ok(())
    } else {
        Err(QuestError::CondsNotMet(quest))
    }
}

/// Official `internalAcceptQuest`: the parent is made or reset, then the quest starts at once.
fn accept(
    world: &mut World,
    player: Entity,
    quest: QuestId,
    source: AcceptSource,
    gate: Gate,
) -> Result<(), QuestError> {
    check_accept(world, player, quest, source, gate)?;
    let data = tables(world);
    let row = data
        .quest()
        .subs
        .get(quest)
        .ok_or(QuestError::UnknownQuest(quest))?;
    let now = now_secs(world);

    if begin_parent(world, player, row.main, now)
        && let Some((chapter, state)) = chapter::begin_state(world, player, row.main)
    {
        chapter::set_state(world, player, chapter, state);
    }
    insert_unstarted(world, player, row, now)?;

    start(world, player, quest)
}

/// True when the parent is new or a repeatable one begins again, its counters kept.
fn begin_parent(world: &mut World, player: Entity, main: MainQuestId, now: u32) -> bool {
    let Some(mut book) = world.get_mut::<QuestBook>(player) else {
        return false;
    };
    let open = book
        .parents
        .get(&main)
        .is_some_and(|parent| parent.state == ParentQuestState::None);
    if open {
        return false;
    }

    let parent = book
        .parents
        .entry(main)
        .or_insert_with(|| ParentQuest::new(main));
    parent.state = ParentQuestState::None;
    parent.children.clear();
    parent.quest_vars = ParentQuest::new(main).quest_vars;
    parent.accept_time_secs = now;

    true
}

/// A fresh `Unstarted` quest, replacing a live one and the state its parent recorded.
fn insert_unstarted(
    world: &mut World,
    player: Entity,
    row: &SubQuestRow,
    now: u32,
) -> Result<(), QuestError> {
    let mut book = world
        .get_mut::<QuestBook>(player)
        .ok_or(QuestError::NotLive(row.id))?;
    if let Some(parent) = book.parents.get_mut(&row.main) {
        parent.children.remove(&row.id);
    }
    let quest = SubQuest {
        id: row.id,
        main: row.main,
        state: QuestState::Unstarted,
        finish_progress: vec![0; row.finish_cond.len()],
        fail_progress: vec![0; row.fail_cond.len()],
        accept_time_secs: now,
        ..SubQuest::default()
    };
    book.quests.insert(row.id, quest);

    emit_state(world, player, row.id, QuestState::Unstarted);
    Ok(())
}

/// Official `Quest::onStart`, only from `Unstarted`; the game clock is not read yet.
pub(crate) fn start(world: &mut World, player: Entity, quest: QuestId) -> Result<(), QuestError> {
    let now = now_secs(world);
    let mut book = world
        .get_mut::<QuestBook>(player)
        .ok_or(QuestError::NotLive(quest))?;
    let live = book
        .quests
        .get_mut(&quest)
        .filter(|live| live.state == QuestState::Unstarted)
        .ok_or(QuestError::NotLive(quest))?;
    live.state = QuestState::Unfinished;
    live.start_time_secs = now;
    let main = live.main;

    notify::send_list_update(world, player, quest);
    let data = tables(world);
    let begin = data
        .quest()
        .subs
        .get(quest)
        .and_then(|row| row.accept.as_ref())
        .map_or(&[][..], |accept| &accept.begin_exec);
    run_execs(world, player, quest, main, begin);
    emit_state(world, player, quest, QuestState::Unfinished);
    Ok(())
}

/// Official `Quest::finish` and `Quest::fail` with `internalFinishQuest` and `internalFailQuest`.
fn end(
    world: &mut World,
    player: Entity,
    quest: QuestId,
    state: QuestState,
) -> Result<(), QuestError> {
    let data = tables(world);
    let quests = data.quest();
    let row = quests
        .subs
        .get(quest)
        .ok_or(QuestError::UnknownQuest(quest))?;
    let mut book = world
        .get_mut::<QuestBook>(player)
        .ok_or(QuestError::NotLive(quest))?;
    let live = book
        .quests
        .get_mut(&quest)
        .filter(|live| live.state == QuestState::Unfinished)
        .ok_or(QuestError::NotLive(quest))?;
    live.state = state;

    let finished = state == QuestState::Finished;
    let (execs, ends_parent, parent_op) = if finished {
        let op = QuestOp::FinishParent { main: row.main };
        (&row.finish_exec, row.finish_parent, op)
    } else {
        let op = QuestOp::FailParent { main: row.main };
        (&row.fail_exec, row.fail_parent, op)
    };
    run_execs(world, player, quest, row.main, execs);
    notify::send_list_update(world, player, quest);
    emit_state(world, player, quest, state);

    if ends_parent {
        push(world, player, parent_op);
    }
    if finished && let Some(chapter) = quests.chapter_ended_by(quest) {
        chapter::set_state(world, player, chapter, ChapterState::End);
    }
    for &post in quests.post_quests(quest) {
        let accept = QuestOp::Accept {
            quest: post,
            source: AcceptSource::PostQuest,
            gate: Gate::Honour,
        };
        push(world, player, accept);
    }
    if finished {
        open_state::recheck(world, player, CondKind::QuestFinished);
    }
    Ok(())
}

/// Official `internalRemoveQuest`.
fn remove(world: &mut World, player: Entity, quest: QuestId, tell: Tell) -> Result<(), QuestError> {
    let mut book = world
        .get_mut::<QuestBook>(player)
        .ok_or(QuestError::NotLive(quest))?;
    book.quests
        .remove(&quest)
        .ok_or(QuestError::NotLive(quest))?;

    if tell == Tell::Client {
        notify::send_del(world, player, quest);
    }
    Ok(())
}

/// Official `ParentQuest::finish`, `fail` and `cancel`; the children leave as later silent ops.
fn end_parent(
    world: &mut World,
    player: Entity,
    main: MainQuestId,
    state: ParentQuestState,
) -> Result<(), QuestError> {
    let now = now_secs(world);
    let mut book = world
        .get_mut::<QuestBook>(player)
        .ok_or(QuestError::ParentNotLive(main))?;
    let book = &mut *book;
    let children: Vec<(QuestId, QuestState)> = book
        .quests
        .values()
        .filter(|quest| quest.main == main)
        .map(|quest| (quest.id, quest.state))
        .collect();
    let parent = book
        .parents
        .get_mut(&main)
        .filter(|parent| parent.state == ParentQuestState::None)
        .ok_or(QuestError::ParentNotLive(main))?;
    parent.state = state;
    parent.children.extend(children.iter().copied());
    let finished = state == ParentQuestState::Finished;
    if finished {
        parent.total_finish_count = parent.total_finish_count.saturating_add(1);
        parent.today_finish_count = parent.today_finish_count.saturating_add(1);
        parent.last_finish_time_secs = now;
        parent.quest_vars = ParentQuest::new(main).quest_vars;
    }

    notify::send_parent_update(world, player, main);
    if let Some(uid) = notify::uid(world, player) {
        let changed = ParentQuestStateChanged {
            uid,
            main_id: main,
            state,
        };
        emit(world, changed);
    }
    if finished {
        open_state::recheck(world, player, CondKind::MainQuestFinished);
    }
    for (quest, _) in children {
        let tell = Tell::Nobody;
        push(world, player, QuestOp::Remove { quest, tell });
    }
    Ok(())
}

/// Later live children are removed and told, the target starts again from `Unstarted`.
fn rollback_parent(
    world: &mut World,
    player: Entity,
    main: MainQuestId,
    to: QuestId,
) -> Result<(), QuestError> {
    let data = tables(world);
    let quests = data.quest();
    let row = quests.subs.get(to).ok_or(QuestError::UnknownQuest(to))?;
    let main_row = quests.mains.get(main).ok_or(QuestError::UnknownQuest(to))?;
    if main_row.active_mode == PlayMode::Single && players(world, player) > 1 {
        return Err(QuestError::SingleMode(to));
    }
    let book = world
        .get::<QuestBook>(player)
        .ok_or(QuestError::ParentNotLive(main))?;
    let open = book
        .parent(main)
        .is_some_and(|parent| parent.state == ParentQuestState::None);
    if !open || row.main != main {
        return Err(QuestError::ParentNotLive(main));
    }

    let order = quests.subs_of(main);
    let at = order
        .iter()
        .position(|&quest| quest == to)
        .unwrap_or(order.len());
    let later: Vec<QuestId> = order
        .iter()
        .skip(at + 1)
        .copied()
        .filter(|&quest| book.quest(quest).is_some())
        .collect();
    for quest in later {
        remove(world, player, quest, Tell::Client)?;
    }

    let now = now_secs(world);
    insert_unstarted(world, player, row, now)?;
    start(world, player, to)
}

/// Official `Quest::checkAndUpdateState` on a live quest whose counters moved.
pub(crate) fn check_state(world: &mut World, player: Entity, quest: QuestId) {
    let data = tables(world);
    let Some(row) = data.quest().subs.get(quest) else {
        return;
    };
    let Some(live) = world
        .get::<QuestBook>(player)
        .and_then(|book| book.quest(quest))
    else {
        return;
    };
    if live.state != QuestState::Unfinished {
        return;
    }
    match settle(row, live) {
        Settle::Finish => push(world, player, QuestOp::Finish { quest }),
        Settle::Fail => push(world, player, QuestOp::Fail { quest }),
        Settle::Stay => {}
    }
}

/// Official `Quest::checkAndUpdateState`: finish wins when both hold.
pub(crate) fn settle(row: &SubQuestRow, quest: &SubQuest) -> Settle {
    if holds(
        row.finish_cond_comb,
        &row.finish_cond,
        &quest.finish_progress,
    ) {
        Settle::Finish
    } else if !row.fail_cond.is_empty()
        && holds(row.fail_cond_comb, &row.fail_cond, &quest.fail_progress)
    {
        Settle::Fail
    } else {
        Settle::Stay
    }
}

/// Official `Quest::isCondSatisfy`; counters that do not match the row never hold.
fn holds(comb: LogicType, contents: &[QuestContent], progress: &[u32]) -> bool {
    if contents.len() != progress.len() {
        return false;
    }
    let reached: Vec<bool> = contents
        .iter()
        .zip(progress)
        .map(|(content, &count)| count >= content.target())
        .collect();

    comb.eval(&reached)
}

/// Official `refreshQuestComp` at login: accept what holds with no event, start the unstarted.
pub(crate) fn refresh_on_login(world: &mut World, player: Entity) {
    if world.get::<QuestBook>(player).is_none() {
        warn!("{player} logged in without a quest book");
        return;
    }
    world.entity_mut(player).insert(chapter::Refreshing);

    accept_by_cond(world, player);
    let unstarted: Vec<QuestId> = world
        .get::<QuestBook>(player)
        .map(|book| {
            book.quests()
                .filter(|quest| quest.state == QuestState::Unstarted)
                .map(|quest| quest.id)
                .collect()
        })
        .unwrap_or_default();
    for quest in unstarted {
        if let Err(error) = start(world, player, quest) {
            debug!("quest {quest} did not start at login: {error}");
        }
    }

    world.entity_mut(player).remove::<chapter::Refreshing>();
}

/// Official `tryAcceptQuestByCond(QUEST_COND_NONE)`, one gate check per main quest.
fn accept_by_cond(world: &mut World, player: Entity) {
    let data = tables(world);
    let quests = data.quest();
    let plugins = plugins(world);
    let handlers = Handlers::of(world);
    for main in quests.mains.iter() {
        let startable = startability_with(quests, main.id, &plugins, &handlers);
        if startable != Startability::Startable {
            continue;
        }
        for &quest in quests.subs_of(main.id) {
            let source = AcceptSource::Cond;
            if check_accept(world, player, quest, source, Gate::Skip).is_ok() {
                let gate = Gate::Skip;
                push(
                    world,
                    player,
                    QuestOp::Accept {
                        quest,
                        source,
                        gate,
                    },
                );
            }
        }
    }
}

fn emit_state(world: &mut World, player: Entity, quest: QuestId, state: QuestState) {
    if let Some(uid) = notify::uid(world, player) {
        let changed = QuestStateChanged {
            uid,
            quest_id: quest,
            state,
        };
        emit(world, changed);
    }
}

fn now_secs(world: &World) -> u32 {
    let now = world.resource::<WallClock>().now();
    u32::try_from(now.0 / 1000).unwrap_or(u32::MAX)
}

/// Players in the world, this one included; 1 until the seam writes `WorldFacts`.
fn players(world: &World, player: Entity) -> u32 {
    world
        .get::<WorldFacts>(player)
        .map_or(1, |facts| facts.players)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::MessageKind;
    use open_shen_proto::game as wire;

    use super::*;
    use crate::testing::{
        BLOCKED_QUEST, CHAPTER, Harness, MAIN, NEXT, QUEST, SINGLE, SINGLE_QUEST, TestHandlers,
        kinds, of,
    };

    fn accept_op(quest: QuestId, source: AcceptSource) -> QuestOp {
        QuestOp::Accept {
            quest,
            source,
            gate: Gate::Honour,
        }
    }

    fn check(harness: &Harness, quest: QuestId, source: AcceptSource) -> Result<(), QuestError> {
        check_accept(&harness.world, harness.player, quest, source, Gate::Honour)
    }

    #[test]
    fn accept_creates_the_parent_and_starts_the_quest() {
        let mut harness = Harness::new();

        harness.push(accept_op(QUEST, AcceptSource::Cond));

        let book = harness.book();
        let quest = book.quest(QUEST).unwrap();
        assert_eq!(quest.state, QuestState::Unfinished);
        assert_eq!(quest.finish_progress, [0]);
        assert_eq!(quest.accept_time_secs, harness.now_secs());
        let parent = book.parent(MAIN).unwrap();
        assert_eq!(parent.state, ParentQuestState::None);
        assert_eq!(parent.accept_time_secs, harness.now_secs());
        assert_eq!(book.chapter(CHAPTER).unwrap().state, ChapterState::Begin);
        assert_eq!(
            kinds(&harness.sent()),
            [
                MessageKind::ChapterStateNotify,
                MessageKind::QuestListUpdateNotify
            ]
        );
        assert_eq!(
            harness.quest_states(),
            [
                (QUEST, QuestState::Unstarted),
                (QUEST, QuestState::Unfinished)
            ]
        );
    }

    #[test]
    fn an_accept_whose_conds_fail_is_refused_unless_a_gm_asks() {
        let mut harness = Harness::new();
        harness.handlers(TestHandlers::Refuse);

        let refused = check(&harness, QUEST, AcceptSource::Cond);

        assert!(matches!(refused, Err(QuestError::CondsNotMet(QUEST))));
        assert!(check(&harness, QUEST, AcceptSource::Gm).is_ok());
    }

    #[test]
    fn a_blocked_main_refuses_unless_the_gate_is_skipped() {
        let harness = Harness::new();

        let honoured = check(&harness, BLOCKED_QUEST, AcceptSource::Gm);
        let skipped = check_accept(
            &harness.world,
            harness.player,
            BLOCKED_QUEST,
            AcceptSource::Gm,
            Gate::Skip,
        );

        assert!(matches!(honoured, Err(QuestError::Blocked(..))));
        assert!(skipped.is_ok());
    }

    #[test]
    fn a_single_mode_quest_is_refused_while_other_players_are_in_the_world() {
        let mut harness = Harness::new();
        harness.set_players(2);

        let single = check(&harness, SINGLE_QUEST, AcceptSource::Gm);
        assert!(matches!(single, Err(QuestError::SingleMode(SINGLE_QUEST))));
        assert!(check(&harness, QUEST, AcceptSource::Gm).is_ok());

        harness.set_players(1);
        assert!(check(&harness, SINGLE_QUEST, AcceptSource::Gm).is_ok());
    }

    #[test]
    fn finish_runs_finish_execs_before_the_list_update() {
        let mut harness = Harness::with_live_quest();

        harness.push(QuestOp::Finish { quest: QUEST });

        let sent = kinds(&harness.sent());
        assert_eq!(
            sent[..2],
            [
                MessageKind::QuestGlobalVarNotify,
                MessageKind::QuestListUpdateNotify
            ]
        );
    }

    #[test]
    fn post_quests_are_accepted_after_the_finished_quest_is_notified() {
        let mut harness = Harness::with_live_quest();

        harness.push(QuestOp::Finish { quest: QUEST });

        let updates: Vec<wire::QuestListUpdateNotify> = of(&harness.sent());
        let states: Vec<(u32, u32)> = updates
            .iter()
            .map(|notify| (notify.quest_list[0].quest_id, notify.quest_list[0].state))
            .collect();
        assert_eq!(states, [(QUEST.0, 3), (NEXT.0, 2)]);
    }

    #[test]
    fn finishing_the_last_quest_ends_the_parent_and_records_its_children() {
        let mut harness = Harness::with_live_quest();
        harness.push(QuestOp::Finish { quest: QUEST });
        harness.sent();

        harness.push(QuestOp::Finish { quest: NEXT });

        let book = harness.book();
        assert!(book.quest(QUEST).is_none() && book.quest(NEXT).is_none());
        let parent = book.parent(MAIN).unwrap();
        assert_eq!(parent.state, ParentQuestState::Finished);
        assert_eq!(
            (parent.total_finish_count, parent.today_finish_count),
            (1, 1)
        );
        assert_eq!(parent.last_finish_time_secs, harness.now_secs());
        assert_eq!(parent.children[&QUEST], QuestState::Finished);
        assert_eq!(book.state(NEXT, MAIN), QuestState::Finished);
        assert_eq!(book.chapter(CHAPTER).unwrap().state, ChapterState::End);
        let sent = harness.sent();
        assert!(!kinds(&sent).contains(&MessageKind::QuestDelNotify));
        let parents: Vec<wire::FinishedParentQuestUpdateNotify> = of(&sent);
        assert_eq!(parents.len(), 1);
        assert!(parents[0].parent_quest_list[0].is_finished);
        assert_eq!(
            harness.parent_states(),
            [(MAIN, ParentQuestState::Finished)]
        );
    }

    #[test]
    fn a_finished_non_repeatable_parent_refuses_a_new_accept() {
        let harness = Harness::with_finished_parent();

        let again = check(&harness, QUEST, AcceptSource::Gm);

        assert!(matches!(again, Err(QuestError::ParentDone(MAIN))));
    }

    #[test]
    fn an_accepted_quest_is_not_accepted_twice() {
        let harness = Harness::with_live_quest();

        assert!(matches!(
            check(&harness, QUEST, AcceptSource::Gm),
            Err(QuestError::Exists(QUEST))
        ));
    }

    #[test]
    fn finish_wins_over_fail_when_both_hold_in_one_update() {
        let harness = Harness::new();
        let data = harness.data();
        let row = data.quest().subs.get(QUEST).unwrap();
        let quest = |finish: u32, fail: u32| SubQuest {
            finish_progress: vec![finish],
            fail_progress: vec![fail],
            state: QuestState::Unfinished,
            ..SubQuest::default()
        };

        assert_eq!(settle(row, &quest(1, 1)), Settle::Finish);
        assert_eq!(settle(row, &quest(0, 1)), Settle::Fail);
        assert_eq!(settle(row, &quest(0, 0)), Settle::Stay);
    }

    #[test]
    fn rollback_removes_later_children_and_restarts_the_target() {
        let mut harness = Harness::with_live_quest();
        harness.push(QuestOp::Finish { quest: QUEST });
        harness.sent();
        harness.clear_events();

        harness.push(QuestOp::RollbackParent {
            main: MAIN,
            to: QUEST,
        });

        let book = harness.book();
        assert!(book.quest(NEXT).is_none());
        assert_eq!(book.quest(QUEST).unwrap().state, QuestState::Unfinished);
        let sent = harness.sent();
        let deleted: Vec<wire::QuestDelNotify> = of(&sent);
        assert_eq!(deleted.len(), 1);
        assert_eq!(deleted[0].quest_id, NEXT.0);
        assert_eq!(kinds(&sent)[0], MessageKind::QuestDelNotify);
        assert_eq!(
            harness.quest_states(),
            [
                (QUEST, QuestState::Unstarted),
                (QUEST, QuestState::Unfinished)
            ]
        );
    }

    #[test]
    fn rollback_is_refused_in_multiplayer_for_single_mode_quests() {
        let mut harness = Harness::new();
        harness.push(accept_op(SINGLE_QUEST, AcceptSource::Gm));
        harness.set_players(2);
        harness.sent();
        harness.clear_events();

        harness.push(QuestOp::RollbackParent {
            main: SINGLE,
            to: SINGLE_QUEST,
        });

        assert!(harness.sent().is_empty());
        assert!(harness.quest_states().is_empty());
    }

    #[test]
    fn login_accepts_what_holds_and_leaves_blocked_mains_alone() {
        let mut harness = Harness::new();

        harness.login();

        let book = harness.book();
        assert_eq!(book.quest(QUEST).unwrap().state, QuestState::Unfinished);
        assert_eq!(
            book.quest(SINGLE_QUEST).unwrap().state,
            QuestState::Unfinished
        );
        assert!(book.quest(NEXT).is_none());
        assert!(book.quest(BLOCKED_QUEST).is_none());
    }
}
