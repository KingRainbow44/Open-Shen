//! The handbook, official `PlayerInvestigationComp`: chapters, target watchers, the enemy list.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::FirstLoginToday;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_player_core::item::ActionReason;
use open_shen_player_watcher::{
    WatcherConfig, WatcherId, WatcherKind, WatcherProgressed, WatcherStatus,
};
use open_shen_proto::game::{
    ActionReasonType, Investigation, InvestigationMonster, InvestigationQuestDailyNotify,
    InvestigationReadQuestDailyNotify, InvestigationTarget, MarkTargetInvestigationMonsterNotify,
    PlayerInvestigationAllInfoNotify, PlayerInvestigationNotify, PlayerInvestigationTargetNotify,
    TakeInvestigationRewardReq, TakeInvestigationRewardRsp, TakeInvestigationTargetRewardReq,
    TakeInvestigationTargetRewardRsp, investigation, investigation_monster, investigation_target,
};
use open_shen_resources::{
    ExplorationTables, InvestigationMonsterRow, InvestigationRow, InvestigationTargetRow,
    MapMarkConditionType, MapMarkCreateType,
};
use open_shen_types::{GroupId, ItemLimitType, MonsterId, Retcode, SceneId};
use tracing::debug;

use crate::{conds, open_state, reward, send_to};

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct Investigations {
    /// Open chapters by `InvestigationConfigData` id.
    pub chapters: BTreeMap<u32, ChapterRecord>,
    pub targets_finished: BTreeSet<u32>,
    pub targets_rewarded: BTreeSet<u32>,
    /// Official `quest_daily_notify_today_ack_`: the client read today's daily notify.
    pub daily_notify_read: bool,
}

/// Runtime only: set by the first scene entry; open state changes before it send no notify.
#[derive(Component, Clone, Copy, Debug)]
struct DailyNotifyReady;

/// Runtime only: the login's own daily refresh is still queued, official `onLoginDailyRefresh`.
#[derive(Component, Clone, Copy, Debug)]
struct LoginRefreshQueued;

/// `progress` counts the chapter's target rewards taken, not its finished targets, as official.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChapterRecord {
    pub progress: u32,
    pub reward_taken: bool,
}

/// Wire values of both `Investigation.State` and `InvestigationTarget.State`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Invalid = 0,
    InProgress = 1,
    Complete = 2,
    RewardTaken = 3,
}

/// Runtime only, official `current_tracking_info_`: the enemy the map tracks.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrackedMonster {
    pub id: u32,
    pub scene_id: SceneId,
    pub group_id: GroupId,
    pub monster_id: MonsterId,
}

fn tables(world: &World) -> std::sync::Arc<open_shen_resources::ResourcePack> {
    world.resource::<GameData>().0.clone()
}

/// The chapter's live targets; disused rows never count, as official `getInvestigationTargetVec`.
fn chapter_targets(tables: &ExplorationTables, chapter: u32) -> Vec<&InvestigationTargetRow> {
    tables
        .investigation_targets
        .iter()
        .filter(|row| row.investigation_id == chapter && !row.is_disuse)
        .collect()
}

fn chapter_state(tables: &ExplorationTables, chapter: u32, record: ChapterRecord) -> State {
    if !tables.investigations.contains(chapter) {
        return State::Invalid;
    }
    if record.reward_taken {
        return State::RewardTaken;
    }
    let total = chapter_targets(tables, chapter).len() as u32;
    if total > record.progress {
        State::InProgress
    } else {
        State::Complete
    }
}

pub fn chapter(world: &World, player: Entity, chapter: u32) -> State {
    let data = tables(world);
    let record = world
        .get::<Investigations>(player)
        .and_then(|investigations| investigations.chapters.get(&chapter).copied());
    let Some(record) = record else {
        return State::Invalid;
    };

    chapter_state(data.exploration(), chapter, record)
}

fn watcher_id(target: u32) -> WatcherId {
    WatcherId::new(WatcherKind::Investigation, target)
}

/// Official `getTargetStateIgnoreInvestigation`.
fn target_state_alone(world: &World, player: Entity, target: u32) -> State {
    let empty = Investigations::default();
    let records = world.get::<Investigations>(player).unwrap_or(&empty);
    if records.targets_rewarded.contains(&target) {
        State::RewardTaken
    } else if records.targets_finished.contains(&target) {
        State::Complete
    } else if open_shen_player_watcher::progress(world, player, watcher_id(target)).is_some() {
        State::InProgress
    } else {
        State::Invalid
    }
}

