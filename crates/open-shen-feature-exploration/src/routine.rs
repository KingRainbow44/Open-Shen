//! World routines, official `PlayerRoutineComp`: the snow mountain kind an offering opens.

use std::collections::BTreeMap;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::DailyRules;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_player_core::item::ActionReason;
use open_shen_proto::Command;
use open_shen_proto::game::{
    ActionReasonType, MsgParam, PlayerRoutineDataNotify, PlayerRoutineInfo, ShowMessageNotify,
    SvrMsgId, WorldAllRoutineTypeNotify, WorldRoutineChangeNotify, WorldRoutineInfo,
    WorldRoutineTypeCloseNotify, WorldRoutineTypeInfo, WorldRoutineTypeRefreshNotify, msg_param,
};
use open_shen_resources::{
    OfferingActionType, RoutineDetailRow, RoutineFinishType, RoutineType, RoutineTypeRow,
};
use open_shen_types::{GroupId, ItemLimitType, Uid};
use tracing::warn;

use crate::events::RoutineFinished;
use crate::groups::GroupRequest;
use crate::request::select;
use crate::{offering, reputation, reward, send_to};

pub const ROUTINE_SNOW_MOUNTAIN: u32 = 1;
/// Slot 0 is the special tag, slot 1 how many tagged routines a draw takes.
const SNOW_MOUNTAIN_ROUTINE: &str = "CONST_VALUE_SNOW_MOUNTAIN_ROUTINE";

/// Routine type, then its record; a type is open while it has one.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct Routines(pub BTreeMap<u32, RoutineTypeRecord>);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoutineTypeRecord {
    pub finished_num: u32,
    /// Unix seconds.
    pub last_refresh: u32,
    pub routines: BTreeMap<u32, RoutineProgress>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RoutineProgress {
    pub progress: u32,
    pub finished: bool,
}

/// Finished routines' groups waiting out the type's `delayUnloadTime`; not saved.
#[derive(Component, Default)]
struct PendingUnload(BTreeMap<GroupId, (u32, TimerId)>);

/// The 3.4 code of an offering action's routine type name.
pub(crate) fn type_by_name(name: &str) -> Option<u32> {
    (name.trim() == "ROUTINE_SNOW_MOUNTAIN").then_some(ROUTINE_SNOW_MOUNTAIN)
}

/// Official `openRoutineType`; an open type is left as it is.
pub(crate) fn open(world: &mut World, player: Entity, routine_type: u32) -> bool {
    if record(world, player, routine_type).is_some() {
        return true;
    }
    if type_row(world, routine_type).is_none() {
        return false;
    }

    let mut entity = world.entity_mut(player);
    let mut routines = entity.entry::<Routines>().or_default().into_mut();
    routines
        .0
        .insert(routine_type, RoutineTypeRecord::default());
    try_refresh(world, player, routine_type, true);

    true
}

/// Official `closeRoutineType`.
pub(crate) fn close(world: &mut World, player: Entity, routine_type: u32) -> bool {
    if record(world, player, routine_type).is_none() {
        return false;
    }
    clear(world, player, routine_type);
    if let Some(mut routines) = world.get_mut::<Routines>(player) {
        routines.0.remove(&routine_type);
    }

    let notify = WorldRoutineTypeCloseNotify {
        routine_type,
        ..WorldRoutineTypeCloseNotify::default()
    };
    send_to_world(world, player, notify);

    true
}

/// Official `onLogin`: a due type redraws, the others register their unfinished groups again.
pub(crate) fn on_login(world: &mut World, player: Entity) {
    for routine_type in open_types(world, player) {
        if !try_refresh(world, player, routine_type, false) {
            register(world, player, routine_type);
        }
    }
}

/// Official `onDailyRefresh`.
pub(crate) fn on_player_event(world: &mut World, event: &PlayerEvent) {
    if !matches!(event.kind, PlayerEventKind::DailyRefresh { .. }) {
        return;
    }
    for routine_type in open_types(world, event.player) {
        try_refresh(world, event.player, routine_type, true);
    }
}

/// Official `onMonsterDie`, fed by the seam for a monster of `group` the player's world lost.
pub fn on_monster_died(world: &mut World, player: Entity, group: GroupId) {
    feed(world, player, group, RoutineFinishType::KillMonster);
}

