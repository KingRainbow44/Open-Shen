use std::collections::{BTreeMap, BTreeSet, VecDeque};

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar::DelNotify;
use open_shen_types::{MainQuestId, QuestId};
use tracing::{error, warn};

use crate::content::ContentEvent;
use crate::gate::Gate;

/// The drain limit: past it the queue is cleared and logged.
pub(crate) const DRAIN_CAP: usize = 1_000_000;

/// Well past the largest real burst (2143 accepts), so a runaway shows long before the cap.
const DRAIN_WARN: usize = 10_000;

/// Past the widest main, whose 38 steps can all fail into one rollback at once.
pub(crate) const ROLLBACK_CAP: u32 = 64;

/// Why a quest is being accepted.
///
/// `Gm` and `Coop` (forced) skip the accept conds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AcceptSource {
    Cond,
    PostQuest,
    Gm,
    Exec,
    Talk,
    Coop,
    PersonalLine,
    DailyTask,
    Reputation,
}

/// Whether a removal tells the client.
///
/// A parent's finish removes its children silently.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tell {
    Client,
    Nobody,
}

/// How a quest is removed, as the log records it.
///
/// Only a rollback's removal skips the post quests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RemoveKind {
    ParentEnded,
    Rollback,
    /// A started step took an NPC this unfinished one shares.
    SharedNpcTaken,
}

/// A deferred rewind move waits for the next login entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RewindMove {
    Instant,
    Deferred,
}

/// Quest ops: quest state never changes re-entrantly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum QuestOp {
    Update(ContentEvent),
    Accept {
        quest: QuestId,
        source: AcceptSource,
        gate: Gate,
    },
    Finish {
        quest: QuestId,
    },
    Fail {
        quest: QuestId,
    },
    Remove {
        quest: QuestId,
        tell: Tell,
        kind: RemoveKind,
    },
    RemoveParent {
        main: MainQuestId,
    },
    FinishParent {
        main: MainQuestId,
    },
    FailParent {
        main: MainQuestId,
    },
    CancelParent {
        main: MainQuestId,
    },
    RollbackParent {
        main: MainQuestId,
        to: QuestId,
        mode: RewindMove,
    },
    /// A login's rollback: a done target with no begin exec and nothing live after it stays.
    LoginRollback {
        main: MainQuestId,
        to: QuestId,
    },
    /// Puts back what a finish content counted before the login's rollback started its step over.
    KeepGain {
        quest: QuestId,
        index: usize,
        count: u32,
    },
    /// Updates the cond meet status over the quests checked since the last one.
    CondMeet,
    /// Accepts a random parent quest that `random::accept` registered.
    AcceptRandomParent {
        main: MainQuestId,
    },
    /// Queued at the back, or at the front when started at once.
    Start {
        quest: QuestId,
    },
    /// An ended step frees its exclusive NPCs and places.
    UnregisterResource {
        quest: QuestId,
    },
    /// Queued right behind the `UnregisterResource` it follows; the last one queued tells.
    NotifyOccupied,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Draining {
    #[default]
    Idle,
    Busy,
}

#[derive(Component, Debug, Default)]
pub(crate) struct QuestOps {
    queue: VecDeque<QuestOp>,
    draining: Draining,
    /// Each queued shared restart's chain of starts that led to it, oldest restart first.
    restarts: BTreeMap<QuestId, VecDeque<Vec<QuestId>>>,
    /// Steps whose start refresh ended them into their own rollback this drain.
    start_rollbacks: BTreeSet<QuestId>,
    /// Steps refused for a start rollback, tried again at the next scene entry. Not saved.
    start_refused: BTreeSet<QuestId>,
    /// How often this drain rolled a main back to a step.
    rollbacks: BTreeMap<(MainQuestId, QuestId), u32>,
    /// Failed steps taken out of the book as a drain refused their rollback. Not saved.
    given_back: BTreeSet<QuestId>,
}

pub(crate) type RunOp = fn(&mut World, Entity, QuestOp);

/// Pushes `op` and drains unless a drain is already running further up the stack.
pub(crate) fn push(world: &mut World, player: Entity, op: QuestOp) {
    push_all(world, player, [op]);
}

