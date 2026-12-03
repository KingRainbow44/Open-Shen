//! Official `PlayerReunionComp` and `ReunionHandler` against the world: hooks, timer, requests.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::DailyRules;
use open_shen_player_core::basic::props::level;
use open_shen_player_core::basic::time::LoginTimes;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_player_core::item::{self, ActionReason};
use open_shen_player_watcher::{
    self as watcher, WatcherConfig, WatcherId, WatcherKind, WatcherProgressed, WatcherStatus,
};
use open_shen_proto::Command;
use open_shen_proto::game::{
    ActionReasonType, GetReunionMissionInfoReq, GetReunionMissionInfoRsp, GetReunionSignInInfoReq,
    GetReunionSignInInfoRsp, ReunionActivateNotify, ReunionBriefInfo, ReunionBriefInfoReq,
    ReunionBriefInfoRsp, ReunionDailyRefreshNotify, ReunionGiftsInfo, ReunionGiftsNotify,
    ReunionMissionInfo, ReunionPrivilegeChangeNotify, ReunionPrivilegeInfo, ReunionSettleNotify,
    ReunionSignInInfo, ReunionWatcherInfo, TakeAllReunionSignInRewardReq,
    TakeAllReunionSignInRewardRsp, TakeReunionGiftsRewardReq, TakeReunionGiftsRsp,
    TakeReunionGiftsWatcherReq, TakeReunionMissionRewardReq, TakeReunionMissionRewardRsp,
    TakeReunionSignInRewardReq, TakeReunionSignInRewardRsp, TakeReunionWatcherRewardReq,
    TakeReunionWatcherRewardRsp, UpdateReunionWatcherNotify,
};
use open_shen_resources::formula::reward;
use open_shen_resources::{
    ResourcePack, ReunionScheduleRow, ReunionTables, ReunionV2GiftWatcherRow, WatcherTriggerType,
};
use open_shen_types::{ItemCount, ItemLimitType, Retcode, RewardId, UnixMillis};
use tracing::{debug, error, warn};

use crate::ReunionReads;
use crate::config::{
    GiftRules, Rules, current_schedule, gift_completions, gift_reward_group, gift_target,
    gift_watcher_set, v2_watcher_set, watcher_set,
};
use crate::record::{
    Absence, Active, GiftClaims, Reunion, eligible, gifts_eligible, open_day_start,
};

/// Runtime only: the timer that settles the reunion at its finish time.
#[derive(Component, Clone, Copy, Debug)]
struct SettleTimer(TimerId);

/// Runtime only: the notifies the login hook owes, sent by the burst as the hook's are dropped.
#[derive(Component, Clone, Copy, Debug, Default)]
struct LoginNotifies {
    settle: bool,
    activate: bool,
}

/// Runtime only: each gift task's completions 7964 has told, from the login burst on.
#[derive(Component, Clone, Debug, Default)]
struct GiftsHeard(BTreeMap<u32, u32>);

impl GiftsHeard {
    /// True when `completions` is past what was told, which it then becomes.
    fn advance(&mut self, task_id: u32, completions: u32) -> bool {
        let heard = self.0.entry(task_id).or_default();
        let past = completions > *heard;
        *heard = (*heard).max(completions);
        past
    }
}

fn pack(world: &World) -> Arc<ResourcePack> {
    world.resource::<GameData>().0.clone()
}

fn tables(pack: &ResourcePack) -> &ReunionTables {
    &pack.activity().reunion
}

fn now(world: &World) -> UnixMillis {
    world.resource::<WallClock>().now()
}

fn secs(at: UnixMillis) -> u32 {
    u32::try_from(at.as_secs()).unwrap_or(u32::MAX)
}

fn record(world: &World, player: Entity) -> Reunion {
    world.get::<Reunion>(player).cloned().unwrap_or_default()
}

fn send_to<M: Command>(world: &mut World, player: Entity, message: M) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    send(world, Recipient::Player(uid), message);
}

fn watcher_id(id: u32) -> WatcherId {
    WatcherId::new(WatcherKind::Reunion, id)
}

fn v2_watcher_id(id: u32) -> WatcherId {
    WatcherId::new(WatcherKind::ReunionV2, id)
}

fn gift_watcher_id(id: u32) -> WatcherId {
    WatcherId::new(WatcherKind::ReunionV2Gift, id)
}

