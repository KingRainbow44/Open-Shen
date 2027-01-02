//! Accept, start, finish, fail, remove, parent ends and rollback.

mod reward;

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::cond::CondKind;
use open_shen_player_core::basic::open_state::{OpenStateId, OpenStates};
use open_shen_player_core::basic::{open_state, profile};
use open_shen_player_core::item::{self, ActionReason};
use open_shen_player_core::team::facts::WorldFacts;
use open_shen_proto::game::ActionReasonType;
use open_shen_resources::{
    LogicType, PlayMode, ProfilePictureUnlockType, QuestContent, QuestContentType, QuestExec,
    QuestExecType, QuestTables, SubQuestRow,
};
use open_shen_types::{ItemLimitType, MainQuestId, QuestId};
use tracing::{debug, warn};

use crate::chapter;
use crate::cond::{CondCx, eval_conds};
use crate::content::activity::gained_counts;
use crate::content::world::scene::{arrival_range, room_range, scene_range};
use crate::content::{self, ContentEvent, ContentList};
use crate::error::QuestError;
use crate::event::{ParentQuestStateChanged, QuestStateChanged};
use crate::exec::{ExecParams, drop_held, run_execs, unlock_quest_team};
use crate::gate::{Gate, Startabilities, Startability};
use crate::intent::{RangeEdge, RegisterQuestSceneRange, UnregisterQuestSceneRange};
use crate::notify::{self, Refreshing};
use crate::occupancy;
use crate::ops::{
    AcceptSource, QuestOp, RemoveKind, RewindMove, Tell, admit_rollback, give_back,
    hold_start_rollback, is_given_back, is_rollback_spent, is_start_rollback, push, push_all,
    push_next, refuse_start_rollback, take_given_back, take_start_refused,
};
use crate::reads::WorldReads;
use crate::scripts::QuestScripts;
use crate::scripts::rewind;
use crate::state::{ChapterState, ParentQuest, ParentQuestState, QuestBook, QuestState, SubQuest};
use crate::tables;
use crate::trigger::{quest_var_changed, update};
use crate::{pages::inference, random, story::coop, talk::anecdote};

/// A parent's own execs run under no quest.
const PARENT_EXEC_QUEST: QuestId = QuestId(0);

/// Execs that only set a record of the player's, so a second run changes nothing.
const RECORD_EXECS: &[QuestExecType] = &[
    QuestExecType::SetTpsGlassesChatProgress,
    QuestExecType::ChangePlayerTrainFigureSgv,
    QuestExecType::UnlockSceneMp,
];

/// What happens once the counters moved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Settle {
    Finish,
    Fail,
    Stay,
}

pub(crate) fn run(world: &mut World, player: Entity, op: QuestOp) {
    let result = match op {
        QuestOp::Update(ref event) => {
            content::apply_update(world, player, event);
            Ok(())
        }
        QuestOp::Accept { quest, source, gate } => accept(world, player, quest, source, gate),
        QuestOp::Finish { quest } => end(world, player, quest, QuestState::Finished),
        QuestOp::Fail { quest } => end(world, player, quest, QuestState::Failed),
        QuestOp::Remove { quest, tell, kind } => remove(world, player, quest, tell, kind),
        QuestOp::RemoveParent { main } => remove_parent(world, player, main),
        QuestOp::FinishParent { main } => finish_parent(world, player, main),
        QuestOp::FailParent { main } => drop_parent(world, player, main, ParentQuestState::Failed),
        QuestOp::CancelParent { main } => {
            drop_parent(world, player, main, ParentQuestState::Canceled)
        }
        QuestOp::RollbackParent { main, to, mode } => {
            if admit_rollback(world, player, main, to) {
                rollback_parent(world, player, main, to, mode, Rollback::InPlay)
            } else {
                give_back_failed(world, player, main, to)
            }
        }
        QuestOp::LoginRollback { main, to } => {
            let mode = RewindMove::Deferred;
            rollback_parent(world, player, main, to, mode, Rollback::Login)
        }
        QuestOp::KeepGain { quest, index, count } => {
            content::set_progress(world, player, quest, ContentList::Finish, index, count);
            check_state(world, player, quest);
            Ok(())
        }
        QuestOp::CondMeet => {
            crate::cond::meet::flush(world, player);
            Ok(())
        }
        QuestOp::AcceptRandomParent { main } => accept_random_parent(world, player, main),
        QuestOp::Start { quest } => start(world, player, quest),
        QuestOp::UnregisterResource { quest } => {
            occupancy::release(world, player, quest);
            Ok(())
        }
        QuestOp::NotifyOccupied => {
            occupancy::notify_occupied(world, player);
            Ok(())
        }
    };

    if let Err(error) = result {
        debug!("quest op {op:?} refused: {error}");
    }
}

/// Also run before an accept is queued so a caller hears why.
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
    let row = random::sub_row(world, player, data.quest(), quest)
        .ok_or(QuestError::UnknownQuest(quest))?;
    let main = random::main_row(world, player, data.quest(), row.main)
        .ok_or(QuestError::UnknownQuest(quest))?;

    if gate == Gate::Honour
        && !parent_live(book, row.main)
        && let Startability::Blocked(reasons) = Startabilities::of(world).get(row.main)
    {
        return Err(QuestError::Blocked(row.main, reasons));
    }

    if !main.repeatable && finished_once(book, row.main) {
        return Err(QuestError::ParentDone(row.main));
    }

    if main.active_mode == PlayMode::Single && players(world, player) > 1 {
        return Err(QuestError::SingleMode(quest));
    }

    if source != AcceptSource::Gm && !coop::can_accept_quest(world, player, quest) {
        return Err(QuestError::CoopPoint(quest));
    }

    if matches!(source, AcceptSource::Gm | AcceptSource::Coop) {
        return Ok(());
    }

    let Some(accept) = &row.accept else {
        return Err(QuestError::CondsNotMet(quest));
    };

    let cx = CondCx { world, player, quest, main: row.main };

    if !eval_conds(&cx, accept.cond_comb, &accept.conds) {
        return Err(QuestError::CondsNotMet(quest));
    }

    let blockable = matches!(source, AcceptSource::Cond | AcceptSource::PostQuest);
    if blockable && data.quest().starts_only_from_page(quest) {
        return Err(QuestError::CondsNotMet(quest));
    }

    if restarts_main_at_start(&row) {
        return Err(QuestError::CondsNotMet(quest));
    }

    if blockable && (is_start_rollback(world, player, quest) || spins(world, player, &row)) {
        return Err(QuestError::StartRolledBack(quest));
    }

    Ok(())
}

/// Whether a step given back after its rollback was refused would go round again.
fn spins(world: &World, player: Entity, row: &SubQuestRow) -> bool {
    is_given_back(world, player, row.id)
        && (is_rollback_spent(world, player, row.main)
            || settle(row, &content::first_progress(world, player, row)) == Settle::Fail)
}

/// The GM rerun's refusals, checked before it removes anything.
pub(crate) fn check_rerun(world: &World, player: Entity, quest: QuestId) -> Result<(), QuestError> {
    let data = tables(world);
    let row = random::sub_row(world, player, data.quest(), quest)
        .ok_or(QuestError::UnknownQuest(quest))?;
    let main = random::main_row(world, player, data.quest(), row.main)
        .ok_or(QuestError::UnknownQuest(quest))?;
    if main.active_mode == PlayMode::Single && players(world, player) > 1 {
        return Err(QuestError::SingleMode(quest));
    }

    Ok(())
}

/// What refuses the start of a main dropped first, asked before the drop.
pub(crate) fn check_restart(
    world: &World,
    player: Entity,
    quest: QuestId,
) -> Result<(), QuestError> {
    check_rerun(world, player, quest)?;

    let data = tables(world);
    let row = random::sub_row(world, player, data.quest(), quest)
        .ok_or(QuestError::UnknownQuest(quest))?;
    match Startabilities::of(world).get(row.main) {
        Startability::Startable => Ok(()),
        Startability::Blocked(reasons) => Err(QuestError::Blocked(row.main, reasons)),
    }
}

/// The gate only holds a main back.
///
/// Once a parent is live its steps answer to their own conds.
pub(crate) fn parent_live(book: &QuestBook, main: MainQuestId) -> bool {
    book.parent(main)
        .is_some_and(|parent| parent.state == ParentQuestState::None)
}

pub(crate) fn finished_once(book: &QuestBook, main: MainQuestId) -> bool {
    book.parent(main)
        .is_some_and(|parent| parent.total_finish_count > 0)
}

/// The parent is made if absent, then the quest starts at once.
fn accept(
    world: &mut World,
    player: Entity,
    quest: QuestId,
    source: AcceptSource,
    gate: Gate,
) -> Result<(), QuestError> {
    if let Err(error) = check_accept(world, player, quest, source, gate) {
        if is_start_rollback(world, player, quest)
            && matches!(error, QuestError::StartRolledBack(_))
        {
            refuse_start_rollback(world, player, quest);
        }
        return Err(error);
    }

    let data = tables(world);
    let row = random::sub_row(world, player, data.quest(), quest)
        .ok_or(QuestError::UnknownQuest(quest))?;
    let now = now_secs(world);
    let waits = if source == AcceptSource::Gm {
        gate
    } else {
        Gate::Honour
    };

    if begin_parent(world, player, row.main, now) == Parent::Created
        && waits == Gate::Honour
        && let Some(chapter) = chapter::begun_by_main(data.quest(), row.main)
        && !chapter::can_start_parent(world, player, row.main)
    {
        chapter::set_state(world, player, chapter, ChapterState::UnableToBegin);
    }

    take_given_back(world, player, quest);
    insert_unstarted(world, player, &row, now)?;
    chapter::record_pre_open(world, player, row.main);

    start_past(world, player, quest, waits)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Parent {
    Created,
    Open,
}

/// Never reopens a finished parent: a repeatable rerun cancels or resets it first.
fn begin_parent(world: &mut World, player: Entity, main: MainQuestId, now: u32) -> Parent {
    let data = tables(world);
    let Some(mut book) = world.get_mut::<QuestBook>(player) else {
        return Parent::Open;
    };

    let created = !book.parents.contains_key(&main);
    let parent = book.parents.entry(main).or_insert_with(|| {
        let mut parent = ParentQuest::new(main);
        inference::init(&data.quest().inference, &mut parent);
        parent.accept_time_secs = now;

        parent
    });

    let told = !parent.children.is_empty();
    parent.children.clear();

    if told || created {
        notify::send_parent_update(world, player, main);
    }

    if created {
        let begun = ContentEvent::ParentQuestState { main, state: ParentQuestState::None };
        update(world, player, begun);

        Parent::Created
    } else {
        Parent::Open
    }
}

/// A fresh `Unstarted` quest, told to the client.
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
        mp_block: row.is_mp_block,
        client_mp_ban: row.ban_type.is_some(),
        ..SubQuest::default()
    };

    book.quests.insert(row.id, quest);

    notify::send_list_update(world, player, row.id);
    emit_state(world, player, row.id, QuestState::Unstarted);

    Ok(())
}

/// An under-level chapter leaves the quest `Unstarted`.
pub(crate) fn start(world: &mut World, player: Entity, quest: QuestId) -> Result<(), QuestError> {
    start_past(world, player, quest, Gate::Honour)
}

/// Under `Gate::Skip`, a GM accept past the gate, no wait for the chapter level or a held NPC.
fn start_past(
    world: &mut World,
    player: Entity,
    quest: QuestId,
    waits: Gate,
) -> Result<(), QuestError> {
    let main = world
        .get::<QuestBook>(player)
        .and_then(|book| book.quest(quest))
        .filter(|live| live.state == QuestState::Unstarted)
        .map(|live| live.main)
        .ok_or(QuestError::NotLive(quest))?;
    if waits == Gate::Honour && !chapter::can_start_parent(world, player, main) {
        debug!("quest {quest} waits for its chapter's level");
        return Ok(());
    }

    if waits == Gate::Honour && !occupancy::resources_free(world, player, quest, main) {
        debug!("quest {quest} waits for an occupied NPC or place");
        return Ok(());
    }

    mark_started(world, player, quest)?;
    run_start(world, player, quest, main);

    let unfinished = world
        .get::<QuestBook>(player)
        .and_then(|book| book.quest(quest))
        .is_some_and(|live| live.state == QuestState::Unfinished);
    if unfinished {
        occupancy::rollback_shared(world, player, quest);
        trigger_post(world, player, quest);
    }

    Ok(())
}

/// Stamps the quest `Unfinished` with its start time and the game clock.
fn mark_started(world: &mut World, player: Entity, quest: QuestId) -> Result<(), QuestError> {
    let now = now_secs(world);
    let game_minutes = (WorldReads::of(world).game_minutes)(world).unwrap_or(0);
    let mut book = world
        .get_mut::<QuestBook>(player)
        .ok_or(QuestError::NotLive(quest))?;
    let live = book
        .quests
        .get_mut(&quest)
        .ok_or(QuestError::NotLive(quest))?;
    live.state = QuestState::Unfinished;
    live.start_time_secs = now;
    live.start_game_minutes = u32::try_from(game_minutes).unwrap_or(u32::MAX);

    Ok(())
}

/// Tells the client, holds the quest's NPCs and runs its begin execs, then its start events.
fn run_start(world: &mut World, player: Entity, quest: QuestId, main: MainQuestId) {
    notify::send_list_update(world, player, quest);
    occupancy::hold(world, player, quest, main);
    anecdote::close_occupied(world, player);

    let data = tables(world);
    let row = random::sub_row(world, player, data.quest(), quest);
    let begin = row
        .as_deref()
        .and_then(|row| row.accept.as_ref())
        .map_or(&[][..], |accept| &accept.begin_exec);
    run_execs(world, player, quest, main, begin);

    emit_state(world, player, quest, QuestState::Unfinished);
    coop::on_quest_started(world, player, quest);
    register_scene_ranges(world, player, quest);
    if let Some(row) = row.as_deref()
        && rolls_back_at_start(world, player, row)
    {
        hold_start_rollback(world, player, quest);
    }

    content::refresh_progress(world, player, quest);
    // Official ends a step whose contents hold already before it accepts the next sibling.
    if let Some(end) = settled_op(world, player, quest) {
        push_next(world, player, end);
    }
    quest_var_changed(world, player, main);

    if let Some(chapter) = chapter::begun_by_quest(data.quest(), main, quest) {
        chapter::set_state(world, player, chapter, ChapterState::Begin);
    }
}