/// [`push`], but ahead of every op that waits already.
pub(crate) fn push_next(world: &mut World, player: Entity, op: QuestOp) {
    push_front(world, player, std::iter::once(op));
    push_all(world, player, []);
}

/// Every op is queued before the first one runs.
pub(crate) fn push_all(world: &mut World, player: Entity, ops: impl IntoIterator<Item = QuestOp>) {
    push_with(world, player, ops, crate::lifecycle::run);

    // Ended trials and a dangling focus clear once the outermost drain has ended.
    let idle = world
        .get::<QuestOps>(player)
        .is_some_and(|ops| ops.draining == Draining::Idle);

    if idle {
        crate::exec::clear_ended_trials(world, player, DelNotify::Send);
        crate::focus::drop_dangling(world, player);
    }
}

/// The ops it pushes run once it returns.
pub(crate) fn guarded(world: &mut World, player: Entity, body: impl FnOnce(&mut World)) {
    let Some(mut queue) = world.get_mut::<QuestOps>(player) else {
        body(world);
        return;
    };

    let outer = queue.draining == Draining::Busy;
    queue.draining = Draining::Busy;

    body(world);
    if outer {
        return;
    }

    if let Some(mut queue) = world.get_mut::<QuestOps>(player) {
        queue.draining = Draining::Idle;
    }

    push_all(world, player, []);
}

/// The sharers `quest`'s start rolls back, minus the starts that restarted it.
pub(crate) fn claim_rollbacks(
    world: &mut World,
    player: Entity,
    quest: QuestId,
    sharers: BTreeSet<QuestId>,
) -> Vec<QuestId> {
    let Some(mut ops) = world.get_mut::<QuestOps>(player) else {
        return sharers.into_iter().collect();
    };

    let mut chain = ops
        .restarts
        .get_mut(&quest)
        .and_then(VecDeque::pop_front)
        .unwrap_or_default();
    chain.push(quest);

    let fresh: Vec<QuestId> = sharers
        .into_iter()
        .filter(|sharer| !chain.contains(sharer))
        .collect();
    for sharer in &fresh {
        let queued = ops.restarts.entry(*sharer).or_default();
        queued.push_back(chain.clone());
    }

    fresh
}

/// Keeps `quest` from cond and post quest accepts until the drain ends, so a rollback can't loop.
pub(crate) fn hold_start_rollback(world: &mut World, player: Entity, quest: QuestId) {
    if let Some(mut ops) = world.get_mut::<QuestOps>(player) {
        ops.start_rollbacks.insert(quest);
    }
}

pub(crate) fn is_start_rollback(world: &World, player: Entity, quest: QuestId) -> bool {
    world
        .get::<QuestOps>(player)
        .is_some_and(|ops| ops.start_rollbacks.contains(&quest))
}

pub(crate) fn refuse_start_rollback(world: &mut World, player: Entity, quest: QuestId) {
    if let Some(mut ops) = world.get_mut::<QuestOps>(player) {
        ops.start_refused.insert(quest);
    }
}

pub(crate) fn take_start_refused(world: &mut World, player: Entity) -> BTreeSet<QuestId> {
    world
        .get_mut::<QuestOps>(player)
        .map(|mut ops| std::mem::take(&mut ops.start_refused))
        .unwrap_or_default()
}

/// Counts a rollback of `main` to `to`.
///
/// False past the cap of a drain, as steps that fail again on each accept would go round for ever.
pub(crate) fn admit_rollback(
    world: &mut World,
    player: Entity,
    main: MainQuestId,
    to: QuestId,
) -> bool {
    let Some(mut ops) = world.get_mut::<QuestOps>(player) else {
        return true;
    };

    let count = ops.rollbacks.entry((main, to)).or_default();
    *count += 1;
    if *count == ROLLBACK_CAP + 1 {
        warn!(
            "main quest {main} rolled back to {to} {ROLLBACK_CAP} times in one drain for {player}, \
             no more until it ends"
        );
    }

    *count <= ROLLBACK_CAP
}

/// Marks `quest` as one whose rollback was refused.
///
/// Its conds may offer it again only once it wouldn't fail right away, or the loop starts over.
pub(crate) fn give_back(world: &mut World, player: Entity, quest: QuestId) {
    if let Some(mut ops) = world.get_mut::<QuestOps>(player) {
        ops.given_back.insert(quest);
    }
}