/// The activated reunion that has not run out, as official `isActivated && !isFinished`.
fn running(world: &World, player: Entity) -> Option<Active> {
    let active = world.get::<Reunion>(player)?.active.clone()?;
    (!active.is_finished(now(world))).then_some(active)
}

fn unlocked(world: &World, player: Entity) -> impl Fn(u32) -> bool {
    let last_activate = record(world, player).last_activate;
    let daily = *world.resource::<DailyRules>();
    let now = now(world);
    move |day| now >= open_day_start(last_activate, day, daily)
}

/// Official `onLogin`; a relogin's held entity keeps its watchers and only gets the notify.
pub(crate) fn on_login(world: &mut World, player: Entity) {
    world.entity_mut(player).remove::<GiftsHeard>();

    let reads = world
        .get_resource::<ReunionReads>()
        .copied()
        .unwrap_or_default();
    if (reads.is_relogin)(world, player) {
        let resend = LoginNotifies {
            activate: true,
            ..LoginNotifies::default()
        };
        world.entity_mut(player).insert(resend);
        return;
    }

    let new_player = world
        .get::<LoginTimes>(player)
        .is_none_or(|times| times.last == UnixMillis(0));
    let notifies = LoginNotifies {
        settle: settle_if_finished(world, player),
        activate: try_activate(world, player, new_player),
    };
    world.entity_mut(player).insert(notifies);
    start_settle_timer(world, player);

    let Some(active) = running(world, player) else {
        return;
    };
    add_watchers(world, player, &active);
    let daily = *world.resource::<DailyRules>();
    let pack = pack(world);
    let now = now(world);
    update(world, player, |active| {
        active.auto_sign_in(tables(&pack), now, daily);
        active.refresh_privilege(now, daily);
    });
}

/// Official `onDailyRefresh`: a finished one settles, a running one signs in and is resent.
pub(crate) fn on_player_event(world: &mut World, event: &PlayerEvent) {
    if !matches!(event.kind, PlayerEventKind::DailyRefresh { .. }) {
        return;
    }
    let player = event.player;
    settle_if_finished(world, player);
    if running(world, player).is_none() {
        return;
    }

    let daily = *world.resource::<DailyRules>();
    let pack = pack(world);
    let now = now(world);
    update(world, player, |active| {
        active.auto_sign_in(tables(&pack), now, daily);
        active.refresh_privilege(now, daily);
    });

    let notify = ReunionDailyRefreshNotify {
        reunion_brief_info: Some(brief_info(world, player)),
        ..ReunionDailyRefreshNotify::default()
    };
    send_to(world, player, notify);
}

/// Runs `step` on the running reunion and writes back only a change, which dirties the save.
fn update(world: &mut World, player: Entity, step: impl FnOnce(&mut Active)) {
    let mut record = record(world, player);
    let Some(active) = record.active.as_mut() else {
        return;
    };
    let before = active.clone();
    step(active);
    if *active != before {
        world.entity_mut(player).insert(record);
    }
}

/// Official `tryRefreshReunion` after its settle; true when it activated one.
fn try_activate(world: &mut World, player: Entity, new_player: bool) -> bool {
    if world
        .get::<Reunion>(player)
        .is_some_and(|record| record.active.is_some())
    {
        return false;
    }

    let pack = pack(world);
    let Some(schedule) = current_schedule(tables(&pack)) else {
        return false;
    };
    let Some(rules) = Rules::from_consts(&pack.item().const_values) else {
        warn!("CONST_VALUE_REUNION_PARAM is missing or short; no reunion activates");
        return false;
    };
    let absence = Absence {
        level: level(world, player),
        last_login: if new_player {
            UnixMillis(0)
        } else {
            world
                .get::<LoginTimes>(player)
                .map_or(UnixMillis(0), |times| times.last)
        },
        now: now(world),
    };
    let daily = *world.resource::<DailyRules>();
    let activates = eligible(&record(world, player), absence, schedule, rules, daily);
    if activates {
        activate(world, player, schedule.clone(), rules, absence);
    }

    activates
}

