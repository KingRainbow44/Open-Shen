//! Activity watchers on the client and their reward claims (official `takeWatcherReward`).

use open_shen_ecs::prelude::*;
use open_shen_player_core::item::{self, ActionReason};
use open_shen_player_watcher::{
    self as watcher, WatcherId, WatcherKind, WatcherProgressed, WatcherStatus,
};
use open_shen_proto::game::{ActionReasonType, ActivityUpdateWatcherNotify, ActivityWatcherInfo};
use open_shen_resources::reward;
use open_shen_types::{ItemCount, Retcode};
use tracing::{debug, warn};

use crate::cond::update_conds;
use crate::ids::ActivityId;
use crate::index::ActivityIndex;
use crate::record::Activities;
use crate::send_to;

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
}
