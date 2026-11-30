//! Official `SummerTimeActivity`'s float signal groups and sprint boat races; stages are not built.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::{DailyRules, begin_secs_by_open_day};
use open_shen_player_quest::intent::GroupUnload;
use open_shen_player_watcher::{self as watcher, Step, WatcherConfig};
use open_shen_proto::game::activity_info::Detail;
use open_shen_proto::game::{
    SummerTimeDetailInfo, SummerTimeSprintBoatInfo, SummerTimeSprintBoatRecord,
};
use open_shen_resources::{
    ActivityTables, NewActivityCondType, NewActivityType, SummerTimeRaceRow, TypeName,
    WatcherTriggerType,
};
use open_shen_types::GroupId;
use tracing::debug;

use crate::dungeon_context::opening_of_type;
use crate::ids::ActivityId;
use crate::info::send_info;
use crate::kind::ActivityKind;
use crate::proto::SummerTimeDetailBin;
use crate::record::{Activities, read_detail, write_detail};
use crate::vintage::{register, unregister};

pub(crate) const KIND: ActivityKind = ActivityKind {
    on_start: register_signal_groups,
    on_settle: unregister_signal_groups,
    on_login: register_signal_groups,
    detail,
    ..ActivityKind::base(NewActivityType::SummerTime)
};

/// Official `SUMMER_TIME_SPRINT_BOAT_TIME` and `_GATHER_POINT` challenge marks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SprintBoatMarkKind {
    Time,
    GatherPoint,
}

/// Official `LuaMarkedChallengeEvent` of a sprint boat mark; `value` is seconds left or gathered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SprintBoatMark {
    pub group_id: GroupId,
    pub kind: SprintBoatMarkKind,
    pub value: u32,
    pub limit: u32,
    pub success: bool,
}

/// Official `onMarkedChallengeEvent` on the world owner's opening summer time.
pub fn sprint_boat_marked(world: &mut World, player: Entity, mark: &SprintBoatMark) {
    let Some((activity, _)) = opening_of_type(world, player, NewActivityType::SummerTime) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let tables = data.activity();
    let race = tables
        .summer_time_races
        .iter()
        .find(|race| race_group(tables, race) == Some(mark.group_id));
    let Some(race) = race else {
        return debug!(
            "summer time {activity:?}: group {} is no race",
            mark.group_id
        );
    };

    let mut saved = read_detail::<SummerTimeDetailBin>(world, player, activity).unwrap_or_default();
    let boat = saved.sprint_boats.entry(race.id).or_default();
    if mark.kind == SprintBoatMarkKind::GatherPoint {
        boat.gather_points = mark.value;
        boat.gather_limit = mark.limit;
        return write_detail(world, player, activity, &saved);
    }

    if mark.success {
        boat.is_touched = true;
        boat.left_time_s = mark.value;
        let time_points = mark.value.saturating_mul(race.time_factor);
        let gather_points = boat.gather_points.saturating_mul(race.gold_factor);
        boat.new_score = time_points.saturating_add(gather_points);
        let reached = (mark.group_id, boat.new_score);
        let kind = WatcherTriggerType::GroupSummerTimeSprintBoatReachPoints;
        watcher::report_with(world, player, kind, &reached, reach_points_step);
    }
    // Official's settle notify: 7.2 has none, so only the best score and the info remain.
    boat.best_score = boat.best_score.max(boat.new_score);
    write_detail(world, player, activity, &saved);
    send_info(world, player, activity);
}

/// Official `GroupSummerTimeSprintBoatReachPointsWatcher`: `param[0]` the group, progress raised.
fn reach_points_step(config: &WatcherConfig, &(group, points): &(GroupId, u32)) -> Option<Step> {
    (config.param(0) == Some(group.0)).then_some(Step::Max(points))
}

/// Official `rewriteRaceConfig`: the first medal watcher's `param[0]`.
fn race_group(tables: &ActivityTables, race: &SummerTimeRaceRow) -> Option<GroupId> {
    let watcher = tables.watchers.get(*race.medal_watcher.first()?)?;
    let group = watcher.trigger_config.params[0].parse().ok()?;
    Some(GroupId(group))
}