/// Official `getInvestigationTargetState`: nothing until the target's chapter is open.
pub fn target(world: &World, player: Entity, target: u32) -> State {
    let data = tables(world);
    let Some(row) = data.exploration().investigation_targets.get(target) else {
        return State::Invalid;
    };
    if chapter(world, player, row.investigation_id) == State::Invalid {
        return State::Invalid;
    }

    target_state_alone(world, player, target)
}

/// Official `openInvestigation` conds: open state, player level, and the previous chapter's reward.
fn can_open(world: &World, player: Entity, row: &InvestigationRow, previous: Option<u32>) -> bool {
    if !open_state::is_open(world, player, &row.unlock_open_state_type) {
        return false;
    }
    let level = world.get::<PlayerLevel>(player).map_or(0, |level| level.0);
    if row.unlock_level != 0 && level < row.unlock_level {
        return false;
    }

    previous.is_none_or(|previous| chapter(world, player, previous) == State::RewardTaken)
}

/// Official `checkOpenInvestigation`; a chapter that opens is announced only when `notify`.
pub(crate) fn check_open(world: &mut World, player: Entity, notify: bool) {
    let data = tables(world);
    let tables = data.exploration();
    let previous: BTreeMap<u32, u32> = tables
        .investigations
        .iter()
        .flat_map(|row| {
            row.next_investigation_id_list
                .iter()
                .map(|next| (*next, row.id))
        })
        .collect();
    let open: BTreeSet<u32> = world
        .get::<Investigations>(player)
        .map(|records| records.chapters.keys().copied().collect())
        .unwrap_or_default();

    let mut opened = Vec::new();
    for row in tables.investigations.iter() {
        if open.contains(&row.id) {
            continue;
        }
        if can_open(world, player, row, previous.get(&row.id).copied()) {
            opened.push(row.id);
        }
    }
    if opened.is_empty() {
        return;
    }

    let mut entity = world.entity_mut(player);
    let mut records = entity.entry::<Investigations>().or_default().into_mut();
    for id in &opened {
        records.chapters.insert(*id, ChapterRecord::default());
    }
    if notify {
        for id in opened {
            notify_chapter(world, player, id);
            let targets = chapter_targets(tables, id)
                .iter()
                .map(|row| row.id)
                .collect();
            notify_targets(world, player, targets);
        }
    }
}

/// Official `refreshAllInvestigation`: every target still to do gets its watcher, open or not.
pub(crate) fn on_login(world: &mut World, player: Entity) {
    check_open(world, player, false);

    let data = tables(world);
    for row in data.exploration().investigation_targets.iter() {
        if row.is_disuse || target_state_alone(world, player, row.id) != State::Invalid {
            continue;
        }
        let config = WatcherConfig::new(&row.trigger_config, row.progress);
        open_shen_player_watcher::add(world, player, watcher_id(row.id), &config);
    }
}

/// Official `onOpenStateChange`, `onPlayerLevelup` and `onDailyRefresh`.
pub(crate) fn on_player_event(world: &mut World, event: &PlayerEvent) {
    match event.kind {
        PlayerEventKind::OpenStateChanged { .. } => {
            check_open(world, event.player, true);
            send_daily_notify(world, event.player);
        }
        PlayerEventKind::LevelUp { .. } => check_open(world, event.player, true),
        PlayerEventKind::DailyRefresh { .. } => on_daily_refresh(world, event.player),
        _ => {}
    }
}

/// Marks the refresh `daily` just ran for this login, the one that must not send.
pub(crate) fn on_spawned(world: &mut World, player: Entity) {
    if world.get::<FirstLoginToday>(player).is_some() {
        world.entity_mut(player).insert(LoginRefreshQueued);
    }
}

/// Official `onDailyRefresh` sends at once, scene or not; `onLoginDailyRefresh` only clears.
fn on_daily_refresh(world: &mut World, player: Entity) {
    if let Some(mut records) = world.get_mut::<Investigations>(player) {
        records.daily_notify_read = false;
    }

    let at_login = world
        .get_entity_mut(player)
        .is_ok_and(|mut entity| entity.take::<LoginRefreshQueued>().is_some());
    if !at_login {
        send_to(world, player, InvestigationQuestDailyNotify::default());
    }
}

/// Official `onEnterScene`: the daily notify, until the client reads it today.
pub fn on_entered_scene(world: &mut World, player: Entity) {
    world.entity_mut(player).insert(DailyNotifyReady);
    send_daily_notify(world, player);
}

