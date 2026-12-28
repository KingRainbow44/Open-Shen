//! What other crates call: accepts, GM paths and state reads.

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::open_state::{self, OpenStateId};
use open_shen_resources::{QuestExec, QuestExecType};
use open_shen_types::{MainQuestId, QuestId, Retcode};
use tracing::{debug, warn};

use crate::cond::{CondCx, eval_conds};
use crate::content::{self, ContentList};
use crate::error::QuestError;
use crate::exec::run_execs;
use crate::gate::{Gate, Startabilities, Startability};
use crate::lifecycle::{
    accept_by_cond, check_accept, check_rerun, children_of, counts_finished, emit_state,
    finished_once, parent_live,
};
use crate::ops::{AcceptSource, QuestOp, RemoveKind, RewindMove, Tell, push, push_all};
use crate::state::{ParentQuestState, QuestBook, QuestState};
use crate::{notify, random, tables};

/// Checks now, then queues the accept, which checks again when it runs.
pub fn accept(
    world: &mut World,
    player: Entity,
    quest: QuestId,
    source: AcceptSource,
) -> Result<(), QuestError> {
    check_accept(world, player, quest, source, Gate::Honour)?;
    push(
        world,
        player,
        QuestOp::Accept { quest, source, gate: Gate::Honour },
    );

    Ok(())
}

/// The GM accept: skips the accept conds, and the gate too when told to, with one warn.
pub fn force_accept(
    world: &mut World,
    player: Entity,
    quest: QuestId,
    gate: Gate,
) -> Result<(), QuestError> {
    if gate == Gate::Skip
        && let Some(row) = tables(world).quest().subs.get(quest)
        && let Startability::Blocked(reasons) = Startabilities::of(world).get(row.main)
    {
        warn!("quest {quest} accepted past its gate: {reasons:?}");
    }

    check_accept(world, player, quest, AcceptSource::Gm, gate)?;
    push(
        world,
        player,
        QuestOp::Accept { quest, source: AcceptSource::Gm, gate },
    );

    Ok(())
}

/// Finishes a quest the way the GM command does.
///
/// One that ends its main also sets the glider flag of the steps it skipped.
pub fn force_finish(world: &mut World, player: Entity, quest: QuestId) -> Result<(), Retcode> {
    live(world, player, quest)?;
    push(world, player, QuestOp::Finish { quest });

    // Repeatable parents aside, a live step's parent is open, so a finished one was ended here.
    if let Some(row) = tables(world).quest().subs.get(quest)
        && parent_state(world, player, row.main) == Some(ParentQuestState::Finished)
    {
        set_skipped_flyable(world, player, row.main);
    }

    Ok(())
}

/// 3.4 sets `PROP_IS_FLYABLE` only in 35604's finish, which a GM jump to 35606 skips.
fn set_skipped_flyable(world: &mut World, player: Entity, main: MainQuestId) {
    let data = tables(world);
    let quests = data.quest();

    for &step in quests.subs_of(main) {
        let Some(row) = quests.subs.get(step) else {
            continue;
        };

        if state(world, player, step) == QuestState::Finished {
            continue;
        }

        let flyable: Vec<QuestExec> = row
            .finish_exec
            .iter()
            .filter(|exec| exec.kind.known() == Some(QuestExecType::SetIsFlyable))
            .cloned()
            .collect();
        run_execs(world, player, step, main, &flyable);
    }
}

/// GM `QUEST FINISH FATHER`.
///
/// `Ok(true)` once a step's finish ended the main again.
pub fn force_finish_parent(
    world: &mut World,
    player: Entity,
    main: MainQuestId,
) -> Result<bool, QuestError> {
    let data = tables(world);
    if random::main_row(world, player, data.quest(), main).is_none() {
        return Err(QuestError::UnknownMain(main));
    }

    let before = finish_count(world, player, main).ok_or(QuestError::ParentNotLive(main))?;
    let steps = parent_steps(world, player, main)?;

    for step in &steps {
        if let Err(error) = force_accept(world, player, step.quest, Gate::Honour) {
            debug!(
                "GM finish of parent {main}: {} not accepted: {error}",
                step.quest
            );
        }

        // The finish is skipped on `ROLLBACK_QUEST` only, not on `ROLLBACK_PARENT_QUEST`.
        if step.rolls_back {
            continue;
        }

        if force_finish(world, player, step.quest).is_err() {
            debug!("GM finish of parent {main}: {} is not live", step.quest);
            continue;
        }

        if finish_count(world, player, main) > Some(before) {
            open_skipped_lasting_states(world, player, main, &steps);
            return Ok(true);
        }
    }

    Ok(false)
}

/// Opens the lasting states of each step before the first end the walk left unfinished.
///
/// Lasting only: a toggled state (6303) replayed after a later step would come out wrong.
fn open_skipped_lasting_states(
    world: &mut World,
    player: Entity,
    main: MainQuestId,
    steps: &[ParentStep],
) {
    let data = tables(world);
    let quests = data.quest();
    let Some(end) = quests.first_end_order(main) else {
        return;
    };

    for step in steps
        .iter()
        .filter(|step| step.order < end && !step.rolls_back)
    {
        let ended = matches!(
            state(world, player, step.quest),
            QuestState::Finished | QuestState::Failed
        );
        if ended {
            continue;
        }

        for &(id, value) in quests.lasting_open_states_of(step.quest) {
            open_state::set(world, player, OpenStateId(id), value);
        }
    }
}

