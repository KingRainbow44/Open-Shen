//! The Secret Tsarist Assignments: one quest of the Tsaritsa's a week, part after part.

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::DailyRules;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_proto::game as wire;
use open_shen_protobuf::Message;
use open_shen_resources::{AssignmentRow, QuestCond, QuestCondType, QuestTables, ResourcePack};
use open_shen_types::MainQuestId;

use crate::cond::CondCx;
use crate::event::{ParentQuestStateChanged, QuestGlobalVarChanged};
use crate::proto::AssignmentsBin;
use crate::state::ParentQuestState;
use crate::vars::quest_global_var;
use crate::{api, notify, tables, trigger};

type LockReason = wire::reputation_snez_info::LockReason;

pub const ASSIGNMENTS: PersistEntry = PersistEntry {
    tag: "player-quest/assignments",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<NextAssignment>(cx),
    save,
    load,
};

/// Unix seconds, set as an assignment finishes.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
struct NextAssignment(u32);

/// What the page shows, as last sent.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
struct Board {
    stage: u32,
    /// The assignment the player may take or is on, 0 for none.
    current: u32,
    finished: Vec<u32>,
    next_refresh: u32,
    lock: LockReason,
}

fn save(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let next = cx
        .root()
        .get::<NextAssignment>()
        .copied()
        .unwrap_or_default();
    let bin = AssignmentsBin { next_refresh_secs: next.0, ..Default::default() };
    bin.encode(out);

    Ok(())
}

fn load(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let bin = AssignmentsBin::decode(bytes)?;
    let root = cx.root();
    cx.world()
        .entity_mut(root)
        .insert(NextAssignment(bin.next_refresh_secs));

    Ok(())
}

fn now_secs(world: &World) -> u32 {
    let now = world.resource::<WallClock>().now();
    u32::try_from(now.0 / 1000).unwrap_or(u32::MAX)
}

/// The policy's next refresh from now, which is now without one.
fn refresh_after_now(world: &World, data: &ResourcePack) -> u32 {
    let now = now_secs(world);
    let zone = world
        .get_resource::<DailyRules>()
        .copied()
        .unwrap_or_default()
        .timezone;
    let policy = data
        .scene()
        .refresh_policies
        .get(data.quest().assignments.rules.refresh_id);
    let next = policy.and_then(|policy| policy.next_refresh(i64::from(now), zone));

    next.and_then(|next| u32::try_from(next).ok())
        .unwrap_or(now)
}

fn main_of(quests: &QuestTables, row: &AssignmentRow) -> Option<MainQuestId> {
    Some(quests.subs.get(row.start_quest_id)?.main)
}

fn main_state(
    world: &World,
    player: Entity,
    quests: &QuestTables,
    id: u32,
) -> Option<ParentQuestState> {
    let row = quests.assignments.quests.get(id)?;
    api::parent_state(world, player, main_of(quests, row)?)
}

fn board(world: &World, player: Entity) -> Board {
    let data = tables(world);
    let rows = &data.quest().assignments;
    let is = |id, state| main_state(world, player, data.quest(), id) == Some(state);
    let var_is_set = |var| var != 0 && quest_global_var(world, player, var) != 0;

    let assignments = || {
        rows.stages
            .iter()
            .flat_map(|stage| stage.assignments.iter().map(move |id| (stage, *id)))
    };
    let finished: Vec<u32> = assignments()
        .map(|(_, id)| id)
        .filter(|id| is(*id, ParentQuestState::Finished))
        .collect();
    let left = || assignments().filter(|(_, id)| !finished.contains(id));
    // An older save may have a later one under way.
    let under_way = left().find(|(_, id)| is(*id, ParentQuestState::None));

    let Some((stage, id)) = under_way.or_else(|| left().next()) else {
        let last = rows.stages.iter().map(|stage| stage.stage_id).max();
        return Board {
            stage: last.map_or(0, |last| last + 1),
            finished,
            lock: LockReason::LOCK_REASON_NO_AVAILABLE_TASK,
            ..Board::default()
        };
    };

    let away = var_is_set(rows.rules.leave_var) && !var_is_set(rows.rules.back_var);
    let lock = if away {
        LockReason::LOCK_REASON_DAMESELETTE_LEAVE
    } else if stage.open_var != 0 && !var_is_set(stage.open_var) {
        LockReason::LOCK_REASON_NO_AVAILABLE_TASK
    } else {
        LockReason::LOCK_REASON_NONE
    };

    let next = world.get::<NextAssignment>(player).copied();
    // A clock set back must not leave more than the usual wait.
    let next_refresh = next
        .unwrap_or_default()
        .0
        .min(refresh_after_now(world, &data));
    let waits = under_way.is_none() && now_secs(world) < next_refresh;
    let given = lock == LockReason::LOCK_REASON_NONE && !waits;

    Board {
        stage: stage.stage_id,
        current: if given { id } else { 0 },
        finished,
        next_refresh: if waits { next_refresh } else { 0 },
        lock,
    }
}

