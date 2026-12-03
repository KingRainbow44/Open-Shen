//! Official `SummerTimeActivity`'s float signals and sprint boat races; stages are not built.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::{DailyRules, begin_secs_by_open_day};
use open_shen_player_quest::intent::GroupUnload;
use open_shen_player_watcher::{self as watcher, Step, WatcherConfig};
use open_shen_proto::game::activity_info::Detail;
use open_shen_proto::game::{
    SummerTimeDetailInfo, SummerTimeSprintBoatInfo, SummerTimeSprintBoatRecord,
};
use open_shen_resources::{
    ActivityTables, NewActivityCondType, NewActivityType, SummerTimeFloatSignalRow,
    SummerTimeRaceRow, Table, TypeName, WatcherTriggerType,
};
use open_shen_types::{ConfigId, GroupId};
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

/// Why official `unlockFloatSignal` answers -1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FloatSignalRefusal {
    /// No summer time is opening, or its content is closed.
    Closed,
    NoSignal,
    /// The signal has no `relative_order`; only official 3.4's data carries one.
    NoOrder,
}

/// Official `unlockFloatSignal` on the group owner's opening summer time; the two notifies it
/// sends have no 7.2 command, so the next signal is only stored.
pub fn unlock_float_signal(
    world: &mut World,
    owner: Entity,
    group_id: GroupId,
    config_id: ConfigId,
) -> Result<(), FloatSignalRefusal> {
    let (activity, _) = opening_of_type(world, owner, NewActivityType::SummerTime)
        .ok_or(FloatSignalRefusal::Closed)?;
    let record = world
        .get::<Activities>(owner)
        .and_then(|all| all.get(activity));
    if record.is_none_or(|record| record.content_closed) {
        return Err(FloatSignalRefusal::Closed);
    }
    let data = world.resource::<GameData>().0.clone();
    let signals = &data.activity().summer_time_float_signals;
    let signal = signals
        .iter()
        .find(|signal| signal.group_id == group_id && signal.config_id == config_id)
        .ok_or(FloatSignalRefusal::NoSignal)?;
    if signal.relative_order == 0 {
        return Err(FloatSignalRefusal::NoOrder);
    }

    let mut saved = read_detail::<SummerTimeDetailBin>(world, owner, activity).unwrap_or_default();
    let mut state = FloatSignals::from_bin(&saved);
    let zones = MistZones::new(signals);
    if !state.unlock(&zones, signal.id) {
        return Ok(());
    }
    let Some(earlier) = zones.earlier(signal.mist_zone_id, signal.relative_order) else {
        return Err(FloatSignalRefusal::NoOrder);
    };
    state.disabled.extend(earlier);
    if state.disabled.len() == signals.len() {
        state.last = 0;
        state.next = 0;
    } else {
        state.next = zones.next(signal.mist_zone_id, signal.relative_order);
    }
    debug!(
        "summer time {activity:?}: signal {} unlocked, next {}",
        signal.id, state.next
    );

    state.write_bin(&mut saved);
    write_detail(world, owner, activity, &saved);
    Ok(())
}

/// Official `SummerTimeActivity`'s signal state.
struct FloatSignals {
    disabled: BTreeSet<u32>,
    unlocked_zones: BTreeSet<u32>,
    last: u32,
    next: u32,
}

impl FloatSignals {
    fn from_bin(bin: &SummerTimeDetailBin) -> Self {
        Self {
            disabled: bin.disabled_float_signals.iter().copied().collect(),
            unlocked_zones: bin.unlocked_mist_zones.iter().copied().collect(),
            last: bin.last_float_signal_id,
            next: bin.next_float_signal_id,
        }
    }

    fn write_bin(self, bin: &mut SummerTimeDetailBin) {
        bin.disabled_float_signals = self.disabled.into_iter().collect();
        bin.unlocked_mist_zones = self.unlocked_zones.into_iter().collect();
        bin.last_float_signal_id = self.last;
        bin.next_float_signal_id = self.next;
    }

    /// False when nothing changed: a plain signal already passed.
    fn unlock(&mut self, zones: &MistZones, signal: u32) -> bool {
        let Some(&(zone, anchor)) = zones.signals.get(&signal) else {
            return false;
        };
        if !self.disabled.contains(&signal) {
            if anchor {
                self.disabled.extend(zones.signals_of(zone));
                self.unlocked_zones.insert(zone);
            }
            self.disabled.insert(signal);
        } else if anchor {
            let later = (zone + 1..).map_while(|zone| zones.order.get(&zone));
            for signal in later.flat_map(BTreeMap::values) {
                self.disabled.remove(signal);
            }
        } else {
            return false;
        }

        self.last = signal;
        true
    }
}

/// Official `mist_zone_signal_order_map` and each signal's zone and anchor flag.
struct MistZones {
    /// Zone, then `relative_order`, to signal id.
    order: BTreeMap<u32, BTreeMap<u32, u32>>,
    signals: BTreeMap<u32, (u32, bool)>,
}

impl MistZones {
    fn new(rows: &Table<SummerTimeFloatSignalRow>) -> Self {
        let mut zones = Self {
            order: BTreeMap::new(),
            signals: BTreeMap::new(),
        };
        for row in rows.iter().filter(|row| row.relative_order != 0) {
            let zone = zones.order.entry(row.mist_zone_id).or_default();
            zone.insert(row.relative_order, row.id);
            let place = (row.mist_zone_id, row.is_transfer_anchor);
            zones.signals.insert(row.id, place);
        }
        zones
    }