fn finish_count(world: &World, player: Entity, main: MainQuestId) -> Option<u32> {
    let parent = world.get::<QuestBook>(player)?.parent(main)?;
    Some(parent.total_finish_count)
}

struct ParentStep {
    order: u32,
    quest: QuestId,
    rolls_back: bool,
}

/// By order, a random parent's rolled steps if it has them.
///
/// Refused if a step has no row.
fn parent_steps(
    world: &World,
    player: Entity,
    main: MainQuestId,
) -> Result<Vec<ParentStep>, QuestError> {
    let data = tables(world);
    let quests = data.quest();
    let ids =
        random::steps_of(world, player, main).unwrap_or_else(|| quests.subs_of(main).to_vec());

    let mut steps = Vec::with_capacity(ids.len());
    for quest in ids {
        let row =
            random::sub_row(world, player, quests, quest).ok_or(QuestError::UnknownQuest(quest))?;
        let rolls_back = row
            .finish_exec
            .iter()
            .any(|exec| exec.kind.known() == Some(QuestExecType::RollbackQuest));
        steps.push(ParentStep { order: row.order, quest, rolls_back });
    }

    steps.sort_by_key(|step| step.order);

    Ok(steps)
}

pub fn force_fail(world: &mut World, player: Entity, quest: QuestId) -> Result<(), Retcode> {
    live(world, player, quest)?;
    push(world, player, QuestOp::Fail { quest });

    Ok(())
}

/// A finished parent is cancelled too, and its record dropped.
pub fn cancel_parent(world: &mut World, player: Entity, main: MainQuestId) -> Result<(), Retcode> {
    if parent_state(world, player, main).is_none() {
        return Err(Retcode::QUEST_NOT_EXIST);
    }
    push(world, player, QuestOp::CancelParent { main });

    Ok(())
}

/// GM `QUEST CLEAR FATHER`: steps and parent dropped, accepts rerun, never mid-drain.
pub fn clear_parent(world: &mut World, player: Entity, main: MainQuestId) -> Result<(), Retcode> {
    if tables(world).quest().mains.get(main).is_none() {
        return Err(Retcode::QUEST_NOT_EXIST);
    }

    if world.get::<QuestBook>(player).is_none() {
        return Err(Retcode::QUEST_NOT_EXIST);
    }

    drop_main(world, player, main);
    accept_by_cond(world, player);

    Ok(())
}

/// Live steps removed, the record dropped, the client told of a finished main's lost steps.
fn drop_main(world: &mut World, player: Entity, main: MainQuestId) {
    let Some(book) = world.get::<QuestBook>(player) else {
        return;
    };

    let removes: Vec<QuestOp> = children_of(book, main)
        .into_iter()
        .map(|(quest, _)| QuestOp::Remove {
            quest,
            tell: Tell::Client,
            kind: RemoveKind::ParentEnded,
        })
        .collect();
    push_all(world, player, removes);

    // A finished parent tells the client its children are gone.
    let told = world.get_mut::<QuestBook>(player).and_then(|mut book| {
        let parent = book.parents.get_mut(&main)?;
        let told = !parent.children.is_empty();
        parent.children.clear();

        Some(told)
    });

    if told == Some(true) {
        notify::send_parent_update(world, player, main);
    }

    if told.is_some() {
        push(world, player, QuestOp::RemoveParent { main });
    }
}

/// The GM `quest state`: moves a step to `to` from any state, its execs running as normal.
///
/// `None` and `Unstarted` take it out of the book; `Unfinished` drops an ended main to run again.
pub fn set_state(
    world: &mut World,
    player: Entity,
    quest: QuestId,
    to: QuestState,
) -> Result<(), QuestError> {
    let data = tables(world);
    let main = random::sub_row(world, player, data.quest(), quest)
        .ok_or(QuestError::UnknownQuest(quest))?
        .main;

    let ends = matches!(to, QuestState::Finished | QuestState::Failed);
    if ends && state(world, player, quest) == to {
        return Ok(());
    }

    let list = match to {
        QuestState::None | QuestState::Unstarted => {
            unstart(world, player, quest, main);
            return Ok(());
        }
        QuestState::Unfinished => None,
        QuestState::Finished => Some(ContentList::Finish),
        QuestState::Failed => Some(ContentList::Fail),
    };

    let main_ended =
        parent_state(world, player, main).is_some_and(|state| state != ParentQuestState::None);
    if ends && main_ended && live(world, player, quest).is_err() {
        record_child(world, player, quest, main, to);
        return Ok(());
    }

    run_again(world, player, quest, main)?;

    // Its contents may already hold when it starts, which ends it on its own.
    let now = state(world, player, quest);
    match list {
        Some(list) if now == QuestState::Unfinished => end_now(world, player, quest, list),
        _ if now == to => Ok(()),
        _ => Err(QuestError::Settled(quest, now)),
    }
}