/// Official `internalActivateReunion` and `postActivate`, less the notify the burst sends.
fn activate(
    world: &mut World,
    player: Entity,
    schedule: ReunionScheduleRow,
    rules: Rules,
    absence: Absence,
) {
    let pack = pack(world);
    let tables = tables(&pack);
    let daily = *world.resource::<DailyRules>();
    let now = now(world);

    let mut active = Active::start(&schedule, now, rules);
    active.auto_sign_in(tables, now, daily);
    let group = tables
        .missions
        .get(active.mission.mission_id)
        .map(|row| row.watcher_group_id);
    match group {
        Some(group) => active.mission.watchers = watcher_set(tables, group, level(world, player)),
        None => error!(
            "reunion mission {} has no row; it starts with no watchers",
            active.mission.mission_id
        ),
    }
    active.refresh_privilege(now, daily);

    let previous = record(world, player);
    let gift_rules = GiftRules::from_consts(&pack.item().const_values);
    if gift_rules.is_none() {
        warn!("CONST_VALUE_REUNION_WP_PARAM is missing or short; no Reunion Gifts unlock");
    }
    active.gifts = gift_rules.is_some_and(|rules| gifts_eligible(&previous, absence, rules, daily));

    let record = Reunion {
        last_activate: now,
        last_gift_activate: if active.gifts {
            now
        } else {
            previous.last_gift_activate
        },
        active: Some(active.clone()),
    };
    world.entity_mut(player).insert(record);
    add_watchers(world, player, &active);
    debug!("reunion {} activated for {player}", schedule.id);
}

/// Official `sendReunionActivateNotify`: empty unless one is activated, finished or not.
fn activate_notify(world: &World, player: Entity) -> ReunionActivateNotify {
    let activated = world
        .get::<Reunion>(player)
        .is_some_and(|record| record.active.is_some());
    if !activated {
        return ReunionActivateNotify::default();
    }

    ReunionActivateNotify {
        reunion_brief_info: Some(brief_info(world, player)),
        is_activate: true,
        ..ReunionActivateNotify::default()
    }
}

pub(crate) fn notify_login(world: &mut World, player: Entity) {
    let Some(notifies) = world.entity_mut(player).take::<LoginNotifies>() else {
        return;
    };
    if notifies.settle {
        send_to(world, player, ReunionSettleNotify::default());
    }
    if notifies.activate {
        let notify = activate_notify(world, player);
        send_to(world, player, notify);
    }
    start_gifts_heard(world, player);
}

/// From here on a gift task's next completion sends 7964; the login's own steps send none.
fn start_gifts_heard(world: &mut World, player: Entity) {
    if !running(world, player).is_some_and(|active| active.gifts) {
        return;
    }
    let pack = pack(world);
    let tables = tables(&pack);

    let heard = gift_watcher_set(tables)
        .into_iter()
        .filter_map(|id| tables.v2_gift_watchers.get(id))
        .map(|row| {
            let cur = gift_progress(world, player, row.id);
            (row.id, gift_completions(row, cur))
        })
        .collect();
    world.entity_mut(player).insert(GiftsHeard(heard));
}

/// The gift tasks, the mission's 3.4 watchers, then the V2 schedule's, which have no level range.
fn add_watchers(world: &mut World, player: Entity, active: &Active) {
    let pack = pack(world);
    let tables = tables(&pack);
    let gift_ids = if active.gifts {
        gift_watcher_set(tables)
    } else {
        BTreeSet::new()
    };
    let gifts = gift_ids.into_iter().filter_map(|id| {
        let row = tables.v2_gift_watchers.get(id)?;
        Some((
            gift_watcher_id(id),
            WatcherConfig::new(&row.trigger_config, gift_target(row)),
        ))
    });
    let mission = active.mission.watchers.iter().filter_map(|id| {
        let row = tables.watchers.get(*id)?;
        Some((
            watcher_id(*id),
            WatcherConfig::new(&row.trigger_config, row.progress),
        ))
    });
    let v2 = v2_watcher_set(tables).into_iter().filter_map(|id| {
        let row = tables.v2_watchers.get(id)?;
        Some((
            v2_watcher_id(id),
            WatcherConfig::new(&row.trigger_config, row.progress),
        ))
    });
    let all = gifts.chain(mission).chain(v2);
    watcher::add_all(world, player, all.collect::<Vec<_>>());
}

/// Official `internalDeactivateReunion` for a reunion past its finish time; true if it settled.
fn settle_if_finished(world: &mut World, player: Entity) -> bool {
    let now = now(world);
    let mut record = record(world, player);
    let Some(active) = record.active.take_if(|active| active.is_finished(now)) else {
        return false;
    };

    for id in &active.mission.watchers {
        watcher::delete(world, player, watcher_id(*id));
    }
    watcher::delete_kind(world, player, WatcherKind::ReunionV2);
    watcher::delete_kind(world, player, WatcherKind::ReunionV2Gift);
    world.entity_mut(player).insert(record);
    send_to(world, player, ReunionSettleNotify::default());

    true
}

