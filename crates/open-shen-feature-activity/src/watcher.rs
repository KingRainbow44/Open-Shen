//! Activity watchers on the client and their reward claims (official `takeWatcherReward`).

use open_shen_ecs::prelude::*;
use open_shen_player_core::item::{self, ActionReason};
use open_shen_player_watcher::table::Cx;
use open_shen_player_watcher::{
    self as watcher, Step, WatcherConfig, WatcherId, WatcherKind, WatcherProgressed, WatcherStatus,
};
use open_shen_proto::game::{ActionReasonType, ActivityUpdateWatcherNotify, ActivityWatcherInfo};
use open_shen_resources::{NewActivityRow, ResourcePack, WatcherTriggerType, reward};
use open_shen_types::{ItemCount, Retcode};
use tracing::{debug, warn};

use crate::cond::update_conds;
use crate::exhibition::{self, ExhibitionChange, ExhibitionField};
use crate::expedition_path;
use crate::gcg_pve;
use crate::ids::{ActivityId, ExhibitionId};
use crate::index::ActivityIndex;
use crate::kind::kind_of;
use crate::record::Activities;
use crate::score::reward_item_limit;
use crate::send_to;

/// Official `ExhibitionAccumulableValueWatcher` is refreshable: a value held before it counts.
pub(crate) fn install_refreshes(world: &mut World) {
    let kind = WatcherTriggerType::ExhibitionAccumulableValue;
    watcher::set_leaf_refresh(world, kind, accumulable_value_now);
    let kind = WatcherTriggerType::ActivityScoreExceedValue;
    watcher::set_leaf_refresh(world, kind, score_exceed_value_now);
    let kind = WatcherTriggerType::ActivityExpeditionFinish;
    watcher::set_leaf_refresh(world, kind, expedition_path::finish_count_now);
}

/// Official `triggerActivityScoreChange`, after a score add that landed.
pub(crate) fn on_score_added(world: &mut World, player: Entity, activity: ActivityId, added: u32) {
    let kind = WatcherTriggerType::ActivityScoreExceedValue;
    watcher::report_with_cx(world, player, kind, &(activity, added), score_exceed_value);
}

/// Official `triggerExhibition*ValueIncrease`, after every write that landed.
pub(crate) fn on_exhibition_added(world: &mut World, player: Entity, change: &ExhibitionChange) {
    match change.field {
        ExhibitionField::Accumulable => {
            let kind = WatcherTriggerType::ExhibitionAccumulableValue;
            watcher::report_with(world, player, kind, change, accumulable_value);
        }
        ExhibitionField::Replaceable => {
            let kind = WatcherTriggerType::ExhibitionReplaceableValueSettleNum;
            watcher::report_with(world, player, kind, change, replaceable_settle_num);
        }
    }
}

/// Progress of a watcher of an open activity goes to the client; a finished auto-grant one pays.
pub(crate) fn on_progressed(world: &mut World, event: &WatcherProgressed) {
    if event.watcher_id.kind != WatcherKind::Activity {
        return;
    }
    let id = event.watcher_id.id;
    let data = world.resource::<GameData>().0.clone();
    if data.activity().watchers.get(id).is_none() {
        return;
    }
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let Some(activity) = world.resource::<ActivityIndex>().watcher(id) else {
        return;
    };
    let open = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity));
    let Some(record) = open.filter(|record| record.is_open()) else {
        return debug!("progress of watcher {id} outside an open activity ignored");
    };
    if record.finished_watchers.contains(&id) {
        return;
    }
    if event.status == WatcherStatus::Finished {
        return finish(world, player, activity, event.watcher_id);
    }

    send_watcher(world, player, activity, id);
    update_conds(world, player);
}

