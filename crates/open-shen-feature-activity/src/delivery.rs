//! Official `DeliveryActivity`'s failed watchers and day index; its rewards are not built.

use open_shen_ecs::prelude::*;
use open_shen_player_quest::api::state;
use open_shen_player_quest::state::QuestState;
use open_shen_player_watcher::{
    self as watcher, WatcherConfig, WatcherId, WatcherKind, WatcherProgressed,
};
use open_shen_proto::game::DeliveryActivityDetailInfo;
use open_shen_proto::game::activity_info::Detail;
use open_shen_resources::NewActivityType;
use open_shen_types::QuestId;

use crate::calendar::schedule_day_index;
use crate::dungeon_context::opening_of_type;
use crate::event::ActivityTriggerFailed;
use crate::ids::ActivityId;
use crate::kind::ActivityKind;
use crate::record::Activities;

pub(crate) const KIND: ActivityKind = ActivityKind {
    on_start: add_watchers,
    on_login: add_watchers,
    on_settle: remove_watchers,
    detail,
    ..ActivityKind::base(NewActivityType::Delivery)
};

/// Official `addDeliveryWatchers`: every row of the delivery watcher table.
fn add_watchers(world: &mut World, player: Entity, _: ActivityId) {
    let data = world.resource::<GameData>().0.clone();
    for row in data.activity().delivery.watchers.iter() {
        let id = WatcherId::new(WatcherKind::Activity, row.id);
        watcher::add(
            world,
            player,
            id,
            &WatcherConfig::new(&row.trigger_config, row.progress),
        );
    }
}

/// Official `delDeliveryWatchers`.
fn remove_watchers(world: &mut World, player: Entity, _: ActivityId) {
    let data = world.resource::<GameData>().0.clone();
    for row in data.activity().delivery.watchers.iter() {
        watcher::remove(world, player, WatcherId::new(WatcherKind::Activity, row.id));
    }
}

pub(crate) fn on_progressed(world: &mut World, event: &WatcherProgressed) {
    if event.watcher_id.kind != WatcherKind::Activity {
        return;
    }
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let unfinished =
        |world: &World, player, quest| state(world, player, quest) == QuestState::Unfinished;
    raise_failed(world, player, event.watcher_id.id, unfinished);
}

/// Official `onWatcherProgressUpdate`: one event per unfinished quest of the day listing it.
fn raise_failed(
    world: &mut World,
    player: Entity,
    watcher: u32,
    unfinished: fn(&World, Entity, QuestId) -> bool,
) {
    let data = world.resource::<GameData>().0.clone();
    let delivery = &data.activity().delivery;
    if delivery.watchers.get(watcher).is_none() {
        return;
    }
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    let Some((activity_id, schedule)) = opening_of_type(world, player, NewActivityType::Delivery)
    else {
        return;
    };

    let day = schedule_day_index(world, schedule).unwrap_or(0);
    for quest in delivery.quests_failed_by(schedule.0, day, watcher) {
        if unfinished(world, player, quest) {
            emit(world, ActivityTriggerFailed { uid, activity_id });
        }
    }
}

/// Official `toClient`, day index only: no finished quest or daily reward is kept.
fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let record = world.get::<Activities>(player)?.get(activity)?;
    let schedule = record.schedule_id;

    let day = schedule_day_index(world, schedule).unwrap_or(0);
    let data = world.resource::<GameData>().0.clone();
    let listed = data.activity().delivery.day(schedule.0, day).is_some();
    let day_index = if listed { day } else { 0 };

    Some(Detail::DeliveryInfo(DeliveryActivityDetailInfo {
        day_index,
        ..DeliveryActivityDetailInfo::default()
    }))
}

#[cfg(test)]
mod tests {
    use open_shen_types::UnixMillis;

    use super::*;
    use crate::testing::*;

    fn watcher_live(harness: &Harness, id: u32) -> bool {
        let id = WatcherId::new(WatcherKind::Activity, id);
        watcher::progress(&harness.world, harness.player, id).is_some()
    }

    fn open_delivery() -> Harness {
        let mut harness = Harness::new();
        harness.apply_next(vec![month(DELIVERY_SCHEDULE, DELIVERY)]);
        harness.sent();
        harness
    }

    #[test]
    fn the_delivery_watchers_live_from_the_start_to_the_settle() {
        let mut harness = open_delivery();
        assert!(
            DELIVERY_WATCHERS
                .iter()
                .all(|id| watcher_live(&harness, *id))
        );

        harness.relog();
        assert!(
            DELIVERY_WATCHERS
                .iter()
                .all(|id| watcher_live(&harness, *id))
        );

        harness.apply_next(Vec::new());
        assert!(
            !DELIVERY_WATCHERS
                .iter()
                .any(|id| watcher_live(&harness, *id))
        );
    }

    #[test]
    fn a_watcher_fails_each_unfinished_quest_of_the_day_that_lists_it() {
        let mut harness = open_delivery();
        let player = harness.player;
        let [fly, dash] = DELIVERY_WATCHERS;
        let only_first = |_: &World, _, quest| quest == DELIVERY_QUESTS[0];
        let every = |_: &World, _, _| true;

        raise_failed(&mut harness.world, player, fly, every);
        harness.settle();
        let failed = ActivityTriggerFailed {
            uid: UID,
            activity_id: ActivityId(DELIVERY),
        };
        assert_eq!(harness.caught().trigger_failures, [failed, failed]);

        harness
            .world
            .resource_mut::<Caught>()
            .trigger_failures
            .clear();
        raise_failed(&mut harness.world, player, fly, only_first);
        raise_failed(&mut harness.world, player, dash, only_first);
        harness.settle();
        assert_eq!(harness.caught().trigger_failures, [failed]);

        harness
            .world
            .resource_mut::<Caught>()
            .trigger_failures
            .clear();
        harness.advance_to(UnixMillis(BEGIN.0 + DAY_MS + 3_600_000));
        raise_failed(&mut harness.world, player, dash, every);
        harness.settle();
        assert_eq!(harness.caught().trigger_failures, [failed]);

        harness
            .world
            .resource_mut::<Caught>()
            .trigger_failures
            .clear();
        harness.apply_next(Vec::new());
        raise_failed(&mut harness.world, player, fly, every);
        harness.settle();
        assert!(harness.caught().trigger_failures.is_empty());
    }

    #[test]
    fn the_detail_counts_days_from_one_and_zero_past_the_last_daily_row() {
        let mut harness = open_delivery();
        let day_index = |harness: &Harness| {
            let detail = detail(&harness.world, harness.player, ActivityId(DELIVERY));
            match detail {
                Some(Detail::DeliveryInfo(info)) => info.day_index,
                other => panic!("no delivery detail: {other:?}"),
            }
        };

        assert_eq!(day_index(&harness), 1);
        harness.advance_to(UnixMillis(BEGIN.0 + DAY_MS + 3_600_000));
        assert_eq!(day_index(&harness), 2);
        harness.advance_to(UnixMillis(BEGIN.0 + 2 * DAY_MS + 3_600_000));
        assert_eq!(day_index(&harness), 0);
    }

    #[test]
    fn progress_with_no_running_delivery_quest_fails_nothing() {
        let mut harness = open_delivery();
        let progressed = WatcherProgressed {
            uid: UID,
            watcher_id: WatcherId::new(WatcherKind::Activity, DELIVERY_WATCHERS[0]),
            cur: 1,
            total: 1,
            status: watcher::WatcherStatus::Finished,
        };

        on_progressed(&mut harness.world, &progressed);
        harness.settle();

        assert!(harness.caught().trigger_failures.is_empty());
    }
}
