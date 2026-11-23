//! Activity watchers on the client and their reward claims (official `takeWatcherReward`).

use open_shen_ecs::prelude::*;
use open_shen_player_core::item::{self, ActionReason};
use open_shen_player_watcher::table::Cx;
use open_shen_player_watcher::{
    self as watcher, Step, WatcherConfig, WatcherId, WatcherKind, WatcherProgressed, WatcherStatus,
};
use open_shen_proto::game::{ActionReasonType, ActivityUpdateWatcherNotify, ActivityWatcherInfo};
use open_shen_resources::{WatcherTriggerType, reward};
use open_shen_types::{ItemCount, Retcode};
use tracing::{debug, warn};

use crate::cond::update_conds;
use crate::exhibition::{self, ExhibitionChange, ExhibitionField};
use crate::ids::{ActivityId, ExhibitionId};
use crate::index::ActivityIndex;
use crate::record::Activities;
use crate::send_to;

/// Official `ExhibitionAccumulableValueWatcher` is refreshable: a value held before it counts.
pub(crate) fn install_refreshes(world: &mut World) {
    let kind = WatcherTriggerType::ExhibitionAccumulableValue;
    watcher::set_leaf_refresh(world, kind, accumulable_value_now);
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
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let id = event.watcher_id.id;
    let Some(activity) = world.resource::<ActivityIndex>().watcher(id) else {
        return;
    };
    let open = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity));
    if !open.is_some_and(|record| record.is_open()) {
        return debug!("progress of watcher {id} outside an open activity ignored");
    }

    send_watcher(world, player, activity, id);
    let data = world.resource::<GameData>().0.clone();
    let auto = data
        .activity()
        .watchers
        .get(id)
        .is_some_and(|row| row.is_auto_grant);
    if auto && event.status == WatcherStatus::Finished {
        let reason = ActionReasonType::ACTIVITY_WATCHER;
        if let Err(retcode) = take_watcher_reward(world, player, activity, id, reason) {
            debug!("auto-grant watcher {id} not claimed: {retcode:?}");
        }
        return;
    }
    update_conds(world, player);
}

/// The checks in official order, then the grant, the claim, the conds and the notify.
pub(crate) fn take_watcher_reward(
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
    let id = WatcherId::new(WatcherKind::Activity, watcher_id);
    let progress = watcher::progress(world, player, id);
    if !progress.is_some_and(|progress| progress.status == WatcherStatus::Finished) {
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
    item::grant(world, player, &items, ActionReason::new(reason));
    if let Some(mut activities) = world.get_mut::<Activities>(player)
        && let Some(record) = activities.records.get_mut(&activity)
    {
        record.taken_watchers.insert(watcher_id);
    }
    send_watcher(world, player, activity, watcher_id);
    update_conds(world, player);

    Ok(items)
}

pub(crate) fn watcher_info(
    world: &World,
    player: Entity,
    activity: ActivityId,
    id: u32,
) -> ActivityWatcherInfo {
    let progress = watcher::progress(world, player, WatcherId::new(WatcherKind::Activity, id));
    let total = progress.map_or(1, |progress| progress.total);
    let taken = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity))
        .is_some_and(|record| record.taken_watchers.contains(&id));
    let cur = match progress {
        Some(progress) => progress.cur,
        None if taken => total,
        None => 0,
    };

    ActivityWatcherInfo {
        watcher_id: id,
        cur_progress: cur,
        total_progress: total,
        is_taken_reward: taken,
        ..ActivityWatcherInfo::default()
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
    let notify = ActivityUpdateWatcherNotify {
        activity_id: activity.0,
        watcher_info: Some(watcher_info(world, player, activity, id)),
        ..ActivityUpdateWatcherNotify::default()
    };
    send_to(world, player, notify);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    fn write(harness: &mut Harness, id: u32, field: ExhibitionField, value: u32) {
        let player = harness.player;
        exhibition::add(&mut harness.world, player, ExhibitionId(id), field, value);
        harness.settle();
    }

    fn cur(harness: &Harness, watcher_id: u32) -> u32 {
        let id = WatcherId::new(WatcherKind::Activity, watcher_id);
        let progress = watcher::progress(&harness.world, harness.player, id);
        progress.map_or(0, |progress| progress.cur)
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
    fn an_accumulable_exhibition_write_steps_its_watcher_by_what_it_added() {
        let mut harness = Harness::open(SUMMER);

        write(&mut harness, SUMMER_VALUE, ExhibitionField::Accumulable, 2);
        write(&mut harness, SUMMER_VALUE, ExhibitionField::Replaceable, 5);
        write(&mut harness, SUMMER_RUN, ExhibitionField::Accumulable, 4);

        assert_eq!(cur(&harness, SUMMER_ACCUMULATE), 2);
    }

    #[test]
    fn a_replaceable_exhibition_watcher_counts_each_crossing_of_its_value() {
        let mut harness = Harness::open(SUMMER);
        let player = harness.player;

        write(&mut harness, SUMMER_RUN, ExhibitionField::Replaceable, 6);
        write(&mut harness, SUMMER_RUN, ExhibitionField::Replaceable, 4);
        write(&mut harness, SUMMER_RUN, ExhibitionField::Replaceable, 5);
        write(&mut harness, SUMMER_RUN, ExhibitionField::Accumulable, 20);
        assert_eq!(cur(&harness, SUMMER_SETTLE), 1);

        exhibition::clear_replaceable(&mut harness.world, player, ExhibitionId(SUMMER_RUN));
        write(&mut harness, SUMMER_RUN, ExhibitionField::Replaceable, 12);

        assert_eq!(cur(&harness, SUMMER_SETTLE), 2);
    }

    #[test]
    fn an_accumulable_watcher_added_late_starts_from_the_value_already_held() {
        let mut harness = Harness::new();
        write(&mut harness, NURSERY_LEVEL, ExhibitionField::Accumulable, 3);

        harness.apply_next(vec![month(1, SUMMER)]);

        assert_eq!(cur(&harness, SUMMER_NURSERY), 3);
    }
}