/// Official `onWatcherProgressUpdate`'s finish: the one notify goes last, after the auto claim.
fn finish(world: &mut World, player: Entity, activity: ActivityId, watcher_id: WatcherId) {
    let id = watcher_id.id;
    mark_finished(world, player, activity, &[id]);
    watcher::delete(world, player, watcher_id);

    let data = world.resource::<GameData>().0.clone();
    if let Some(row) = data.activity().activities.get(activity.0) {
        (kind_of(world, &row.activity_type).on_watcher_finished)(world, player, activity, id);
    }
    update_conds(world, player);

    let row = data.activity().watchers.get(id);
    if row.is_some_and(|row| row.is_auto_grant) {
        let reason = ActionReasonType::ACTIVITY_WATCHER;
        if let Err(retcode) = claim(world, player, activity, id, reason) {
            debug!("auto-grant watcher {id} not claimed: {retcode:?}");
        }
    }

    send_watcher(world, player, activity, id);
}

/// Official `takeWatcherReward`, then the conds `NOT_TAKE_ALL_WATCHER` reads; no watcher notify.
pub(crate) fn take_watcher_reward(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    watcher_id: u32,
    reason: ActionReasonType,
) -> Result<Vec<ItemCount>, Retcode> {
    let items = claim(world, player, activity, watcher_id, reason)?;
    update_conds(world, player);

    Ok(items)
}

/// Official `takeWatcherReward`: the checks in official order, then the grant and the claim.
fn claim(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    watcher_id: u32,
    reason: ActionReasonType,
) -> Result<Vec<ItemCount>, Retcode> {
    let now = world.resource::<WallClock>().now();
    let record = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity));
    let record = record
        .filter(|record| record.is_opening(now))
        .ok_or(Retcode::ACTIVITY_CLOSE)?;
    let index = world.resource::<ActivityIndex>();
    if index.watcher(watcher_id) != Some(activity) {
        return Err(Retcode::ACTIVITY_CLOSE);
    }
    if !record.finished_watchers.contains(&watcher_id) {
        return Err(Retcode::ACTIVITY_WATCHER_REWARD_NOT_FINISHED);
    }
    if record.taken_watchers.contains(&watcher_id) {
        return Err(Retcode::ACTIVITY_WATCHER_REWARD_TAKEN);
    }

    let data = world.resource::<GameData>().0.clone();
    let row = data
        .activity()
        .watchers
        .get(watcher_id)
        .ok_or(Retcode::ACTIVITY_CLOSE)?;
    let items = reward::items(&data, row.reward_id).unwrap_or_else(|error| {
        warn!("activity watcher {watcher_id} claimed without its reward: {error}");
        Vec::new()
    });
    let reason = ActionReason::limited(reason, reward_item_limit(&data, activity));
    item::check_grant(world, player, &items, reason).map_err(|code| Retcode(code.0))?;
    let items = if item::check_and_record_reward(world, player, row.reward_id, reason.item_limit) {
        item::grant(world, player, &items, reason);
        items
    } else {
        Vec::new()
    };
    if let Some(mut activities) = world.get_mut::<Activities>(player)
        && let Some(record) = activities.records.get_mut(&activity)
    {
        record.taken_watchers.insert(watcher_id);
    }
    if let Some(row) = data.activity().activities.get(activity.0) {
        let kind = kind_of(world, &row.activity_type);
        (kind.on_watcher_reward_taken)(world, player, activity, watcher_id);
    }

    Ok(items)
}

/// Official `fillWatcherProto`: finished shows its total, live its progress, anything else zeroes.
pub(crate) fn watcher_info(
    world: &World,
    player: Entity,
    activity: ActivityId,
    id: u32,
) -> Option<ActivityWatcherInfo> {
    let data = &world.resource::<GameData>().0;
    let total = data.activity().watchers.get(id)?.progress;
    let record = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity));
    let finished = record.is_some_and(|record| record.finished_watchers.contains(&id));
    let taken = record.is_some_and(|record| record.taken_watchers.contains(&id));
    let cur = if finished || taken {
        total
    } else {
        let id = WatcherId::new(WatcherKind::Activity, id);
        let Some(progress) = watcher::progress(world, player, id) else {
            return Some(ActivityWatcherInfo::default());
        };
        progress.cur
    };

    Some(ActivityWatcherInfo {
        watcher_id: id,
        cur_progress: cur,
        total_progress: total,
        is_taken_reward: taken,
        ..ActivityWatcherInfo::default()
    })
}