    fn signals_of(&self, zone: u32) -> impl Iterator<Item = u32> + '_ {
        self.order
            .get(&zone)
            .into_iter()
            .flat_map(|order| order.values().copied())
    }

    /// The signals official disables before this one; the zone's first stays open beside its
    /// second, as official's `prev == begin` check leaves it.
    fn earlier(&self, zone: u32, relative_order: u32) -> Option<Vec<u32>> {
        let order = self.order.get(&zone)?;
        order.get(&relative_order)?;
        let before: Vec<u32> = order.range(..relative_order).map(|(_, id)| *id).collect();
        Some(if before.len() < 2 { Vec::new() } else { before })
    }

    /// Official `findNextFloatSignal`: the zone's next by order, else the next zone's first, else 0.
    fn next(&self, zone: u32, relative_order: u32) -> u32 {
        let later = self.order.get(&zone).and_then(|order| {
            let mut after = order.range(relative_order + 1..);
            after.next().map(|(_, id)| *id)
        });
        let next_zone = || self.signals_of(zone + 1).next();
        later.or_else(next_zone).unwrap_or(0)
    }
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

    fn unlock(harness: &mut Harness, id: u32) -> Result<(), FloatSignalRefusal> {
        let group = SIGNAL_GROUPS[(id as usize + 1) % 2];
        let config = ConfigId(id * 1000 + 70_001);
        let player = harness.player;
        unlock_float_signal(&mut harness.world, player, group, config)
    }

    /// Disabled signals, unlocked zones, last and next.
    fn signal_state(harness: &Harness) -> (Vec<u32>, Vec<u32>, u32, u32) {
        let activity = ActivityId(SUMMER_TIME);
        let saved = read_detail::<SummerTimeDetailBin>(&harness.world, harness.player, activity);
        let saved = saved.unwrap_or_default();
        (
            saved.disabled_float_signals,
            saved.unlocked_mist_zones,
            saved.last_float_signal_id,
            saved.next_float_signal_id,
        )
    }

    #[test]
    fn the_next_signal_follows_the_zone_order_then_the_next_zone_s_first() {
        let zones = MistZones::new(&activity_tables().summer_time_float_signals);

        assert_eq!(zones.next(1, 1), 2);
        assert_eq!(zones.next(1, 4), 6);
        assert_eq!(zones.next(2, 1), 5);
        assert_eq!(zones.next(2, 2), 0);
    }

    #[test]
    fn a_signal_disables_those_before_it_once_two_or_more_are() {
        let mut third = Harness::open(SUMMER_TIME);
        let mut second = Harness::open(SUMMER_TIME);

        assert_eq!(unlock(&mut third, 3), Ok(()));
        assert_eq!(unlock(&mut second, 2), Ok(()));

        assert_eq!(
            signal_state(&third),
            (vec![1, 2, 3], vec![], 3, SIGNAL_ANCHOR)
        );
        assert_eq!(signal_state(&second), (vec![2], vec![], 2, 3));
    }

    #[test]
    fn an_anchor_disables_its_zone_and_again_reopens_the_later_zones() {
        let mut harness = Harness::open(SUMMER_TIME);

        unlock(&mut harness, SIGNAL_ANCHOR).unwrap();
        let zone_one = signal_state(&harness);
        unlock(&mut harness, 6).unwrap();
        let zone_two = signal_state(&harness);
        unlock(&mut harness, SIGNAL_ANCHOR).unwrap();
        harness.relog();

        assert_eq!(zone_one, (vec![1, 2, 3, 4], vec![1], 4, 6));
        assert_eq!(zone_two, (vec![1, 2, 3, 4, 6], vec![1], 6, 5));
        assert_eq!(signal_state(&harness), (vec![1, 2, 3, 4], vec![1], 4, 6));
    }

    #[test]
    fn the_last_signal_clears_both_ids_and_a_passed_one_changes_nothing() {
        let mut harness = Harness::open(SUMMER_TIME);

        unlock(&mut harness, SIGNAL_ANCHOR).unwrap();
        unlock(&mut harness, 5).unwrap();
        let before = signal_state(&harness);
        assert_eq!(unlock(&mut harness, 2), Ok(()));
        assert_eq!(signal_state(&harness), before);
        unlock(&mut harness, 6).unwrap();

        assert_eq!(
            signal_state(&harness),
            (vec![1, 2, 3, 4, 5, 6], vec![1], 0, 0)
        );
    }

    #[test]
    fn an_unknown_signal_or_a_closed_summer_time_is_refused() {
        let mut harness = Harness::open(SUMMER_TIME);
        let mut closed = Harness::new();
        let player = harness.player;

        let unknown = unlock_float_signal(&mut harness.world, player, GroupId(1), ConfigId(1));
        let mut activities = harness.world.get_mut::<Activities>(player).unwrap();
        let record = activities
            .records
            .get_mut(&ActivityId(SUMMER_TIME))
            .unwrap();
        record.content_closed = true;

        assert_eq!(unknown, Err(FloatSignalRefusal::NoSignal));
        assert_eq!(unlock(&mut harness, 1), Err(FloatSignalRefusal::Closed));
        assert_eq!(unlock(&mut closed, 1), Err(FloatSignalRefusal::Closed));
    }

    #[test]
    fn a_signal_without_its_3_4_order_is_refused_and_changes_nothing() {
        let mut pack = test_pack();
        let mut tables = activity_tables();
        let rows = tables.summer_time_float_signals.iter().cloned();
        let rows = rows.map(|row| SummerTimeFloatSignalRow {
            relative_order: 0,
            ..row
        });
        tables.summer_time_float_signals = Table::from_rows("signals", rows.collect()).unwrap();
        pack.set_activity(tables);
        let mut harness = Harness::open_in(SUMMER_TIME, pack);

        assert_eq!(unlock(&mut harness, 3), Err(FloatSignalRefusal::NoOrder));
        assert_eq!(signal_state(&harness), (vec![], vec![], 0, 0));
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