/// An ended main's record of a step, set without its execs, which belong to a run that's over.
fn record_child(
    world: &mut World,
    player: Entity,
    quest: QuestId,
    main: MainQuestId,
    to: QuestState,
) {
    if let Some(mut book) = world.get_mut::<QuestBook>(player)
        && let Some(parent) = book.parents.get_mut(&main)
    {
        parent.children.insert(quest, to);
    }

    notify::send_parent_update(world, player, main);
    emit_state(world, player, quest, to);
}

/// Fills a running step's list, then finishes or fails it.
fn end_now(
    world: &mut World,
    player: Entity,
    quest: QuestId,
    list: ContentList,
) -> Result<(), QuestError> {
    content::fill(world, player, quest, list);
    let ended = match list {
        ContentList::Finish => force_finish(world, player, quest),
        ContentList::Fail => force_fail(world, player, quest),
    };

    ended.map_err(|_| QuestError::NotLive(quest))
}

/// Out of the book, a live main no other step holds cancelled, unless it has finishes or vars.
fn unstart(world: &mut World, player: Entity, quest: QuestId, main: MainQuestId) {
    let Some(book) = world.get::<QuestBook>(player) else {
        return;
    };

    if book.quest(quest).is_none() {
        let recorded = world.get_mut::<QuestBook>(player).and_then(|mut book| {
            let parent = book.parents.get_mut(&main)?;
            parent.children.remove(&quest)
        });
        if recorded.is_some() {
            notify::send_parent_update(world, player, main);
            emit_state(world, player, quest, QuestState::None);
        }
        return;
    }

    let held_elsewhere = book
        .quests()
        .any(|live| live.main == main && live.id != quest);
    let kept = book.parent(main).is_some_and(|parent| {
        parent.total_finish_count > 0 || parent.quest_vars.iter().any(|&var| var != 0)
    });
    let drops_main = parent_live(book, main) && !held_elsewhere && !kept;
    let remove = QuestOp::Remove {
        quest,
        tell: Tell::Client,
        kind: RemoveKind::Rollback,
    };

    push(world, player, remove);
    emit_state(world, player, quest, QuestState::None);
    if drops_main {
        push(world, player, QuestOp::CancelParent { main });
    }
}

/// Running again past its accept conds and the gate, begin execs and all.
///
/// Refused with nothing removed if the accept would be.
fn run_again(
    world: &mut World,
    player: Entity,
    quest: QuestId,
    main: MainQuestId,
) -> Result<(), QuestError> {
    let held = world
        .get::<QuestBook>(player)
        .and_then(|book| book.quest(quest))
        .map(|live| live.state);
    if held == Some(QuestState::Unfinished) {
        return Ok(());
    }

    let parent = parent_state(world, player, main);
    let drops_main = parent.is_some_and(|state| state != ParentQuestState::None);
    // The drop forgets a random main's roll, and with it the step's row.
    if drops_main && random::is_random_parent(main) {
        return Err(QuestError::ParentEnded(main));
    }

    check_rerun(world, player, quest)?;

    if held.is_some() {
        let remove = QuestOp::Remove {
            quest,
            tell: Tell::Client,
            kind: RemoveKind::Rollback,
        };
        push(world, player, remove);
    }

    if drops_main {
        drop_main(world, player, main);
    }

    if parent == Some(ParentQuestState::Finished) {
        notify::send_cancel_finished(world, player, main);
    }

    force_accept(world, player, quest, Gate::Skip)
}

/// The GM `quest content`: one counter of a running step set, then the step checked.
///
/// The progress is clamped to the content's count, and `Ok` holds what was written.
pub fn set_content(
    world: &mut World,
    player: Entity,
    quest: QuestId,
    list: ContentList,
    index: usize,
    progress: u32,
) -> Result<u32, QuestError> {
    let data = tables(world);
    let row = random::sub_row(world, player, data.quest(), quest)
        .ok_or(QuestError::UnknownQuest(quest))?;
    if state(world, player, quest) != QuestState::Unfinished {
        return Err(QuestError::NotLive(quest));
    }

    let contents = match list {
        ContentList::Finish => &row.finish_cond,
        ContentList::Fail => &row.fail_cond,
    };
    let len = contents.len();
    let content = contents
        .get(index)
        .ok_or(QuestError::NoContent { quest, index, len })?;
    let progress = progress.min(content.target());

    content::set_progress(world, player, quest, list, index, progress);
    check_state(world, player, quest);

    Ok(progress)
}

/// Finishes or fails a live quest whose counters say so, finish first.
pub fn check_state(world: &mut World, player: Entity, quest: QuestId) {
    crate::lifecycle::check_state(world, player, quest);
}

/// Later steps removed, a rewind `to` accepted again.
pub fn rollback_parent(
    world: &mut World,
    player: Entity,
    main: MainQuestId,
    to: QuestId,
) -> Result<(), Retcode> {
    if parent_state(world, player, main) != Some(ParentQuestState::None) {
        return Err(Retcode::QUEST_NOT_EXIST);
    }

    let mode = RewindMove::Instant;
    push(world, player, QuestOp::RollbackParent { main, to, mode });

    Ok(())
}