/// Forgets a given back step as it is accepted again.
pub(crate) fn take_given_back(world: &mut World, player: Entity, quest: QuestId) {
    if let Some(mut ops) = world.get_mut::<QuestOps>(player) {
        ops.given_back.remove(&quest);
    }
}

/// Whether this drain has refused a rollback of `main`.
pub(crate) fn is_rollback_spent(world: &World, player: Entity, main: MainQuestId) -> bool {
    world.get::<QuestOps>(player).is_some_and(|ops| {
        let mut rollbacks = ops.rollbacks.iter();
        rollbacks.any(|(&(rolled, _), &count)| rolled == main && count > ROLLBACK_CAP)
    })
}

pub(crate) fn is_given_back(world: &World, player: Entity, quest: QuestId) -> bool {
    world
        .get::<QuestOps>(player)
        .is_some_and(|ops| ops.given_back.contains(&quest))
}

/// Whether `op` still waits in the queue of the drain now running.
pub(crate) fn is_queued(world: &World, player: Entity, op: QuestOp) -> bool {
    world
        .get::<QuestOps>(player)
        .is_some_and(|ops| ops.queue.contains(&op))
}

/// Whether an accept of `quest` still waits in the queue, whatever its source or gate.
pub(crate) fn is_accept_queued(world: &World, player: Entity, quest: QuestId) -> bool {
    let accepts =
        |op: &QuestOp| matches!(op, QuestOp::Accept { quest: queued, .. } if *queued == quest);
    world
        .get::<QuestOps>(player)
        .is_some_and(|ops| ops.queue.iter().any(accepts))
}

/// Whether a removal of `quest` still waits in the queue.
pub(crate) fn is_remove_queued(world: &World, player: Entity, quest: QuestId) -> bool {
    let removes =
        |op: &QuestOp| matches!(op, QuestOp::Remove { quest: queued, .. } if *queued == quest);
    world
        .get::<QuestOps>(player)
        .is_some_and(|ops| ops.queue.iter().any(removes))
}

/// Pushes to the front but called back to front, so `ops` run next, in order.
pub(crate) fn push_front(
    world: &mut World,
    player: Entity,
    ops: impl DoubleEndedIterator<Item = QuestOp>,
) {
    let Some(mut queue) = world.get_mut::<QuestOps>(player) else {
        return;
    };
    for op in ops.rev() {
        queue.queue.push_front(op);
    }
}

/// [`push_all`] with the op runner passed in, so the queue is tested on its own.
pub(crate) fn push_with(
    world: &mut World,
    player: Entity,
    ops: impl IntoIterator<Item = QuestOp>,
    run: RunOp,
) {
    let Some(mut queue) = world.get_mut::<QuestOps>(player) else {
        let dropped: Vec<QuestOp> = ops.into_iter().collect();
        error!("dropped {dropped:?} for {player}, which has no quest book");
        return;
    };

    queue.queue.extend(ops);
    if queue.draining == Draining::Busy {
        return;
    }

    queue.draining = Draining::Busy;

    let mut ran = 0;
    while let Some(op) = next(world, player) {
        if ran == DRAIN_CAP {
            give_up(world, player, op);
            break;
        }

        if ran == DRAIN_WARN {
            warn!("quest ops for {player} passed {DRAIN_WARN} in one drain, now at {op:?}");
        }

        run(world, player, op);
        ran += 1;
    }

    if let Some(mut queue) = world.get_mut::<QuestOps>(player) {
        queue.draining = Draining::Idle;
        queue.restarts.clear();
        queue.start_rollbacks.clear();
        queue.rollbacks.clear();
    }
}

fn next(world: &mut World, player: Entity) -> Option<QuestOp> {
    world.get_mut::<QuestOps>(player)?.queue.pop_front()
}