/// Nothing holds `row` open, so its start would restart the main, forever.
fn restarts_main_at_start(row: &SubQuestRow) -> bool {
    let mut execs = row.finish_exec.iter();
    let restarts = execs.any(|exec| exec.kind.known() == Some(QuestExecType::RollbackParentQuest));

    restarts && row.finish_cond.is_empty() && !row.waits_for_arrival()
}

/// The start refresh would end `row` at once, into a `ROLLBACK_QUEST` of its own.
fn rolls_back_at_start(world: &World, player: Entity, row: &SubQuestRow) -> bool {
    let execs = match settle(row, &content::start_progress(world, player, row)) {
        Settle::Finish => &row.finish_exec,
        Settle::Fail => &row.fail_exec,
        Settle::Stay => return false,
    };

    execs
        .iter()
        .any(|exec| exec.kind.known() == Some(QuestExecType::RollbackQuest))
}

/// Accepts each step refused for a start rollback again, unless its start would still roll back.
pub(crate) fn retry_start_rollbacks(world: &mut World, player: Entity) {
    let data = tables(world);
    let mut accepts = Vec::new();
    for quest in take_start_refused(world, player) {
        let Some(row) = random::sub_row(world, player, data.quest(), quest) else {
            continue;
        };

        let open = world
            .get::<QuestBook>(player)
            .is_some_and(|book| parent_live(book, row.main));
        if !open {
            continue;
        }

        if rolls_back_at_start(world, player, &row) {
            refuse_start_rollback(world, player, quest);
        } else {
            let source = AcceptSource::Cond;
            accepts.push(QuestOp::Accept { quest, source, gate: Gate::Honour });
        }
    }

    push_all(world, player, accepts);
}

/// One range per `LEAVE_SCENE_RANGE` and room content, and the place an arrival step waits for.
fn register_scene_ranges(world: &mut World, player: Entity, quest: QuestId) {
    let Some(uid) = notify::uid(world, player) else {
        return;
    };

    let data = tables(world);
    let Some(row) = random::sub_row(world, player, data.quest(), quest) else {
        return;
    };

    let mut ranges = Vec::new();
    for content in row.finish_cond.iter().chain(&row.fail_cond) {
        let range = match content.kind.known() {
            Some(QuestContentType::LeaveSceneRange) => scene_range(world, content),
            Some(QuestContentType::LeaveSceneRangeAndRoom) => {
                room_range(world, content).map(|(range, _)| range)
            }
            _ => continue,
        };
        match range {
            Some(range) => ranges.push(range),
            None => warn!(
                "quest {quest}: no scene range at {:?}, not registered",
                content.param_str
            ),
        }
    }

    let mut ranges: Vec<_> = ranges
        .into_iter()
        .map(|range| (RangeEdge::Leave, range))
        .collect();
    if row.waits_for_arrival() {
        match arrival_range(world, &row.guide) {
            Some(place) => ranges.push((RangeEdge::Reach, place)),
            None => warn!(
                "quest {quest}: no place at {:?}, not registered",
                row.guide.params
            ),
        }
    }

    for (edge, range) in ranges {
        let register = RegisterQuestSceneRange {
            uid,
            quest,
            edge,
            scene_id: range.scene_id,
            center: range.center,
            radius: range.radius,
        };
        request(world, register);
    }
}

/// The player got to the place `quest` guides to.
pub(crate) fn arrive(world: &mut World, player: Entity, quest: QuestId) {
    let data = tables(world);
    let main = world
        .get::<QuestBook>(player)
        .and_then(|book| book.quest(quest))
        .filter(|live| live.state == QuestState::Unfinished)
        .map(|live| live.main);
    let Some(main) = main else {
        return;
    };

    if content::held_back(world, player, data.quest(), main) {
        // The report dropped the range, and the guests may leave with the player still here.
        register_scene_ranges(world, player, quest);
    } else {
        push(world, player, QuestOp::Finish { quest });
    }
}

/// World-scene drops a range once left and on a relog, so each scene entry arms it again.
pub(crate) fn rearm_scene_ranges(world: &mut World, player: Entity) {
    let data = tables(world);
    let quests = world
        .get::<QuestBook>(player)
        .map_or_else(Vec::new, |book| ranged_quests(data.quest(), book));

    for quest in quests {
        register_scene_ranges(world, player, quest);
    }
}

/// Running quests with a range to register: to leave, or to arrive in.
fn ranged_quests(quests: &QuestTables, book: &QuestBook) -> Vec<QuestId> {
    let has_range = |quest| quests.subs.get(quest).is_some_and(holds_range);
    book.quests()
        .filter(|live| live.state == QuestState::Unfinished && has_range(live.id))
        .map(|live| live.id)
        .collect()
}

fn holds_range(row: &SubQuestRow) -> bool {
    let ranged = [
        QuestContentType::LeaveSceneRange,
        QuestContentType::LeaveSceneRangeAndRoom,
    ];
    let mut contents = row.finish_cond.iter().chain(&row.fail_cond);
    let leaves = contents.any(|content| {
        content
            .kind
            .known()
            .is_some_and(|kind| ranged.contains(&kind))
    });

    leaves || row.waits_for_arrival()
}

/// Every quest whose accept cond reads this one's state.
fn trigger_post(world: &mut World, player: Entity, quest: QuestId) {
    if random::is_random_quest(quest) {
        trigger_random_steps(world, player, quest);
    } else {
        trigger_fixed_posts(world, player, quest);
    }

    // Queued after the accepts, so a sibling step takes the freed NPC before another parent.
    if occupancy::frees_resources(world, player, quest) {
        occupancy::will_tell(world, player, quest);
        let release = QuestOp::UnregisterResource { quest };
        push_all(world, player, [release, QuestOp::NotifyOccupied]);
    }
}

fn trigger_fixed_posts(world: &mut World, player: Entity, quest: QuestId) {
    let data = tables(world);
    let accepts = data
        .quest()
        .post_quests(quest)
        .iter()
        .map(|&post| QuestOp::Accept {
            quest: post,
            source: AcceptSource::PostQuest,
            gate: Gate::Honour,
        });
    push_all(world, player, accepts);
    crate::cond::meet::check(world, player, data.quest().post_quests(quest));
}

/// A random step triggers its post quests: every other step of its parent is tried.
fn trigger_random_steps(world: &mut World, player: Entity, quest: QuestId) {
    let steps = random::steps_with(world, player, quest);
    let accepts = steps
        .into_iter()
        .filter(|&step| step != quest)
        .map(|step| QuestOp::Accept {
            quest: step,
            source: AcceptSource::PostQuest,
            gate: Gate::Honour,
        });
    push_all(world, player, accepts);
}

/// Finishes or fails a quest.
fn end(
    world: &mut World,
    player: Entity,
    quest: QuestId,
    state: QuestState,
) -> Result<(), QuestError> {
    let data = tables(world);
    let quests = data.quest();
    let row =
        random::sub_row(world, player, quests, quest).ok_or(QuestError::UnknownQuest(quest))?;
    let mut book = world
        .get_mut::<QuestBook>(player)
        .ok_or(QuestError::NotLive(quest))?;
    let live = book
        .quests
        .get_mut(&quest)
        .filter(|live| live.state == QuestState::Unfinished)
        .ok_or(QuestError::NotLive(quest))?;
    live.state = state;
    if let Some(uid) = notify::uid(world, player) {
        request(world, UnregisterQuestSceneRange { uid, quest });
    }

    let finished = state == QuestState::Finished;
    if finished {
        grant_gain_items(world, player, &row);
    }

    let execs = if finished {
        &row.finish_exec
    } else {
        &row.fail_exec
    };

    run_execs(world, player, quest, row.main, execs);
    notify::send_list_update(world, player, quest);
    emit_state(world, player, quest, state);

    if !finished {
        trigger_post(world, player, quest);
        if row.fail_parent {
            push(world, player, QuestOp::FailParent { main: row.main });
        }
        return Ok(());
    }

    if row.finish_parent {
        push(world, player, QuestOp::FinishParent { main: row.main });
    }

    if let Some(chapter) = quests.chapter_ended_by(quest) {
        chapter::set_state(world, player, chapter, ChapterState::End);
    }

    trigger_post(world, player, quest);
    open_state::recheck(world, player, CondKind::QuestFinished);

    Ok(())
}

/// Grants the quest's `quest_item_id_list`: stack-clipped, before the finish execs.
fn grant_gain_items(world: &mut World, player: Entity, row: &SubQuestRow) {
    if row.gain_items.is_empty() {
        return;
    }
    let reason = ActionReason::limited(ActionReasonType::QUEST_ITEM, ItemLimitType::QUEST_ADD_ITEM);
    item::grant_with_stack_limit(world, player, &row.gain_items, reason);
}

fn remove(
    world: &mut World,
    player: Entity,
    quest: QuestId,
    tell: Tell,
    kind: RemoveKind,
) -> Result<(), QuestError> {
    let mut book = world
        .get_mut::<QuestBook>(player)
        .ok_or(QuestError::NotLive(quest))?;
    book.quests
        .remove(&quest)
        .ok_or(QuestError::NotLive(quest))?;
    if let Some(uid) = notify::uid(world, player) {
        request(world, UnregisterQuestSceneRange { uid, quest });
    }

    if kind == RemoveKind::Rollback {
        drop_held(world, player, quest);
        occupancy::release_on_rollback(world, player, quest);
    } else {
        trigger_post(world, player, quest);
    }

    if tell == Tell::Client {
        notify::send_del(world, player, quest);
    }

    Ok(())
}

fn remove_parent(world: &mut World, player: Entity, main: MainQuestId) -> Result<(), QuestError> {
    let mut book = world
        .get_mut::<QuestBook>(player)
        .ok_or(QuestError::ParentNotLive(main))?;
    book.parents
        .remove(&main)
        .ok_or(QuestError::ParentNotLive(main))?;
    random::forget(world, player, main);

    Ok(())
}

/// The parent made and told, then each step tried.
fn accept_random_parent(
    world: &mut World,
    player: Entity,
    main: MainQuestId,
) -> Result<(), QuestError> {
    let steps = random::steps_of(world, player, main).ok_or(QuestError::ParentNotLive(main))?;
    let now = now_secs(world);
    begin_parent(world, player, main, now);

    let accepts = steps.into_iter().map(|quest| QuestOp::Accept {
        quest,
        source: AcceptSource::PostQuest,
        gate: Gate::Honour,
    });

    push_all(world, player, accepts);

    Ok(())
}

/// Child states recorded, all config children removed.
fn finish_parent(world: &mut World, player: Entity, main: MainQuestId) -> Result<(), QuestError> {
    let config_children = random::steps_of(world, player, main)
        .unwrap_or_else(|| tables(world).quest().subs_of(main).to_vec());
    let now = now_secs(world);
    let mut book = world
        .get_mut::<QuestBook>(player)
        .ok_or(QuestError::ParentNotLive(main))?;
    let book = &mut *book;
    let children = children_of(book, main);
    let parent = book
        .parents
        .get_mut(&main)
        .filter(|parent| parent.state == ParentQuestState::None)
        .ok_or(QuestError::ParentNotLive(main))?;
    parent.state = ParentQuestState::Finished;
    parent.children.extend(children.iter().copied());
    parent.total_finish_count = parent.total_finish_count.saturating_add(1);
    parent.today_finish_count = parent.today_finish_count.saturating_add(1);
    parent.last_finish_time_secs = now;
    parent.quest_vars = ParentQuest::new(main).quest_vars;
    inference::clear(parent);

    run_end_execs(world, player, main, ParentQuestState::Finished);
    run_skipped_records(world, player, main);
    notify::send_parent_update(world, player, main);
    reward::grant(world, player, main);
    unlock_picture(world, player, main);
    emit_parent_state(world, player, main, ParentQuestState::Finished);
    open_state::recheck(world, player, CondKind::MainQuestFinished);
    let removes = config_children.into_iter().map(|quest| QuestOp::Remove {
        quest,
        tell: Tell::Nobody,
        kind: RemoveKind::ParentEnded,
    });

    push_all(world, player, removes);

    Ok(())
}

/// The 7.2 pictures of every finished parent, for a save from before they were unlocked.
pub(crate) fn unlock_finished_pictures(world: &mut World, player: Entity) {
    let Some(book) = world.get::<QuestBook>(player) else {
        return;
    };

    let mut finished = Vec::new();
    for parent in book.parents() {
        if parent.state == ParentQuestState::Finished {
            finished.push(parent.id);
        }
    }

    for main in finished {
        unlock_picture(world, player, main);
    }
}

/// Stores the lasting open states of finished steps the save never stored; a stored 0 stays.
pub(crate) fn restore_finished_open_states(world: &mut World, player: Entity) {
    let data = tables(world);
    let quests = data.quest();
    let (Some(book), Some(states)) = (
        world.get::<QuestBook>(player),
        world.get::<OpenStates>(player),
    ) else {
        return;
    };

    let mut missing = Vec::new();
    for (quest, writes) in quests.lasting_open_states() {
        let counted = quests
            .subs
            .get(quest)
            .is_some_and(|row| counts_finished(quests, book, row));
        if !counted {
            continue;
        }

        let unset = writes
            .iter()
            .filter(|(id, _)| !states.is_set(OpenStateId(*id)));
        missing.extend(unset.map(|&(id, value)| (OpenStateId(id), value)));
    }

    open_state::set_on_login(world, player, missing);
}

/// Runs the record execs of finished steps again, for a save older than their handlers.
pub(crate) fn rerun_record_execs(world: &mut World, player: Entity) {
    let data = tables(world);

    // The burst tells the client what they wrote.
    world.entity_mut(player).insert(Refreshing);
    run_record_execs(world, player, data.quest().subs.iter());
    world.entity_mut(player).remove::<Refreshing>();
}