/// The row's watchers, but a card game PvE record's are its own schedule's reward watchers.
pub(crate) fn record_watchers(
    world: &World,
    player: Entity,
    data: &ResourcePack,
    row: &NewActivityRow,
) -> Vec<u32> {
    let record = world
        .get::<Activities>(player)
        .and_then(|all| all.get(ActivityId(row.activity_id)));
    let (Some(record), Some(activity_type)) = (record, row.activity_type.known()) else {
        return row.watchers.clone();
    };

    let rewards = gcg_pve::reward_watchers(data, activity_type).into_iter();
    let own = rewards.filter(|&(schedule, _)| schedule == record.schedule_id);
    let own: Vec<u32> = own.map(|(_, watcher)| watcher).collect();
    if own.is_empty() {
        row.watchers.clone()
    } else {
        own
    }
}

/// A save from before the finished set: a watcher saved at its total loads as finished.
pub(crate) fn restore_finished(world: &mut World, player: Entity, activity: ActivityId) {
    let data = world.resource::<GameData>().0.clone();
    let tables = data.activity();
    let Some(row) = tables.activities.get(activity.0) else {
        return;
    };

    let mut finished = Vec::new();
    for id in record_watchers(world, player, &data, row) {
        let Some(total) = tables.watchers.get(id).map(|row| row.progress) else {
            continue;
        };
        let saved =
            watcher::saved_progress(world, player, WatcherId::new(WatcherKind::Activity, id));
        // A total of 0 finishes through its add, with the notify and the auto claim.
        if saved.is_some_and(|cur| total > 0 && cur >= total) {
            finished.push(id);
        }
    }
    mark_finished(world, player, activity, &finished);
}

fn mark_finished(world: &mut World, player: Entity, activity: ActivityId, ids: &[u32]) {
    let record = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity));
    let Some(record) = record else {
        return;
    };
    if ids.iter().all(|id| record.finished_watchers.contains(id)) {
        return;
    }

    if let Some(mut activities) = world.get_mut::<Activities>(player)
        && let Some(record) = activities.records.get_mut(&activity)
    {
        record.finished_watchers.extend(ids);
    }
}

/// Official `ExhibitionAccumulableValueWatcher`: p0 the id, stepped by what the write added.
fn accumulable_value(config: &WatcherConfig, change: &ExhibitionChange) -> Option<Step> {
    let added = change.after - change.before;
    (config.param(0) == Some(change.id.0)).then_some(Step::Add(added))
}

/// Official `refreshProgressImpl`: only a watcher with no progress takes the held value.
fn accumulable_value_now(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    if cx.cur != 0 {
        return None;
    }
    let id = ExhibitionId(config.param(0)?);
    let held = exhibition::value(cx.world, cx.player, id).accumulable;
    (held != 0).then_some(Step::Add(held))
}

/// Official `ActivityScoreExceedValueWatcher`: p0 the activity, while its record is opening.
fn score_exceed_value(
    cx: &Cx,
    config: &WatcherConfig,
    &(activity, added): &(ActivityId, u32),
) -> Option<Step> {
    if config.param(0) != Some(activity.0) {
        return None;
    }
    opening_score(cx, activity).map(|_| Step::Add(added))
}

/// Official `refreshProgressImpl`: only a watcher with no progress takes the held score.
fn score_exceed_value_now(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    if cx.cur != 0 {
        return None;
    }
    let held = opening_score(cx, ActivityId(config.param(0)?))?;
    (held != 0).then_some(Step::Add(held))
}

/// The score of the player's record of `activity`, none unless it is opening now.
fn opening_score(cx: &Cx, activity: ActivityId) -> Option<u32> {
    let now = cx.world.resource::<WallClock>().now();
    let record = cx.world.get::<Activities>(cx.player)?.get(activity)?;
    record.is_opening(now).then_some(record.score)
}

/// Official `ExhibitionReplaceableValueSettleNumWatcher`: p0 the id, once per crossing of p1.
fn replaceable_settle_num(config: &WatcherConfig, change: &ExhibitionChange) -> Option<Step> {
    if config.param(0) != Some(change.id.0) {
        return None;
    }
    let target = config.param(1)?;
    let crossed = change.before < target && target <= change.after;
    crossed.then_some(Step::Add(1))
}

