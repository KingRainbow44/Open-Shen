//! Official `DeliveryActivity`'s failed watchers, finished quests and day; no daily reward.

use open_shen_ecs::prelude::*;
use open_shen_player_quest::api::state;
use open_shen_player_quest::event::{ParentQuestStateChanged, QuestStateChanged};
use open_shen_player_quest::state::{ParentQuestState, QuestState};
use open_shen_player_quest::trigger::finish_plot;
use open_shen_player_watcher::{
    self as watcher, Step, WatcherConfig, WatcherId, WatcherKind, WatcherProgressed,
};
use open_shen_proto::game::DeliveryActivityDetailInfo;
use open_shen_proto::game::activity_info::Detail;
use open_shen_resources::{NewActivityType, WatcherTriggerType};
use open_shen_types::{MainQuestId, QuestId, TalkId};

use crate::ActivityRules;
use crate::calendar::schedule_day_index;
use crate::dungeon_context::opening_of_type;
use crate::event::ActivityTriggerFailed;
use crate::ids::{ActivityId, ActivityScheduleId};
use crate::kind::ActivityKind;
use crate::proto::DeliveryDetailBin;
use crate::record::{Activities, read_detail, write_detail};

pub(crate) const KIND: ActivityKind = ActivityKind {
    on_start: add_watchers,
    on_login: login,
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

fn login(world: &mut World, player: Entity, activity: ActivityId) {
    add_watchers(world, player, activity);
    finish_start_steps(world, player);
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
    raise_failed(world, player, event.watcher_id.id, running);
}

fn running(world: &World, player: Entity, quest: QuestId) -> bool {
    state(world, player, quest) == QuestState::Unfinished
}

/// A start step its day's cond just accepted finishes at once under the stand-in.
pub(crate) fn on_quest_state_changed(world: &mut World, event: &QuestStateChanged) {
    if event.state != QuestState::Unfinished {
        return;
    }
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    finish_start_steps(world, player);
}

/// Each start step's `FINISH_PLOT` waits on its own id.
fn finish_start_steps(world: &mut World, player: Entity) {
    for quest in start_steps(world, player, running) {
        finish_plot(world, player, quest.0);
    }
}

/// Whether any day of the opening delivery lists `talk` as a `talkQuestId`.
pub(crate) fn lists_talk(world: &World, player: Entity, talk: TalkId) -> bool {
    let Some((_, schedule)) = opening_of_type(world, player, NewActivityType::Delivery) else {
        return false;
    };
    let data = world.resource::<GameData>().0.clone();
    let mut listed = data.activity().delivery.days_of(schedule.0);

    listed.any(|day| {
        let mut quests = day.delivery_quest_config.iter();
        quests.any(|quest| quest.talk_quest_id.0 == talk.0)
    })
}

/// Today's running `startQuestId` steps while the stand-in is on; today's row stands for their cond.
fn start_steps(
    world: &World,
    player: Entity,
    running: fn(&World, Entity, QuestId) -> bool,
) -> Vec<QuestId> {
    let Some(schedule) = stand_in_schedule(world, player) else {
        return Vec::new();
    };
    let day = schedule_day_index(world, schedule).unwrap_or(0);

    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.activity().delivery.day(schedule.0, day) else {
        return Vec::new();
    };
    let starts = row
        .delivery_quest_config
        .iter()
        .map(|quest| quest.start_quest_id);

    starts
        .filter(|&step| running(world, player, step))
        .collect()
}

/// The opening delivery's schedule, while the stand-in is switched on.
fn stand_in_schedule(world: &World, player: Entity) -> Option<ActivityScheduleId> {
    let rules = world
        .get_resource::<ActivityRules>()
        .copied()
        .unwrap_or_default();
    if !rules.retired_page_stand_in {
        return None;
    }
    let (_, schedule) = opening_of_type(world, player, NewActivityType::Delivery)?;

    Some(schedule)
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

/// Official `onFinishParentQuestEvent`; `FinishDeliveryNotify` has no 7.2 command id.
pub(crate) fn on_parent_quest(world: &mut World, event: &ParentQuestStateChanged) {
    if event.state != ParentQuestState::Finished {
        return;
    }
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let Some((activity, schedule)) = opening_of_type(world, player, NewActivityType::Delivery)
    else {
        return;
    };
    let day = schedule_day_index(world, schedule).unwrap_or(0);
    let Some(index) = parent_index(world, schedule, day, event.main_id) else {
        return;
    };

    let mut detail = read_detail::<DeliveryDetailBin>(world, player, activity).unwrap_or_default();
    if detail.day_index != day {
        detail = DeliveryDetailBin {
            day_index: day,
            ..DeliveryDetailBin::default()
        };
    }
    if !detail.finished_quest_indexes.contains(&index) {
        detail.finished_quest_indexes.push(index);
    }
    write_detail(world, player, activity, &detail);

    let kind = WatcherTriggerType::FinishDailyDeliveryNum;
    watcher::report_with(world, player, kind, &(), finish_step);
}

/// Official `findDeliveryParentQuestIdVecByDayIndex`: the parent's position in the day's row.
fn parent_index(
    world: &World,
    schedule: ActivityScheduleId,
    day: u32,
    parent: MainQuestId,
) -> Option<u32> {
    let data = world.resource::<GameData>().0.clone();
    let row = data.activity().delivery.day(schedule.0, day)?;
    let mut quests = row.delivery_quest_config.iter();
    let position = quests.position(|quest| quest.parent_quest_id == parent)?;

    u32::try_from(position).ok()
}

/// Official `DeliveryFinishWatcher`: one per finish, whatever its params.
fn finish_step(_: &WatcherConfig, _: &()) -> Option<Step> {
    Some(Step::Add(1))
}

/// Official `toClient`; the stored indexes count only on their own day, and no reward is kept.
fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let record = world.get::<Activities>(player)?.get(activity)?;
    let schedule = record.schedule_id;

    let day = schedule_day_index(world, schedule).unwrap_or(0);
    let data = world.resource::<GameData>().0.clone();
    let listed = data.activity().delivery.day(schedule.0, day).is_some();
    let day_index = if listed { day } else { 0 };

    let stored = read_detail::<DeliveryDetailBin>(world, player, activity).unwrap_or_default();
    let finished_delivery_quest_index = if stored.day_index == day_index {
        stored.finished_quest_indexes
    } else {
        Vec::new()
    };

    Some(Detail::DeliveryInfo(DeliveryActivityDetailInfo {
        day_index,
        finished_delivery_quest_index,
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

    fn talk(id: QuestId) -> TalkId {
        TalkId(id.0)
    }

    #[test]
    fn the_open_delivery_lists_the_talk_of_any_day() {
        let mut harness = open_delivery();
        let lists = |harness: &Harness, id| lists_talk(&harness.world, harness.player, talk(id));

        assert!(lists(&harness, DELIVERY_TALKS[0]));
        assert!(lists(&harness, DELIVERY_TALKS[2]));
        assert!(!lists(&harness, QuestId(4_112_103)));
        harness.apply_next(Vec::new());
        assert!(!lists(&harness, DELIVERY_TALKS[0]));
    }

    #[test]
    fn the_stand_in_finishes_only_today_s_running_start_steps() {
        let mut harness = open_delivery();
        let player = harness.player;
        let [first, second, late] = DELIVERY_STARTS;
        let every = |_: &World, _, _| true;
        let only_first = |_: &World, _, quest| quest == DELIVERY_STARTS[0];

        assert_eq!(start_steps(&harness.world, player, every), [first, second]);
        assert_eq!(start_steps(&harness.world, player, only_first), [first]);
        harness.advance_to(UnixMillis(BEGIN.0 + DAY_MS + 3_600_000));
        assert_eq!(start_steps(&harness.world, player, every), [late]);
        harness.advance_to(UnixMillis(BEGIN.0 + 2 * DAY_MS + 3_600_000));
        assert!(start_steps(&harness.world, player, every).is_empty());
    }

    #[test]
    fn no_start_step_finishes_when_switched_off_or_with_the_activity_closed() {
        let mut harness = open_delivery();
        let player = harness.player;
        let every = |_: &World, _, _| true;

        harness.world.insert_resource(ActivityRules {
            retired_page_stand_in: false,
            ..ActivityRules::default()
        });
        assert!(start_steps(&harness.world, player, every).is_empty());

        harness.world.insert_resource(ActivityRules::default());
        harness.apply_next(Vec::new());
        assert!(start_steps(&harness.world, player, every).is_empty());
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

    fn end_parent(harness: &mut Harness, main_id: MainQuestId, state: ParentQuestState) {
        let event = ParentQuestStateChanged {
            uid: UID,
            main_id,
            state,
        };

        emit(&mut harness.world, event);
        harness.settle();
    }

    fn finish_parent(harness: &mut Harness, main_id: MainQuestId) {
        end_parent(harness, main_id, ParentQuestState::Finished);
    }

    fn finished_indexes(harness: &Harness) -> Vec<u32> {
        let detail = detail(&harness.world, harness.player, ActivityId(DELIVERY));
        match detail {
            Some(Detail::DeliveryInfo(info)) => info.finished_delivery_quest_index,
            other => panic!("no delivery detail: {other:?}"),
        }
    }

    fn stored(harness: &Harness) -> DeliveryDetailBin {
        let stored = read_detail(&harness.world, harness.player, ActivityId(DELIVERY));
        stored.unwrap_or_default()
    }

    fn finish_watcher(harness: &Harness) -> u32 {
        let id = WatcherId::new(WatcherKind::Activity, DELIVERY_FINISH_WATCHER);
        let progress = watcher::progress(&harness.world, harness.player, id);
        progress.map_or(0, |progress| progress.cur)
    }

    #[test]
    fn a_finished_parent_of_today_records_its_index_once_and_steps_the_watcher_each_time() {
        let mut harness = open_delivery();
        let [first, second, _] = DELIVERY_PARENTS;

        finish_parent(&mut harness, second);
        finish_parent(&mut harness, first);
        finish_parent(&mut harness, second);

        assert_eq!(finished_indexes(&harness), [1, 0]);
        assert_eq!(finish_watcher(&harness), 3);
    }

    #[test]
    fn only_a_finished_parent_of_today_in_an_open_delivery_counts() {
        let mut harness = open_delivery();
        let [first, _, late] = DELIVERY_PARENTS;

        finish_parent(&mut harness, late);
        finish_parent(&mut harness, MainQuestId(41_122));
        end_parent(&mut harness, first, ParentQuestState::Failed);
        assert!(finished_indexes(&harness).is_empty());
        assert_eq!(finish_watcher(&harness), 0);

        harness.apply_next(Vec::new());
        finish_parent(&mut harness, first);
        assert!(stored(&harness).finished_quest_indexes.is_empty());
    }

    #[test]
    fn a_new_day_clears_the_finished_indexes_and_the_detail_shows_only_today_s() {
        let mut harness = open_delivery();
        let [first, _, late] = DELIVERY_PARENTS;
        finish_parent(&mut harness, first);

        harness.advance_to(UnixMillis(BEGIN.0 + DAY_MS + 3_600_000));
        assert!(finished_indexes(&harness).is_empty());
        finish_parent(&mut harness, late);

        assert_eq!(finished_indexes(&harness), [0]);
        let stored = stored(&harness);
        assert_eq!(
            (stored.day_index, stored.finished_quest_indexes),
            (2, vec![0])
        );
    }
}