/// Official `updateReunionSettleTimer`.
fn start_settle_timer(world: &mut World, player: Entity) {
    if let Some(SettleTimer(old)) = world.entity_mut(player).take::<SettleTimer>() {
        cancel(world, old);
    }
    let Some(active) = running(world, player) else {
        return;
    };
    let spec = TimerSpec {
        clock: Clock::Wall,
        delay: active.finish.saturating_since(now(world)),
        repeat: Repeat::Once,
        owner: player,
        callback: on_settle_timer,
        payload: 0,
    };
    match schedule(world, spec) {
        Ok(id) => {
            world.entity_mut(player).insert(SettleTimer(id));
        }
        Err(error) => error!("reunion settle timer for {player} not scheduled: {error}"),
    }
}

/// A clock set back makes the timer fire before the finish, so it is armed again.
fn on_settle_timer(world: &mut World, fired: Fired) {
    world.entity_mut(fired.owner).remove::<SettleTimer>();
    settle_if_finished(world, fired.owner);
    start_settle_timer(world, fired.owner);
}

/// Official `onWatcherProgressUpdate`; a V2 finish sends nothing, as no 7.2 notify is recovered.
pub(crate) fn on_watcher_progressed(world: &mut World, event: &WatcherProgressed) {
    if event.watcher_id.kind != WatcherKind::Reunion || event.status != WatcherStatus::Finished {
        return;
    }
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let Some(mut active) = running(world, player) else {
        return;
    };
    let pack = pack(world);
    let id = event.watcher_id.id;
    if !active.watcher_finished(tables(&pack), id) {
        return;
    }

    let mission_id = active.mission.mission_id;
    update(world, player, |kept| *kept = active);
    let notify = UpdateReunionWatcherNotify {
        mission_id,
        watcher_info: Some(watcher_info(world, player, id)),
        ..UpdateReunionWatcherNotify::default()
    };
    send_to(world, player, notify);
}

/// A V2 watcher's first finish steps the gift tasks of its type; the V2 one sends nothing.
pub(crate) fn on_v2_watcher_progressed(world: &mut World, event: &WatcherProgressed) {
    if event.watcher_id.kind != WatcherKind::ReunionV2 {
        return;
    }
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };

    let pack = pack(world);
    let now = now(world);
    let mut code = None;
    update(world, player, |active| {
        code = active.v2_finish_report(tables(&pack), now, event);
    });

    if let Some(code) = code {
        let kind = WatcherTriggerType::ReunionFinishWatcher;
        watcher::report(world, player, kind, code, 1);
    }
}

/// A gift task's completion resends the gifts info, as a 3.4 mission watcher's finish is sent.
pub(crate) fn on_gift_watcher_progressed(world: &mut World, event: &WatcherProgressed) {
    if event.watcher_id.kind != WatcherKind::ReunionV2Gift {
        return;
    }
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let Some(active) = running(world, player) else {
        return;
    };

    let pack = pack(world);
    let Some(row) = tables(&pack).v2_gift_watchers.get(event.watcher_id.id) else {
        return;
    };
    let completions = gift_completions(row, event.cur);
    let due = world
        .get_mut::<GiftsHeard>(player)
        .is_some_and(|mut heard| heard.advance(row.id, completions));
    if !due {
        return;
    }

    let notify = ReunionGiftsNotify {
        gifts_info: gifts_info(world, player, &active),
        ..ReunionGiftsNotify::default()
    };
    if notify.gifts_info.is_some() {
        send_to(world, player, notify);
    }
}

/// Official `fillWatcherInfo`: a finished watcher shows its target as progress.
fn watcher_info(world: &World, player: Entity, id: u32) -> ReunionWatcherInfo {
    let pack = pack(world);
    let reunion = record(world, player);
    let Some(row) = tables(&pack).watchers.get(id) else {
        return ReunionWatcherInfo {
            watcher_id: id,
            ..ReunionWatcherInfo::default()
        };
    };
    let mission = reunion
        .active
        .map(|active| active.mission)
        .unwrap_or_default();
    let cur_progress = if mission.finished.contains(&id) {
        row.progress
    } else {
        watcher::progress(world, player, watcher_id(id)).map_or(0, |progress| progress.cur)
    };
    let daily = *world.resource::<DailyRules>();
    let unlock = open_day_start(reunion.last_activate, row.reward_unlock_day, daily);

    ReunionWatcherInfo {
        watcher_id: id,
        cur_progress,
        total_progress: row.progress,
        is_taken_reward: mission.taken.contains(&id),
        reward_unlock_time: secs(unlock),
        ..ReunionWatcherInfo::default()
    }
}