/// `params[0]` is the assignment, which holds while the player may take it or is on it.
pub(crate) fn is_given(cx: &CondCx, cond: &QuestCond) -> bool {
    let Some(id) = cond.params.first().and_then(|id| u32::try_from(*id).ok()) else {
        return false;
    };
    let data = tables(cx.world);
    let state = main_state(cx.world, cx.player, data.quest(), id);
    let under_way = state == Some(ParentQuestState::None);

    under_way || (id != 0 && board(cx.world, cx.player).current == id)
}

pub(crate) fn notify(world: &mut World, player: Entity) {
    let Some(uid) = notify::uid(world, player) else {
        return;
    };
    if tables(world).quest().assignments.quests.is_empty() {
        return;
    }

    let board = board(world, player);
    let info = wire::ReputationSnezInfo {
        uid: uid.0,
        current_stage_id: board.stage,
        current_task_id: board.current,
        finished_task_id_list: board.finished.clone(),
        next_refresh_time: board.next_refresh,
        lock_reason: board.lock,
        ..Default::default()
    };
    world.entity_mut(player).insert(board);

    let notify = wire::ReputationSnezInfoNotify { info: Some(info), ..Default::default() };
    send(world, Recipient::Player(uid), notify);
}

/// Tells a changed page and starts the assignment that became free.
fn refresh(world: &mut World, player: Entity) {
    if world.get::<Board>(player) == Some(&board(world, player)) {
        return;
    }

    notify(world, player);
    trigger::accept_by_cond(world, player, QuestCondType::ReputationSnezTaskActive, None);
}

/// The burst sends the page, a week that turned offline still brings its quest.
pub(crate) fn on_login(world: &mut World, player: Entity) {
    trigger::accept_by_cond(world, player, QuestCondType::ReputationSnezTaskActive, None);
}

pub(crate) fn on_player_event(world: &mut World, event: &PlayerEvent) {
    if matches!(event.kind, PlayerEventKind::DailyRefresh { .. }) {
        refresh(world, event.player);
    }
}

pub(crate) fn on_parent_quest_changed(world: &mut World, event: &ParentQuestStateChanged) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let data = tables(world);
    let quests = data.quest();
    let mut rows = quests.assignments.quests.iter();
    if !rows.any(|row| main_of(quests, row) == Some(event.main_id)) {
        return;
    }

    if event.state == ParentQuestState::Finished {
        let next = refresh_after_now(world, &data);
        world.entity_mut(player).insert(NextAssignment(next));
    }
    refresh(world, player);
}