fn send_watcher(world: &mut World, player: Entity, activity: ActivityId, id: u32) {
    let Some(info) = watcher_info(world, player, activity, id) else {
        return;
    };
    let notify = ActivityUpdateWatcherNotify {
        activity_id: activity.0,
        watcher_info: Some(info),
        ..ActivityUpdateWatcherNotify::default()
    };
    send_to(world, player, notify);
}

#[cfg(test)]
mod tests {
    use open_shen_resources::TypeName;

    use super::*;
    use crate::record::ActivityPhase;
    use crate::score::{add_score, set_score_limit};
    use crate::testing::*;

    fn write(harness: &mut Harness, id: u32, field: ExhibitionField, value: u32) {
        let player = harness.player;
        exhibition::add(&mut harness.world, player, ExhibitionId(id), field, value);
        harness.settle();
    }

    fn add_score_mission(harness: &mut Harness, id: u32, activity: u32) -> WatcherId {
        let id = WatcherId::new(WatcherKind::BattlePass, id);
        let config = WatcherConfig {
            trigger: TypeName::Known(WatcherTriggerType::ActivityScoreExceedValue),
            params: [activity.to_string().as_str(), "", "", "", ""].map(Box::from),
            progress: 1_000,
        };
        watcher::add(&mut harness.world, harness.player, id, &config);
        id
    }

    fn mission_cur(harness: &Harness, id: WatcherId) -> u32 {
        let mission = watcher::progress(&harness.world, harness.player, id);
        mission.map_or(0, |mission| mission.cur)
    }

    fn add(harness: &mut Harness, amount: u32) {
        add_score(
            &mut harness.world,
            harness.player,
            ActivityId(BANNER),
            amount,
        );
    }

    fn limited() -> Harness {
        let mut harness = Harness::open(BANNER);
        let player = harness.player;
        set_score_limit(
            &mut harness.world,
            player,
            ActivityId(BANNER),
            SCORE_LIMIT_300,
        );
        harness
    }

    #[test]
    fn a_score_add_moves_the_missions_of_its_activity_by_what_it_added() {
        let mut harness = limited();
        let banner = add_score_mission(&mut harness, 40_208, BANNER);
        let other = add_score_mission(&mut harness, 79_909, OTHER);

        add(&mut harness, 250);
        assert_eq!(mission_cur(&harness, banner), 250);
        add(&mut harness, 100);

        assert_eq!(mission_cur(&harness, banner), 300);
        assert_eq!(mission_cur(&harness, other), 0);
    }

    #[test]
    fn a_new_mission_takes_the_held_score_once() {
        let mut harness = limited();
        add(&mut harness, 200);

        let mission = add_score_mission(&mut harness, 40_208, BANNER);
        add_score_mission(&mut harness, 40_208, BANNER);

        assert_eq!(mission_cur(&harness, mission), 200);
    }

    #[test]
    fn a_mission_of_a_closed_activity_takes_nothing() {
        let mut harness = Harness::new();

        let mission = add_score_mission(&mut harness, 40_208, BANNER);

        assert_eq!(mission_cur(&harness, mission), 0);
    }

    #[test]
    fn claiming_an_unfinished_watcher_fails_with_not_finished() {
        let mut harness = Harness::open(BANNER);

        let claimed = harness.claim_watcher(BANNER, WATCHER);

        assert_eq!(claimed, Err(Retcode::ACTIVITY_WATCHER_REWARD_NOT_FINISHED));
    }

    #[test]
    fn claiming_twice_fails_with_reward_taken() {
        let mut harness = Harness::open(BANNER);
        harness.progress(0);

        assert_eq!(harness.claim_watcher(BANNER, WATCHER), Ok(()));
        assert_eq!(harness.count(GEM), 10);
        assert_eq!(
            harness.claim_watcher(BANNER, WATCHER),
            Err(Retcode::ACTIVITY_WATCHER_REWARD_TAKEN)
        );
        assert_eq!(harness.count(GEM), 10);
    }