/// Official `onWorldGather`.
pub fn on_gathered(world: &mut World, player: Entity, group: GroupId) {
    feed(world, player, group, RoutineFinishType::Gather);
}

/// Official `onChallengeFinish`.
pub fn on_challenge_finished(world: &mut World, player: Entity, group: GroupId, success: bool) {
    if success {
        feed(world, player, group, RoutineFinishType::ChallengeFinish);
    }
}

/// Official `fillWorldAllRoutineTypeNotify`, for the seam to send whoever enters `owner`'s world.
pub fn world_notify(world: &World, owner: Entity) -> WorldAllRoutineTypeNotify {
    let types = open_types(world, owner).into_iter();
    let infos = types.filter_map(|routine_type| type_info(world, owner, routine_type));

    WorldAllRoutineTypeNotify {
        world_routine_type_list: infos.collect(),
        ..WorldAllRoutineTypeNotify::default()
    }
}

/// Official `notifyAllData`.
pub(crate) fn notify_all(world: &mut World, player: Entity) {
    let routines = world.get::<Routines>(player).cloned().unwrap_or_default();
    let infos = routines
        .0
        .iter()
        .map(|(&routine_type, record)| PlayerRoutineInfo {
            finished_num: record.finished_num,
            routine_type,
            ..PlayerRoutineInfo::default()
        });
    let notify = PlayerRoutineDataNotify {
        routine_info_list: infos.collect(),
        ..PlayerRoutineDataNotify::default()
    };
    send_to(world, player, notify);
}

fn record(world: &World, player: Entity, routine_type: u32) -> Option<&RoutineTypeRecord> {
    world.get::<Routines>(player)?.0.get(&routine_type)
}

fn open_types(world: &World, player: Entity) -> Vec<u32> {
    let routines = world.get::<Routines>(player);
    routines.map_or_else(Vec::new, |routines| routines.0.keys().copied().collect())
}

fn type_row(world: &World, routine_type: u32) -> Option<RoutineTypeRow> {
    let data = &world.resource::<GameData>().0;
    let kind = RoutineType::from_code(routine_type);

    data.exploration().routine_types.get(kind).cloned()
}

fn detail_row(world: &World, routine_id: u32) -> Option<RoutineDetailRow> {
    let data = &world.resource::<GameData>().0;
    data.exploration().routine_details.get(routine_id).cloned()
}

fn now_secs(world: &World) -> u32 {
    let now = world.resource::<WallClock>().now();
    u32::try_from(now.0 / 1000).unwrap_or(u32::MAX)
}

/// Official `getNextRefreshTimeAndRefreshInterval`; a missing policy never refreshes.
fn next_refresh(world: &World, refresh_id: u32, last: u32) -> Option<u32> {
    let data = &world.resource::<GameData>().0;
    let policy = data.scene().refresh_policies.get(refresh_id)?;
    let zone = world.resource::<DailyRules>().timezone;
    let next = policy.next_refresh(i64::from(last), zone)?;

    u32::try_from(next).ok()
}

/// Official `tryRefreshRoutineTypeInfo`; true when it redrew.
fn try_refresh(world: &mut World, player: Entity, routine_type: u32, notify: bool) -> bool {
    let (Some(row), Some(record)) = (
        type_row(world, routine_type),
        record(world, player, routine_type),
    ) else {
        return false;
    };
    let now = now_secs(world);
    let next = next_refresh(world, row.refresh_id, record.last_refresh);
    if !next.is_some_and(|at| now >= at) {
        return false;
    }

    clear(world, player, routine_type);
    redraw(world, player, routine_type, &row, now);
    if notify {
        notify_all(world, player);
        if let Some(info) = type_info(world, player, routine_type) {
            let refresh = WorldRoutineTypeRefreshNotify {
                world_routine_type: Some(info),
                ..WorldRoutineTypeRefreshNotify::default()
            };
            send_to_world(world, player, refresh);
        }
    }

    true
}

