//! What other crates call: accepts, GM paths and state reads.

use open_shen_ecs::prelude::*;
use open_shen_resources::{QuestExec, QuestExecType};
use open_shen_types::{MainQuestId, QuestId, Retcode};
use tracing::warn;

use crate::cond::{CondCx, eval_conds};
use crate::error::QuestError;
use crate::exec::run_execs;
use crate::gate::{Gate, Startabilities, Startability};
use crate::lifecycle::{accept_by_cond, check_accept, children_of, finished_once};
use crate::ops::{AcceptSource, QuestOp, RemoveKind, RewindMove, Tell, push, push_all};
use crate::state::{ParentQuestState, QuestBook, QuestState};
use crate::{notify, tables};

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
        QuestOp::Accept {
            quest,
            source,
            gate: Gate::Honour,
        },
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
        QuestOp::Accept {
            quest,
            source: AcceptSource::Gm,
            gate,
        },
    );
    Ok(())
}

/// The GM finish; one that ends its main also sets the glider flag of the steps it skipped.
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

/// Official 3.4 sets `PROP_IS_FLYABLE` only in 35604's finish, which a GM jump to 35606 skips.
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

pub fn force_fail(world: &mut World, player: Entity, quest: QuestId) -> Result<(), Retcode> {
    live(world, player, quest)?;
    push(world, player, QuestOp::Fail { quest });
    Ok(())
}

/// Official `cancelParentQuest`; a finished parent is cancelled too, and its record dropped.
pub fn cancel_parent(world: &mut World, player: Entity, main: MainQuestId) -> Result<(), Retcode> {
    if parent_state(world, player, main).is_none() {
        return Err(Retcode::QUEST_NOT_EXIST);
    }
    push(world, player, QuestOp::CancelParent { main });
    Ok(())
}

/// Official GM `QUEST CLEAR FATHER`: steps and parent dropped, accepts rerun; never mid-drain.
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

    // Official `clearChildQuestState`: a finished parent tells the client its children are gone.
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

/// Official `rollbackParentQuest`: later steps removed, a rewind `to` accepted again.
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

/// A rewind step whose accept conds fail now; a rollback's unforced re-accept drops it.
pub fn rollback_refuses(world: &World, player: Entity, quest: QuestId) -> bool {
    let data = tables(world);
    let Some(row) = data.quest().subs.get(quest).filter(|row| row.is_rewind) else {
        return false;
    };
    let Some(accept) = &row.accept else {
        return false;
    };
    let cx = CondCx {
        world,
        player,
        quest,
        main: row.main,
    };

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

/// Official `getAllFinishQuestResCollection`: collections whose mains each finished once.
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
    use crate::handler::Handlers;
    use crate::state::ParentQuest;
    use crate::testing::{
        GLIDER_LAST, GLIDER_MAIN, GLIDER_STEP, HIGH_MAIN, Harness, MAIN_COLLECTION,
        PAIR_COLLECTION, REWIND, ROWLESS_REWIND, ROWLESS_STEP, SINGLE,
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