    #[test]
    fn a_watcher_reward_the_bag_cannot_hold_is_refused_and_left_untaken() {
        let mut harness = Harness::open(BANNER);
        harness.progress(0);
        let held = [ItemCount {
            item: GEM,
            count: 9_990,
        }];
        let reason = ActionReasonType::GM.into();
        item::grant(&mut harness.world, harness.player, &held, reason);

        let claimed = harness.claim_watcher(BANNER, WATCHER);

        assert_eq!(claimed, Err(Retcode::ITEM_EXCEED_LIMIT));
        assert_eq!(harness.count(GEM), 9_990);
        assert!(!harness.record(BANNER).taken_watchers.contains(&WATCHER));
    }

    #[test]
    fn a_watcher_of_another_activity_is_refused_as_closed() {
        let mut harness = Harness::open(BANNER);
        harness.progress(0);

        let claimed = harness.claim_watcher(BANNER, OTHER_WATCHER);

        assert_eq!(claimed, Err(Retcode::ACTIVITY_CLOSE));
    }

    #[test]
    fn an_auto_grant_watcher_is_claimed_when_it_finishes() {
        let mut harness = Harness::open(BANNER);

        harness.progress(AUTO_PARAM);

        assert!(
            harness
                .record(BANNER)
                .taken_watchers
                .contains(&AUTO_WATCHER)
        );
        assert_eq!(harness.count(GEM), 10);
    }

    #[test]
    fn an_auto_grant_watcher_s_first_finish_sends_one_notify_after_its_claim() {
        let mut harness = Harness::open(BANNER);
        harness.sent();

        harness.progress(AUTO_PARAM);

        let sent = notified(&mut harness, AUTO_WATCHER);
        assert_eq!(sent.len(), 1);
        assert_eq!((sent[0].cur_progress, sent[0].total_progress), (1, 1));
        assert!(sent[0].is_taken_reward);
    }

    #[test]
    fn an_activity_watcher_is_deleted_at_its_first_finish() {
        let mut harness = Harness::open(BANNER);

        harness.progress(0);

        let id = WatcherId::new(WatcherKind::Activity, WATCHER);
        assert!(watcher::progress(&harness.world, harness.player, id).is_none());
        assert!(harness.record(BANNER).finished_watchers.contains(&WATCHER));
        let info =
            watcher_info(&harness.world, harness.player, ActivityId(BANNER), WATCHER).unwrap();
        assert_eq!((info.cur_progress, info.total_progress), (1, 1));
    }

    #[test]
    fn progress_of_a_watcher_outside_any_open_activity_is_ignored() {
        let mut harness = Harness::new();

        harness.progress(0);

        assert!(harness.sent_of::<ActivityUpdateWatcherNotify>().is_empty());
    }

    #[test]
    fn progress_of_an_open_activity_s_watcher_reaches_the_client() {
        let mut harness = Harness::open(BANNER);

        harness.progress(0);

        let sent = harness.sent_of::<ActivityUpdateWatcherNotify>();
        let info = sent[0].watcher_info.clone().unwrap();
        assert_eq!(
            (sent[0].activity_id, info.watcher_id, info.cur_progress),
            (BANNER, WATCHER, 1)
        );
    }

    #[test]
    fn progress_past_a_finished_watcher_s_total_reaches_no_one() {
        let mut harness = Harness::open(BANNER);
        harness.progress(0);
        harness.sent_of::<ActivityUpdateWatcherNotify>();

        harness.progress(0);

        assert!(harness.sent_of::<ActivityUpdateWatcherNotify>().is_empty());
        let info =
            watcher_info(&harness.world, harness.player, ActivityId(BANNER), WATCHER).unwrap();
        assert_eq!((info.cur_progress, info.total_progress), (1, 1));
    }

    #[test]
    fn progress_of_a_watcher_with_no_row_reaches_no_one() {
        let mut harness = Harness::open(BANNER);
        let player = harness.player;
        let id = WatcherId::new(WatcherKind::Activity, ROWLESS_WATCHER);
        let config = WatcherConfig {
            trigger: TypeName::Known(WatcherTriggerType::GachaNum),
            params: ["", "", "", "", ""].map(Box::from),
            progress: 1,
        };
        watcher::add(&mut harness.world, player, id, &config);
        harness.sent();

        harness.progress(0);

        assert!(notified(&mut harness, ROWLESS_WATCHER).is_empty());
        assert!(live(&harness, ROWLESS_WATCHER));
        let finished = harness.record(BANNER).finished_watchers;
        assert!(!finished.contains(&ROWLESS_WATCHER));
        let info = watcher_info(&harness.world, player, ActivityId(BANNER), ROWLESS_WATCHER);
        assert!(info.is_none());
    }