/// Official `doRefreshRoutineTypeInfo`.
fn redraw(world: &mut World, player: Entity, routine_type: u32, row: &RoutineTypeRow, now: u32) {
    let ids = match routine_type {
        ROUTINE_SNOW_MOUNTAIN => draw_snow_mountain(world, row.refresh_num),
        _ => Vec::new(),
    };
    if ids.len() != row.refresh_num as usize {
        warn!(
            "routine type {routine_type}: drew {} of {}",
            ids.len(),
            row.refresh_num
        );
    }

    let fresh = RoutineTypeRecord {
        finished_num: 0,
        last_refresh: now,
        routines: ids
            .into_iter()
            .map(|id| (id, RoutineProgress::default()))
            .collect(),
    };
    let mut entity = world.entity_mut(player);
    let mut routines = entity.entry::<Routines>().or_default().into_mut();
    routines.0.insert(routine_type, fresh);

    register(world, player, routine_type);
}

/// Official `doRefreshSnowMountainRoutins`: tagged ones first, then normal, then backup.
fn draw_snow_mountain(world: &mut World, refresh_num: u32) -> Vec<u32> {
    let data = world.resource::<GameData>().0.clone();
    let consts = &data.item().const_values;
    let special_tag = consts.u32_at(SNOW_MOUNTAIN_ROUTINE, 0).unwrap_or(0);
    let special_num = consts.u32_at(SNOW_MOUNTAIN_ROUTINE, 1).unwrap_or(0);
    let (mut special, mut normal, mut backup) = (Vec::new(), Vec::new(), Vec::new());
    for row in data.exploration().routine_details.iter() {
        let pool = match row {
            _ if row.routine_type != RoutineType::SnowMountain => continue,
            _ if row.is_backup => &mut backup,
            _ if row.tag == special_tag => &mut special,
            _ => &mut normal,
        };
        pool.push(row.routine_id);
    }

    let wanted = refresh_num as usize;
    let mut drawn = select(world, special, special_num.min(refresh_num) as usize);
    for pool in [normal, backup] {
        let missing = wanted.saturating_sub(drawn.len());
        if missing > 0 {
            drawn.extend(select(world, pool, missing));
        }
    }

    drawn
}

/// Official `registerRoutineTypeGroups`: the unfinished routines' groups.
fn register(world: &mut World, player: Entity, routine_type: u32) {
    let groups = groups_of(world, player, routine_type, false);
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    if !groups.is_empty() {
        let register = GroupRequest::Register {
            uid,
            groups,
            revise_level: 0,
        };
        request(world, register);
    }
}

/// Official `clearRoutineType`: every group goes at once, pending unloads with them.
fn clear(world: &mut World, player: Entity, routine_type: u32) {
    let groups = groups_of(world, player, routine_type, true);
    unload(world, player, groups);

    let mut timers = Vec::new();
    if let Some(mut pending) = world.get_mut::<PendingUnload>(player) {
        pending.0.retain(|_, &mut (kind, timer)| {
            if kind == routine_type {
                timers.push(timer);
            }
            kind != routine_type
        });
    }
    for timer in timers {
        cancel(world, timer);
    }

    if let Some(mut routines) = world.get_mut::<Routines>(player)
        && let Some(record) = routines.0.get_mut(&routine_type)
    {
        record.routines.clear();
        record.finished_num = 0;
    }
}

fn groups_of(world: &World, player: Entity, routine_type: u32, finished: bool) -> Vec<GroupId> {
    let Some(record) = record(world, player, routine_type) else {
        return Vec::new();
    };
    let kept = record
        .routines
        .iter()
        .filter(|(_, routine)| finished || !routine.finished);
    let rows = kept.filter_map(|(&id, _)| detail_row(world, id));

    rows.map(|row| row.group_id).collect()
}

fn unload(world: &mut World, player: Entity, groups: Vec<GroupId>) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    if !groups.is_empty() {
        let unregister = GroupRequest::Unregister {
            uid,
            groups,
            force: true,
        };
        request(world, unregister);
    }
}

fn feed(world: &mut World, player: Entity, group: GroupId, kind: RoutineFinishType) {
    if !reputation::in_own_world(world, player) {
        return;
    }
    let data = world.resource::<GameData>().0.clone();
    let rows = data.exploration().routine_details.iter();
    let Some(row) = rows.into_iter().find(|row| row.group_id == group) else {
        return;
    };
    let Some(routine_type) = row.routine_type.code() else {
        return;
    };

    if try_refresh(world, player, routine_type, true) {
        return;
    }
    if row.finish_content.finish_type == kind {
        add_progress(world, player, routine_type, row);
    }
}