/// The GM rollback of a whole main, as `ROLLBACK_PARENT_QUEST` runs it.
///
/// Refused once the main ended, since the rollback drops its record.
pub fn restart_parent(
    world: &mut World,
    player: Entity,
    main: MainQuestId,
) -> Result<(), QuestError> {
    if tables(world).quest().mains.get(main).is_none() {
        return Err(QuestError::UnknownMain(main));
    }

    match parent_state(world, player, main) {
        None => return Err(QuestError::ParentNotLive(main)),
        Some(ParentQuestState::None) => {}
        Some(_) => return Err(QuestError::ParentEnded(main)),
    }

    crate::exec::restart_parent(world, player, main);

    Ok(())
}

/// `None` for a quest with no row as for one never accepted.
pub fn state(world: &World, player: Entity, quest: QuestId) -> QuestState {
    let data = tables(world);
    let Some(main) = crate::random::sub_row(world, player, data.quest(), quest).map(|row| row.main)
    else {
        return QuestState::None;
    };

    world
        .get::<QuestBook>(player)
        .map_or(QuestState::None, |book| book.state(quest, main))
}

pub fn is_quest_finished(world: &World, player: Entity, quest: QuestId) -> bool {
    state(world, player, quest) == QuestState::Finished
}

/// Finished, or skipped by a main that has since finished.
pub fn is_quest_passed(world: &World, player: Entity, quest: QuestId) -> bool {
    if is_quest_finished(world, player, quest) {
        return true;
    }

    let data = tables(world);
    let quests = data.quest();
    let (Some(book), Some(row)) = (world.get::<QuestBook>(player), quests.subs.get(quest)) else {
        return false;
    };

    counts_finished(quests, book, row)
}

/// A rewind step with no accept row: a rollback to it, at a login too, removes it for good.
pub fn rollback_removes(world: &World, quest: QuestId) -> bool {
    let data = tables(world);
    let quests = data.quest();
    let row = quests.subs.get(quest);

    row.is_some_and(|row| row.is_rewind && row.accept.is_none())
        && !quests.page_start_skips_conds(quest)
}

/// A rewind step whose accept conds fail now.
///
/// A rollback's unforced re-accept drops it.
pub fn rollback_refuses(world: &World, player: Entity, quest: QuestId) -> bool {
    let data = tables(world);
    let Some(row) = data.quest().subs.get(quest).filter(|row| row.is_rewind) else {
        return false;
    };

    let Some(accept) = &row.accept else {
        return false;
    };

    let cx = CondCx { world, player, quest, main: row.main };

    !eval_conds(&cx, accept.cond_comb, &accept.conds)
}

pub fn parent_state(world: &World, player: Entity, main: MainQuestId) -> Option<ParentQuestState> {
    let parent = world.get::<QuestBook>(player)?.parent(main)?;
    Some(parent.state)
}

fn live(world: &World, player: Entity, quest: QuestId) -> Result<(), Retcode> {
    let live = world
        .get::<QuestBook>(player)
        .is_some_and(|book| book.quest(quest).is_some());
    if live {
        Ok(())
    } else {
        Err(Retcode::QUEST_NOT_EXIST)
    }
}

/// Collections whose mains each finished once.
pub fn finished_res_collections(world: &World, player: Entity) -> Vec<u32> {
    let Some(book) = world.get::<QuestBook>(player) else {
        return Vec::new();
    };

    let data = tables(world);
    let quests = data.quest();

    let mut finished = Vec::new();
    for collection in quests.res_collections.iter() {
        let mains = quests.mains_of_res_collection(collection.id);
        if !mains.is_empty() && mains.iter().all(|&main| finished_once(book, main)) {
            finished.push(collection.id);
        }
    }

    finished
}

/// Player-core's evaluators for `OPEN_STATE_COND_QUEST` and `OPEN_STATE_COND_PARENT_QUEST`.
pub(crate) fn quest_finished_cond(world: &World, player: Entity, params: [u32; 2]) -> bool {
    is_quest_finished(world, player, QuestId(params[0]))
}