/// Official `rewriteRaceConfig`: the race cond's first `DAYS_GREAT_EQUAL` param, else 0.
fn race_open_day(tables: &ActivityTables, race: &SummerTimeRaceRow) -> u32 {
    let days = TypeName::Known(NewActivityCondType::DaysGreatEqual);
    let Some(cond) = tables.conds.get(race.activity_cond_id) else {
        return 0;
    };
    let item = cond.items.iter().find(|item| item.cond_type == days);
    let day = item.and_then(|item| item.param(0));
    day.and_then(|day| u32::try_from(day).ok()).unwrap_or(0)
}

/// Official `toClient`'s sprint boat records and content close; stages, signals and coins are not.
fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let record = world.get::<Activities>(player)?.get(activity)?;
    let saved = read_detail::<SummerTimeDetailBin>(world, player, activity)?;
    let rules = *world.resource::<DailyRules>();
    let data = world.resource::<GameData>().0.clone();
    let tables = data.activity();

    let record_of = |race: &SummerTimeRaceRow| {
        let boat = saved
            .sprint_boats
            .get(&race.id)
            .cloned()
            .unwrap_or_default();
        let open_day = race_open_day(tables, race);
        SummerTimeSprintBoatRecord {
            group_id: race_group(tables, race).map_or(0, |group| group.0),
            watcher_id_list: race.medal_watcher.clone(),
            start_time: begin_secs_by_open_day(open_day, record.begin, rules),
            is_touched: boat.is_touched,
            best_score: boat.best_score,
            ..SummerTimeSprintBoatRecord::default()
        }
    };
    let record_list = tables.summer_time_races.iter().map(record_of).collect();
    // Official `findSummerTimePreviewData` takes the table's first row.
    let preview = tables.summer_time_previews.iter().next();
    let close_day = preview.map(|preview| preview.content_duration);
    let content_close_time =
        close_day.map_or(0, |day| begin_secs_by_open_day(day, record.begin, rules));

    Some(Detail::SummerTimeInfo(SummerTimeDetailInfo {
        sprint_boat_info: Some(SummerTimeSprintBoatInfo {
            record_list,
            ..SummerTimeSprintBoatInfo::default()
        }),
        is_content_closed: record.content_closed,
        content_close_time,
        ..SummerTimeDetailInfo::default()
    }))
}

/// Official loads its groups by server-only execs; every float signal's group stands in.
fn register_signal_groups(world: &mut World, player: Entity, _: ActivityId) {
    let data = world.resource::<GameData>().0.clone();
    for group in signal_groups(data.activity()) {
        register(world, player, group);
    }
}

fn unregister_signal_groups(world: &mut World, player: Entity, _: ActivityId) {
    let data = world.resource::<GameData>().0.clone();
    let groups = signal_groups(data.activity());
    unregister(world, player, groups, GroupUnload::Now);
}