/// Official `addRoutineProgress`.
fn add_progress(world: &mut World, player: Entity, routine_type: u32, row: &RoutineDetailRow) {
    let Some(mut routines) = world.get_mut::<Routines>(player) else {
        return;
    };
    let record = routines.0.get_mut(&routine_type);
    let Some(routine) = record.and_then(|record| record.routines.get_mut(&row.routine_id)) else {
        return;
    };
    if routine.finished {
        return;
    }
    routine.progress = routine.progress.saturating_add(1);
    routine.finished = routine.progress >= row.finish_content.progress;
    let routine = *routine;

    if routine.finished {
        on_world_finish(world, player, routine_type, row);
    }
    let notify = WorldRoutineChangeNotify {
        routine_info: Some(routine_info(row, routine)),
        routine_type,
        ..WorldRoutineChangeNotify::default()
    };
    send_to_world(world, player, notify);
}

/// Official `onWorldRoutineFinish`: every player in the owner's world is credited.
fn on_world_finish(world: &mut World, owner: Entity, routine_type: u32, row: &RoutineDetailRow) {
    let (Some(type_row), Some(owner_uid)) = (
        type_row(world, routine_type),
        world.get::<PlayerUid>(owner).map(|uid| uid.0),
    ) else {
        return;
    };
    let players = world.resource::<PlayerIndex>().iter();
    let guests: Vec<Entity> = players
        .map(|(_, player)| player)
        .filter(|&player| player != owner)
        .collect();

    credit(world, owner, &type_row, row, owner_uid);
    for guest in guests {
        credit(world, guest, &type_row, row, owner_uid);
    }

    let delay = Duration::from_secs(u64::from(type_row.delay_unload_time));
    let spec = TimerSpec {
        clock: Clock::Wall,
        delay,
        repeat: Repeat::Once,
        owner,
        callback: on_unload_due,
        payload: u64::from(row.group_id.0),
    };
    let Ok(timer) = schedule(world, spec) else {
        warn!("routine {}: no unload timer", row.routine_id);
        return;
    };
    let mut entity = world.entity_mut(owner);
    let mut pending = entity.entry::<PendingUnload>().or_default().into_mut();
    pending.0.insert(row.group_id, (routine_type, timer));
}

/// Official `tryUnregisterGroups` for one group.
fn on_unload_due(world: &mut World, fired: Fired) {
    let group = GroupId(fired.payload as u32);
    let removed = world
        .get_mut::<PendingUnload>(fired.owner)
        .and_then(|mut pending| pending.0.remove(&group));
    if removed.is_some_and(|(_, timer)| timer == fired.id) {
        unload(world, fired.owner, vec![group]);
    }
}

/// Official `onOwnerRoutineFinish`, for the owner and each guest on their own record.
fn credit(
    world: &mut World,
    player: Entity,
    type_row: &RoutineTypeRow,
    row: &RoutineDetailRow,
    owner_uid: Uid,
) {
    let Some(routine_type) = type_row.routine_type.code() else {
        return;
    };
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    let finished_num = world.get_mut::<Routines>(player).and_then(|mut routines| {
        let record = routines.0.get_mut(&routine_type)?;
        record.finished_num += 1;
        Some(record.finished_num)
    });
    let Some(finished_num) = finished_num else {
        show_not_open(world, player, routine_type);
        return;
    };

    notify_all(world, player);
    let finished = RoutineFinished {
        uid,
        routine_type,
        routine_id: row.routine_id,
    };
    emit(world, finished);

    if finished_num <= type_row.reward_limit_num {
        let reason = if uid == owner_uid {
            ActionReasonType::ROUTINE_HOST
        } else {
            ActionReasonType::ROUTINE_GUEST
        };
        let reason = ActionReason::limited(reason, item_limit(routine_type));
        reward::grant(world, player, row.reward_id, reason);
    } else {
        show_message(
            world,
            player,
            SvrMsgId::ROUTINE_TYPE_REWARD_MAX_NUM,
            routine_type,
        );
    }
}