/// Runs the record execs of a finished main's steps, the ones it skipped too.
fn run_skipped_records(world: &mut World, player: Entity, main: MainQuestId) {
    let data = tables(world);
    let quests = data.quest();
    let steps = quests.subs_of(main).iter();

    run_record_execs(
        world,
        player,
        steps.filter_map(|step| quests.subs.get(*step)),
    );
}

fn run_record_execs<'a>(
    world: &mut World,
    player: Entity,
    rows: impl Iterator<Item = &'a SubQuestRow>,
) {
    let data = tables(world);
    let quests = data.quest();
    let Some(book) = world.get::<QuestBook>(player) else {
        return;
    };

    let mut due = Vec::new();
    for row in rows {
        let records = row.finish_exec.iter().filter(|exec| is_record(exec));
        let records: Vec<QuestExec> = records.cloned().collect();
        if !records.is_empty() && counts_finished(quests, book, row) {
            due.push((row.id, row.main, records));
        }
    }

    for (quest, main, execs) in due {
        run_execs(world, player, quest, main, &execs);
    }
}

fn is_record(exec: &QuestExec) -> bool {
    exec.kind
        .known()
        .is_some_and(|kind| RECORD_EXECS.contains(&kind))
}

/// A finished main counts each step up to its first end, as a GM jump left some unfinished.
pub(crate) fn counts_finished(quests: &QuestTables, book: &QuestBook, row: &SubQuestRow) -> bool {
    let parent = book.parent(row.main).map(|parent| parent.state);
    if parent == Some(ParentQuestState::Finished) {
        return quests
            .first_end_order(row.main)
            .is_some_and(|end| row.order <= end);
    }

    book.state(row.id, row.main) == QuestState::Finished
}

fn unlock_picture(world: &mut World, player: Entity, main: MainQuestId) {
    let by_parent = ProfilePictureUnlockType::ByParentQuest;
    profile::unlock_pictures(world, player, by_parent, main.0);
}

fn drop_parent(
    world: &mut World,
    player: Entity,
    main: MainQuestId,
    state: ParentQuestState,
) -> Result<(), QuestError> {
    let config_children = random::steps_of(world, player, main)
        .unwrap_or_else(|| tables(world).quest().subs_of(main).to_vec());
    let mut book = world
        .get_mut::<QuestBook>(player)
        .ok_or(QuestError::ParentNotLive(main))?;
    let parent = book
        .parents
        .get_mut(&main)
        .ok_or(QuestError::ParentNotLive(main))?;
    let before = parent.state;
    if before == ParentQuestState::None {
        parent.state = state;
    }

    // Only a cancel reads the flag; `finish` and `fail` keep the lock.
    let releases_team =
        before == ParentQuestState::None && state == ParentQuestState::Canceled && parent.lock_team;

    match before {
        ParentQuestState::None => {
            run_end_execs(world, player, main, state);
            emit_parent_state(world, player, main, state);
            if releases_team {
                unlock_quest_team(world, player);
            }

            notify::send_parent_update(world, player, main);
        }
        ParentQuestState::Finished if state == ParentQuestState::Canceled => {
            notify::send_cancel_finished(world, player, main);
        }
        _ => warn!("parent {main} left in state {before:?}, wanted {state:?}"),
    }

    let removes = config_children.into_iter().map(|quest| QuestOp::Remove {
        quest,
        tell: Tell::Client,
        kind: RemoveKind::ParentEnded,
    });

    push_all(world, player, removes);
    push(world, player, QuestOp::RemoveParent { main });

    Ok(())
}

/// The share config's `finish_action`, `fail_action` or `cancel_action`, before the client hears.
fn run_end_execs(world: &mut World, player: Entity, main: MainQuestId, end: ParentQuestState) {
    let Some(scripts) = world.get_resource::<QuestScripts>().cloned() else {
        return;
    };
    let execs = scripts.end_execs(main, end);
    run_execs(world, player, PARENT_EXEC_QUEST, main, execs);
}

pub(crate) fn children_of(book: &QuestBook, main: MainQuestId) -> Vec<(QuestId, QuestState)> {
    book.quests()
        .filter(|quest| quest.main == main)
        .map(|quest| (quest.id, quest.state))
        .collect()
}

/// Who asked for a rollback: the login refresh, or an exec or GM command in play.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rollback {
    Login,
    InPlay,
}

/// Live steps leave from the last back to the target.
fn rollback_parent(
    world: &mut World,
    player: Entity,
    main: MainQuestId,
    to: QuestId,
    mode: RewindMove,
    rollback: Rollback,
) -> Result<(), QuestError> {
    check_rollback(world, player, main, to)?;

    let (later, target) = rollback_span(world, player, main, to);
    let nothing_after = later.is_empty();
    let book = world.get::<QuestBook>(player);
    let has_any = |state| {
        let mut states = later.iter().chain([&to]).map(|&quest| book?.quest(quest));
        states.any(|live| live.is_some_and(|live| live.state == state))
    };
    // A new pack's conds mustn't end a main its player is in the middle of.
    let forced = match rollback {
        Rollback::Login => has_any(QuestState::Unfinished),
        Rollback::InPlay => has_any(QuestState::Failed) && !has_begin_exec(world, to),
    };
    let removes = later.into_iter().map(|quest| QuestOp::Remove {
        quest,
        tell: Tell::Client,
        kind: RemoveKind::Rollback,
    });

    push_all(world, player, removes);

    if target.is_none_or(|state| state == QuestState::Unstarted) {
        return Ok(());
    }

    coop::on_rollback(world, player, main, to);
    // At login a done step with nothing live after it stays done, so it isn't offered again.
    let done = target == Some(QuestState::Finished) && !has_begin_exec(world, to);
    if !(rollback == Rollback::Login && nothing_after && done) {
        // What a one-time reward paid can't come in again, so a login keeps it counted.
        let gains = match rollback {
            Rollback::Login => gained_counts(world, player, to),
            Rollback::InPlay => Vec::new(),
        };
        let keeps =
            gains
                .into_iter()
                .map(|(index, count)| QuestOp::KeepGain { quest: to, index, count });

        accept_again(world, player, to, forced);
        push_all(world, player, keeps);
    }

    rewind::restore_vars(world, player, main, to);
    rewind::move_player(world, player, main, to, mode);

    Ok(())
}

/// Takes the failed steps a refused rollback left behind out of the book.
///
/// Failed in the book, a step is never offered again and the steps after it wait for good.
fn give_back_failed(
    world: &mut World,
    player: Entity,
    main: MainQuestId,
    to: QuestId,
) -> Result<(), QuestError> {
    check_rollback(world, player, main, to)?;

    let data = tables(world);
    let (later, _) = rollback_span(world, player, main, to);
    let failed: Vec<QuestId> = later
        .into_iter()
        .filter(|&quest| {
            let live = world
                .get::<QuestBook>(player)
                .and_then(|book| book.quest(quest));
            let row = data.quest().subs.get(quest);

            live.is_some_and(|live| live.state == QuestState::Failed)
                && row.is_some_and(|row| fails_back_to(row, to))
        })
        .collect();

    for &quest in &failed {
        give_back(world, player, quest);
    }

    let removes = failed.into_iter().map(|quest| QuestOp::Remove {
        quest,
        tell: Tell::Client,
        kind: RemoveKind::Rollback,
    });
    push_all(world, player, removes);

    Ok(())
}

fn fails_back_to(row: &SubQuestRow, to: QuestId) -> bool {
    row.fail_exec.iter().any(|exec| {
        exec.kind.known() == Some(QuestExecType::RollbackQuest)
            && ExecParams::of(exec).u32(0).is_ok_and(|step| step == to.0)
    })
}

fn has_begin_exec(world: &World, quest: QuestId) -> bool {
    let data = tables(world);
    let row = data.quest().subs.get(quest);

    row.and_then(|row| row.accept.as_ref())
        .is_some_and(|accept| !accept.begin_exec.is_empty())
}

/// Removes and re-accepts the target, begin exec and all. Asks its conds unless `forced`.
fn accept_again(world: &mut World, player: Entity, to: QuestId, forced: bool) {
    // A quick launch or a page skips this step's accept conds, so its rollback skips them too.
    let data = tables(world);
    let quests = data.quest();
    let launch = quests.quick_launches.get(to);
    let launched = launch.is_some_and(|row| row.skips_accept_conds);
    let source = if forced || launched || quests.page_start_skips_conds(to) {
        AcceptSource::Gm
    } else {
        AcceptSource::Exec
    };

    let again = [
        QuestOp::Remove {
            quest: to,
            tell: Tell::Client,
            kind: RemoveKind::Rollback,
        },
        QuestOp::Accept { quest: to, source, gate: Gate::Honour },
    ];
    push_all(world, player, again);
}

fn check_rollback(
    world: &World,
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

    if !row.is_rewind {
        return Err(QuestError::NotRewind(to));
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

    Ok(())
}

/// The live steps after the target, last first, and the target's own state.
fn rollback_span(
    world: &World,
    player: Entity,
    main: MainQuestId,
    to: QuestId,
) -> (Vec<QuestId>, Option<QuestState>) {
    let data = tables(world);
    let book = world
        .get::<QuestBook>(player)
        .expect("checked by check_rollback");
    let later = data
        .quest()
        .subs_of(main)
        .iter()
        .rev()
        .copied()
        .filter(|&quest| book.quest(quest).is_some())
        .take_while(|&quest| quest != to)
        .collect();

    (later, book.quest(to).map(|quest| quest.state))
}

/// Updates a live quest whose counters moved.
pub(crate) fn check_state(world: &mut World, player: Entity, quest: QuestId) {
    if let Some(end) = settled_op(world, player, quest) {
        push(world, player, end);
    }
}

/// The finish or fail an unfinished quest's counters call for.
fn settled_op(world: &World, player: Entity, quest: QuestId) -> Option<QuestOp> {
    let data = tables(world);
    let row = random::sub_row(world, player, data.quest(), quest)?;
    let live = world.get::<QuestBook>(player)?.quest(quest)?;
    if live.state != QuestState::Unfinished {
        return None;
    }

    match settle(&row, live) {
        Settle::Finish => Some(QuestOp::Finish { quest }),
        Settle::Fail => Some(QuestOp::Fail { quest }),
        Settle::Stay => None,
    }
}

/// Finish wins when both hold.
pub(crate) fn settle(row: &SubQuestRow, quest: &SubQuest) -> Settle {
    let finished = holds(
        row.finish_cond_comb,
        &row.finish_cond,
        &quest.finish_progress,
    );
    if finished && !row.waits_for_arrival() {
        Settle::Finish
    } else if !row.fail_cond.is_empty()
        && holds(row.fail_cond_comb, &row.fail_cond, &quest.fail_progress)
    {
        Settle::Fail
    } else {
        Settle::Stay
    }
}

/// Counters that do not match the row never hold.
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

/// At login: accepts what holds, starts the rest, without a notify.
pub(crate) fn refresh_on_login(world: &mut World, player: Entity) {
    if world.get::<QuestBook>(player).is_none() {
        warn!("{player} logged in without a quest book");
        return;
    }

    world.entity_mut(player).insert(Refreshing);

    crate::ops::guarded(world, player, |world| {
        refresh_all(world, player);
        clear_last_dungeon_settle(world, player);
    });

    coop::repair_point(world, player);
    rollback_all(world, player);
    accept_by_cond(world, player);
    crate::cond::meet::check_all(world, player);
    start_all(world, player);

    world.entity_mut(player).remove::<Refreshing>();
}

/// Before any op the login's progress refresh queued.
fn clear_last_dungeon_settle(world: &mut World, player: Entity) {
    if let Some(mut book) = world.get_mut::<QuestBook>(player) {
        book.last_dungeon_settle.clear();
    }
}

/// Each main goes back to its last live rewind step.
fn rollback_all(world: &mut World, player: Entity) {
    let Some(book) = world.get::<QuestBook>(player) else {
        return;
    };

    let mains: BTreeSet<MainQuestId> = book.quests().map(|quest| quest.main).collect();
    let data = tables(world);

    for main in mains {
        let to = world
            .get::<QuestBook>(player)
            .and_then(|book| last_live_rewind(data.quest(), book, main));
        if let Some(to) = to {
            push(world, player, QuestOp::LoginRollback { main, to });
        }
    }
}

/// A rollback with no target: the highest-order rewind step still in the book.
fn last_live_rewind(quests: &QuestTables, book: &QuestBook, main: MainQuestId) -> Option<QuestId> {
    quests.subs_of(main).iter().rev().copied().find(|&quest| {
        book.quest(quest).is_some() && quests.subs.get(quest).is_some_and(|row| row.is_rewind)
    })
}

/// Every live quest's refresh, silent like the rest.
fn refresh_all(world: &mut World, player: Entity) {
    let live: Vec<QuestId> = world
        .get::<QuestBook>(player)
        .map(|book| book.quests().map(|quest| quest.id).collect())
        .unwrap_or_default();
    for quest in live {
        if !held_in_co_op(world, player, quest) {
            content::refresh_quest(world, player, quest);
        }
    }
}

/// A single-mode main's single-mode-only step waits.
fn held_in_co_op(world: &World, player: Entity, quest: QuestId) -> bool {
    if !WorldFacts::of(world, player).in_mp() {
        return false;
    }

    let data = tables(world);
    let Some(row) = random::sub_row(world, player, data.quest(), quest) else {
        return false;
    };

    let single = random::main_row(world, player, data.quest(), row.main)
        .is_some_and(|main| main.active_mode == PlayMode::Single);

    single && row.is_refresh_single_mode_only
}

/// At login and on every level-up: each `Unstarted` quest tries again.
pub(crate) fn start_all(world: &mut World, player: Entity) {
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
            debug!("quest {quest} did not start: {error}");
        }
    }
}

/// Every check runs before any accept.
pub(crate) fn accept_by_cond(world: &mut World, player: Entity) {
    let Some(book) = world.get::<QuestBook>(player) else {
        return;
    };

    let data = tables(world);
    let quests = data.quest();
    let startabilities = Startabilities::of(world);
    let source = AcceptSource::Cond;
    let mut accepts = Vec::new();
    for main in quests.mains.iter() {
        if !parent_live(book, main.id) && !startabilities.is_startable(main.id) {
            continue;
        }

        let candidates = match book.parent(main.id) {
            None => quests.entrances_of(main.id),
            Some(_) if !main.repeatable && finished_once(book, main.id) => continue,
            Some(_) => quests.subs_of(main.id),
        };

        for &quest in candidates {
            if check_accept(world, player, quest, source, Gate::Skip).is_ok() {
                let gate = Gate::Skip;
                accepts.push(QuestOp::Accept { quest, source, gate });
            }
        }
    }

    push_all(world, player, accepts);
}