    #[test]
    fn an_unfinished_watcher_that_is_not_live_is_an_all_zero_entry() {
        let mut harness = Harness::open(BANNER);
        let player = harness.player;
        let id = WatcherId::new(WatcherKind::Activity, WATCHER);
        watcher::delete(&mut harness.world, player, id);

        let info = watcher_info(&harness.world, player, ActivityId(BANNER), WATCHER);

        assert_eq!(info, Some(ActivityWatcherInfo::default()));
    }

    fn reset(_: &WatcherConfig, _: &()) -> Option<Step> {
        Some(Step::Set(0))
    }

    fn notified(harness: &mut Harness, watcher_id: u32) -> Vec<ActivityWatcherInfo> {
        let sent = harness.sent_of::<ActivityUpdateWatcherNotify>();
        let infos = sent.into_iter().filter_map(|notify| notify.watcher_info);
        infos.filter(|info| info.watcher_id == watcher_id).collect()
    }

    #[test]
    fn a_watcher_finished_when_added_reaches_the_client_once() {
        let mut harness = Harness::new();
        harness.set_level(ZERO_WATCHER_LEVEL - 1);
        harness.sent();
        let player = harness.player;

        harness.apply_next(vec![month(1, ZERO_BANNER)]);
        let first = notified(&mut harness, ZERO_WATCHER);
        watcher::add_raw(&mut harness.world, player, ZERO_WATCHER, 1);
        harness.settle();

        assert_eq!(first.len(), 1);
        assert_eq!((first[0].cur_progress, first[0].total_progress), (0, 0));
        assert!(notified(&mut harness, ZERO_WATCHER).is_empty());
        let finished = harness.record(ZERO_BANNER).finished_watchers;
        assert!(finished.contains(&ZERO_WATCHER));
    }

    #[test]
    fn an_auto_grant_watcher_finished_when_added_is_claimed() {
        let mut harness = Harness::new();
        harness.set_level(ZERO_WATCHER_LEVEL - 1);

        harness.apply_next(vec![month(1, ZERO_BANNER)]);

        let record = harness.record(ZERO_BANNER);
        assert!(record.taken_watchers.contains(&ZERO_AUTO_WATCHER));
        assert_eq!(harness.count(GEM), 10);
    }

    #[test]
    fn a_finished_watcher_that_drops_and_climbs_back_finishes_once() {
        let mut harness = Harness::open(BANNER);
        harness.progress(0);
        harness.sent();
        let player = harness.player;

        let kind = WatcherTriggerType::GachaNum;
        watcher::report_with(&mut harness.world, player, kind, &(), reset);
        harness.settle();
        let info = watcher_info(&harness.world, player, ActivityId(BANNER), WATCHER).unwrap();
        harness.progress(0);

        assert_eq!((info.cur_progress, info.total_progress), (1, 1));
        assert!(notified(&mut harness, WATCHER).is_empty());
        assert_eq!(harness.claim_watcher(BANNER, WATCHER), Ok(()));
    }

    fn live(harness: &Harness, watcher_id: u32) -> bool {
        let id = WatcherId::new(WatcherKind::Activity, watcher_id);
        watcher::progress(&harness.world, harness.player, id).is_some()
    }

    fn set_phase(harness: &mut Harness, activity: u32, phase: ActivityPhase) {
        let player = harness.player;
        let mut activities = harness.world.get_mut::<Activities>(player).unwrap();
        activities
            .records
            .get_mut(&ActivityId(activity))
            .unwrap()
            .phase = phase;
    }