/// Official `getLimitTypeFromRoutineType`: only the snow mountain type has one.
fn item_limit(routine_type: u32) -> ItemLimitType {
    if routine_type == ROUTINE_SNOW_MOUNTAIN {
        ItemLimitType::SNOW_MOUNTAIN_TREE_TASK
    } else {
        ItemLimitType::NONE
    }
}

/// Official `showRoutineTypeCloseNotify`: silent once the closing offering level is reached.
fn show_not_open(world: &mut World, player: Entity, routine_type: u32) {
    let closed = close_level(world, routine_type)
        .is_some_and(|(offering, level)| offering::level(world, player, offering) >= level);
    if !closed {
        show_message(world, player, SvrMsgId::ROUTINE_TYPE_NOT_OPEN, routine_type);
    }
}

/// Official `findRoutineCloseConfig`: the offering level whose action closes the type.
fn close_level(world: &World, routine_type: u32) -> Option<(u32, u32)> {
    let data = &world.resource::<GameData>().0;
    let mut rows = data.exploration().offering_levels.iter();
    let row = rows.find(|row| {
        row.action_vec.iter().any(|action| {
            action.action_type == OfferingActionType::CloseRoutine
                && type_by_name(&action.param) == Some(routine_type)
        })
    })?;

    Some((row.offering_id, row.level))
}

fn show_message(world: &mut World, player: Entity, msg_id: SvrMsgId, routine_type: u32) {
    let param = MsgParam {
        param: Some(msg_param::Param::IntParam(routine_type)),
        ..MsgParam::default()
    };
    let notify = ShowMessageNotify {
        params: vec![param],
        msg_id,
        ..ShowMessageNotify::default()
    };
    send_to(world, player, notify);
}

/// Official `fillWorldRoutineTypeProto`.
fn type_info(world: &World, player: Entity, routine_type: u32) -> Option<WorldRoutineTypeInfo> {
    let row = type_row(world, routine_type)?;
    let record = record(world, player, routine_type)?;
    let infos = record.routines.iter().filter_map(|(&id, &routine)| {
        let detail = detail_row(world, id)?;
        Some(routine_info(&detail, routine))
    });

    Some(WorldRoutineTypeInfo {
        world_routine_info_list: infos.collect(),
        routine_type,
        next_refresh_time: next_refresh(world, row.refresh_id, record.last_refresh).unwrap_or(0),
        ..WorldRoutineTypeInfo::default()
    })
}

/// Official `fillWorldRoutineProto`.
fn routine_info(row: &RoutineDetailRow, routine: RoutineProgress) -> WorldRoutineInfo {
    WorldRoutineInfo {
        finish_progress: row.finish_content.progress,
        is_finished: routine.finished,
        routine_id: row.routine_id,
        progress: routine.progress,
        ..WorldRoutineInfo::default()
    }
}