/// Also moves every quest watching this one.
pub(crate) fn emit_state(world: &mut World, player: Entity, quest: QuestId, state: QuestState) {
    if let Some(uid) = notify::uid(world, player) {
        let changed = QuestStateChanged { uid, quest_id: quest, state };
        emit(world, changed);
    }
    update(world, player, ContentEvent::QuestState { quest, state });
}

fn emit_parent_state(
    world: &mut World,
    player: Entity,
    main: MainQuestId,
    state: ParentQuestState,
) {
    if let Some(uid) = notify::uid(world, player) {
        let changed = ParentQuestStateChanged { uid, main_id: main, state };
        emit(world, changed);
    }
    update(
        world,
        player,
        ContentEvent::ParentQuestState { main, state },
    );
}

fn now_secs(world: &World) -> u32 {
    let now = world.resource::<WallClock>().now();
    u32::try_from(now.0 / 1000).unwrap_or(u32::MAX)
}

/// Players in the world, this one included.
///
/// 1 until the seam writes `WorldFacts`.
fn players(world: &World, player: Entity) -> u32 {
    world
        .get::<WorldFacts>(player)
        .map_or(1, |facts| facts.players)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use open_shen_player_core::basic::profile::Profile;
    use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
    use open_shen_player_core::intent::{TransferDest, TransferPlayer, TransferReason};
    use open_shen_player_core::item;
    use open_shen_player_core::team::lock;
    use open_shen_proto::{MessageKind, Packet, game as wire};
    use open_shen_resources::{QuestExec, QuestExecType, TypeName};
    use open_shen_types::{DungeonId, ItemCount, Retcode, SceneId, Vec3};

    use super::*;
    use crate::{
        api,
        cond::CONDS,
        content::CONTENTS,
        daily::{DailyTask, DailyTasks},
        exec::EXECS,
        exec::co_op,
        exec::{ExecCx, ExecError, ExecHandler},
        gate::handler::{Handlers, Needs, Provenance},
        pages::glasses_chat,
        persist::{from_bin, to_bin},
        scripts::rewind::{PendingRewindMove, take_rewind_move},
        scripts::{AvatarScript, ParentQuestScript, QuestScript, ScriptPoint},
        testing::FIRMAMENT,
        testing::GLASSES_TOPIC,
        testing::{
            AFTER_FAIL, ARRIVAL_QUEST, BLOCKED_QUEST, BOUNCE_BACK, BOUNCE_STEP, BOUNCE_VAR,
            CHAPTER, CLOSED, COMMISSION_END, COMMISSION_MAIN, COMMISSION_SIBLING, COMMISSION_TASK,
            DEAD_FIGHT, DEAD_RETURN, DEAD_VAR, ENCORE_EMPTY, ENCORE_OPEN, ENCORE_TALK, ENCORE_VAR,
            ENTRANCE, FORCED_ENTRANCE, FORCED_NEXT, FORCED_SIDE, FREE_REFRESH_QUEST, GAIN_QUEST,
            GRANT_END, GRANT_MAIN, GRANT_STEP, GRANTED, HELD_REFRESH_QUEST, HIGH_CHAPTER,
            HIGH_LEVEL, HIGH_QUEST, Harness, LEAVE_DOOR, LEAVE_ENTRANCE, LEAVE_ESCAPE, LEAVE_MAIN,
            LEAVE_ROOM, LEAVE_ROOM_SCENE, LEAVE_SIDE, LEAVE_VAR, MAIN, MAIN_PICTURE, MATERIAL,
            MIDDLE, NEXT, PARALLEL, PLACED, QUEST, RANGE_QUEST, REFRESH_VAR, REOPENED, REPEAT_MAIN,
            REWIND, REWIND_MAIN, REWIND_NEXT, ROLLBACK_ENTRANCE, ROLLBACK_FIGHT, ROLLBACK_MAIN,
            ROLLBACK_VAR, ROOM_QUEST, ROUND_AGAIN, ROUND_LEFT, ROUND_OPEN, ROUND_RIGHT, ROUND_SEEN,
            ROUND_VAR, SEEDED_COMMISSION_MAIN, SINGLE, SINGLE_QUEST, SPIN_BACK, SPIN_MAIN,
            SPIN_STEP, SPIN_VAR, STARTED_COMMISSION_MAIN, STEP, TOGGLED, TestHandlers, UID,
            WATCH_REWIND, WATCH_SINGLE, commission_step, kinds, of, test_tables,
        },
        trigger::{Entered, QuestTrigger, trigger},
        vars::quest_global_var,
        vars::{VarOp, VarWrite, write_quest_vars},
    };

    fn accept_op(quest: QuestId, source: AcceptSource) -> QuestOp {
        QuestOp::Accept { quest, source, gate: Gate::Honour }
    }

    fn check(harness: &Harness, quest: QuestId, source: AcceptSource) -> Result<(), QuestError> {
        check_accept(&harness.world, harness.player, quest, source, Gate::Honour)
    }

    fn deleted(sent: &[Packet]) -> Vec<u32> {
        of::<wire::QuestDelNotify>(sent)
            .iter()
            .map(|notify| notify.quest_id)
            .collect()
    }

    /// `(quest, state)` of every `QuestListUpdateNotify`, in send order.
    fn updates(sent: &[Packet]) -> Vec<(u32, u32)> {
        of::<wire::QuestListUpdateNotify>(sent)
            .iter()
            .map(|notify| (notify.quest_list[0].quest_id, notify.quest_list[0].state))
            .collect()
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
        let sent = harness.sent();
        assert_eq!(updates(&sent), [(QUEST.0, 1), (QUEST.0, 2)]);
        assert_eq!(kinds(&sent).last(), Some(&MessageKind::ChapterStateNotify));
        let order = kinds(&sent);
        let at = |kind| order.iter().position(|&each| each == kind);
        let parent_at = at(MessageKind::FinishedParentQuestUpdateNotify).expect("parent told");
        assert!(parent_at < at(MessageKind::QuestListUpdateNotify).unwrap());
        let parents: Vec<wire::FinishedParentQuestUpdateNotify> = of(&sent);
        let created = &parents[0].parent_quest_list[0];
        assert_eq!(
            (created.parent_quest_id, created.parent_quest_state),
            (MAIN.0, 0)
        );
        assert!(!created.is_finished);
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

    fn force(harness: &mut Harness, quest: QuestId) {
        harness.push(QuestOp::Accept { quest, source: AcceptSource::Gm, gate: Gate::Skip });
    }

    #[test]
    fn a_forced_main_accepts_its_next_step_on_its_own() {
        let mut harness = Harness::new();
        let before = check(&harness, FORCED_NEXT, AcceptSource::Gm);
        assert!(matches!(before, Err(QuestError::Blocked(..))));

        force(&mut harness, FORCED_ENTRANCE);
        harness.push(QuestOp::Finish { quest: FORCED_ENTRANCE });

        let next = harness.book().quest(FORCED_NEXT).unwrap().state;
        assert_eq!(next, QuestState::Unfinished);
    }

    #[test]
    fn login_accepts_the_steps_of_a_forced_main() {
        let mut harness = Harness::new();
        force(&mut harness, FORCED_ENTRANCE);
        harness.set_level(HIGH_LEVEL);

        harness.login();

        let side = harness.book().quest(FORCED_SIDE).unwrap().state;
        assert_eq!(side, QuestState::Unfinished);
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
    fn an_under_level_accept_waits_unstarted_until_a_login_after_the_level_up() {
        let mut harness = Harness::new();

        harness.push(accept_op(HIGH_QUEST, AcceptSource::Cond));

        let book = harness.book();
        assert_eq!(book.quest(HIGH_QUEST).unwrap().state, QuestState::Unstarted);
        let chapter = book.chapter(HIGH_CHAPTER).unwrap().state;
        assert_eq!(chapter, ChapterState::UnableToBegin);
        let sent = harness.sent();
        assert_eq!(
            kinds(&sent)[..2],
            [
                MessageKind::FinishedParentQuestUpdateNotify,
                MessageKind::ChapterStateNotify
            ]
        );
        assert_eq!(updates(&sent), [(HIGH_QUEST.0, 1)]);

        harness.set_level(HIGH_LEVEL);
        harness.login();

        let book = harness.book();
        let quest = book.quest(HIGH_QUEST).unwrap();
        assert_eq!(quest.state, QuestState::Unfinished);
        assert_eq!(
            book.chapter(HIGH_CHAPTER).unwrap().state,
            ChapterState::Begin
        );
    }

    #[test]
    fn a_level_up_starts_a_waiting_quest_without_a_login() {
        let mut harness = Harness::new();
        harness.push(accept_op(HIGH_QUEST, AcceptSource::Cond));
        harness.sent();
        harness.handlers(TestHandlers::Refuse);

        harness.set_level(HIGH_LEVEL);
        let level_up = PlayerEvent {
            uid: UID,
            player: harness.player,
            kind: PlayerEventKind::LevelUp { old: 1, new: HIGH_LEVEL },
        };

        emit(&mut harness.world, level_up);
        harness.settle();

        let quest = harness.book().quest(HIGH_QUEST).unwrap().state;
        assert_eq!(quest, QuestState::Unfinished);
        let sent = harness.sent();
        assert_eq!(updates(&sent), [(HIGH_QUEST.0, 2)]);
        let chapters: Vec<wire::ChapterStateNotify> = of(&sent);
        let told: Vec<(u32, i32)> = chapters
            .iter()
            .map(|notify| (notify.chapter_id, notify.chapter_state.0))
            .collect();
        assert_eq!(told, [(HIGH_CHAPTER.0, ChapterState::Begin.code() as i32)]);
    }

    #[test]
    fn starting_a_quest_accepts_a_post_quest_waiting_on_it_unfinished() {
        let mut harness = Harness::new();

        harness.push(accept_op(STEP, AcceptSource::Cond));

        let parallel = harness.book().quest(PARALLEL).unwrap().state;
        assert_eq!(parallel, QuestState::Unfinished);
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
    fn finish_grants_the_gain_items_before_the_finish_execs() {
        let mut harness = Harness::new();
        let test = *harness.world.resource::<Handlers>();
        let execs = EXECS;
        harness.world.insert_resource(Handlers { execs, ..test });
        harness.push(accept_op(GAIN_QUEST, AcceptSource::Gm));
        harness.push(QuestOp::Finish { quest: GAIN_QUEST });

        let held = item::count(&harness.world, harness.player, MATERIAL);
        assert_eq!(held, 1);
    }

    #[test]
    fn finish_clips_the_gain_items_at_their_stack_limit() {
        let mut harness = Harness::new();
        let test = *harness.world.resource::<Handlers>();
        let execs = EXECS;
        harness.world.insert_resource(Handlers { execs, ..test });
        let stock = [ItemCount { item: MATERIAL, count: 998 }];
        let reason = ActionReason::new(ActionReasonType::GM);
        item::grant(&mut harness.world, harness.player, &stock, reason);
        harness.push(accept_op(GAIN_QUEST, AcceptSource::Gm));
        harness.push(QuestOp::Finish { quest: GAIN_QUEST });

        let held = item::count(&harness.world, harness.player, MATERIAL);
        assert_eq!(held, 998);
    }

    #[test]
    fn post_quests_are_accepted_after_the_finished_quest_is_notified() {
        let mut harness = Harness::with_live_quest();

        harness.push(QuestOp::Finish { quest: QUEST });

        let states = updates(&harness.sent());
        assert_eq!(states, [(QUEST.0, 3), (NEXT.0, 1), (NEXT.0, 2)]);
    }

    fn pictures(harness: &Harness) -> Vec<u32> {
        let profile = harness.world.get::<Profile>(harness.player).unwrap();
        profile.pictures.iter().map(|picture| picture.0).collect()
    }

    #[test]
    fn finishing_a_parent_unlocks_its_profile_picture() {
        let harness = Harness::with_finished_parent();
        assert_eq!(pictures(&harness), [MAIN_PICTURE]);
    }

    #[test]
    fn login_unlocks_the_pictures_of_parents_finished_before() {
        let mut harness = Harness::with_finished_parent();
        let player = harness.player;
        harness
            .world
            .get_mut::<Profile>(player)
            .unwrap()
            .pictures
            .clear();

        harness.login();
        assert_eq!(pictures(&harness), [MAIN_PICTURE]);
    }

    fn granted_states(harness: &Harness) -> [u32; 4] {
        let states = harness.world.get::<OpenStates>(harness.player).unwrap();
        [GRANTED, REOPENED, CLOSED, TOGGLED].map(|id| states.get(OpenStateId(id)))
    }

    fn change_notifies(harness: &mut Harness) -> usize {
        of::<wire::OpenStateChangeNotify>(&harness.sent()).len()
    }

    fn grant_parent(harness: &mut Harness, state: ParentQuestState, finished: &[QuestId]) {
        let mut parent = ParentQuest::new(GRANT_MAIN);
        parent.state = state;
        for &quest in finished {
            parent.children.insert(quest, QuestState::Finished);
        }

        let mut book = harness.world.get_mut::<QuestBook>(harness.player).unwrap();
        book.parents.insert(GRANT_MAIN, parent);
    }

    #[test]
    fn login_stores_the_unset_lasting_states_of_a_finished_main_s_steps_without_a_notify() {
        let mut harness = Harness::new();
        let player = harness.player;
        open_state::set(&mut harness.world, player, OpenStateId(REOPENED), 1);
        open_state::set(&mut harness.world, player, OpenStateId(REOPENED), 0);
        grant_parent(&mut harness, ParentQuestState::Finished, &[]);
        harness.settle();
        harness.sent();

        harness.login();

        assert_eq!(granted_states(&harness), [1, 0, 0, 0]);
        assert_eq!(change_notifies(&mut harness), 0);
        assert_eq!(quest_global_var(&harness.world, player, REFRESH_VAR), 0);
    }

    #[test]
    fn login_stores_a_running_main_s_lasting_states_only_for_its_steps_recorded_finished() {
        let mut harness = Harness::new();
        grant_parent(&mut harness, ParentQuestState::None, &[]);
        harness.login();
        let before = granted_states(&harness);

        grant_parent(&mut harness, ParentQuestState::None, &[GRANT_STEP]);
        harness.login();

        assert_eq!(before, [0; 4]);
        assert_eq!(granted_states(&harness), [1, 1, 0, 0]);
    }

    #[test]
    fn login_opens_the_glasses_topic_of_a_step_finished_before_only_in_the_burst() {
        let mut harness = Harness::new();
        grant_parent(&mut harness, ParentQuestState::None, &[GRANT_STEP]);
        harness.login();
        let before_burst = of::<wire::TpsGlassesChatDataNotify>(&harness.sent());

        glasses_chat::notify_all(&mut harness.world, harness.player);

        let burst: wire::TpsGlassesChatDataNotify = harness.only_sent();
        let topics = burst.data.unwrap().topic_list;
        assert!(before_burst.is_empty());
        assert_eq!((topics.len(), topics[0].topic_id), (1, GLASSES_TOPIC));
    }

    #[test]
    fn login_opens_the_co_op_scene_of_a_step_finished_before_only_in_the_burst() {
        let mut harness = Harness::new();
        grant_parent(&mut harness, ParentQuestState::Finished, &[]);
        harness.login();
        let before_burst = of::<wire::SceneMpUnlockNotify>(&harness.sent());

        co_op::notify_all(&mut harness.world, harness.player);

        let burst: wire::SceneMpUnlockNotify = harness.only_sent();
        assert!(before_burst.is_empty());
        assert_eq!(burst.unlocked_scene_id_list, [FIRMAMENT.0]);
    }

    #[test]
    fn a_main_that_ends_opens_the_glasses_topic_of_a_step_it_skipped() {
        let mut harness = Harness::new();
        api::force_accept(&mut harness.world, harness.player, GRANT_END, Gate::Skip).unwrap();
        harness.settle();
        harness.sent();

        harness.push(QuestOp::Finish { quest: GRANT_END });

        let shown: Vec<wire::TpsGlassesChatDataNotify> = of(&harness.sent());
        let topics = shown.last().unwrap().data.as_ref().unwrap();
        assert_eq!(topics.topic_list[0].topic_id, GLASSES_TOPIC);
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
        assert!(deleted(&sent).is_empty());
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
    fn a_failed_parent_is_removed_and_its_quest_can_be_accepted_again() {
        let mut harness = Harness::with_live_quest();

        harness.push(QuestOp::Fail { quest: QUEST });

        let book = harness.book();
        assert!(book.parent(MAIN).is_none());
        assert!(book.quests().all(|quest| quest.main != MAIN));
        let sent = harness.sent();
        let parents: Vec<wire::FinishedParentQuestUpdateNotify> = of(&sent);
        let failed = &parents[0].parent_quest_list[0];
        assert_eq!((failed.parent_quest_state, failed.is_finished), (2, false));
        assert_eq!(deleted(&sent), [QUEST.0, AFTER_FAIL.0]);
        assert!(check(&harness, QUEST, AcceptSource::Cond).is_ok());
    }

    #[test]
    fn a_failed_quest_s_post_quests_run_before_its_parent_fails() {
        let mut harness = Harness::with_live_quest();

        harness.push(QuestOp::Fail { quest: QUEST });

        let sent = harness.sent();
        let accepted = sent
            .iter()
            .position(|packet| {
                wire::QuestListUpdateNotify::try_from(packet.clone())
                    .is_ok_and(|notify| notify.quest_list[0].quest_id == AFTER_FAIL.0)
            })
            .expect("the post quest was accepted");
        let parent = kinds(&sent)
            .iter()
            .position(|&kind| kind == MessageKind::FinishedParentQuestUpdateNotify)
            .unwrap();
        assert!(accepted < parent);
    }

    #[test]
    fn cancelling_a_parent_tells_the_client_and_removes_it() {
        let mut harness = Harness::with_live_quest();

        harness.push(QuestOp::CancelParent { main: MAIN });

        assert!(harness.book().parent(MAIN).is_none());
        let sent = harness.sent();
        let parents: Vec<wire::FinishedParentQuestUpdateNotify> = of(&sent);
        assert_eq!(parents[0].parent_quest_list[0].parent_quest_state, 3);
        assert_eq!(deleted(&sent), [QUEST.0]);
    }

    #[test]
    fn a_step_accepted_behind_a_cancel_leaves_with_the_cancelled_parent() {
        let mut harness = Harness::with_live_quest();
        harness.handlers(TestHandlers::Refuse);
        let gm = |quest| QuestOp::Accept { quest, source: AcceptSource::Gm, gate: Gate::Skip };
        let cancel = QuestOp::CancelParent { main: MAIN };

        push_all(
            &mut harness.world,
            harness.player,
            [cancel, gm(QUEST), gm(NEXT)],
        );
        harness.settle();

        let book = harness.book();
        assert!(book.parent(MAIN).is_none());
        assert!(book.quest(QUEST).is_none());
        assert!(book.quest(NEXT).is_none());
        assert_eq!(deleted(&harness.sent()), [QUEST.0, NEXT.0]);
    }

    #[test]
    fn a_post_accept_queued_behind_a_parent_fail_still_reads_the_finished_step() {
        let mut harness = Harness::with_live_quest();
        harness.handlers(TestHandlers::Refuse);
        let ops = [
            QuestOp::Finish { quest: QUEST },
            QuestOp::FailParent { main: MAIN },
        ];

        push_all(&mut harness.world, harness.player, ops);
        harness.settle();

        assert!(
            harness
                .quest_states()
                .contains(&(NEXT, QuestState::Unfinished))
        );
        let book = harness.book();
        assert!(book.parent(MAIN).is_none());
        assert!(book.quest(NEXT).is_none());
        assert_eq!(deleted(&harness.sent()), [QUEST.0, NEXT.0]);
    }

    #[test]
    fn cancelling_a_finished_parent_sends_the_cancel_notify_and_removes_it() {
        let mut harness = Harness::with_finished_parent();

        crate::api::cancel_parent(&mut harness.world, harness.player, MAIN).unwrap();
        harness.settle();

        assert!(harness.book().parent(MAIN).is_none());
        let notify: wire::CancelFinishParentQuestNotify = harness.only_sent();
        assert_eq!(notify.parent_quest_id, MAIN.0);
    }

    /// `MAIN`'s share config sets global var 9002 to 6 on a finish, 7 on a fail, 8 on a cancel.
    fn ends_set_global(harness: &mut Harness) {
        let set = |value: &str| {
            vec![QuestExec {
                kind: TypeName::Known(QuestExecType::SetQuestGlobalVar),
                params: vec!["9002".into(), value.into()],
            }]
        };

        let parent = ParentQuestScript {
            finish: set("6"),
            fail: set("7"),
            cancel: set("8"),
            ..ParentQuestScript::default()
        };

        let (scripts, _) = QuestScripts::resolve(HashMap::from([(MAIN, parent)]), |_, _| None);
        harness.world.insert_resource(scripts);
    }

    fn sent_before_the_parent_update(harness: &mut Harness) -> MessageKind {
        let sent = kinds(&harness.sent());
        let update = sent
            .iter()
            .position(|&kind| kind == MessageKind::FinishedParentQuestUpdateNotify)
            .expect("the parent update was sent");

        sent[update - 1]
    }

    #[test]
    fn finishing_a_parent_runs_its_finish_execs_before_telling_the_client() {
        let mut harness = Harness::with_live_quest();
        ends_set_global(&mut harness);
        harness.push(QuestOp::Finish { quest: QUEST });
        harness.sent();

        harness.push(QuestOp::Finish { quest: NEXT });

        assert_eq!(quest_global_var(&harness.world, harness.player, 9002), 6);
        let before = sent_before_the_parent_update(&mut harness);
        assert_eq!(before, MessageKind::QuestGlobalVarNotify);
    }

    #[test]
    fn failing_a_parent_runs_its_fail_execs_before_telling_the_client() {
        let mut harness = Harness::with_live_quest();
        ends_set_global(&mut harness);

        harness.push(QuestOp::Fail { quest: QUEST });

        assert_eq!(quest_global_var(&harness.world, harness.player, 9002), 7);
        let before = sent_before_the_parent_update(&mut harness);
        assert_eq!(before, MessageKind::QuestGlobalVarNotify);
    }

    #[test]
    fn cancelling_a_parent_runs_its_cancel_execs_before_telling_the_client() {
        let mut harness = Harness::with_live_quest();
        ends_set_global(&mut harness);

        harness.push(QuestOp::CancelParent { main: MAIN });

        assert_eq!(quest_global_var(&harness.world, harness.player, 9002), 8);
        let sent = kinds(&harness.sent());
        assert_eq!(
            sent[..2],
            [
                MessageKind::QuestGlobalVarNotify,
                MessageKind::FinishedParentQuestUpdateNotify
            ]
        );
    }

    #[test]
    fn each_parent_end_runs_only_its_own_execs() {
        let mut failed = Harness::with_live_quest();
        ends_set_global(&mut failed);

        failed.push(QuestOp::Fail { quest: QUEST });

        assert!(failed.book().parent(MAIN).is_none());
        assert_eq!(quest_global_var(&failed.world, failed.player, 9002), 7);

        let mut finished = Harness::with_finished_parent();
        ends_set_global(&mut finished);

        crate::api::cancel_parent(&mut finished.world, finished.player, MAIN).unwrap();
        finished.settle();

        assert!(finished.book().parent(MAIN).is_none());
        assert_eq!(quest_global_var(&finished.world, finished.player, 9002), 5);
    }

    /// What `MAIN`'s recorded cancel exec saw when it ran.
    #[derive(Resource)]
    struct CancelExecSaw {
        quest: QuestId,
        team_locked: bool,
    }

    fn record_cancel_exec(cx: &mut ExecCx, _: &QuestExec) -> Result<(), ExecError> {
        let saw = CancelExecSaw {
            quest: cx.quest,
            team_locked: lock::is_locked(cx.world, cx.player),
        };
        cx.world.insert_resource(saw);

        Ok(())
    }

    static RECORDING_EXECS: [ExecHandler; 1] = [ExecHandler {
        kind: QuestExecType::None,
        needs: Needs::Core,
        provenance: Provenance::Official,
        run: record_cancel_exec,
    }];

    /// `MAIN`'s share config cancels with one exec, the only one left with a handler.
    fn cancel_records(harness: &mut Harness) {
        let record = QuestExec {
            kind: TypeName::Known(QuestExecType::None),
            params: Vec::new(),
        };

        let parent = ParentQuestScript {
            cancel: vec![record],
            ..ParentQuestScript::default()
        };

        let (scripts, _) = QuestScripts::resolve(HashMap::from([(MAIN, parent)]), |_, _| None);
        harness.world.insert_resource(scripts);

        let handlers = Handlers {
            execs: &RECORDING_EXECS,
            ..Handlers::of(&harness.world)
        };

        harness.world.insert_resource(handlers);
    }

    #[test]
    fn a_parent_runs_its_cancel_execs_under_quest_zero() {
        let mut harness = Harness::with_live_quest();
        cancel_records(&mut harness);

        harness.push(QuestOp::CancelParent { main: MAIN });

        let saw = harness.world.resource::<CancelExecSaw>();
        assert_eq!(saw.quest, QuestId(0));
    }

    #[test]
    fn cancelling_the_locking_parent_runs_its_execs_before_the_team_unlocks() {
        let mut harness = Harness::with_live_quest();
        let handlers = Handlers {
            execs: Handlers::BUILT.execs,
            ..Handlers::of(&harness.world)
        };

        harness.world.insert_resource(handlers);

        let lock_team = [
            (QuestExecType::GrantTrialAvatar, "1"),
            (QuestExecType::LockAvatarTeam, "10000021"),
        ]
        .map(|(kind, param)| QuestExec {
            kind: TypeName::Known(kind),
            params: vec![param.into()],
        });

        run_execs(&mut harness.world, harness.player, QUEST, MAIN, &lock_team);
        harness.settle();
        assert!(lock::is_locked(&harness.world, harness.player));

        cancel_records(&mut harness);
        harness.sent();

        harness.push(QuestOp::CancelParent { main: MAIN });

        assert!(harness.world.resource::<CancelExecSaw>().team_locked);
        assert!(!lock::is_locked(&harness.world, harness.player));
        let sent = kinds(&harness.sent());
        let updates = sent
            .iter()
            .filter(|kind| **kind == MessageKind::FinishedParentQuestUpdateNotify);
        assert_eq!(updates.count(), 1);
    }

    #[test]
    fn re_accepting_a_repeatable_parent_tells_the_client_its_children_were_cleared() {
        let mut harness = Harness::new();
        harness.push(accept_op(STEP, AcceptSource::Cond));
        harness.push(QuestOp::Finish { quest: STEP });
        assert!(
            !harness
                .book()
                .parent(REPEAT_MAIN)
                .unwrap()
                .children
                .is_empty()
        );
        harness.sent();

        harness.push(accept_op(STEP, AcceptSource::Cond));

        assert!(
            harness
                .book()
                .parent(REPEAT_MAIN)
                .unwrap()
                .children
                .is_empty()
        );
        let sent = harness.sent();
        assert_eq!(
            kinds(&sent)[0],
            MessageKind::FinishedParentQuestUpdateNotify
        );
        let parents: Vec<wire::FinishedParentQuestUpdateNotify> = of(&sent);
        assert!(parents[0].parent_quest_list[0].child_quest_list.is_empty());
    }

    #[test]
    fn a_step_waiting_on_the_finish_step_leaves_with_its_finished_repeatable_parent() {
        let mut harness = Harness::new();
        harness.push(accept_op(COMMISSION_END, AcceptSource::Cond));
        harness.push(QuestOp::Finish { quest: COMMISSION_END });

        let book = harness.book();
        assert!(book.quest(COMMISSION_SIBLING).is_none());
        let parent = book.parent(COMMISSION_MAIN).unwrap();
        assert_eq!(parent.state, ParentQuestState::Finished);
        assert_eq!(parent.total_finish_count, 1);
    }

    /// Holds `COMMISSION_TASK` as today's, `finished` as `NOTIFY_DAILY_TASK` would leave it.
    fn hold_commission_task(harness: &mut Harness, finished: bool) {
        let now = harness.world.resource::<WallClock>().now();
        let mut tasks = harness.world.get_mut::<DailyTasks>(harness.player).unwrap();
        tasks.last_refresh = now;
        let task = DailyTask { finished, ..DailyTask::default() };
        tasks.tasks.insert(COMMISSION_TASK, task);
    }

    /// The order the client finished 24007 in: 3 and 5 first, then 2, 4 and the end, 6.
    fn play_commission(harness: &mut Harness, main: MainQuestId) {
        let step = |order| commission_step(main, order);

        hold_commission_task(harness, false);
        harness.push(QuestOp::Accept {
            quest: step(1),
            source: AcceptSource::Cond,
            gate: Gate::Skip,
        });

        for order in [1, 3, 5, 2, 4] {
            harness.push(QuestOp::Finish { quest: step(order) });
        }

        hold_commission_task(harness, true);
        harness.push(QuestOp::Finish { quest: step(6) });
    }

    #[test]
    fn a_finished_commission_whose_steps_wait_on_its_task_accepts_none_again_past_a_relog() {
        let mut harness = Harness::new();

        play_commission(&mut harness, STARTED_COMMISSION_MAIN);

        let parent = harness.book().parent(STARTED_COMMISSION_MAIN).unwrap();
        assert_eq!(parent.state, ParentQuestState::Finished);
        assert_eq!(parent.children.len(), 6);
        assert!(children_of(harness.book(), STARTED_COMMISSION_MAIN).is_empty());

        let book = from_bin(to_bin(harness.book()), &test_tables()).unwrap();
        harness.world.entity_mut(harness.player).insert(book);
        harness.login();

        let parent = harness.book().parent(STARTED_COMMISSION_MAIN).unwrap();
        assert_eq!(parent.state, ParentQuestState::Finished);
        assert_eq!(parent.children.len(), 6);
        assert!(children_of(harness.book(), STARTED_COMMISSION_MAIN).is_empty());
    }

    /// The same on 3.4: a parent end's removals run the entrance's post quests on its record.
    #[test]
    fn a_finished_commission_whose_steps_wait_only_on_its_entrance_accepts_the_first_again() {
        let mut harness = Harness::new();

        play_commission(&mut harness, SEEDED_COMMISSION_MAIN);

        let book = harness.book();
        let parent = book.parent(SEEDED_COMMISSION_MAIN).unwrap();
        assert_eq!(parent.state, ParentQuestState::Finished);
        assert!(parent.children.is_empty());
        let again = (
            commission_step(SEEDED_COMMISSION_MAIN, 2),
            QuestState::Unfinished,
        );
        assert_eq!(children_of(book, SEEDED_COMMISSION_MAIN), [again]);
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
    fn a_step_that_guides_to_a_place_finishes_as_the_player_gets_there() {
        let mut harness = Harness::new();
        harness.push(QuestOp::Accept {
            quest: ARRIVAL_QUEST,
            source: AcceptSource::Gm,
            gate: Gate::Skip,
        });

        let place = RegisterQuestSceneRange {
            uid: UID,
            quest: ARRIVAL_QUEST,
            edge: RangeEdge::Reach,
            scene_id: SceneId(3),
            center: Vec3::new(3030.5, 439.5, 3351.0),
            radius: 30.0,
        };
        let place = format!("{place:?}");
        let armed = |harness: &Harness| {
            let intents = harness.intents();
            intents.iter().filter(|&intent| *intent == place).count()
        };
        assert_eq!(armed(&harness), 1);
        let state = |harness: &Harness| harness.book().quest(ARRIVAL_QUEST).unwrap().state;
        assert_eq!(state(&harness), QuestState::Unfinished);

        let reached = QuestTrigger::ReachQuestPlace { quest: ARRIVAL_QUEST };
        let guest = WorldFacts {
            in_own_world: false,
            players: 2,
            ..WorldFacts::default()
        };
        harness.world.entity_mut(harness.player).insert(guest);
        trigger(&mut harness.world, harness.player, reached);
        harness.settle();
        assert_eq!(state(&harness), QuestState::Unfinished);
        assert_eq!(armed(&harness), 2);

        harness.set_players(1);
        trigger(&mut harness.world, harness.player, reached);
        harness.settle();
        assert_eq!(state(&harness), QuestState::Finished);
    }

    #[test]
    fn a_step_with_no_finish_content_finishes_as_it_starts() {
        let step = SubQuestRow::default();

        assert_eq!(settle(&step, &SubQuest::default()), Settle::Finish);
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
    fn rollback_removes_later_children_and_accepts_the_target_again() {
        let mut harness = Harness::new();
        harness.push(accept_op(REWIND, AcceptSource::Cond));
        harness.push(QuestOp::Finish { quest: REWIND });
        assert!(harness.book().quest(REWIND_NEXT).is_some());
        harness.sent();
        harness.clear_events();

        harness.push(QuestOp::RollbackParent {
            main: REWIND_MAIN,
            to: REWIND,
            mode: RewindMove::Instant,
        });

        let book = harness.book();
        assert!(book.quest(REWIND_NEXT).is_none());
        assert_eq!(book.quest(REWIND).unwrap().state, QuestState::Unfinished);
        let sent = harness.sent();
        assert_eq!(deleted(&sent), [REWIND_NEXT.0, REWIND.0]);
        assert_eq!(kinds(&sent)[..2], [MessageKind::QuestDelNotify; 2]);
        assert_eq!(
            harness.quest_states(),
            [
                (REWIND, QuestState::Unstarted),
                (REWIND, QuestState::Unfinished)
            ]
        );
    }

    #[test]
    fn a_rolled_back_step_drops_its_scene_range() {
        let mut harness = Harness::new();
        harness.push(accept_op(REWIND, AcceptSource::Cond));
        harness.push(QuestOp::Finish { quest: REWIND });
        harness.clear_events();

        harness.push(QuestOp::RollbackParent {
            main: REWIND_MAIN,
            to: REWIND,
            mode: RewindMove::Instant,
        });

        assert!(harness.cleared_ranges().contains(&REWIND_NEXT));
    }

    #[test]
    fn removing_a_cancelled_parent_s_child_accepts_its_post_quests() {
        let mut harness = Harness::new();
        harness.push(accept_op(SINGLE_QUEST, AcceptSource::Gm));
        assert!(harness.book().quest(WATCH_SINGLE).is_none());

        harness.push(QuestOp::CancelParent { main: SINGLE });

        let watch = harness.book().quest(WATCH_SINGLE).map(|quest| quest.state);
        assert_eq!(watch, Some(QuestState::Unfinished));
    }

    #[test]
    fn a_rollback_s_removals_accept_no_post_quests() {
        let mut harness = Harness::new();
        harness.push(accept_op(REWIND, AcceptSource::Cond));
        harness.push(QuestOp::Finish { quest: REWIND });
        assert!(harness.book().quest(REWIND_NEXT).is_some());

        harness.push(QuestOp::RollbackParent {
            main: REWIND_MAIN,
            to: REWIND,
            mode: RewindMove::Instant,
        });

        let book = harness.book();
        assert!(book.quest(REWIND_NEXT).is_none());
        assert!(book.quest(WATCH_REWIND).is_none());
    }

    #[test]
    fn rollback_to_a_finished_step_with_no_begin_exec_accepts_it_again() {
        let mut harness = Harness::with_live_quest();
        harness.push(QuestOp::Finish { quest: QUEST });
        assert!(harness.book().quest(NEXT).is_some());
        harness.sent();
        harness.clear_events();

        harness.push(QuestOp::RollbackParent { main: MAIN, to: QUEST, mode: RewindMove::Instant });

        let book = harness.book();
        assert!(book.quest(NEXT).is_none());
        let quest = book.quest(QUEST).unwrap();
        assert_eq!(
            (quest.state, &quest.finish_progress[..]),
            (QuestState::Unfinished, &[0][..])
        );
        assert_eq!(deleted(&harness.sent()), [NEXT.0, QUEST.0]);
        assert_eq!(
            harness.quest_states(),
            [
                (QUEST, QuestState::Unstarted),
                (QUEST, QuestState::Unfinished)
            ]
        );
    }

    /// `ROLLBACK_ENTRANCE` finished with progress 1 and `ROLLBACK_FIGHT` running, real handlers.
    fn rollback_harness() -> Harness {
        let mut harness = Harness::new();
        harness
            .world
            .insert_resource(Handlers { conds: CONDS, contents: CONTENTS, execs: EXECS });

        let player = harness.player;
        let mut book = harness.world.get_mut::<QuestBook>(player).unwrap();
        book.global_vars.insert(ROLLBACK_VAR, 1);

        harness.push(accept_op(ROLLBACK_ENTRANCE, AcceptSource::Cond));
        harness.push(QuestOp::Finish { quest: ROLLBACK_ENTRANCE });
        let mut book = harness.world.get_mut::<QuestBook>(player).unwrap();
        book.quests
            .get_mut(&ROLLBACK_ENTRANCE)
            .unwrap()
            .finish_progress = vec![1];
        assert!(harness.book().quest(ROLLBACK_FIGHT).is_some());

        harness.sent();

        harness
    }

    #[test]
    fn a_step_failing_into_a_rollback_accepts_its_rewind_entrance_again() {
        let mut harness = rollback_harness();

        harness.push(QuestOp::Fail { quest: ROLLBACK_FIGHT });

        let book = harness.book();
        assert!(book.quest(ROLLBACK_FIGHT).is_none());
        let entrance = book.quest(ROLLBACK_ENTRANCE).unwrap();
        assert_eq!(entrance.state, QuestState::Unfinished);
        assert!(book.parent(ROLLBACK_MAIN).is_some());
        let sent = harness.sent();
        assert_eq!(deleted(&sent), [ROLLBACK_FIGHT.0, ROLLBACK_ENTRANCE.0]);
    }

    /// 76147 after a pack update: a fail goes back to a step whose var was never set.
    #[test]
    fn a_failed_step_goes_back_to_a_rewind_step_whose_conds_refuse_it_now() {
        let mut harness = rollback_harness();
        let player = harness.player;
        let mut book = harness.world.get_mut::<QuestBook>(player).unwrap();
        book.global_vars.remove(&ROLLBACK_VAR);

        harness.push(QuestOp::Fail { quest: ROLLBACK_FIGHT });

        let entrance = live(&harness, ROLLBACK_ENTRANCE);
        assert_eq!(entrance, Some(QuestState::Unfinished));
        assert_eq!(live(&harness, ROLLBACK_FIGHT), None);
    }

    /// 39401's branch: official removes a target with a begin exec and accepts it unforced.
    #[test]
    fn a_rollback_target_with_a_begin_exec_leaves_the_book_as_its_conds_refuse_it() {
        let mut harness = Harness::new();
        harness.push(accept_op(REWIND, AcceptSource::Cond));
        harness.push(QuestOp::Finish { quest: REWIND });
        harness.handlers(TestHandlers::Refuse);
        harness.sent();
        let mode = RewindMove::Instant;

        harness.push(QuestOp::RollbackParent { main: REWIND_MAIN, to: REWIND, mode });

        let book = harness.book();
        assert!(book.quest(REWIND).is_none());
        assert!(book.quest(REWIND_NEXT).is_none());
        assert!(book.parent(REWIND_MAIN).is_some());
        assert_eq!(deleted(&harness.sent()), [REWIND_NEXT.0, REWIND.0]);
    }

    fn real_handlers_in_scene(harness: &mut Harness, scene: SceneId) {
        harness
            .world
            .insert_resource(Handlers { conds: CONDS, contents: CONTENTS, execs: EXECS });
        stand_in(harness, scene);
    }

    fn stand_in(harness: &mut Harness, scene: SceneId) {
        let location: fn(&World, Entity) -> _ = match scene {
            LEAVE_ROOM_SCENE => |_, _| Some((LEAVE_ROOM_SCENE, Vec3::ZERO)),
            SceneId(3) => |_, _| Some((SceneId(3), Vec3::ZERO)),
            _ => |_, _| Some((SceneId(4), Vec3::ZERO)),
        };
        harness
            .world
            .insert_resource(WorldReads { location, ..WorldReads::default() });
    }

    fn enter(harness: &mut Harness, scene: SceneId, kind: Entered) {
        stand_in(harness, scene);
        trigger(
            &mut harness.world,
            harness.player,
            QuestTrigger::EnterScene { scene_id: scene, kind },
        );
        harness.settle();
    }

    fn fails_of(harness: &Harness, quest: QuestId) -> usize {
        let failed = (quest, QuestState::Failed);
        harness
            .quest_states()
            .into_iter()
            .filter(|&changed| changed == failed)
            .count()
    }

    fn live(harness: &Harness, quest: QuestId) -> Option<QuestState> {
        harness.book().quest(quest).map(|live| live.state)
    }

    /// `LEAVE_ENTRANCE` running, the player standing in `scene`.
    fn leave_scene_harness(scene: SceneId) -> Harness {
        let mut harness = Harness::new();
        real_handlers_in_scene(&mut harness, scene);

        let player = harness.player;
        let mut book = harness.world.get_mut::<QuestBook>(player).unwrap();
        book.global_vars.insert(LEAVE_VAR, 1);

        harness.push(accept_op(LEAVE_ENTRANCE, AcceptSource::Cond));
        harness.sent();
        harness.clear_events();

        harness
    }

    /// 8011 outside 20180: 801101 fails into its rollback once, 801112 is accepted again.
    #[test]
    fn a_step_its_start_rolls_back_is_not_accepted_again_by_its_conds_in_the_same_drain() {
        let mut harness = leave_scene_harness(SceneId(3));

        harness.push(QuestOp::Finish { quest: LEAVE_ENTRANCE });

        assert_eq!(live(&harness, LEAVE_ROOM), None);
        assert_eq!(live(&harness, LEAVE_DOOR), Some(QuestState::Unfinished));
        assert_eq!(live(&harness, LEAVE_SIDE), Some(QuestState::Unfinished));
        assert_eq!(fails_of(&harness, LEAVE_ROOM), 1);
    }

    #[test]
    fn the_next_drain_accepts_a_step_its_start_rolled_back() {
        let mut harness = leave_scene_harness(SceneId(3));
        harness.push(QuestOp::Finish { quest: LEAVE_ENTRANCE });
        assert_eq!(live(&harness, LEAVE_ROOM), None);
        stand_in(&mut harness, LEAVE_ROOM_SCENE);

        harness.push(accept_op(LEAVE_ROOM, AcceptSource::Cond));

        assert_eq!(live(&harness, LEAVE_ROOM), Some(QuestState::Unfinished));
    }

    /// 8011: 801101 refused outside 20180 waits for a scene entry where its start holds.
    #[test]
    fn a_scene_entry_accepts_a_step_refused_for_its_start_rollback_once_its_start_holds() {
        let mut harness = leave_scene_harness(SceneId(3));
        harness.push(QuestOp::Finish { quest: LEAVE_ENTRANCE });

        enter(&mut harness, SceneId(4), Entered::Other);
        assert_eq!(live(&harness, LEAVE_ROOM), None);
        assert_eq!(fails_of(&harness, LEAVE_ROOM), 1);

        enter(&mut harness, LEAVE_ROOM_SCENE, Entered::Other);

        assert_eq!(live(&harness, LEAVE_ROOM), Some(QuestState::Unfinished));
        assert_eq!(fails_of(&harness, LEAVE_ROOM), 1);
    }

    /// 8011: 801103 fails on an event, not its start, so its rollback accepts it again at once.
    #[test]
    fn a_step_failed_by_an_event_is_accepted_again_after_its_rollback() {
        let mut harness = leave_scene_harness(LEAVE_ROOM_SCENE);
        harness.push(QuestOp::Finish { quest: LEAVE_ENTRANCE });
        harness.clear_events();

        enter(&mut harness, LEAVE_ROOM_SCENE, Entered::MyWorld);

        assert_eq!(fails_of(&harness, LEAVE_ESCAPE), 1);
        assert_eq!(live(&harness, LEAVE_ESCAPE), Some(QuestState::Unfinished));
    }

    /// 10003: 1000310 fails on a team wipe, and 1000315 finishing at its start accepts it again.
    #[test]
    fn a_rollback_target_finishing_at_its_start_accepts_its_failed_post_quest_again() {
        let mut harness = Harness::new();
        real_handlers_in_scene(&mut harness, SceneId(3));
        let player = harness.player;
        let mut book = harness.world.get_mut::<QuestBook>(player).unwrap();
        book.global_vars.insert(DEAD_VAR, 1);
        harness.push(accept_op(DEAD_RETURN, AcceptSource::Cond));
        assert_eq!(live(&harness, DEAD_FIGHT), Some(QuestState::Unfinished));
        harness.clear_events();

        trigger(&mut harness.world, player, QuestTrigger::TeamDead);
        harness.settle();

        assert_eq!(fails_of(&harness, DEAD_FIGHT), 1);
        assert_eq!(live(&harness, DEAD_RETURN), Some(QuestState::Finished));
        assert_eq!(live(&harness, DEAD_FIGHT), Some(QuestState::Unfinished));
    }

    /// 75275: eight talkers' steps have no content, only the step that hears them all does.
    #[test]
    fn a_step_that_would_restart_its_main_as_it_starts_never_starts() {
        let mut harness = Harness::new();
        real_handlers_in_scene(&mut harness, SceneId(3));
        let player = harness.player;
        let mut book = harness.world.get_mut::<QuestBook>(player).unwrap();
        book.global_vars.insert(ENCORE_VAR, 1);

        harness.push(accept_op(ENCORE_OPEN, AcceptSource::Cond));
        harness.push(QuestOp::Finish { quest: ENCORE_OPEN });

        assert_eq!(live(&harness, ENCORE_OPEN), Some(QuestState::Finished));
        assert_eq!(live(&harness, ENCORE_EMPTY), None);
        assert_eq!(live(&harness, ENCORE_TALK), Some(QuestState::Unfinished));

        harness.push(QuestOp::Finish { quest: ENCORE_TALK });

        assert_eq!(live(&harness, ENCORE_OPEN), Some(QuestState::Unfinished));
        assert_eq!(live(&harness, ENCORE_TALK), None);
    }

    fn round_harness() -> Harness {
        let mut harness = Harness::new();
        real_handlers_in_scene(&mut harness, SceneId(3));
        let mut book = harness.world.get_mut::<QuestBook>(harness.player).unwrap();
        book.global_vars.insert(ROUND_VAR, 1);

        harness
    }

    /// 7321103: a step with nothing left to do ends before 7321104 is accepted.
    #[test]
    fn a_step_whose_content_already_holds_ends_before_the_next_sibling_starts() {
        let mut harness = round_harness();
        harness.sent();

        harness.push(accept_op(ROUND_OPEN, AcceptSource::Cond));

        let told: Vec<(u32, u32)> = [
            (ROUND_OPEN, 1),
            (ROUND_OPEN, 2),
            (ROUND_SEEN, 1),
            (ROUND_SEEN, 2),
            (ROUND_SEEN, 3),
            (ROUND_LEFT, 1),
            (ROUND_LEFT, 2),
            (ROUND_RIGHT, 1),
            (ROUND_RIGHT, 2),
        ]
        .map(|(quest, state)| (quest.0, state))
        .into();
        assert_eq!(updates(&harness.sent()), told);
    }

    /// 4015: each day offers the branches again that failed on one another the day before.
    #[test]
    fn branches_a_rollback_offers_again_forget_how_the_last_round_ended() {
        let mut harness = round_harness();
        harness.push(accept_op(ROUND_OPEN, AcceptSource::Cond));
        harness.push(QuestOp::Finish { quest: ROUND_LEFT });
        assert_eq!(live(&harness, ROUND_RIGHT), Some(QuestState::Failed));

        harness.push(QuestOp::Finish { quest: ROUND_AGAIN });

        assert_eq!(live(&harness, ROUND_AGAIN), None);
        assert_eq!(live(&harness, ROUND_LEFT), Some(QuestState::Unfinished));
        assert_eq!(live(&harness, ROUND_RIGHT), Some(QuestState::Unfinished));
        assert_eq!(fails_of(&harness, ROUND_RIGHT), 1);
    }

    /// A rollback target finishing at its start accepts the step back as a post quest.
    #[test]
    fn a_step_its_start_rolls_back_is_not_accepted_again_as_a_post_quest_in_the_same_drain() {
        let mut harness = Harness::new();
        real_handlers_in_scene(&mut harness, SceneId(3));
        let player = harness.player;
        let mut book = harness.world.get_mut::<QuestBook>(player).unwrap();
        book.global_vars.insert(BOUNCE_VAR, 1);

        harness.push(accept_op(BOUNCE_BACK, AcceptSource::Cond));

        assert_eq!(live(&harness, BOUNCE_BACK), Some(QuestState::Finished));
        assert_eq!(live(&harness, BOUNCE_STEP), None);
        assert_eq!(fails_of(&harness, BOUNCE_STEP), 1);
    }

    /// 8011: the retry fires on a finished transfer as well as on a scene entry.
    #[test]
    fn a_finished_transfer_accepts_a_step_refused_for_its_start_rollback_once_its_start_holds() {
        let mut harness = leave_scene_harness(SceneId(3));
        harness.push(QuestOp::Finish { quest: LEAVE_ENTRANCE });
        assert_eq!(live(&harness, LEAVE_ROOM), None);
        stand_in(&mut harness, LEAVE_ROOM_SCENE);

        trigger(
            &mut harness.world,
            harness.player,
            QuestTrigger::TransferFinished { scene_id: LEAVE_ROOM_SCENE },
        );
        harness.settle();

        assert_eq!(live(&harness, LEAVE_ROOM), Some(QuestState::Unfinished));
        assert_eq!(fails_of(&harness, LEAVE_ROOM), 1);
    }

    #[test]
    fn a_scene_entry_leaves_a_refused_step_of_a_finished_main_alone() {
        let mut harness = leave_scene_harness(SceneId(3));
        harness.push(QuestOp::Finish { quest: LEAVE_ENTRANCE });
        harness.push(QuestOp::FinishParent { main: LEAVE_MAIN });
        assert!(harness.book().parent(LEAVE_MAIN).is_some());

        enter(&mut harness, LEAVE_ROOM_SCENE, Entered::Other);

        assert_eq!(live(&harness, LEAVE_ROOM), None);
    }

    #[test]
    fn login_rolls_a_parent_back_to_its_last_live_rewind_step() {
        let mut harness = Harness::new();
        harness.push(accept_op(REWIND, AcceptSource::Cond));
        harness.push(QuestOp::Finish { quest: REWIND });
        assert!(harness.book().quest(REWIND_NEXT).is_some());
        harness.sent();

        harness.login();

        let book = harness.book();
        assert!(book.quest(REWIND_NEXT).is_none());
        assert_eq!(book.quest(REWIND).unwrap().state, QuestState::Unfinished);
        assert!(deleted(&harness.sent()).is_empty());
    }

    /// How a login registers a live step's dynamic groups again: there is no spawn-time redo.
    #[test]
    fn login_runs_the_begin_exec_of_the_live_rewind_step_again() {
        let mut harness = Harness::new();
        harness.push(accept_op(REWIND, AcceptSource::Cond));
        assert_eq!(harness.book().global_vars.get(&9001), Some(&7));
        let player = harness.player;
        let mut book = harness.world.get_mut::<QuestBook>(player).unwrap();
        book.global_vars.insert(9001, 0);

        harness.login();

        let book = harness.book();
        assert_eq!(book.global_vars.get(&9001), Some(&7));
        assert_eq!(book.quest(REWIND).unwrap().state, QuestState::Unfinished);
    }

    /// `REWIND` finished and `REWIND_NEXT` gone from the book, as 39401 (it has a begin exec).
    fn finished_rewind_save() -> Harness {
        let mut harness = Harness::new();
        harness.push(accept_op(REWIND, AcceptSource::Cond));
        harness.push(QuestOp::Finish { quest: REWIND });
        let player = harness.player;
        let mut book = harness.world.get_mut::<QuestBook>(player).unwrap();
        book.quests.remove(&REWIND_NEXT);
        harness.clear_events();

        harness
    }

    /// 39404's save: the rewind entrance finished, its conds gone, the step after it not live.
    #[test]
    fn login_drops_a_rewind_step_whose_conds_no_longer_hold_before_accepting_its_next() {
        let mut harness = finished_rewind_save();
        harness.handlers(TestHandlers::Refuse);

        harness.login();

        let book = harness.book();
        assert!(book.quest(REWIND).is_none());
        assert!(book.quest(REWIND_NEXT).is_none());
    }

    #[test]
    fn the_login_rollback_runs_before_the_login_accepts() {
        let mut harness = finished_rewind_save();

        harness.login();

        let book = harness.book();
        assert_eq!(book.quest(REWIND).unwrap().state, QuestState::Unfinished);
        assert!(book.quest(REWIND_NEXT).is_none());
        let states = harness.quest_states();
        assert!(states.iter().all(|&(quest, _)| quest != REWIND_NEXT));
    }

    /// 800308's save: finished, no begin exec, nothing live after it.
    #[test]
    fn a_finished_rewind_step_with_no_begin_exec_stays_finished_through_a_relog() {
        let mut harness = rollback_harness();
        let player = harness.player;
        let mut book = harness.world.get_mut::<QuestBook>(player).unwrap();
        book.quests.remove(&ROLLBACK_FIGHT);
        let saved = to_bin(harness.book());
        let book = from_bin(saved, harness.data().quest()).unwrap();
        harness.world.entity_mut(player).insert(book);
        harness.clear_events();

        harness.login();

        let accepted_again = (ROLLBACK_ENTRANCE, QuestState::Unstarted);
        let state = live(&harness, ROLLBACK_ENTRANCE);
        assert_eq!(state, Some(QuestState::Finished));
        assert!(!harness.quest_states().contains(&accepted_again));
    }

    #[test]
    fn a_step_that_fails_on_a_var_its_rollback_keeps_stops_going_round() {
        let mut harness = Harness::new();
        harness
            .world
            .insert_resource(Handlers { conds: CONDS, contents: CONTENTS, execs: EXECS });
        let player = harness.player;
        let mut book = harness.world.get_mut::<QuestBook>(player).unwrap();
        book.global_vars.insert(SPIN_VAR, 1);
        harness.push(accept_op(SPIN_BACK, AcceptSource::Cond));
        assert_eq!(live(&harness, SPIN_STEP), Some(QuestState::Unfinished));

        let write = VarWrite { index: 0, value: 2, op: VarOp::Set };
        write_quest_vars(&mut harness.world, player, SPIN_MAIN, &[write]).unwrap();

        assert_eq!(live(&harness, SPIN_BACK), Some(QuestState::Unfinished));
        assert_eq!(live(&harness, SPIN_STEP), None);
    }

    /// 77191's loop: a later step's rollback runs again after the first round removed it.
    #[test]
    fn an_in_play_rollback_accepts_a_finished_target_with_nothing_after_it_again() {
        let mut harness = rollback_harness();
        let player = harness.player;
        let mut book = harness.world.get_mut::<QuestBook>(player).unwrap();
        book.quests.remove(&ROLLBACK_FIGHT);
        let mode = RewindMove::Instant;

        harness.push(QuestOp::RollbackParent { main: ROLLBACK_MAIN, to: ROLLBACK_ENTRANCE, mode });

        let state = live(&harness, ROLLBACK_ENTRANCE);
        assert_eq!(state, Some(QuestState::Unfinished));
    }

    /// A pack update can change a step's accept conds under a player who is on it.
    #[test]
    fn a_login_keeps_a_running_rewind_step_whose_accept_conds_fail_now() {
        let mut harness = Harness::new();
        harness.push(accept_op(REWIND, AcceptSource::Cond));
        harness.handlers(TestHandlers::Refuse);
        let player = harness.player;
        let mut book = harness.world.get_mut::<QuestBook>(player).unwrap();
        book.global_vars.insert(9001, 0);

        harness.login();

        assert_eq!(live(&harness, REWIND), Some(QuestState::Unfinished));
        let begun = harness.book().global_vars.get(&9001);
        assert_eq!(begun, Some(&7), "its begin exec runs all the same");
    }

    #[test]
    fn a_login_goes_back_to_a_refused_rewind_step_while_a_step_after_it_runs() {
        let mut harness = Harness::new();
        harness.push(accept_op(REWIND, AcceptSource::Cond));
        harness.push(QuestOp::Finish { quest: REWIND });
        assert_eq!(live(&harness, REWIND_NEXT), Some(QuestState::Unfinished));
        harness.handlers(TestHandlers::Refuse);

        harness.login();

        assert_eq!(live(&harness, REWIND), Some(QuestState::Unfinished));
        assert_eq!(live(&harness, REWIND_NEXT), None);
    }

    #[test]
    fn a_login_accepts_a_gm_accepted_rewind_step_again_while_its_accept_conds_hold() {
        let mut harness = Harness::new();
        harness.push(accept_op(REWIND, AcceptSource::Gm));
        harness.clear_events();

        harness.login();

        let state = harness.book().quest(REWIND).map(|quest| quest.state);
        let accepted_again = (REWIND, QuestState::Unstarted);
        assert_eq!(state, Some(QuestState::Unfinished));
        assert!(harness.quest_states().contains(&accepted_again));
    }

    #[test]
    fn login_leaves_a_parent_with_no_live_rewind_step_alone() {
        let mut harness = Harness::new();
        harness.handlers(TestHandlers::Refuse);
        harness.push(accept_op(REWIND_NEXT, AcceptSource::Gm));

        harness.login();

        let book = harness.book();
        assert!(book.quest(REWIND).is_none());
        assert!(book.quest(REWIND_NEXT).is_some());
    }

    #[test]
    fn clearing_a_parent_removes_its_steps_and_accepts_its_entrance_again() {
        let mut harness = Harness::with_live_quest();
        harness.push(QuestOp::Finish { quest: QUEST });
        harness.sent();
        let (world, player) = (&mut harness.world, harness.player);

        crate::api::clear_parent(world, player, MAIN).unwrap();
        harness.settle();

        let book = harness.book();
        assert!(book.quest(NEXT).is_none());
        assert_eq!(book.quest(QUEST).unwrap().state, QuestState::Unfinished);
        let mut gone = deleted(&harness.sent());
        gone.sort_unstable();
        assert_eq!(gone, [QUEST.0, NEXT.0]);
    }

    #[test]
    fn clearing_a_main_needs_only_its_row_not_a_live_parent() {
        let mut harness = Harness::new();
        let (world, player) = (&mut harness.world, harness.player);

        let idle = crate::api::clear_parent(world, player, SINGLE);
        let missing = crate::api::clear_parent(world, player, MainQuestId(999));

        assert_eq!(idle, Ok(()));
        assert_eq!(missing, Err(Retcode::QUEST_NOT_EXIST));
    }

    #[test]
    fn clearing_a_finished_parent_tells_the_client_its_child_states_are_gone() {
        let mut harness = Harness::with_finished_parent();
        let (world, player) = (&mut harness.world, harness.player);

        crate::api::clear_parent(world, player, MAIN).unwrap();
        harness.settle();

        assert_eq!(
            harness.book().quest(QUEST).unwrap().state,
            QuestState::Unfinished
        );
        let sent = harness.sent();
        assert_eq!(
            kinds(&sent)[0],
            MessageKind::FinishedParentQuestUpdateNotify
        );
        let parents: Vec<wire::FinishedParentQuestUpdateNotify> = of(&sent);
        let parent = &parents[0].parent_quest_list[0];
        assert_eq!(parent.parent_quest_id, MAIN.0);
        assert!(parent.child_quest_list.is_empty());
    }

    #[test]
    fn rollback_refuses_a_target_that_is_not_a_rewind_step() {
        let mut harness = Harness::with_live_quest();
        harness.push(QuestOp::Finish { quest: QUEST });
        harness.sent();

        harness.push(QuestOp::RollbackParent { main: MAIN, to: NEXT, mode: RewindMove::Instant });

        assert!(harness.sent().is_empty());
        assert!(harness.book().quest(NEXT).is_some());
    }

    #[test]
    fn rollback_to_a_step_never_accepted_only_removes_the_live_steps() {
        let mut harness = Harness::new();
        harness.handlers(TestHandlers::Refuse);
        harness.push(accept_op(REWIND_NEXT, AcceptSource::Gm));
        harness.sent();
        harness.clear_events();

        harness.push(QuestOp::RollbackParent {
            main: REWIND_MAIN,
            to: REWIND,
            mode: RewindMove::Instant,
        });

        let book = harness.book();
        assert!(book.quest(REWIND).is_none() && book.quest(REWIND_NEXT).is_none());
        assert_eq!(deleted(&harness.sent()), [REWIND_NEXT.0]);
        assert!(harness.quest_states().is_empty());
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
            mode: RewindMove::Instant,
        });

        assert!(harness.sent().is_empty());
        assert!(harness.quest_states().is_empty());
    }

    /// `REWIND` finished, so `REWIND_NEXT` is live, with packets and events dropped.
    fn rewind_ready(harness: &mut Harness) {
        harness.push(accept_op(REWIND, AcceptSource::Cond));
        harness.push(QuestOp::Finish { quest: REWIND });
        harness.sent();
        harness.clear_events();
    }

    fn rollback_to_rewind(harness: &mut Harness, mode: RewindMove) {
        harness.push(QuestOp::RollbackParent { main: REWIND_MAIN, to: REWIND, mode });
    }

    fn rewind_avatar(scene_id: u32, offline_dungeon_id: u32) -> QuestScript {
        let point = ScriptPoint {
            scene_id: SceneId(scene_id),
            name: "Q905Player".into(),
            placed: None,
        };
        let avatar = AvatarScript {
            point,
            offline_dungeon_id: DungeonId(offline_dungeon_id),
        };

        QuestScript { avatar: Some(avatar), ..QuestScript::default() }
    }

    fn rewind_transfer(scene_id: u32) -> String {
        let transfer = TransferPlayer {
            uid: UID,
            dest: TransferDest::Position {
                scene_id: SceneId(scene_id),
                pos: PLACED.pos,
                rot: PLACED.rot,
            },
            reason: TransferReason::Quest,
        };
        format!("{transfer:?}")
    }

    fn pending(harness: &Harness) -> Option<PendingRewindMove> {
        harness
            .world
            .get::<PendingRewindMove>(harness.player)
            .copied()
    }

    #[test]
    fn rollback_restores_the_rewind_vars_keeping_the_negative_ones() {
        let mut harness = Harness::new();
        let vars = QuestScript {
            quest_var: vec![2, -1, 4],
            ..QuestScript::default()
        };

        harness.rewind_script(REWIND_MAIN, REWIND, vars);
        rewind_ready(&mut harness);
        let mut book = harness.world.get_mut::<QuestBook>(harness.player).unwrap();
        let parent = book.parents.get_mut(&REWIND_MAIN).unwrap();
        parent.quest_vars[..3].copy_from_slice(&[5, 6, 7]);
        let seq = parent.quest_var_seq;

        rollback_to_rewind(&mut harness, RewindMove::Instant);

        let parent = harness.book().parent(REWIND_MAIN).unwrap();
        assert_eq!(parent.quest_vars[..4], [2, 6, 4, 0]);
        assert_eq!(parent.quest_var_seq, seq + 1);
        let sent = kinds(&harness.sent());
        assert_eq!(sent[0], MessageKind::QuestUpdateQuestVarNotify);
        assert_eq!(sent[1], MessageKind::QuestDelNotify);
    }

    #[test]
    fn rollback_without_rewind_vars_moves_no_sequence() {
        let mut harness = Harness::new();
        rewind_ready(&mut harness);
        let seq = harness.book().parent(REWIND_MAIN).unwrap().quest_var_seq;

        rollback_to_rewind(&mut harness, RewindMove::Instant);

        assert_eq!(
            harness.book().parent(REWIND_MAIN).unwrap().quest_var_seq,
            seq
        );
        let sent = kinds(&harness.sent());
        assert!(!sent.contains(&MessageKind::QuestUpdateQuestVarNotify));
        assert!(harness.intents().is_empty());
    }

    #[test]
    fn an_instant_rollback_moves_the_player_to_the_rewind_avatar_point() {
        let mut harness = Harness::new();
        harness.rewind_script(REWIND_MAIN, REWIND, rewind_avatar(3, 0));
        rewind_ready(&mut harness);

        rollback_to_rewind(&mut harness, RewindMove::Instant);

        assert_eq!(harness.intents(), [rewind_transfer(3)]);
        assert_eq!(pending(&harness), None);
    }

    #[test]
    fn a_deferred_rollback_keeps_the_first_pending_move() {
        let mut harness = Harness::new();
        harness.rewind_script(REWIND_MAIN, REWIND, rewind_avatar(3, 0));
        rewind_ready(&mut harness);

        rollback_to_rewind(&mut harness, RewindMove::Deferred);
        harness.rewind_script(REWIND_MAIN, REWIND, rewind_avatar(1080, 0));
        rollback_to_rewind(&mut harness, RewindMove::Deferred);

        let first = PendingRewindMove {
            scene_id: SceneId(3),
            pos: PLACED.pos,
            rot: PLACED.rot,
        };

        assert_eq!(pending(&harness), Some(first));
        assert!(harness.intents().is_empty());
        assert_eq!(
            take_rewind_move(&mut harness.world, harness.player),
            Some(first)
        );
        assert_eq!(pending(&harness), None);
    }

    #[test]
    fn a_dungeon_rewind_point_moves_only_inside_its_offline_dungeon() {
        let mut harness = Harness::new();
        harness.rewind_script(REWIND_MAIN, REWIND, rewind_avatar(20299, 0));
        rewind_ready(&mut harness);
        rollback_to_rewind(&mut harness, RewindMove::Instant);
        assert!(harness.intents().is_empty());

        harness.rewind_script(REWIND_MAIN, REWIND, rewind_avatar(20299, 7));
        rollback_to_rewind(&mut harness, RewindMove::Instant);
        assert!(harness.intents().is_empty());

        harness.world.insert_resource(WorldReads {
            cur_dungeon: |_, _| Some(DungeonId(7)),
            location: |_, _| Some((SceneId(20299), Vec3::ZERO)),
            ..WorldReads::default()
        });

        rollback_to_rewind(&mut harness, RewindMove::Instant);
        assert_eq!(harness.intents(), [rewind_transfer(20299)]);
    }

    #[test]
    fn a_rollback_to_an_unstarted_target_restores_nothing() {
        let mut harness = Harness::new();
        let mut script = rewind_avatar(3, 0);
        script.quest_var = vec![2];
        harness.rewind_script(REWIND_MAIN, REWIND, script);
        harness.handlers(TestHandlers::Refuse);
        harness.push(accept_op(REWIND_NEXT, AcceptSource::Gm));
        assert!(harness.book().quest(REWIND).is_none());
        harness.sent();
        harness.clear_events();
        let seq = harness.book().parent(REWIND_MAIN).unwrap().quest_var_seq;

        rollback_to_rewind(&mut harness, RewindMove::Instant);

        assert_eq!(
            harness.book().parent(REWIND_MAIN).unwrap().quest_var_seq,
            seq
        );
        assert_eq!(
            harness.book().parent(REWIND_MAIN).unwrap().quest_var_seq,
            seq
        );
        assert!(harness.intents().is_empty());
        assert_eq!(pending(&harness), None);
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
        assert!(book.quest(FORCED_SIDE).is_none());
    }

    #[test]
    fn a_single_mode_only_step_waits_for_a_login_outside_co_op_to_refresh() {
        let mut harness = Harness::new();
        harness.push(accept_op(HELD_REFRESH_QUEST, AcceptSource::Gm));
        harness.push(accept_op(FREE_REFRESH_QUEST, AcceptSource::Gm));
        harness.set_players(2);
        crate::vars::set_global_var(&mut harness.world, harness.player, REFRESH_VAR, 3);
        let state =
            |harness: &Harness, quest| crate::api::state(&harness.world, harness.player, quest);

        harness.login();
        let in_co_op = (
            state(&harness, HELD_REFRESH_QUEST),
            state(&harness, FREE_REFRESH_QUEST),
        );
        harness.set_players(1);
        harness.login();

        assert_eq!(in_co_op, (QuestState::Unfinished, QuestState::Finished));
        assert_eq!(state(&harness, HELD_REFRESH_QUEST), QuestState::Finished);
    }

    #[test]
    fn login_tries_only_the_entrances_of_a_main_with_no_parent() {
        let mut harness = Harness::new();

        harness.login();

        let book = harness.book();
        assert!(book.quest(ENTRANCE).is_none());
        assert!(book.quest(MIDDLE).is_none());
    }

    #[test]
    fn the_login_refresh_sends_no_quest_packets() {
        let mut harness = Harness::new();

        harness.login();

        assert!(harness.book().quest(REWIND).is_some());
        let sent = kinds(&harness.sent());
        let quiet = [
            MessageKind::QuestListUpdateNotify,
            MessageKind::QuestGlobalVarNotify,
            MessageKind::ChapterStateNotify,
            MessageKind::FinishedParentQuestUpdateNotify,
        ];
        assert!(sent.iter().all(|kind| !quiet.contains(kind)), "{sent:?}");
    }

    #[test]
    fn a_running_plain_or_room_range_quest_is_one_to_arm_again() {
        let mut harness = Harness::new();
        let ranged = |harness: &Harness| ranged_quests(harness.data().quest(), harness.book());

        for quest in [QUEST, ROOM_QUEST, RANGE_QUEST] {
            harness.push(QuestOp::Accept { quest, source: AcceptSource::Gm, gate: Gate::Skip });
        }

        assert_eq!(ranged(&harness), [ROOM_QUEST, RANGE_QUEST]);

        harness.push(QuestOp::Fail { quest: RANGE_QUEST });

        assert_eq!(ranged(&harness), [ROOM_QUEST]);
    }
}