/// Official `onInvestigationReadQuestDailyNotify`.
pub(crate) fn on_read_daily_notify(
    world: &mut World,
    ctx: &HandlerCtx,
    _notify: InvestigationReadQuestDailyNotify,
) {
    let mut entity = world.entity_mut(ctx.player);
    entity
        .entry::<Investigations>()
        .or_default()
        .into_mut()
        .daily_notify_read = true;
}

/// Official `sendQuestDailyNotify`, held back until a scene was entered.
fn send_daily_notify(world: &mut World, player: Entity) {
    let read = world
        .get::<Investigations>(player)
        .is_some_and(|records| records.daily_notify_read);
    if read || world.get::<DailyNotifyReady>(player).is_none() {
        return;
    }
    send_to(world, player, InvestigationQuestDailyNotify::default());
}

/// Official `onWatcherProgressUpdate`: a finished target drops its watcher and waits for its claim.
pub(crate) fn on_watcher_progressed(world: &mut World, event: &WatcherProgressed) {
    if event.watcher_id.kind != WatcherKind::Investigation {
        return;
    }
    let target = event.watcher_id.id;
    if !tables(world)
        .exploration()
        .investigation_targets
        .contains(target)
    {
        return;
    }
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };

    if event.status == WatcherStatus::Finished {
        let already = world
            .get::<Investigations>(player)
            .is_some_and(|records| records.targets_finished.contains(&target));
        if already {
            debug!("investigation target {target} finished twice");
            return;
        }
        open_shen_player_watcher::remove(world, player, watcher_id(target));
        let mut entity = world.entity_mut(player);
        let mut records = entity.entry::<Investigations>().or_default().into_mut();
        records.targets_finished.insert(target);
    }
    notify_targets(world, player, vec![target]);
}

fn chapter_to_client(tables: &ExplorationTables, id: u32, record: ChapterRecord) -> Investigation {
    Investigation {
        id,
        state: investigation::State(chapter_state(tables, id, record) as i32),
        progress: record.progress,
        total_progress: chapter_targets(tables, id).len() as u32,
        ..Investigation::default()
    }
}

/// Official `getInvestigationTagetProto`: `quest_id` carries the target id.
fn target_to_client(
    world: &World,
    player: Entity,
    row: &InvestigationTargetRow,
) -> InvestigationTarget {
    let state = target(world, player, row.id);
    let watcher = open_shen_player_watcher::progress(world, player, watcher_id(row.id));
    let progress = match (watcher, state) {
        (Some(watcher), _) => watcher.cur,
        (None, State::Complete | State::RewardTaken) => row.progress,
        (None, _) => 0,
    };

    InvestigationTarget {
        quest_id: row.id,
        investigation_id: row.investigation_id,
        state: investigation_target::State(state as i32),
        progress,
        total_progress: row.progress,
        ..InvestigationTarget::default()
    }
}

fn notify_chapter(world: &mut World, player: Entity, id: u32) {
    let data = tables(world);
    let record = world
        .get::<Investigations>(player)
        .and_then(|records| records.chapters.get(&id).copied())
        .unwrap_or_default();
    let notify = PlayerInvestigationNotify {
        investigation_list: vec![chapter_to_client(data.exploration(), id, record)],
        ..PlayerInvestigationNotify::default()
    };
    send_to(world, player, notify);
}

fn notify_targets(world: &mut World, player: Entity, targets: Vec<u32>) {
    let data = tables(world);
    let rows = data.exploration();
    let investigation_target_list: Vec<_> = targets
        .iter()
        .filter_map(|id| rows.investigation_targets.get(*id))
        .map(|row| target_to_client(world, player, row))
        .collect();
    if investigation_target_list.is_empty() {
        return;
    }

    let notify = PlayerInvestigationTargetNotify {
        investigation_target_list,
        ..PlayerInvestigationTargetNotify::default()
    };
    send_to(world, player, notify);
}

/// Official `notifyAllData`: each open chapter and all its targets.
pub(crate) fn notify_all(world: &mut World, player: Entity) {
    let data = tables(world);
    let tables = data.exploration();
    let chapters = world
        .get::<Investigations>(player)
        .map(|records| records.chapters.clone())
        .unwrap_or_default();

    let mut notify = PlayerInvestigationAllInfoNotify::default();
    for (id, record) in chapters {
        if !tables.investigations.contains(id) {
            continue;
        }
        notify
            .investigation_list
            .push(chapter_to_client(tables, id, record));
        for row in chapter_targets(tables, id) {
            let target = target_to_client(world, player, row);
            notify.investigation_target_list.push(target);
        }
    }
    send_to(world, player, notify);
}