pub(crate) fn on_global_var_changed(world: &mut World, event: &QuestGlobalVarChanged) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let data = tables(world);
    let rows = &data.quest().assignments;
    let opens_part = rows.stages.iter().any(|stage| stage.open_var == event.key);
    if opens_part || [rows.rules.leave_var, rows.rules.back_var].contains(&event.key) {
        refresh(world, player);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::QuestOp;
    use crate::testing::{
        ASSIGNMENT_AWAY, ASSIGNMENT_BACK, ASSIGNMENT_PART, ASSIGNMENTS_IN_ORDER, Harness, of,
    };
    use crate::vars::set_global_var;

    /// Monday 2026-11-23, 04:00 UTC, the first weekly refresh after `NOW`.
    const NEXT_WEEK: u32 = 1_795_406_400;
    const WEEK: u32 = 604_800;

    fn info(harness: &mut Harness) -> wire::ReputationSnezInfo {
        let mut sent: Vec<wire::ReputationSnezInfoNotify> = of(&harness.sent());
        sent.pop().unwrap().info.unwrap()
    }

    fn page(harness: &mut Harness) -> wire::ReputationSnezInfo {
        harness.sent();
        notify(&mut harness.world, harness.player);
        info(harness)
    }

    fn is_live(harness: &Harness, nth: usize) -> bool {
        harness.book().quest(ASSIGNMENTS_IN_ORDER[nth].1).is_some()
    }

    fn finish(harness: &mut Harness, nth: usize) {
        harness.push(QuestOp::Finish { quest: ASSIGNMENTS_IN_ORDER[nth].1 });
    }

    fn turn_day_at(harness: &mut Harness, secs: u32) {
        let at = open_shen_types::UnixMillis(u64::from(secs) * 1000);
        harness.world.resource_mut::<WallClock>().set(at);
        refresh(&mut harness.world, harness.player);
        harness.settle();
    }

    fn set_var(harness: &mut Harness, var: u32) {
        set_global_var(&mut harness.world, harness.player, var, 1);
        harness.settle();
    }

    #[test]
    fn the_first_assignment_is_there_at_once_and_the_second_is_not() {
        let mut harness = Harness::new();
        harness.login();

        let page = page(&mut harness);

        assert!(is_live(&harness, 0) && !is_live(&harness, 1));
        assert_eq!((page.current_stage_id, page.current_task_id), (1, 101));
        assert_eq!(page.lock_reason, LockReason::LOCK_REASON_NONE);
        assert_ne!(page.uid, 0);
    }

    #[test]
    fn a_finished_assignment_brings_the_next_one_with_the_new_week() {
        let mut harness = Harness::new();
        harness.login();
        finish(&mut harness, 0);

        let waiting = info(&mut harness);
        assert_eq!(waiting.finished_task_id_list, [101]);
        assert_eq!(
            (waiting.current_task_id, waiting.next_refresh_time),
            (0, NEXT_WEEK)
        );

        turn_day_at(&mut harness, NEXT_WEEK - 1);
        assert!(!is_live(&harness, 1));
        turn_day_at(&mut harness, NEXT_WEEK);
        assert!(is_live(&harness, 1));
        assert_eq!(info(&mut harness).current_task_id, 102);
    }

    #[test]
    fn a_week_that_turned_offline_brings_its_assignment_at_the_login() {
        let mut harness = Harness::new();
        harness.login();
        finish(&mut harness, 0);
        let at = open_shen_types::UnixMillis(u64::from(NEXT_WEEK) * 1000);
        harness.world.resource_mut::<WallClock>().set(at);

        harness.login();

        assert!(is_live(&harness, 1));
    }

    #[test]
    fn a_part_waits_for_its_story_and_opens_without_a_new_week() {
        let mut harness = Harness::new();
        harness.login();
        finish(&mut harness, 0);
        turn_day_at(&mut harness, NEXT_WEEK);
        finish(&mut harness, 1);
        turn_day_at(&mut harness, NEXT_WEEK + WEEK);

        let shut = page(&mut harness);
        assert_eq!(shut.lock_reason, LockReason::LOCK_REASON_NO_AVAILABLE_TASK);
        assert_eq!((shut.current_stage_id, shut.current_task_id), (2, 0));

        set_var(&mut harness, ASSIGNMENT_PART);
        assert!(is_live(&harness, 2));
    }

    #[test]
    fn nothing_is_given_while_the_envoy_is_away() {
        let mut harness = Harness::new();
        harness.login();
        finish(&mut harness, 0);
        set_var(&mut harness, ASSIGNMENT_AWAY);
        turn_day_at(&mut harness, NEXT_WEEK);

        let away = page(&mut harness);
        assert_eq!(away.lock_reason, LockReason::LOCK_REASON_DAMESELETTE_LEAVE);
        assert!(!is_live(&harness, 1));

        set_var(&mut harness, ASSIGNMENT_BACK);
        assert!(is_live(&harness, 1));
    }

    #[test]
    fn the_last_assignment_leaves_a_page_with_every_part_behind() {
        let mut harness = Harness::new();
        harness.login();
        set_var(&mut harness, ASSIGNMENT_PART);
        for nth in 0..3 {
            finish(&mut harness, nth);
            turn_day_at(&mut harness, NEXT_WEEK + WEEK * nth as u32);
        }

        let page = page(&mut harness);

        assert_eq!(page.finished_task_id_list, [101, 102, 107]);
        assert_eq!((page.current_stage_id, page.current_task_id), (3, 0));
        assert_eq!(page.lock_reason, LockReason::LOCK_REASON_NO_AVAILABLE_TASK);
    }

    #[test]
    fn a_clock_set_back_leaves_no_more_than_the_usual_wait() {
        let mut harness = Harness::new();
        harness.login();
        let next = NextAssignment(NEXT_WEEK + 10 * WEEK);
        finish(&mut harness, 0);
        harness.world.entity_mut(harness.player).insert(next);

        assert_eq!(page(&mut harness).next_refresh_time, NEXT_WEEK);
    }
}