fn give_up(world: &mut World, player: Entity, op: QuestOp) {
    let Some(mut ops) = world.get_mut::<QuestOps>(player) else {
        return;
    };

    let mut dropped: Vec<QuestOp> = vec![op];
    dropped.extend(ops.queue.drain(..));
    let first: Vec<&QuestOp> = dropped.iter().take(10).collect();
    error!(
        "quest ops for {player} passed {DRAIN_CAP} in one drain; dropped {} from {first:?}",
        dropped.len()
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Resource, Default)]
    struct Ran(Vec<QuestOp>);

    fn finish(id: u32) -> QuestOp {
        QuestOp::Finish { quest: QuestId(id) }
    }

    fn world() -> (World, Entity) {
        let mut world = World::new();
        world.init_resource::<Ran>();
        let player = world.spawn(QuestOps::default()).id();

        (world, player)
    }

    /// Finishing 1 pushes 2 and 3, finishing 2 pushes 4.
    fn nest(world: &mut World, player: Entity, op: QuestOp) {
        world.resource_mut::<Ran>().0.push(op.clone());
        let QuestOp::Finish { quest } = op else {
            return;
        };

        let pushed: &[u32] = match quest.0 {
            1 => &[2, 3],
            2 => &[4],
            _ => &[],
        };

        for &id in pushed {
            push_with(world, player, [finish(id)], nest);
        }
    }

    fn forever(world: &mut World, player: Entity, op: QuestOp) {
        world.resource_mut::<Ran>().0.push(op.clone());
        let QuestOp::Finish { quest } = op else {
            return;
        };
        push_with(world, player, [finish(quest.0 + 1)], forever);
    }

    #[test]
    fn ops_pushed_during_a_drain_run_after_the_current_op() {
        let (mut world, player) = world();

        push_with(&mut world, player, [finish(1)], nest);

        let ran = &world.resource::<Ran>().0;
        assert_eq!(ran, &[finish(1), finish(2), finish(3), finish(4)]);
        assert_eq!(
            world.get::<QuestOps>(player).unwrap().draining,
            Draining::Idle
        );
    }

    #[test]
    fn ops_pushed_together_all_queue_before_the_first_runs() {
        let (mut world, player) = world();

        push_with(&mut world, player, [finish(1), finish(5)], nest);

        let ran = &world.resource::<Ran>().0;
        assert_eq!(
            ran,
            &[finish(1), finish(5), finish(2), finish(3), finish(4)]
        );
    }

    #[test]
    fn a_runaway_drain_stops_at_the_cap_and_clears_the_queue() {
        let (mut world, player) = world();

        push_with(&mut world, player, [finish(1)], forever);

        assert_eq!(world.resource::<Ran>().0.len(), DRAIN_CAP);
        let ops = world.get::<QuestOps>(player).unwrap();
        assert!(ops.queue.is_empty());
        assert_eq!(ops.draining, Draining::Idle);

        push_with(
            &mut world,
            player,
            [QuestOp::FinishParent { main: MainQuestId(1) }],
            forever,
        );
        assert_eq!(world.resource::<Ran>().0.len(), DRAIN_CAP + 1);
    }

    /// Rolls back again as long as it may.
    fn spin(world: &mut World, player: Entity, op: QuestOp) {
        let QuestOp::RollbackParent { main, to, .. } = op else {
            return;
        };

        if admit_rollback(world, player, main, to) {
            world.resource_mut::<Ran>().0.push(op.clone());
            push_with(world, player, [op], spin);
        }
    }

    #[test]
    fn a_main_that_rolls_back_to_one_step_for_ever_stops_until_the_next_drain() {
        let (mut world, player) = world();
        let rollback = QuestOp::RollbackParent {
            main: MainQuestId(1),
            to: QuestId(101),
            mode: RewindMove::Instant,
        };
        let cap = usize::try_from(ROLLBACK_CAP).unwrap();

        for drain in 1..=2 {
            push_with(&mut world, player, [rollback.clone()], spin);

            assert_eq!(world.resource::<Ran>().0.len(), drain * cap);
        }
    }

    #[test]
    fn the_cap_holds_a_burst_of_2143_ops() {
        let (mut world, player) = world();
        let burst = (10..10 + 2143).map(finish);

        push_with(&mut world, player, burst, nest);

        assert_eq!(world.resource::<Ran>().0.len(), 2143);
        assert!(world.get::<QuestOps>(player).unwrap().queue.is_empty());
    }

    #[test]
    fn a_player_without_quest_ops_drops_the_op() {
        let mut world = World::new();
        world.init_resource::<Ran>();
        let player = world.spawn_empty().id();

        push_with(&mut world, player, [finish(1)], nest);

        assert!(world.resource::<Ran>().0.is_empty());
    }
}