/// Official `takeInvestigationReward`.
fn take_reward(world: &mut World, player: Entity, id: u32) -> Result<(), Retcode> {
    match chapter(world, player, id) {
        State::Invalid => return Err(Retcode::INVESTIGAITON_NOT_IN_PROGRESS),
        State::InProgress => return Err(Retcode::INVESTIGAITON_UNCOMPLETE),
        State::RewardTaken => return Err(Retcode::INVESTIGAITON_REWARD_TAKEN),
        State::Complete => {}
    }
    let data = tables(world);
    let row = data
        .exploration()
        .investigations
        .get(id)
        .ok_or(Retcode::FAIL)?;
    if row.is_reward_empty {
        return Err(Retcode::FAIL);
    }
    let reason = ActionReason::limited(
        ActionReasonType::INVESTIGATION_REWARD,
        ItemLimitType::INVESTIGATION,
    );
    let plan = reward::check(world, player, row.reward_id, reason)?;

    let mut entity = world.entity_mut(player);
    let mut records = entity.entry::<Investigations>().or_default().into_mut();
    records.chapters.entry(id).or_default().reward_taken = true;
    reward::pay(world, player, &plan);
    notify_chapter(world, player, id);
    check_open(world, player, true);

    Ok(())
}

/// The reply carries the retcode only, as official.
pub(crate) fn on_take_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    req: TakeInvestigationRewardReq,
) -> TakeInvestigationRewardRsp {
    let retcode = take_reward(world, ctx.player, req.id)
        .err()
        .unwrap_or_default();

    TakeInvestigationRewardRsp {
        retcode: retcode.0,
        ..TakeInvestigationRewardRsp::default()
    }
}

/// Official `takeInvestigationTargetReward`.
fn take_target_reward(world: &mut World, player: Entity, target_id: u32) -> Result<(), Retcode> {
    if target(world, player, target_id) != State::Complete {
        return Err(Retcode::INVESTIGAITON_TARGET_STATE_ERROR);
    }
    let data = tables(world);
    let row = data
        .exploration()
        .investigation_targets
        .get(target_id)
        .ok_or(Retcode::FAIL)?;
    let reason = ActionReason::limited(
        ActionReasonType::INVESTIGATION_TARGET_REWARD,
        ItemLimitType::INVESTIGATION,
    );
    let plan = reward::check(world, player, row.reward_id, reason)?;

    let chapter_id = row.investigation_id;
    let mut entity = world.entity_mut(player);
    let mut records = entity.entry::<Investigations>().or_default().into_mut();
    records.targets_finished.remove(&target_id);
    records.targets_rewarded.insert(target_id);
    records.chapters.entry(chapter_id).or_default().progress += 1;
    reward::pay(world, player, &plan);
    notify_chapter(world, player, chapter_id);
    notify_targets(world, player, vec![target_id]);

    Ok(())
}

/// `quest_id` names the target; the reply carries the retcode only, as official.
pub(crate) fn on_take_target_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    req: TakeInvestigationTargetRewardReq,
) -> TakeInvestigationTargetRewardRsp {
    let retcode = take_target_reward(world, ctx.player, req.quest_id)
        .err()
        .unwrap_or_default();

    TakeInvestigationTargetRewardRsp {
        retcode: retcode.0,
        ..TakeInvestigationTargetRewardRsp::default()
    }
}

/// What the enemy list may show of one enemy before the world fills in where it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MonsterListing {
    /// Only id, city and lock state.
    Locked(investigation_monster::LockState),
    /// Left out of the reply.
    Hidden,
    /// Located by the world.
    Open,
}

/// Official `getInvestigationMonsterLockState` and the unlock parent quest check after it.
fn lock_state(
    world: &World,
    player: Entity,
    row: &InvestigationMonsterRow,
) -> investigation_monster::LockState {
    use investigation_monster::LockState;

    let world_quest_locked = row
        .unlock_wq_parent_quest_id_list
        .iter()
        .any(|main| !conds::parent_quest_finished(world, player, *main));
    let parent_locked = row.unlock_parent_quest_id.0 != 0
        && !conds::parent_quest_finished(world, player, row.unlock_parent_quest_id);
    if world_quest_locked || parent_locked {
        LockState::QUEST
    } else {
        LockState::NONE
    }
}