/// Official `foreachPlayer` over the player's own world; away from it nobody is there to tell.
fn send_to_world<M: Command>(world: &mut World, player: Entity, message: M) {
    if reputation::in_own_world(world, player) {
        send(world, Recipient::World { except: None }, message);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::time::Duration;

    use super::*;
    use crate::testing::*;

    const WEEK: u64 = 7 * 86_400_000;

    fn opened() -> Harness {
        let mut harness = Harness::new();
        let player = harness.player;
        assert!(open(&mut harness.world, player, ROUTINE_SNOW_MOUNTAIN));
        harness.settle();
        harness
    }

    fn record(harness: &Harness) -> Option<RoutineTypeRecord> {
        let routines = harness.world.get::<Routines>(harness.player)?;
        routines.0.get(&ROUTINE_SNOW_MOUNTAIN).cloned()
    }

    #[test]
    fn only_a_snow_mountain_routine_rewards_under_a_limit_type() {
        assert_eq!(
            item_limit(ROUTINE_SNOW_MOUNTAIN),
            ItemLimitType::SNOW_MOUNTAIN_TREE_TASK
        );
        assert_eq!(item_limit(0), ItemLimitType::NONE);
    }

    fn drawn(harness: &Harness) -> Vec<u32> {
        let record = record(harness).unwrap_or_default();
        record.routines.into_keys().collect()
    }

    fn registered(harness: &Harness) -> Vec<GroupId> {
        let requests = harness.intents_of::<GroupRequest>();
        let groups = requests.into_iter().filter_map(|request| match request {
            GroupRequest::Register { groups, .. } => Some(groups),
            _ => None,
        });
        groups
            .flatten()
            .filter(|group| group.0 / 1000 == 133_008)
            .collect()
    }

    fn force_unloaded(harness: &Harness) -> Vec<GroupId> {
        let requests = harness.intents_of::<GroupRequest>();
        let groups = requests.into_iter().filter_map(|request| match request {
            GroupRequest::Unregister {
                groups,
                force: true,
                ..
            } => Some(groups),
            _ => None,
        });
        groups
            .flatten()
            .filter(|group| group.0 / 1000 == 133_008)
            .collect()
    }

    fn kill(harness: &mut Harness, routine_id: u32) {
        let player = harness.player;
        on_monster_died(&mut harness.world, player, routine_group(routine_id));
        harness.settle();
    }

    fn finish_normal(harness: &mut Harness) {
        let player = harness.player;
        let group = routine_group(ROUTINE_NORMAL);
        on_challenge_finished(&mut harness.world, player, group, true);
        harness.settle();
    }

    #[test]
    fn opening_draws_a_special_then_the_normal_then_the_backup_routine() {
        let mut harness = opened();

        let ids = drawn(&harness);
        assert_eq!(ids.len(), ROUTINE_REFRESH_NUM as usize);
        let specials = ids.iter().filter(|id| ROUTINE_SPECIAL.contains(id));
        assert_eq!(specials.count(), 1);
        assert!(ids.contains(&ROUTINE_NORMAL) && ids.contains(&ROUTINE_BACKUP));
        let mut groups = registered(&harness);
        groups.sort();
        let expected: Vec<GroupId> = ids.iter().map(|&id| routine_group(id)).collect();
        assert_eq!(groups, expected);
        let sent = harness.sent();
        let refreshes = sent
            .iter()
            .cloned()
            .map(WorldRoutineTypeRefreshNotify::try_from);
        assert_eq!(refreshes.filter(Result::is_ok).count(), 1);
        let data = sent.into_iter().map(PlayerRoutineDataNotify::try_from);
        assert_eq!(data.filter(Result::is_ok).count(), 1);
    }

    #[test]
    fn an_unknown_type_does_not_open() {
        let mut harness = Harness::new();
        let player = harness.player;

        assert!(!open(&mut harness.world, player, 7));

        assert!(open_types(&harness.world, player).is_empty());
    }

    #[test]
    fn a_routine_kill_counts_only_monsters_of_its_group() {
        let mut harness = opened();
        let unfinished = |harness: &Harness| {
            let record = record(harness).unwrap();
            record.routines[&ROUTINE_BACKUP]
        };

        let player = harness.player;
        on_monster_died(&mut harness.world, player, GroupId(133_999_001));
        on_monster_died(&mut harness.world, player, routine_group(ROUTINE_NORMAL));
        assert_eq!(unfinished(&harness), RoutineProgress::default());

        kill(&mut harness, ROUTINE_BACKUP);

        let finished = RoutineProgress {
            progress: 1,
            finished: true,
        };
        assert_eq!(unfinished(&harness), finished);
        assert_eq!(harness.sent_of::<WorldRoutineChangeNotify>().len(), 1);
    }

    #[test]
    fn a_finish_pays_its_reward_until_the_weekly_limit() {
        let mut harness = opened();

        kill(&mut harness, ROUTINE_BACKUP);
        assert_eq!(harness.count(GEM), ROUTINE_GEMS);
        harness.sent();
        finish_normal(&mut harness);

        assert_eq!(harness.count(GEM), ROUTINE_GEMS);
        assert_eq!(record(&harness).unwrap().finished_num, 2);
        let messages = harness.sent_of::<ShowMessageNotify>();
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].msg_id, SvrMsgId::ROUTINE_TYPE_REWARD_MAX_NUM);
        assert_eq!(harness.events_of::<RoutineFinished>().len(), 2);
    }

    #[test]
    fn a_failed_challenge_counts_nothing() {
        let mut harness = opened();
        let player = harness.player;

        let group = routine_group(ROUTINE_NORMAL);
        on_challenge_finished(&mut harness.world, player, group, false);

        assert!(!record(&harness).unwrap().routines[&ROUTINE_NORMAL].finished);
    }

    #[test]
    fn a_finished_group_unloads_after_the_type_delay() {
        let mut harness = opened();
        kill(&mut harness, ROUTINE_BACKUP);
        let unload = Duration::from_secs(ROUTINE_UNLOAD_SECS).as_millis() as u64;

        harness.advance_to(now(&harness) + unload - 1000);
        assert!(force_unloaded(&harness).is_empty());
        harness.advance_to(now(&harness) + 1000);

        assert_eq!(force_unloaded(&harness), [routine_group(ROUTINE_BACKUP)]);
    }

    #[test]
    fn the_weekly_refresh_redraws_and_resets_the_finished_count() {
        let mut harness = opened();
        kill(&mut harness, ROUTINE_BACKUP);
        let before = drawn(&harness);

        harness.advance_to(now(&harness) + WEEK);
        harness.relogin();

        let record = record(&harness).unwrap();
        assert_eq!(record.finished_num, 0);
        assert!(record.routines.values().all(|routine| !routine.finished));
        let unloaded: BTreeSet<GroupId> = force_unloaded(&harness).into_iter().collect();
        let old: BTreeSet<GroupId> = before.iter().map(|&id| routine_group(id)).collect();
        assert_eq!(unloaded, old);
    }

    #[test]
    fn a_refresh_stamped_in_a_later_week_holds_until_that_week_has_passed() {
        let mut harness = opened();
        kill(&mut harness, ROUTINE_BACKUP);
        let start = now(&harness);
        let later = u32::try_from((start + 2 * WEEK) / 1000).unwrap();
        let player = harness.player;
        let mut routines = harness.world.get_mut::<Routines>(player).unwrap();
        routines
            .0
            .get_mut(&ROUTINE_SNOW_MOUNTAIN)
            .unwrap()
            .last_refresh = later;

        harness.relogin();
        let held = record(&harness).unwrap();
        harness.advance_to(start + 3 * WEEK);
        harness.relogin();

        assert_eq!((held.finished_num, held.last_refresh), (1, later));
        assert_eq!(record(&harness).unwrap().finished_num, 0);
    }

    #[test]
    fn a_relogin_before_the_refresh_registers_the_unfinished_groups_again() {
        let mut harness = opened();
        kill(&mut harness, ROUTINE_BACKUP);
        let before = registered(&harness).len();

        harness.relogin();

        let again = &registered(&harness)[before..];
        assert_eq!(again.len(), ROUTINE_REFRESH_NUM as usize - 1);
        assert!(!again.contains(&routine_group(ROUTINE_BACKUP)));
    }

    #[test]
    fn closing_unloads_every_group_and_tells_the_world() {
        let mut harness = opened();
        let ids = drawn(&harness);
        let player = harness.player;

        assert!(close(&mut harness.world, player, ROUTINE_SNOW_MOUNTAIN));
        harness.settle();

        let mut unloaded = force_unloaded(&harness);
        unloaded.sort();
        let groups: Vec<GroupId> = ids.iter().map(|&id| routine_group(id)).collect();
        assert_eq!(unloaded, groups);
        assert_eq!(record(&harness), None);
        assert_eq!(harness.sent_of::<WorldRoutineTypeCloseNotify>().len(), 1);
        assert!(!close(&mut harness.world, player, ROUTINE_SNOW_MOUNTAIN));
    }

    #[test]
    fn the_world_notify_lists_each_routine_and_the_next_refresh() {
        let harness = opened();

        let notify = world_notify(&harness.world, harness.player);

        let [kind] = &notify.world_routine_type_list[..] else {
            panic!("one type");
        };
        assert_eq!(kind.routine_type, ROUTINE_SNOW_MOUNTAIN);
        assert_eq!(kind.world_routine_info_list.len(), 3);
        assert!(kind.next_refresh_time > record(&harness).unwrap().last_refresh);
    }

    #[test]
    fn the_offering_action_names_the_snow_mountain() {
        assert_eq!(
            type_by_name("ROUTINE_SNOW_MOUNTAIN"),
            Some(ROUTINE_SNOW_MOUNTAIN)
        );
        assert_eq!(type_by_name("ROUTINE_TYPE_NONE"), None);
    }

    fn now(harness: &Harness) -> u64 {
        harness.world.resource::<WallClock>().now().0
    }
}