/// Official `fillBriefInfo`.
fn brief_info(world: &World, player: Entity) -> ReunionBriefInfo {
    let reunion = record(world, player);
    let Some(active) = reunion.active.as_ref() else {
        return ReunionBriefInfo::default();
    };
    let pack = pack(world);
    let daily = *world.resource::<DailyRules>();

    ReunionBriefInfo {
        finish_time: secs(active.finish),
        is_taken_first_gift: active.first_gift_taken,
        first_gift_reward_id: active.first_gift_reward_id,
        sign_in_config_id: active.sign_in.config_id,
        sign_in_has_reward: active.has_sign_in_reward(),
        mission_id: active.mission.mission_id,
        mission_has_reward: active.has_mission_reward(tables(&pack), unlocked(world, player)),
        privilege_id: active.privilege.privilege_id,
        version: active.version.clone(),
        start_time: secs(reunion.last_activate),
        first_day_start_time: secs(open_day_start(reunion.last_activate, 0, daily)),
        privilege_info: Some(privilege_info(active)),
        gifts_info: gifts_info(world, player, active),
        ..ReunionBriefInfo::default()
    }
}

/// The brief's 955, the claims' reply and 7964; none while the gifts are off.
fn gifts_info(world: &World, player: Entity, active: &Active) -> Option<ReunionGiftsInfo> {
    if !active.gifts {
        return None;
    }
    let pack = pack(world);
    let tables = tables(&pack);
    let claims = &active.gift_claims;

    let tasks = gift_watcher_set(tables)
        .into_iter()
        .filter_map(|id| tables.v2_gift_watchers.get(id))
        .map(|row| gift_task_info(world, player, claims, row))
        .collect();

    Some(ReunionGiftsInfo {
        cur_score: claims.score,
        reward_group_id: gift_reward_group(tables).unwrap_or(0),
        watcher_list: tasks,
        is_activated: true,
        taken_reward_id_list: claims.taken_rewards.iter().copied().collect(),
        ..ReunionGiftsInfo::default()
    })
}

/// A task's whole run as its progress; taken once every completion is claimed.
fn gift_task_info(
    world: &World,
    player: Entity,
    claims: &GiftClaims,
    row: &ReunionV2GiftWatcherRow,
) -> ReunionWatcherInfo {
    let total = gift_target(row);
    let cur = gift_progress(world, player, row.id);
    let claimed = claims.completions.get(&row.id).copied().unwrap_or(0);

    ReunionWatcherInfo {
        watcher_id: row.id,
        cur_progress: cur.min(total),
        total_progress: total,
        is_taken_reward: claimed >= row.max_count,
        ..ReunionWatcherInfo::default()
    }
}

fn gift_progress(world: &World, player: Entity, id: u32) -> u32 {
    watcher::progress(world, player, gift_watcher_id(id)).map_or(0, |progress| progress.cur)
}

/// Official `ReunionPrivilegeRecord::toClient`.
fn privilege_info(active: &Active) -> ReunionPrivilegeInfo {
    ReunionPrivilegeInfo {
        privilege_id: active.privilege.privilege_id,
        cur_day_count: active.privilege.cur_day_count,
        total_count: active.privilege.total_count,
        ..ReunionPrivilegeInfo::default()
    }
}

fn sign_in_info(active: &Active) -> ReunionSignInInfo {
    ReunionSignInInfo {
        config_id: active.sign_in.config_id,
        sign_in_count: active.sign_in.count,
        last_sign_in_time: secs(active.sign_in.last),
        reward_day_list: active.sign_in.reward_days.clone(),
        ..ReunionSignInInfo::default()
    }
}