/// Official `getStatusByInvestigationMonsterConfig` up to the world's part.
pub fn monster_listing(
    world: &World,
    player: Entity,
    row: &InvestigationMonsterRow,
    is_for_mark: bool,
) -> MonsterListing {
    let tracked = world
        .get::<TrackedMonster>(player)
        .is_some_and(|tracked| tracked.id == row.id);
    let lock = lock_state(world, player, row);
    if lock != investigation_monster::LockState::NONE {
        return if !is_for_mark || tracked {
            MonsterListing::Locked(lock)
        } else {
            MonsterListing::Hidden
        };
    }
    if !is_for_mark || tracked {
        return MonsterListing::Open;
    }

    let condition = row.map_mark_create_condition;
    let level = world.get::<PlayerLevel>(player).map_or(0, |level| level.0);
    let marked = match (row.map_mark_create_type, condition.condition_type) {
        (MapMarkCreateType::NeverCreate, _) => false,
        (MapMarkCreateType::ExtraConditions, MapMarkConditionType::Invalid) => false,
        (MapMarkCreateType::ExtraConditions, MapMarkConditionType::PlayerLevelAtLeast) => {
            level >= condition.condition_param
        }
        _ => true,
    };
    if marked {
        MonsterListing::Open
    } else {
        MonsterListing::Hidden
    }
}

pub fn tracked(world: &World, player: Entity) -> Option<TrackedMonster> {
    world.get::<TrackedMonster>(player).copied()
}

pub fn set_tracked(world: &mut World, player: Entity, tracked: Option<TrackedMonster>) {
    match tracked {
        Some(tracked) => world.entity_mut(player).insert(tracked),
        None => world.entity_mut(player).remove::<TrackedMonster>(),
    };
}

/// Official `refreshTrackingTarget`: track the enemy's best place while it lives, else stop.
pub fn retrack(world: &mut World, player: Entity, status: &InvestigationMonster) {
    let best = TrackedMonster {
        id: status.id,
        scene_id: SceneId(status.scene_id),
        group_id: GroupId(status.group_id),
        monster_id: MonsterId(status.monster_id),
    };
    set_tracked(world, player, status.is_alive.then_some(best));
}

