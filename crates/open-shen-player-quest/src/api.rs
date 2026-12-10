//! What other crates call: accepts, GM paths and state reads.

use open_shen_ecs::prelude::*;
use open_shen_resources::{QuestExec, QuestExecType};
use open_shen_types::{MainQuestId, QuestId, Retcode};
use tracing::{debug, warn};

use crate::cond::{CondCx, eval_conds};
use crate::error::QuestError;
use crate::exec::run_execs;
use crate::gate::{Gate, Startabilities, Startability};
use crate::lifecycle::{accept_by_cond, check_accept, children_of, finished_once};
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

    for step in steps {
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
            return Ok(true);
        }
    }

    Ok(false)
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

    let Some(book) = world.get::<QuestBook>(player) else {
        return Err(Retcode::QUEST_NOT_EXIST);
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

    accept_by_cond(world, player);

    Ok(())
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

/// A rewind step with no accept row: a rollback to it, at a login too, removes it for good.
pub fn rollback_removes(world: &World, quest: QuestId) -> bool {
    tables(world)
        .quest()
        .subs
        .get(quest)
        .is_some_and(|row| row.is_rewind && row.accept.is_none())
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
    use open_shen_player_core::basic::props::{PlayerProp, prop};

    use super::*;
    use crate::gate::handler::Handlers;
    use crate::state::ParentQuest;
    use crate::testing::{
        GLIDER_FIRST, GLIDER_LAST, GLIDER_MAIN, GLIDER_STEP, HIGH_MAIN, Harness, LOOP_BACK,
        LOOP_FIRST, LOOP_LAST, LOOP_MAIN, MAIN_COLLECTION, PAIR_COLLECTION, REWIND, ROWLESS_REWIND,
        ROWLESS_STEP, SINGLE,
    };

    fn finish_once(harness: &mut Harness, main: MainQuestId) {
        let mut parent = ParentQuest::new(main);
        parent.total_finish_count = 1;
        let mut book = harness.world.get_mut::<QuestBook>(harness.player).unwrap();
        book.parents.insert(main, parent);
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