/// Official `fillMissionInfo`: disused watchers are left out.
fn mission_info(world: &World, player: Entity, active: &Active) -> ReunionMissionInfo {
    let pack = pack(world);
    let watchers = &tables(&pack).watchers;
    let live = active
        .mission
        .watchers
        .iter()
        .filter(|id| watchers.get(**id).is_some_and(|row| !row.is_disuse));
    ReunionMissionInfo {
        mission_id: active.mission.mission_id,
        watcher_list: live.map(|id| watcher_info(world, player, *id)).collect(),
        cur_score: active.mission.score,
        is_taken_reward_list: active.mission.taken_rewards.clone(),
        ..ReunionMissionInfo::default()
    }
}

/// Official `checkGrantRewards` then `grantRewards` over the reward ids; 0 pays nothing.
fn grant_rewards(
    world: &mut World,
    player: Entity,
    rewards: &[RewardId],
    reason: ActionReasonType,
) -> Result<(), Retcode> {
    let pack = pack(world);
    let mut lines_of = Vec::new();
    for &reward_id in rewards.iter().filter(|id| id.0 != 0) {
        let lines = reward::items(&pack, reward_id).map_err(|error| {
            warn!("reunion reward {}: {error}", reward_id.0);
            Retcode::NOT_FOUND_CONFIG
        })?;
        lines_of.push((reward_id, lines));
    }
    let items: Vec<ItemCount> = lines_of
        .iter()
        .flat_map(|(_, lines)| lines.clone())
        .collect();
    if items.is_empty() {
        return Ok(());
    }

    let reason = ActionReason::limited(reason, ItemLimitType::REUNION_REWARD);
    item::check_grant(world, player, &items, reason).map_err(|code| Retcode(code.0))?;
    let mut kept = Vec::new();
    for (reward_id, lines) in lines_of {
        if item::check_and_record_reward(world, player, reward_id, reason.item_limit) {
            kept.extend(lines);
        }
    }
    item::grant(world, player, &kept, reason);
    Ok(())
}

/// The handlers' `isReunionActivated` and the steps' `isFinished`, both 9002.
fn claimable(world: &World, player: Entity) -> Result<Active, Retcode> {
    running(world, player).ok_or(Retcode::REUNION_NOT_ACTIVATED)
}

pub(crate) fn on_brief_info(
    world: &mut World,
    ctx: &HandlerCtx,
    _req: ReunionBriefInfoReq,
) -> ReunionBriefInfoRsp {
    let Some(active) = record(world, ctx.player).active else {
        return ReunionBriefInfoRsp::default();
    };
    if active.is_finished(now(world)) {
        return ReunionBriefInfoRsp {
            is_activate: true,
            retcode: Retcode::REUNION_FINISHED.0,
            ..ReunionBriefInfoRsp::default()
        };
    }
    ReunionBriefInfoRsp {
        is_activate: true,
        reunion_brief_info: Some(brief_info(world, ctx.player)),
        ..ReunionBriefInfoRsp::default()
    }
}

pub(crate) fn on_sign_in_info(
    world: &mut World,
    ctx: &HandlerCtx,
    _req: GetReunionSignInInfoReq,
) -> GetReunionSignInInfoRsp {
    let Some(active) = record(world, ctx.player).active else {
        return GetReunionSignInInfoRsp {
            retcode: Retcode::REUNION_NOT_ACTIVATED.0,
            ..GetReunionSignInInfoRsp::default()
        };
    };
    GetReunionSignInInfoRsp {
        sign_in_info: Some(sign_in_info(&active)),
        ..GetReunionSignInInfoRsp::default()
    }
}

/// Official `takeSignInReward`: the day's rewards, then the day marked.
pub(crate) fn on_take_sign_in(
    world: &mut World,
    ctx: &HandlerCtx,
    req: TakeReunionSignInRewardReq,
) -> TakeReunionSignInRewardRsp {
    let taken = take_sign_in(world, ctx.player, req.reward_day);
    match taken {
        Ok(active) => TakeReunionSignInRewardRsp {
            sign_in_info: Some(sign_in_info(&active)),
            ..TakeReunionSignInRewardRsp::default()
        },
        Err(retcode) => {
            debug!(
                "reunion sign-in day {} refused: {retcode:?}",
                req.reward_day
            );
            TakeReunionSignInRewardRsp {
                retcode: retcode.0,
                ..TakeReunionSignInRewardRsp::default()
            }
        }
    }
}