/// Official `onMarkTargetInvestigationMonsterNotify`; 7.2 moved the ids into its selected fields.
pub(crate) fn on_mark_target_monster(
    world: &mut World,
    ctx: &HandlerCtx,
    notify: MarkTargetInvestigationMonsterNotify,
) {
    let selected = notify.selected_monster.unwrap_or_default();
    let pick = |base: u32, selected: u32| if base != 0 { base } else { selected };
    let id = pick(
        notify.investigation_monster_id,
        notify.selected_investigation_id,
    );
    if !tables(world)
        .exploration()
        .investigation_monsters
        .contains(id)
    {
        debug!(
            "{} tracks investigation monster {id}, which has no row",
            ctx.uid
        );
        return;
    }

    let tracked = TrackedMonster {
        id,
        scene_id: SceneId(pick(notify.scene_id, selected.scene_id)),
        group_id: GroupId(pick(notify.group_id, selected.group_id)),
        monster_id: MonsterId(pick(notify.monster_id, selected.monster_id)),
    };
    set_tracked(world, ctx.player, Some(tracked));
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::basic::daily::DailyReset;
    use open_shen_player_core::basic::open_state as player_open_state;
    use open_shen_player_core::basic::open_state::OpenStateId;
    use open_shen_player_core::event::emit_player;
    use open_shen_proto::game::InvestigationMonsterBasicInfo;
    use open_shen_types::{Uid, UnixMillis};

    use super::*;
    use crate::CityId;
    use crate::city::Cities;
    use crate::testing::*;

    fn records(harness: &Harness) -> Investigations {
        harness
            .world
            .get::<Investigations>(harness.player)
            .cloned()
            .unwrap_or_default()
    }

    fn daily_notifies(harness: &mut Harness) -> usize {
        harness.sent_of::<InvestigationQuestDailyNotify>().len()
    }

    #[test]
    fn the_daily_notify_waits_for_a_scene_and_repeats_until_read() {
        let mut harness = Harness::new();
        harness.open_city();
        let before_scene = daily_notifies(&mut harness);

        on_entered_scene(&mut harness.world, harness.player);
        let first_entry = daily_notifies(&mut harness);
        harness.open_offerings();
        let opened = daily_notifies(&mut harness);
        harness.call(
            on_read_daily_notify,
            InvestigationReadQuestDailyNotify::default(),
        );
        on_entered_scene(&mut harness.world, harness.player);

        assert_eq!((before_scene, first_entry, opened), (0, 1, 3));
        assert_eq!(daily_notifies(&mut harness), 0);
        assert!(records(&harness).daily_notify_read);
    }

    #[test]
    fn a_daily_refresh_asks_again_once_a_scene_was_entered() {
        let mut harness = Harness::new();
        on_entered_scene(&mut harness.world, harness.player);
        harness.call(
            on_read_daily_notify,
            InvestigationReadQuestDailyNotify::default(),
        );
        harness.sent();

        let refresh = PlayerEventKind::DailyRefresh { boundaries: 1 };
        emit_player(&mut harness.world, harness.player, refresh);
        harness.settle();

        assert_eq!(daily_notifies(&mut harness), 1);
        assert!(!records(&harness).daily_notify_read);
    }

    #[test]
    fn a_daily_refresh_before_the_first_scene_asks_at_once_but_the_login_s_own_does_not() {
        let mut harness = Harness::new();
        let guest = harness.add_guest(Uid(2));
        let acked = Investigations {
            daily_notify_read: true,
            ..Investigations::default()
        };
        let now = harness.world.resource::<WallClock>().now();
        let yesterday = DailyReset {
            last_boundary: UnixMillis(now.0 - 86_400_000),
        };
        harness.world.entity_mut(guest).insert((acked, yesterday));
        let save = harness.registry.extract_player(&mut harness.world, Uid(2));
        let guest = harness
            .registry
            .restore_player(&mut harness.world, Uid(2), &save.unwrap(), WorldRole::Guest)
            .unwrap();

        harness.settle();
        let at_login = daily_notifies(&mut harness);
        let read = harness
            .world
            .get::<Investigations>(guest)
            .unwrap()
            .daily_notify_read;

        let refresh = PlayerEventKind::DailyRefresh { boundaries: 1 };
        emit_player(&mut harness.world, guest, refresh);
        harness.settle();

        let notifies = (at_login, daily_notifies(&mut harness));
        assert_eq!((notifies, read), ((0, 1), false));
    }

    #[test]
    fn a_login_refresh_still_queued_when_the_player_leaves_sends_nothing() {
        let mut harness = Harness::new();
        let guest = harness.add_guest(Uid(2));
        harness.world.despawn(guest);

        on_daily_refresh(&mut harness.world, guest);

        assert_eq!(daily_notifies(&mut harness), 0);
    }

    #[test]
    fn login_opens_the_chapters_whose_conds_hold() {
        let harness = Harness::new();

        let chapters: Vec<u32> = records(&harness).chapters.keys().copied().collect();
        assert_eq!(chapters, [CHAPTER_1]);
    }

    #[test]
    fn login_gives_every_unfinished_target_its_watcher_under_the_investigation_kind() {
        let harness = Harness::new();

        for target in [TARGET_1, TARGET_2, TARGET_LOCKED] {
            let id = WatcherId::new(WatcherKind::Investigation, target);
            let progress = open_shen_player_watcher::progress(&harness.world, harness.player, id);
            assert!(progress.is_some(), "{target}");
        }
        let disused = WatcherId::new(WatcherKind::Investigation, TARGET_DISUSED);
        assert!(
            open_shen_player_watcher::progress(&harness.world, harness.player, disused).is_none()
        );
        let achievement = WatcherId::new(WatcherKind::Achievement, TARGET_1);
        assert!(
            open_shen_player_watcher::progress(&harness.world, harness.player, achievement)
                .is_none()
        );
    }

    #[test]
    fn a_city_level_up_finishes_the_handbook_target_of_that_level() {
        let mut harness = Harness::new();
        harness.unlock_city_area();
        harness.give(OCULUS, 1);

        harness.levelup_city(1);

        let finished = &records(&harness).targets_finished;
        assert!(finished.contains(&TARGET_CITY_2));
        assert!(!finished.contains(&TARGET_CITY_3));
    }

    #[test]
    fn a_city_target_already_met_finishes_when_its_watcher_is_added() {
        let mut harness = Harness::new();
        let id = WatcherId::new(WatcherKind::Investigation, TARGET_CITY_3);
        open_shen_player_watcher::remove(&mut harness.world, harness.player, id);
        let mut cities = harness.world.get_mut::<Cities>(harness.player).unwrap();
        cities.0.get_mut(&CityId(CITY)).unwrap().level = 3;

        harness.relogin();

        let finished = &records(&harness).targets_finished;
        assert!(finished.contains(&TARGET_CITY_3));
        assert!(!finished.contains(&TARGET_CITY_2));
    }

    #[test]
    fn an_investigation_target_with_no_progress_finishes_at_login() {
        let harness = Harness::new();

        assert!(records(&harness).targets_finished.contains(&TARGET_ZERO));
        let id = WatcherId::new(WatcherKind::Investigation, TARGET_ZERO);
        assert!(open_shen_player_watcher::progress(&harness.world, harness.player, id).is_none());
    }

    #[test]
    fn a_finished_watcher_finishes_its_target_and_drops_the_watcher() {
        let mut harness = Harness::new();

        harness.finish_target(TARGET_1);

        assert!(records(&harness).targets_finished.contains(&TARGET_1));
        assert_eq!(
            target(&harness.world, harness.player, TARGET_1),
            State::Complete
        );
        let id = WatcherId::new(WatcherKind::Investigation, TARGET_1);
        assert!(open_shen_player_watcher::progress(&harness.world, harness.player, id).is_none());
        let notifies = harness.sent_of::<PlayerInvestigationTargetNotify>();
        let last = &notifies.last().unwrap().investigation_target_list[0];
        assert_eq!(
            (last.quest_id, last.state),
            (TARGET_1, investigation_target::State::COMPLETE)
        );
        assert_eq!(last.progress, last.total_progress);
    }

    #[test]
    fn chapter_progress_counts_target_rewards_taken() {
        let mut harness = Harness::new();
        harness.finish_target(TARGET_1);
        harness.finish_target(TARGET_2);

        assert_eq!(
            chapter(&harness.world, harness.player, CHAPTER_1),
            State::InProgress
        );
        assert_eq!(harness.take_target(TARGET_1), 0);
        assert_eq!(harness.take_target(TARGET_2), 0);

        assert_eq!(records(&harness).chapters[&CHAPTER_1].progress, 2);
        assert_eq!(
            chapter(&harness.world, harness.player, CHAPTER_1),
            State::Complete
        );
        assert_eq!(harness.count(GEM), 2 * TARGET_GEMS);
    }

    #[test]
    fn a_target_reward_needs_the_target_complete_and_pays_once() {
        let mut harness = Harness::new();

        let early = harness.take_target(TARGET_1);
        harness.finish_target(TARGET_1);
        let first = harness.take_target(TARGET_1);
        let again = harness.take_target(TARGET_1);

        let error = Retcode::INVESTIGAITON_TARGET_STATE_ERROR.0;
        assert_eq!((early, first, again), (error, 0, error));
        assert_eq!(harness.count(GEM), TARGET_GEMS);
        assert_eq!(
            target(&harness.world, harness.player, TARGET_1),
            State::RewardTaken
        );
    }

    #[test]
    fn a_chapter_reward_needs_every_target_claimed_and_opens_the_next_chapter() {
        let mut harness = Harness::new();

        assert_eq!(
            harness.take_chapter(CHAPTER_1),
            Retcode::INVESTIGAITON_UNCOMPLETE.0
        );
        assert_eq!(
            harness.take_chapter(CHAPTER_2),
            Retcode::INVESTIGAITON_NOT_IN_PROGRESS.0
        );
        for target in [TARGET_1, TARGET_2] {
            harness.finish_target(target);
            harness.take_target(target);
        }
        assert_eq!(harness.take_chapter(CHAPTER_1), 0);
        assert_eq!(
            harness.take_chapter(CHAPTER_1),
            Retcode::INVESTIGAITON_REWARD_TAKEN.0
        );

        assert!(records(&harness).chapters.contains_key(&CHAPTER_2));
        assert_eq!(harness.count(GEM), 2 * TARGET_GEMS + CHAPTER_GEMS);
        let opened = harness.sent_of::<PlayerInvestigationNotify>();
        assert_eq!(opened.last().unwrap().investigation_list[0].id, CHAPTER_2);
    }

    #[test]
    fn a_level_up_opens_a_level_gated_chapter_with_its_notifies() {
        let mut harness = Harness::new();
        assert!(!records(&harness).chapters.contains_key(&CHAPTER_LEVEL));

        harness.level_up(20);

        assert!(records(&harness).chapters.contains_key(&CHAPTER_LEVEL));
        let chapters = harness.sent_of::<PlayerInvestigationNotify>();
        assert_eq!(chapters[0].investigation_list[0].id, CHAPTER_LEVEL);
    }

    #[test]
    fn an_open_state_change_opens_a_gated_chapter() {
        let mut harness = Harness::new();

        player_open_state::set(
            &mut harness.world,
            harness.player,
            OpenStateId(HOME_OPEN_STATE),
            1,
        );
        harness.settle();

        assert!(records(&harness).chapters.contains_key(&CHAPTER_HOME));
    }

    #[test]
    fn the_login_notify_lists_open_chapters_with_their_targets() {
        let mut harness = Harness::new();

        notify_all(&mut harness.world, harness.player);

        let notify = harness.sent_of::<PlayerInvestigationAllInfoNotify>();
        let chapter = &notify[0].investigation_list[0];
        assert_eq!((chapter.id, chapter.total_progress), (CHAPTER_1, 2));
        assert_eq!(chapter.state, investigation::State::IN_PROGRESS);
        let targets: Vec<u32> = notify[0]
            .investigation_target_list
            .iter()
            .map(|target| target.quest_id)
            .collect();
        assert_eq!(targets, [TARGET_1, TARGET_2]);
    }

    #[test]
    fn a_quest_locked_enemy_shows_its_lock_but_hides_from_the_map() {
        let mut harness = Harness::new();
        let row = harness.monster_row(MONSTER_LOCKED);

        let listed = monster_listing(&harness.world, harness.player, &row, false);
        let marked = monster_listing(&harness.world, harness.player, &row, true);
        harness.finish_parent_quest(MONSTER_UNLOCK_QUEST);
        let unlocked = monster_listing(&harness.world, harness.player, &row, false);

        let quest = investigation_monster::LockState::QUEST;
        assert_eq!(listed, MonsterListing::Locked(quest));
        assert_eq!(marked, MonsterListing::Hidden);
        assert_eq!(unlocked, MonsterListing::Open);
    }

    #[test]
    fn the_map_lists_only_enemies_its_create_type_allows() {
        let mut harness = Harness::new();
        let never = harness.monster_row(MONSTER_NEVER_MARKED);
        let leveled = harness.monster_row(MONSTER_LEVEL_20);

        let never_listed = monster_listing(&harness.world, harness.player, &never, false);
        let never_marked = monster_listing(&harness.world, harness.player, &never, true);
        let low = monster_listing(&harness.world, harness.player, &leveled, true);
        harness.level_up(20);
        let high = monster_listing(&harness.world, harness.player, &leveled, true);

        assert_eq!(never_listed, MonsterListing::Open);
        assert_eq!(never_marked, MonsterListing::Hidden);
        assert_eq!((low, high), (MonsterListing::Hidden, MonsterListing::Open));
    }

    #[test]
    fn retracking_follows_a_living_best_place_and_stops_at_a_dead_one() {
        let mut harness = Harness::new();
        let status = |is_alive| InvestigationMonster {
            id: MONSTER_LEVEL_20,
            is_alive,
            scene_id: 3,
            group_id: 133003902,
            monster_id: 21010201,
            ..InvestigationMonster::default()
        };

        retrack(&mut harness.world, harness.player, &status(true));
        let followed = tracked(&harness.world, harness.player);
        retrack(&mut harness.world, harness.player, &status(false));

        let expected = TrackedMonster {
            id: MONSTER_LEVEL_20,
            scene_id: SceneId(3),
            group_id: GroupId(133003902),
            monster_id: MonsterId(21010201),
        };
        assert_eq!(followed, Some(expected));
        assert_eq!(tracked(&harness.world, harness.player), None);
    }

    #[test]
    fn a_tracked_enemy_is_marked_whatever_its_create_type() {
        let mut harness = Harness::new();
        let never = harness.monster_row(MONSTER_NEVER_MARKED);
        let notify = MarkTargetInvestigationMonsterNotify {
            selected_investigation_id: MONSTER_NEVER_MARKED,
            selected_monster: Some(InvestigationMonsterBasicInfo {
                scene_id: 3,
                group_id: 133003901,
                monster_id: 21010101,
                ..InvestigationMonsterBasicInfo::default()
            }),
            ..MarkTargetInvestigationMonsterNotify::default()
        };

        harness.call(on_mark_target_monster, notify);

        let tracked = tracked(&harness.world, harness.player).unwrap();
        assert_eq!(tracked.id, MONSTER_NEVER_MARKED);
        assert_eq!(tracked.group_id, GroupId(133003901));
        let marked = monster_listing(&harness.world, harness.player, &never, true);
        assert_eq!(marked, MonsterListing::Open);
    }
}