/// Several signals share a group; each group once, ascending.
fn signal_groups(tables: &ActivityTables) -> Vec<GroupId> {
    let signals = tables.summer_time_float_signals.iter();
    let groups: BTreeSet<GroupId> = signals.map(|signal| signal.group_id).collect();
    groups.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActivityInfoNotify;

    use super::*;
    use crate::testing::*;

    fn mark(harness: &mut Harness, group_id: GroupId, kind: SprintBoatMarkKind, value: u32) {
        let mark = SprintBoatMark {
            group_id,
            kind,
            value,
            limit: 20,
            success: true,
        };
        let player = harness.player;
        sprint_boat_marked(&mut harness.world, player, &mark);
        harness.settle();
    }

    fn race(harness: &mut Harness, group_id: GroupId, left_s: u32, gathered: u32) {
        mark(harness, group_id, SprintBoatMarkKind::GatherPoint, gathered);
        mark(harness, group_id, SprintBoatMarkKind::Time, left_s);
    }

    fn boats(harness: &Harness) -> Vec<(u32, bool, u32)> {
        let activity = ActivityId(SUMMER_TIME);
        let saved = read_detail::<SummerTimeDetailBin>(&harness.world, harness.player, activity);
        let boats = saved.unwrap().sprint_boats;
        boats
            .into_iter()
            .map(|(race, boat)| (race, boat.is_touched, boat.best_score))
            .collect()
    }

    #[test]
    fn a_won_race_scores_its_time_and_gathers_and_keeps_the_best() {
        let mut harness = Harness::open(SUMMER_TIME);

        race(&mut harness, RACE_GROUP, 60, 5);
        race(&mut harness, RACE_GROUP, 30, 2);
        let sent = harness.sent_of::<ActivityInfoNotify>().len();
        harness.relog();

        assert_eq!(boats(&harness), [(1, true, 60 * 150 + 5 * 1500)]);
        assert_eq!(sent, 2);
    }

    #[test]
    fn a_won_race_raises_its_reach_points_watchers_to_the_score() {
        let mut harness = Harness::open(SUMMER_TIME);

        race(&mut harness, RACE_GROUP, 60, 5);
        race(&mut harness, RACE_GROUP, 30, 2);

        assert_eq!(harness.watcher_cur(RACE_WATCHERS[1]), 16_500);
        assert_eq!(harness.watcher_cur(LATE_RACE_WATCHER), 0);
    }

    #[test]
    fn a_lost_race_or_a_group_of_no_race_scores_nothing() {
        let mut harness = Harness::open(SUMMER_TIME);
        let lost = SprintBoatMark {
            group_id: RACE_GROUP,
            kind: SprintBoatMarkKind::Time,
            value: 60,
            limit: 0,
            success: false,
        };

        let player = harness.player;
        sprint_boat_marked(&mut harness.world, player, &lost);
        harness.settle();
        race(&mut harness, GroupId(1), 60, 5);

        assert_eq!(boats(&harness), [(1, false, 0)]);
        assert_eq!(harness.watcher_cur(RACE_WATCHERS[1]), 0);
        let mut closed = Harness::new();
        race(&mut closed, RACE_GROUP, 60, 5);
        assert!(closed.sent_of::<ActivityInfoNotify>().is_empty());
    }

    #[test]
    fn the_detail_lists_every_race_with_its_group_watchers_and_start_time() {
        let mut harness = Harness::open(SUMMER_TIME);

        race(&mut harness, RACE_GROUP, 60, 5);
        let activity = ActivityId(SUMMER_TIME);
        let Some(Detail::SummerTimeInfo(info)) = detail(&harness.world, harness.player, activity)
        else {
            panic!("no summer time detail");
        };

        let start = |day| begin_secs_by_open_day(day, BEGIN, DailyRules::default());
        let records: Vec<_> = info
            .sprint_boat_info
            .unwrap()
            .record_list
            .into_iter()
            .map(|record| {
                let touched = (record.is_touched, record.best_score);
                (
                    record.group_id,
                    record.watcher_id_list,
                    record.start_time,
                    touched,
                )
            })
            .collect();
        let expected = [
            (
                RACE_GROUP.0,
                RACE_WATCHERS.to_vec(),
                start(1),
                (true, 16_500),
            ),
            (
                LATE_RACE_GROUP.0,
                vec![LATE_RACE_WATCHER],
                start(3),
                (false, 0),
            ),
        ];
        assert_eq!(records, expected);
    }

    #[test]
    fn the_detail_carries_the_content_close_day_and_flag() {
        let mut harness = Harness::open(SUMMER_TIME);
        let activity = ActivityId(SUMMER_TIME);
        let closes = |harness: &Harness| match detail(&harness.world, harness.player, activity) {
            Some(Detail::SummerTimeInfo(info)) => (info.content_close_time, info.is_content_closed),
            other => panic!("no summer time detail: {other:?}"),
        };
        let open = closes(&harness);

        let mut activities = harness.world.get_mut::<Activities>(harness.player).unwrap();
        activities
            .records
            .get_mut(&activity)
            .unwrap()
            .content_closed = true;

        let day_21 = begin_secs_by_open_day(21, BEGIN, DailyRules::default());
        assert_eq!(open, (day_21, false));
        assert_eq!(closes(&harness), (day_21, true));
    }

    fn registered_groups(harness: &Harness) -> Vec<GroupId> {
        let registered = harness.caught().registered.iter();
        registered.map(|intent| intent.group_id).collect()
    }

    #[test]
    fn signal_groups_list_each_float_signal_group_once() {
        assert_eq!(signal_groups(&activity_tables()), SIGNAL_GROUPS);
    }

    #[test]
    fn the_signal_groups_register_while_the_activity_is_open() {
        let mut harness = Harness::open(SUMMER_TIME);
        assert_eq!(registered_groups(&harness), SIGNAL_GROUPS);

        harness.world.resource_mut::<Caught>().registered.clear();
        harness.relog();
        assert_eq!(registered_groups(&harness), SIGNAL_GROUPS);

        harness.apply_next(Vec::new());
        let unregistered = &harness.caught().unregistered;
        let groups: Vec<GroupId> = unregistered
            .iter()
            .flat_map(|intent| intent.groups.clone())
            .collect();
        assert_eq!(groups, SIGNAL_GROUPS);
    }
}