/// 7.2's sign-in claim of every claimable day; official 3.4 claims one.
pub(crate) fn on_take_all_sign_in(
    world: &mut World,
    ctx: &HandlerCtx,
    req: TakeAllReunionSignInRewardReq,
) -> TakeAllReunionSignInRewardRsp {
    let taken = take_all_sign_in(world, ctx.player, &req.reward_day_list);
    match taken {
        Ok(active) => TakeAllReunionSignInRewardRsp {
            sign_in_info: Some(sign_in_info(&active)),
            ..TakeAllReunionSignInRewardRsp::default()
        },
        Err(retcode) => {
            debug!(
                "reunion sign-in days {:?} refused: {retcode:?}",
                req.reward_day_list
            );
            TakeAllReunionSignInRewardRsp {
                retcode: retcode.0,
                ..TakeAllReunionSignInRewardRsp::default()
            }
        }
    }
}

fn take_all_sign_in(world: &mut World, player: Entity, days: &[u32]) -> Result<Active, Retcode> {
    let mut active = claimable(world, player)?;
    let pack = pack(world);
    let rewards = active.sign_in_rewards_all(tables(&pack), days)?;
    grant_rewards(
        world,
        player,
        &rewards,
        ActionReasonType::REUNION_SIGN_IN_REWARD,
    )?;

    active.sign_in.reward_days.extend(days);
    let kept = active.clone();
    update(world, player, |stored| *stored = kept);

    Ok(active)
}

fn take_sign_in(world: &mut World, player: Entity, day: u32) -> Result<Active, Retcode> {
    let mut active = claimable(world, player)?;
    let pack = pack(world);
    let rewards = active.sign_in_rewards(tables(&pack), day)?;
    grant_rewards(
        world,
        player,
        &rewards,
        ActionReasonType::REUNION_SIGN_IN_REWARD,
    )?;

    active.sign_in.reward_days.push(day);
    let kept = active.clone();
    update(world, player, |stored| *stored = kept);
    Ok(active)
}

pub(crate) fn on_mission_info(
    world: &mut World,
    ctx: &HandlerCtx,
    _req: GetReunionMissionInfoReq,
) -> GetReunionMissionInfoRsp {
    let Some(active) = record(world, ctx.player).active else {
        return GetReunionMissionInfoRsp {
            retcode: Retcode::REUNION_NOT_ACTIVATED.0,
            ..GetReunionMissionInfoRsp::default()
        };
    };
    GetReunionMissionInfoRsp {
        mission_info: Some(mission_info(world, ctx.player, &active)),
        ..GetReunionMissionInfoRsp::default()
    }
}

/// Official `takeMissionWatcherReward`, plus the mission info only 7.2's reply has.
pub(crate) fn on_take_watcher(
    world: &mut World,
    ctx: &HandlerCtx,
    req: TakeReunionWatcherRewardReq,
) -> TakeReunionWatcherRewardRsp {
    let taken = take_watcher(world, ctx.player, req.watcher_id);
    let mut rsp = TakeReunionWatcherRewardRsp {
        mission_id: req.mission_id,
        watcher_id: req.watcher_id,
        ..TakeReunionWatcherRewardRsp::default()
    };
    match taken {
        Ok(active) => rsp.mission_info = Some(mission_info(world, ctx.player, &active)),
        Err(retcode) => {
            debug!(
                "reunion watcher {} claim refused: {retcode:?}",
                req.watcher_id
            );
            rsp.retcode = retcode.0;
        }
    }

    rsp
}

fn take_watcher(world: &mut World, player: Entity, id: u32) -> Result<Active, Retcode> {
    let mut active = claimable(world, player)?;
    let pack = pack(world);
    let row = active
        .watcher_claim(tables(&pack), id, unlocked(world, player))?
        .clone();
    grant_rewards(
        world,
        player,
        &[row.reward_id],
        ActionReasonType::REUNION_WATCHER_REWARD,
    )?;

    active.take_watcher(&row);
    let kept = active.clone();
    update(world, player, |stored| *stored = kept);
    Ok(active)
}

/// Official `takeMissionReward`, under the watcher reward's reason as official.
pub(crate) fn on_take_mission(
    world: &mut World,
    ctx: &HandlerCtx,
    req: TakeReunionMissionRewardReq,
) -> TakeReunionMissionRewardRsp {
    let taken = take_mission(world, ctx.player, req.reward_index);
    let mut rsp = TakeReunionMissionRewardRsp {
        reward_index: req.reward_index,
        reward_id: req.reward_id,
        ..TakeReunionMissionRewardRsp::default()
    };
    match taken {
        Ok(active) => rsp.mission_info = Some(mission_info(world, ctx.player, &active)),
        Err(retcode) => {
            debug!(
                "reunion breakpoint {} refused: {retcode:?}",
                req.reward_index
            );
            rsp.retcode = retcode.0;
        }
    }
    rsp
}