pub(crate) fn main_quest_finished_cond(world: &World, player: Entity, params: [u32; 2]) -> bool {
    parent_state(world, player, MainQuestId(params[0])) == Some(ParentQuestState::Finished)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use open_shen_player_core::basic::open_state::{self, OpenStateId, OpenStates};
    use open_shen_player_core::basic::props::{PlayerProp, prop};
    use open_shen_proto::game as wire;

    use super::*;
    use crate::gate::handler::Handlers;
    use crate::state::ParentQuest;
    use crate::testing::{
        AFTER_FAIL, CLOSED, FREE_REFRESH_QUEST, GLIDER_FIRST, GLIDER_LAST, GLIDER_MAIN,
        GLIDER_STEP, GRANT_END, GRANT_LAST, GRANT_MAIN, GRANT_STEP, GRANTED, HIGH_MAIN, Harness,
        LOOP_BACK, LOOP_FIRST, LOOP_LAST, LOOP_MAIN, MAIN, MAIN_COLLECTION, NEXT, PAIR_COLLECTION,
        QUEST, REFRESH_VAR, REOPENED, REWIND, ROWLESS_REWIND, ROWLESS_STEP, SINGLE, SINGLE_QUEST,
        TOGGLED, of,
    };
    use crate::vars::{quest_global_var, set_global_var};

    fn finish_once(harness: &mut Harness, main: MainQuestId) {
        let mut parent = ParentQuest::new(main);
        parent.total_finish_count = 1;
        let mut book = harness.world.get_mut::<QuestBook>(harness.player).unwrap();
        book.parents.insert(main, parent);
    }

    #[test]
    fn a_step_is_passed_once_its_main_finished_without_it() {
        let mut harness = Harness::new();
        let player = harness.player;
        force_accept(&mut harness.world, player, GRANT_END, Gate::Skip).unwrap();
        harness.settle();
        let running = is_quest_passed(&harness.world, player, GRANT_STEP);

        force_finish(&mut harness.world, player, GRANT_END).unwrap();
        harness.settle();

        let world = &harness.world;
        assert!(!running && !is_quest_finished(world, player, GRANT_STEP));
        let passed = [GRANT_STEP, GRANT_END, GRANT_LAST];
        let passed = passed.map(|step| is_quest_passed(world, player, step));
        assert_eq!(passed, [true, true, false]);
    }

    #[test]
    fn only_a_rewind_step_with_no_accept_row_is_removed_by_a_rollback() {
        let harness = Harness::new();

        let removes = |quest| rollback_removes(&harness.world, quest);

        assert!(removes(ROWLESS_REWIND));
        assert!(!removes(ROWLESS_STEP));
        assert!(!removes(REWIND));
    }

    #[test]
    fn a_gm_finish_that_ends_a_main_runs_the_glider_flag_of_the_step_it_skipped() {
        let mut harness = Harness::new();
        let handlers = Handlers {
            execs: Handlers::BUILT.execs,
            ..Handlers::of(&harness.world)
        };

        harness.world.insert_resource(handlers);
        let player = harness.player;

        force_accept(&mut harness.world, player, GLIDER_LAST, Gate::Skip).unwrap();
        harness.settle();
        force_finish(&mut harness.world, player, GLIDER_LAST).unwrap();
        harness.settle();

        let world = &harness.world;
        let main = parent_state(world, player, GLIDER_MAIN);
        assert_eq!(main, Some(ParentQuestState::Finished));
        assert_eq!(state(world, player, GLIDER_STEP), QuestState::None);
        assert_eq!(prop(world, player, PlayerProp::IsFlyable), 1);
    }

    fn finished_steps(harness: &Harness) -> Vec<QuestId> {
        let states = harness.quest_states().into_iter();
        let finished = states.filter(|&(_, state)| state == QuestState::Finished);

        finished.map(|(quest, _)| quest).collect()
    }

    #[test]
    fn a_gm_parent_finish_finishes_each_step_in_order_and_raises_the_parent_finish() {
        let mut harness = Harness::new();
        let player = harness.player;
        force_accept(&mut harness.world, player, GLIDER_FIRST, Gate::Skip).unwrap();
        harness.settle();
        harness.clear_events();

        let ended_now = force_finish_parent(&mut harness.world, player, GLIDER_MAIN).unwrap();
        harness.settle();

        let ended = (GLIDER_MAIN, ParentQuestState::Finished);
        assert!(ended_now);
        assert_eq!(
            finished_steps(&harness),
            [GLIDER_FIRST, GLIDER_STEP, GLIDER_LAST]
        );
        assert!(harness.parent_states().contains(&ended));
    }

    #[test]
    fn a_gm_parent_finish_opens_only_the_lasting_states_of_the_steps_it_skipped_before_the_end() {
        let mut harness = Harness::new();
        let handlers = Handlers {
            execs: Handlers::BUILT.execs,
            ..Handlers::of(&harness.world)
        };

        harness.world.insert_resource(handlers);
        let player = harness.player;
        open_state::set(&mut harness.world, player, OpenStateId(CLOSED), 1);
        force_accept(&mut harness.world, player, GRANT_END, Gate::Skip).unwrap();
        harness.settle();

        let ended_now = force_finish_parent(&mut harness.world, player, GRANT_MAIN).unwrap();
        harness.settle();

        let world = &harness.world;
        let states = world.get::<OpenStates>(player).unwrap();
        let held = [GRANTED, REOPENED, CLOSED, TOGGLED].map(|id| states.get(OpenStateId(id)));
        assert!(ended_now);
        assert_eq!(held, [1, 1, 1, 0]);
        assert_eq!(quest_global_var(world, player, REFRESH_VAR), 0);
        assert_ne!(state(world, player, GRANT_STEP), QuestState::Finished);
        assert_eq!(state(world, player, GRANT_LAST), QuestState::None);
    }

    #[test]
    fn a_gm_parent_finish_leaves_a_step_whose_finish_rolls_back_accepted() {
        let mut harness = Harness::new();
        let player = harness.player;
        force_accept(&mut harness.world, player, LOOP_FIRST, Gate::Skip).unwrap();
        harness.settle();
        harness.clear_events();

        force_finish_parent(&mut harness.world, player, LOOP_MAIN).unwrap();
        harness.settle();

        let ended = (LOOP_MAIN, ParentQuestState::Finished);
        assert_eq!(finished_steps(&harness), [LOOP_FIRST, LOOP_LAST]);
        assert!(
            harness
                .quest_states()
                .contains(&(LOOP_BACK, QuestState::Unfinished))
        );
        assert!(harness.parent_states().contains(&ended));
    }

    #[test]
    fn a_gm_parent_finish_of_a_repeatable_main_finished_before_walks_on_to_its_next_end() {
        let mut harness = Harness::new();
        let player = harness.player;
        finish_once(&mut harness, LOOP_MAIN);
        force_accept(&mut harness.world, player, LOOP_FIRST, Gate::Skip).unwrap();
        harness.settle();
        harness.clear_events();

        let ended_now = force_finish_parent(&mut harness.world, player, LOOP_MAIN).unwrap();
        harness.settle();

        let book = harness.world.get::<QuestBook>(player).unwrap();
        let parent = book.parent(LOOP_MAIN).unwrap();
        assert!(ended_now);
        assert_eq!(parent.total_finish_count, 2);
        assert_eq!(finished_steps(&harness), [LOOP_FIRST, LOOP_LAST]);
    }

    #[test]
    fn a_gm_parent_finish_of_a_main_already_ended_ends_nothing() {
        let mut harness = Harness::new();
        let player = harness.player;
        force_accept(&mut harness.world, player, GLIDER_FIRST, Gate::Skip).unwrap();
        force_finish_parent(&mut harness.world, player, GLIDER_MAIN).unwrap();
        harness.settle();
        harness.clear_events();

        let ended_now = force_finish_parent(&mut harness.world, player, GLIDER_MAIN).unwrap();
        harness.settle();

        assert!(!ended_now);
        assert!(finished_steps(&harness).is_empty());
        assert!(harness.parent_states().is_empty());
    }

    #[test]
    fn a_gm_parent_finish_refuses_a_main_the_player_never_started() {
        let mut harness = Harness::new();
        let player = harness.player;

        let refused = force_finish_parent(&mut harness.world, player, GLIDER_MAIN);
        harness.settle();

        assert!(matches!(
            refused,
            Err(QuestError::ParentNotLive(GLIDER_MAIN))
        ));
        assert_eq!(
            state(&harness.world, player, GLIDER_FIRST),
            QuestState::None
        );
        assert!(harness.parent_states().is_empty());
    }

    #[test]
    fn a_gm_parent_finish_refuses_a_main_with_no_row() {
        let mut harness = Harness::new();
        let player = harness.player;
        let rowless = MainQuestId(99_999);

        let refused = force_finish_parent(&mut harness.world, player, rowless);

        assert!(matches!(refused, Err(QuestError::UnknownMain(main)) if main == rowless));
    }

    #[test]
    fn a_gm_restart_refuses_a_main_never_started_and_one_with_no_row() {
        let mut harness = Harness::new();
        let player = harness.player;
        let rowless = MainQuestId(99_999);

        let unstarted = restart_parent(&mut harness.world, player, GLIDER_MAIN);
        let unknown = restart_parent(&mut harness.world, player, rowless);

        assert!(matches!(
            unstarted,
            Err(QuestError::ParentNotLive(GLIDER_MAIN))
        ));
        assert!(matches!(unknown, Err(QuestError::UnknownMain(main)) if main == rowless));
    }

    #[test]
    fn a_gm_restart_refuses_a_finished_main_and_keeps_its_record() {
        let mut harness = Harness::new();
        let player = harness.player;
        force_accept(&mut harness.world, player, GLIDER_FIRST, Gate::Skip).unwrap();
        force_finish_parent(&mut harness.world, player, GLIDER_MAIN).unwrap();
        harness.settle();

        let refused = restart_parent(&mut harness.world, player, GLIDER_MAIN);
        harness.settle();

        let book = harness.world.get::<QuestBook>(player).unwrap();
        let parent = book.parent(GLIDER_MAIN).unwrap();
        assert!(matches!(refused, Err(QuestError::ParentEnded(GLIDER_MAIN))));
        assert_eq!(parent.state, ParentQuestState::Finished);
        assert_eq!(parent.total_finish_count, 1);
        assert_eq!(parent.children.len(), 3);
    }

    fn sent_progress(harness: &mut Harness) -> Vec<(u32, Vec<u32>, Vec<u32>)> {
        let notifies: Vec<wire::QuestProgressUpdateNotify> = of(&harness.sent());
        let lists = notifies.into_iter().map(|notify| {
            let wire::QuestProgressUpdateNotify {
                quest_id,
                finish_progress_list,
                fail_progress_list,
                ..
            } = notify;
            (quest_id, finish_progress_list, fail_progress_list)
        });

        lists.collect()
    }

    #[test]
    fn a_gm_state_finish_of_an_unstarted_step_fills_its_contents_and_runs_its_finish_execs() {
        let mut harness = Harness::new();
        let player = harness.player;

        set_state(&mut harness.world, player, QUEST, QuestState::Finished).unwrap();
        harness.settle();

        let world = &harness.world;
        assert_eq!(state(world, player, QUEST), QuestState::Finished);
        assert_eq!(state(world, player, NEXT), QuestState::Unfinished);
        assert_eq!(quest_global_var(world, player, 9002), 5);
        assert!(sent_progress(&mut harness).contains(&(QUEST.0, vec![1], vec![0])));
    }

    #[test]
    fn a_gm_state_fail_of_a_finished_step_removes_it_then_fails_it_and_its_main() {
        let mut harness = Harness::with_live_quest();
        let player = harness.player;
        force_finish(&mut harness.world, player, QUEST).unwrap();
        harness.settle();
        harness.sent();
        harness.clear_events();

        set_state(&mut harness.world, player, QUEST, QuestState::Failed).unwrap();
        harness.settle();

        let states = harness.quest_states().into_iter();
        let moves: Vec<QuestState> = states
            .filter(|&(quest, _)| quest == QUEST)
            .map(|(_, state)| state)
            .collect();
        assert_eq!(
            moves,
            [
                QuestState::Unstarted,
                QuestState::Unfinished,
                QuestState::Failed
            ]
        );
        assert!(
            harness
                .parent_states()
                .contains(&(MAIN, ParentQuestState::Failed))
        );
        assert!(sent_progress(&mut harness).contains(&(QUEST.0, vec![0], vec![1])));
    }

    #[test]
    fn a_gm_state_unstarted_removes_the_step_and_its_main_only_when_no_other_step_holds_it() {
        let mut alone = Harness::with_live_quest();
        let mut beside = Harness::with_live_quest();
        force_finish(&mut beside.world, beside.player, QUEST).unwrap();
        beside.settle();

        set_state(&mut alone.world, alone.player, QUEST, QuestState::Unstarted).unwrap();
        set_state(
            &mut beside.world,
            beside.player,
            NEXT,
            QuestState::Unstarted,
        )
        .unwrap();
        alone.settle();
        beside.settle();

        assert_eq!(state(&alone.world, alone.player, QUEST), QuestState::None);
        assert!(alone.book().parent(MAIN).is_none());
        assert_eq!(state(&beside.world, beside.player, NEXT), QuestState::None);
        assert_eq!(
            state(&beside.world, beside.player, QUEST),
            QuestState::Finished
        );
        assert!(beside.book().parent(MAIN).is_some());
    }

    #[test]
    fn a_gm_state_running_on_a_finished_main_drops_its_record_tells_the_client_and_starts_it() {
        let mut harness = Harness::with_finished_parent();
        let player = harness.player;

        let again = set_state(&mut harness.world, player, QUEST, QuestState::Finished);
        let quiet = harness.quest_states().is_empty();
        set_state(&mut harness.world, player, QUEST, QuestState::Unfinished).unwrap();
        harness.settle();

        let cancels: Vec<wire::CancelFinishParentQuestNotify> = of(&harness.sent());
        let parent = harness.book().parent(MAIN).unwrap();
        assert!(again.is_ok() && quiet);
        assert_eq!(cancels.len(), 1);
        assert_eq!(cancels[0].parent_quest_id, MAIN.0);
        assert_eq!(
            (parent.state, parent.total_finish_count),
            (ParentQuestState::None, 0)
        );
        assert_eq!(state(&harness.world, player, QUEST), QuestState::Unfinished);
        assert_eq!(state(&harness.world, player, NEXT), QuestState::None);
    }

    #[test]
    fn a_gm_state_finish_on_a_finished_main_records_the_step_and_keeps_the_rest_of_the_record() {
        let mut harness = Harness::with_finished_parent();
        let player = harness.player;
        if let Some(mut book) = harness.world.get_mut::<QuestBook>(player) {
            let parent = book.parents.get_mut(&MAIN).unwrap();
            parent.children.insert(NEXT, QuestState::Unstarted);
            parent.children.insert(AFTER_FAIL, QuestState::Finished);
            parent.quest_vars[0] = 7;
        }

        set_state(&mut harness.world, player, NEXT, QuestState::Finished).unwrap();
        harness.settle();

        let updates: Vec<wire::FinishedParentQuestUpdateNotify> = of(&harness.sent());
        let parent = harness.book().parent(MAIN).unwrap();
        let children = BTreeMap::from([
            (QUEST, QuestState::Finished),
            (NEXT, QuestState::Finished),
            (AFTER_FAIL, QuestState::Finished),
        ]);
        assert_eq!(
            (
                parent.state,
                parent.total_finish_count,
                parent.quest_vars[0]
            ),
            (ParentQuestState::Finished, 1, 7)
        );
        assert_eq!(parent.children, children);
        assert_eq!(updates.len(), 1);
    }

    #[test]
    fn a_gm_state_refused_in_co_op_leaves_the_step_it_would_rerun_as_it_was() {
        let mut harness = Harness::new();
        let player = harness.player;
        set_state(
            &mut harness.world,
            player,
            SINGLE_QUEST,
            QuestState::Finished,
        )
        .unwrap();
        harness.settle();
        harness.set_players(2);

        let refused = set_state(&mut harness.world, player, SINGLE_QUEST, QuestState::Failed);
        harness.settle();

        assert!(matches!(refused, Err(QuestError::SingleMode(SINGLE_QUEST))));
        assert_eq!(
            state(&harness.world, player, SINGLE_QUEST),
            QuestState::Finished
        );
    }

    #[test]
    fn a_gm_state_fail_of_a_step_that_finishes_as_it_starts_is_refused_naming_its_end() {
        let mut harness = Harness::new();
        let player = harness.player;
        set_global_var(&mut harness.world, player, REFRESH_VAR, 3);
        harness.settle();

        let settled = set_state(
            &mut harness.world,
            player,
            FREE_REFRESH_QUEST,
            QuestState::Failed,
        );
        harness.settle();

        assert!(matches!(
            settled,
            Err(QuestError::Settled(
                FREE_REFRESH_QUEST,
                QuestState::Finished
            ))
        ));
        assert_eq!(
            state(&harness.world, player, FREE_REFRESH_QUEST),
            QuestState::Finished
        );
    }

    #[test]
    fn a_gm_state_unstarted_keeps_a_main_with_finishes_or_vars_and_cancels_an_empty_one() {
        let mut finished_before = Harness::with_live_quest();
        let mut with_vars = Harness::with_live_quest();
        let mut empty = Harness::with_live_quest();
        let edit = |harness: &mut Harness, edit: fn(&mut ParentQuest)| {
            let mut book = harness.world.get_mut::<QuestBook>(harness.player).unwrap();
            edit(book.parents.get_mut(&MAIN).unwrap());
        };
        edit(&mut finished_before, |parent| parent.total_finish_count = 1);
        edit(&mut with_vars, |parent| parent.quest_vars[0] = 2);

        for harness in [&mut finished_before, &mut with_vars, &mut empty] {
            set_state(
                &mut harness.world,
                harness.player,
                QUEST,
                QuestState::Unstarted,
            )
            .unwrap();
            harness.settle();
        }

        let parent = |harness: &Harness| harness.book().parent(MAIN).cloned();
        let finishes = parent(&finished_before).map(|parent| parent.total_finish_count);
        assert_eq!(finishes, Some(1));
        assert_eq!(
            parent(&with_vars).map(|parent| parent.quest_vars[0]),
            Some(2)
        );
        assert!(parent(&empty).is_none());
        assert!(
            empty
                .parent_states()
                .contains(&(MAIN, ParentQuestState::Canceled))
        );
    }

    #[test]
    fn a_gm_state_unstarted_tells_the_quests_watching_the_step_that_it_left() {
        let mut harness = Harness::with_live_quest();
        let player = harness.player;

        set_state(&mut harness.world, player, QUEST, QuestState::Unstarted).unwrap();
        harness.settle();

        assert!(harness.quest_states().contains(&(QUEST, QuestState::None)));
    }

    #[test]
    fn a_gm_content_set_clamps_to_the_count_and_finishes_a_step_whose_conds_then_hold() {
        let mut harness = Harness::with_live_quest();
        let player = harness.player;

        let set = set_content(&mut harness.world, player, QUEST, ContentList::Finish, 0, 5);
        harness.settle();

        assert_eq!(set.unwrap(), 1);
        assert_eq!(state(&harness.world, player, QUEST), QuestState::Finished);
        assert_eq!(state(&harness.world, player, NEXT), QuestState::Unfinished);
        assert!(sent_progress(&mut harness).contains(&(QUEST.0, vec![1], vec![0])));
    }

    #[test]
    fn a_gm_content_set_refuses_a_step_not_running_and_an_index_past_its_list() {
        let mut harness = Harness::with_live_quest();
        let player = harness.player;

        let idle = set_content(&mut harness.world, player, NEXT, ContentList::Finish, 0, 1);
        let past = set_content(&mut harness.world, player, QUEST, ContentList::Fail, 1, 1);

        assert!(matches!(idle, Err(QuestError::NotLive(NEXT))));
        assert!(matches!(
            past,
            Err(QuestError::NoContent { quest: QUEST, index: 1, len: 1 })
        ));
        assert_eq!(state(&harness.world, player, QUEST), QuestState::Unfinished);
    }

    #[test]
    fn a_resource_collection_is_finished_once_each_of_its_mains_finished_once() {
        let harness = Harness::new();
        let finished = |harness: &Harness| finished_res_collections(&harness.world, harness.player);
        let fresh = finished(&harness);

        let mut harness = Harness::with_finished_parent();
        let after_main = finished(&harness);
        finish_once(&mut harness, HIGH_MAIN);
        let after_one_of_two = finished(&harness);
        finish_once(&mut harness, SINGLE);

        assert!(fresh.is_empty());
        assert_eq!(after_main, [MAIN_COLLECTION]);
        assert_eq!(after_one_of_two, [MAIN_COLLECTION]);
        assert_eq!(finished(&harness), [MAIN_COLLECTION, PAIR_COLLECTION]);
    }
}