    #[test]
    fn a_finished_watcher_stays_finished_silent_and_unregistered_on_relog() {
        let mut harness = Harness::open(BANNER);
        harness.progress(0);
        harness.sent();
        let envelope = harness.extract();

        harness.rejoin(&envelope);

        assert!(notified(&mut harness, WATCHER).is_empty());
        assert!(harness.record(BANNER).finished_watchers.contains(&WATCHER));
        assert!(!live(&harness, WATCHER));
    }

    #[test]
    fn a_save_from_before_the_finished_set_loads_a_watcher_at_its_total_as_finished() {
        let mut harness = Harness::open(BANNER);
        // A closed record's watcher event is ignored, so the engine keeps it at 1 of 1 unmarked.
        set_phase(&mut harness, BANNER, ActivityPhase::Settled);
        harness.progress(0);
        set_phase(&mut harness, BANNER, ActivityPhase::Open);
        harness.sent();
        let envelope = harness.extract();

        harness.rejoin(&envelope);

        assert!(notified(&mut harness, WATCHER).is_empty());
        assert!(harness.record(BANNER).finished_watchers.contains(&WATCHER));
        assert!(!live(&harness, WATCHER));
        let id = WatcherId::new(WatcherKind::Activity, WATCHER);
        assert_eq!(
            watcher::saved_progress(&harness.world, harness.player, id),
            None
        );
    }

    #[test]
    fn a_save_from_before_the_finished_set_finishes_a_watcher_with_no_progress_through_its_add() {
        let mut harness = Harness::new();
        harness.set_level(ZERO_WATCHER_LEVEL - 1);
        harness.apply_next(vec![month(1, ZERO_BANNER)]);
        let player = harness.player;
        let mut activities = harness.world.get_mut::<Activities>(player).unwrap();
        let record = activities
            .records
            .get_mut(&ActivityId(ZERO_BANNER))
            .unwrap();
        record.finished_watchers.clear();
        record.taken_watchers.clear();
        let gems = harness.count(GEM);
        let envelope = harness.extract();
        harness.sent();

        harness.rejoin(&envelope);

        assert_eq!(notified(&mut harness, ZERO_WATCHER).len(), 1);
        let record = harness.record(ZERO_BANNER);
        assert!(record.finished_watchers.contains(&ZERO_WATCHER));
        assert!(record.taken_watchers.contains(&ZERO_AUTO_WATCHER));
        assert_eq!(harness.count(GEM), gems + 10);
    }

    #[test]
    fn an_accumulable_exhibition_write_steps_its_watcher_by_what_it_added() {
        let mut harness = Harness::open(SUMMER);

        write(&mut harness, SUMMER_VALUE, ExhibitionField::Accumulable, 2);
        write(&mut harness, SUMMER_VALUE, ExhibitionField::Replaceable, 5);
        write(&mut harness, SUMMER_RUN, ExhibitionField::Accumulable, 4);

        assert_eq!(harness.watcher_cur(SUMMER_ACCUMULATE), 2);
    }

    #[test]
    fn a_replaceable_exhibition_watcher_counts_each_crossing_of_its_value() {
        let mut harness = Harness::open(SUMMER);
        let player = harness.player;

        write(&mut harness, SUMMER_RUN, ExhibitionField::Replaceable, 6);
        write(&mut harness, SUMMER_RUN, ExhibitionField::Replaceable, 4);
        write(&mut harness, SUMMER_RUN, ExhibitionField::Replaceable, 5);
        write(&mut harness, SUMMER_RUN, ExhibitionField::Accumulable, 20);
        assert_eq!(harness.watcher_cur(SUMMER_SETTLE), 1);

        exhibition::clear_replaceable(&mut harness.world, player, ExhibitionId(SUMMER_RUN));
        write(&mut harness, SUMMER_RUN, ExhibitionField::Replaceable, 12);

        assert_eq!(harness.watcher_cur(SUMMER_SETTLE), 2);
    }

    #[test]
    fn an_accumulable_watcher_added_late_starts_from_the_value_already_held() {
        let mut harness = Harness::new();
        write(&mut harness, NURSERY_LEVEL, ExhibitionField::Accumulable, 3);

        harness.apply_next(vec![month(1, SUMMER)]);

        assert_eq!(harness.watcher_cur(SUMMER_NURSERY), 3);
    }
}