fn take_mission(world: &mut World, player: Entity, index: u32) -> Result<Active, Retcode> {
    let mut active = claimable(world, player)?;
    let pack = pack(world);
    let reward_id = active.mission_reward(tables(&pack), index)?;
    let reason = ActionReasonType::REUNION_WATCHER_REWARD;
    grant_rewards(world, player, &[reward_id], reason)?;

    active.take_mission_reward(index);
    let kept = active.clone();
    update(world, player, |stored| *stored = kept);
    Ok(active)
}

/// A gift task's claim (28556): its completions since the last claim join the EXP.
pub(crate) fn on_take_gift_task(
    world: &mut World,
    ctx: &HandlerCtx,
    req: TakeReunionGiftsWatcherReq,
) -> TakeReunionGiftsRsp {
    let taken = take_gift_task(world, ctx.player, req.watcher_id);
    if let Err(retcode) = &taken {
        debug!(
            "reunion gift task {} claim refused: {retcode:?}",
            req.watcher_id
        );
    }

    gifts_rsp(world, ctx.player, taken)
}

fn take_gift_task(world: &mut World, player: Entity, id: u32) -> Result<Active, Retcode> {
    let mut active = claimable(world, player)?;
    let pack = pack(world);
    let cur = gift_progress(world, player, id);
    active.claim_gift_task(tables(&pack), id, cur)?;

    let kept = active.clone();
    update(world, player, |stored| *stored = kept);

    Ok(active)
}

/// The gift breakpoints' claim (3350), one row or every reached one, paid whole or refused.
pub(crate) fn on_take_gift_rewards(
    world: &mut World,
    ctx: &HandlerCtx,
    req: TakeReunionGiftsRewardReq,
) -> TakeReunionGiftsRsp {
    let taken = take_gift_rewards(world, ctx.player, &req.reward_id_list);
    if let Err(retcode) = &taken {
        debug!(
            "reunion gift breakpoints {:?} refused: {retcode:?}",
            req.reward_id_list
        );
    }

    gifts_rsp(world, ctx.player, taken)
}

fn take_gift_rewards(world: &mut World, player: Entity, ids: &[u32]) -> Result<Active, Retcode> {
    let mut active = claimable(world, player)?;
    let pack = pack(world);
    let rewards = active.gift_rewards(tables(&pack), ids)?;
    let reason = ActionReasonType::REUNION_WP_REWARD;
    grant_rewards(world, player, &rewards, reason)?;

    active.take_gift_rewards(ids);
    let kept = active.clone();
    update(world, player, |stored| *stored = kept);

    Ok(active)
}

/// 6777: the gifts info on success, which the page takes as its new copy.
fn gifts_rsp(world: &World, player: Entity, taken: Result<Active, Retcode>) -> TakeReunionGiftsRsp {
    match taken {
        Ok(active) => TakeReunionGiftsRsp {
            gifts_info: gifts_info(world, player, &active),
            ..TakeReunionGiftsRsp::default()
        },
        Err(retcode) => TakeReunionGiftsRsp {
            retcode: retcode.0,
            ..TakeReunionGiftsRsp::default()
        },
    }
}

/// Official `addPrivilegeCount` with its `ReunionPrivilegeChangeNotify`; false while none runs.
pub(crate) fn use_privilege(world: &mut World, player: Entity) -> bool {
    let Some(mut active) = running(world, player) else {
        return false;
    };

    active.use_privilege();
    let notify = ReunionPrivilegeChangeNotify {
        privilege_info: Some(privilege_info(&active)),
        ..ReunionPrivilegeChangeNotify::default()
    };
    update(world, player, |stored| *stored = active);
    send_to(world, player, notify);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gift_task_is_told_once_per_completion() {
        let mut heard = GiftsHeard(BTreeMap::from([(53101, 2)]));

        assert!(!heard.advance(53101, 2));
        assert!(heard.advance(53101, 3));
        assert!(!heard.advance(53101, 3));
        assert!(!heard.advance(53101, 1));
        assert!(heard.advance(53101, 5));
        assert!(!heard.advance(53103, 0));
        assert!(heard.advance(53103, 1));
    }
}
