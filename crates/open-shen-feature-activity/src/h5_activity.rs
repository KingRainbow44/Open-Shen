//! Official `PlayerH5ActivityComp`: web events by schedule, their watchers and the red dot.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::{DailyRules, FirstLoginToday, boundaries_crossed};
use open_shen_player_core::basic::time::register_time;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_player_watcher::{
    self as watcher, WatcherConfig, WatcherId, WatcherKind, WatcherProgressed, WatcherStatus,
};
use open_shen_proto::game::{
    GetAllH5ActivityInfoReq, GetAllH5ActivityInfoRsp, H5ActivityIdsNotify, H5ActivityInfo,
    SetH5ActivityRedDotTimestampReq,
};
use open_shen_protobuf::Message;
use open_shen_resources::{
    H5ActivityCond, H5ActivityScheduleRow, H5ActivityTables, LogicType, Table,
};
use open_shen_types::UnixMillis;
use tracing::{info, warn};

use crate::info::secs;
use crate::op::{is_open, same_day};
use crate::proto::{H5ActivitiesCompBin, H5ActivityBin};
use crate::send_to;

/// Official `PlayerH5ActivityComp` is the 55th component built; a test pins it to the game's table.
pub(crate) const RANK_H5_ACTIVITY: LoginRank = LoginRank(5500);

/// Official `refreshH5ActivityComp` arms no timer for a change a day or more away.
const TIMER_HORIZON: Duration = Duration::from_secs(86_400);

/// Official `client_red_dot_timestamp_`: whatever the client sends, kept unchecked.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct H5RedDot(pub u32);

/// Official `H5Activity`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct H5Activity {
    pub activity_id: u32,
    pub last_refresh: UnixMillis,
    pub finished: BTreeSet<u32>,
    /// Official `h5_activity_watcher_progress_map_`: a dropped watcher comes back at it.
    pub progress: BTreeMap<u32, u32>,
}

/// Official `h5_activity_map_`, by schedule id.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct H5Activities(pub BTreeMap<u32, H5Activity>);

/// Runtime only: official `refresh_h5_activity_timer_`.
#[derive(Component)]
struct RefreshTimer(TimerId);

/// The refresh `daily` ran while this login spawned; the burst sends the ids for it.
#[derive(Component)]
struct LoginRefreshQueued;

pub(crate) fn register(r: &mut Registrar) {
    r.persist(H5_ACTIVITIES);
    r.on_notify(on_set_red_dot_timestamp);
    r.on_request(on_get_all_h5_activity_info);
    r.on_player(PlayerPhase::Spawned, on_spawned);
    r.on_player(PlayerPhase::Login, on_login);
    r.on_event::<PlayerEvent>(on_player_event);
    r.on_event(on_progressed);
    r.login_notify(RANK_H5_ACTIVITY, notify_ids);
}

/// Unanswered: no version maps `SetH5ActivityRedDotTimestampRsp`, sent by official with retcode 0.
fn on_set_red_dot_timestamp(
    world: &mut World,
    ctx: &HandlerCtx,
    req: SetH5ActivityRedDotTimestampReq,
) {
    let red_dot = H5RedDot(req.client_red_dot_timestamp);
    world.entity_mut(ctx.player).insert(red_dot);
}

fn on_spawned(world: &mut World, player: Entity) {
    if world.get::<FirstLoginToday>(player).is_some() {
        world.entity_mut(player).insert(LoginRefreshQueued);
    }
}

/// Official `onLogin`; the burst sends the ids.
fn on_login(world: &mut World, player: Entity) {
    refresh(world, player, Notify::Never);
}

fn on_timer(world: &mut World, fired: Fired) {
    refresh(world, fired.owner, Notify::OnAdd);
}

/// Official `onDailyRefresh` always sends the ids, `onPlayerLevelupEvent` only for a new event.
fn on_player_event(world: &mut World, event: &PlayerEvent) {
    match event.kind {
        PlayerEventKind::DailyRefresh { .. } => {
            refresh(world, event.player, Notify::Never);
            let at_login = world
                .get_entity_mut(event.player)
                .is_ok_and(|mut entity| entity.take::<LoginRefreshQueued>().is_some());
            if !at_login {
                notify_ids(world, event.player);
            }
        }
        PlayerEventKind::LevelUp { .. } => refresh(world, event.player, Notify::OnAdd),
        _ => {}
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Notify {
    Never,
    OnAdd,
}

/// Official `refreshH5ActivityComp`.
fn refresh(world: &mut World, player: Entity, notify: Notify) {
    let now = world.resource::<WallClock>().now();
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().h5;
    let inputs = CondInputs::of(world, player);
    let held = world
        .get::<H5Activities>(player)
        .cloned()
        .unwrap_or_default();

    let mut records = held.clone();
    let mut ops = Vec::new();
    for (&schedule_id, record) in &mut records.0 {
        match tables.schedules.get(schedule_id) {
            Some(schedule) => ops.extend(refresh_record(&inputs, tables, schedule, record, now)),
            None => ops.extend(deletes(tables, record.activity_id)),
        }
    }

    let wanted: Vec<&H5ActivityScheduleRow> = tables
        .schedules
        .iter()
        .filter(|schedule| is_open(schedule.begin_time, schedule.end_time, now))
        .filter(|schedule| {
            let activity = tables.activities.get(schedule.activity_id);
            activity.is_some_and(|row| inputs.hold(row.cond_comb, &row.cond_list, None, now))
        })
        .collect();
    records
        .0
        .retain(|id, _| wanted.iter().any(|schedule| schedule.schedule_id == *id));
    let mut added = false;
    for schedule in wanted {
        if records.0.contains_key(&schedule.schedule_id) {
            continue;
        }
        let mut record = H5Activity {
            activity_id: schedule.activity_id,
            ..H5Activity::default()
        };
        ops.extend(refresh_record(&inputs, tables, schedule, &mut record, now));
        records.0.insert(schedule.schedule_id, record);
        added = true;
    }

    if records != held {
        world.entity_mut(player).insert(records);
    }
    apply(world, player, tables, &ops);
    rearm(world, player, tables, now);
    if added && notify == Notify::OnAdd {
        notify_ids(world, player);
    }
}

/// Deletes go first, so a watcher a closed schedule drops can come back for an open one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WatcherOp {
    Delete(u32),
    Add { id: u32, cur: u32 },
}

fn deletes(tables: &H5ActivityTables, activity_id: u32) -> Vec<WatcherOp> {
    let Some(activity) = tables.activities.get(activity_id) else {
        return Vec::new();
    };
    activity
        .watcher_ids
        .iter()
        .map(|&id| WatcherOp::Delete(id))
        .collect()
}

/// Official `H5Activity::refreshH5Activity`; `watcher::add_from` skips a watcher already live.
fn refresh_record(
    inputs: &CondInputs,
    tables: &H5ActivityTables,
    schedule: &H5ActivityScheduleRow,
    record: &mut H5Activity,
    now: UnixMillis,
) -> Vec<WatcherOp> {
    let Some(activity) = tables.activities.get(record.activity_id) else {
        warn!("web event {} has no row", record.activity_id);
        return Vec::new();
    };
    if now < schedule.begin_time || now >= schedule.content_close_time {
        return activity
            .watcher_ids
            .iter()
            .map(|&id| WatcherOp::Delete(id))
            .collect();
    }

    let new_day = !same_day(record.last_refresh, now, inputs.rules);
    record.last_refresh = now;

    let mut ops = Vec::new();
    for &id in &activity.watcher_ids {
        let Some(row) = tables.watchers.get(id) else {
            continue;
        };
        let holds = inputs.hold(row.cond_comb, &row.cond_list, Some(schedule), now);
        let starts_over = row.is_daily_refresh && new_day;
        if !holds || starts_over {
            ops.push(WatcherOp::Delete(id));
        }
        if starts_over {
            record.finished.remove(&id);
            record.progress.remove(&id);
        }
        if holds && !record.finished.contains(&id) {
            let cur = record.progress.get(&id).copied().unwrap_or(0);
            ops.push(WatcherOp::Add { id, cur });
        }
    }

    ops
}

fn apply(world: &mut World, player: Entity, tables: &H5ActivityTables, ops: &[WatcherOp]) {
    for op in ops {
        if let WatcherOp::Delete(id) = *op {
            watcher::delete(world, player, h5_watcher(id));
        }
    }

    for op in ops {
        let WatcherOp::Add { id, cur } = *op else {
            continue;
        };
        let Some(row) = tables.watchers.get(id) else {
            continue;
        };
        let config = WatcherConfig::new(&row.trigger_config, row.progress);
        watcher::add_from(world, player, h5_watcher(id), &config, cur);
    }
}

/// Official `refresh_h5_activity_timer_`, at the next begin, end or content close.
fn rearm(world: &mut World, player: Entity, tables: &H5ActivityTables, now: UnixMillis) {
    if let Some(&RefreshTimer(id)) = world.get::<RefreshTimer>(player) {
        cancel(world, id);
        world.entity_mut(player).remove::<RefreshTimer>();
    }
    let edges = tables.schedules.iter().flat_map(|schedule| {
        [
            schedule.begin_time,
            schedule.end_time,
            schedule.content_close_time,
        ]
    });
    let Some(next) = edges.filter(|&at| at > now).min() else {
        return;
    };
    let delay = Duration::from_millis(next.0 - now.0);
    if delay >= TIMER_HORIZON {
        return;
    }

    let spec = TimerSpec {
        clock: Clock::Wall,
        delay,
        repeat: Repeat::Once,
        owner: player,
        callback: on_timer,
        payload: 0,
    };
    match schedule(world, spec) {
        Ok(id) => {
            world.entity_mut(player).insert(RefreshTimer(id));
        }
        Err(error) => warn!("web event refresh timer of {player} not started: {error}"),
    }
}

/// What official `checkH5ActivityConds` reads off the player.
struct CondInputs {
    level: u32,
    registered: UnixMillis,
    rules: DailyRules,
}

impl CondInputs {
    fn of(world: &World, player: Entity) -> Self {
        Self {
            level: world.get::<PlayerLevel>(player).map_or(0, |level| level.0),
            registered: register_time(world, player),
            rules: *world.resource::<DailyRules>(),
        }
    }

    /// A day count needs the schedule: an event row's conds never carry one.
    fn hold(
        &self,
        comb: LogicType,
        conds: &[H5ActivityCond],
        schedule: Option<&H5ActivityScheduleRow>,
        now: UnixMillis,
    ) -> bool {
        let holds: Vec<bool> = conds
            .iter()
            .map(|cond| match *cond {
                H5ActivityCond::PlayerLevel(level) => self.level >= level,
                H5ActivityCond::RegisterTimeGreatEqual(at) => {
                    self.registered >= at.in_zone(self.rules.timezone)
                }
                H5ActivityCond::DayCountGreatEqual(day) => schedule.is_some_and(|schedule| {
                    let days = boundaries_crossed(schedule.begin_time, now, self.rules);
                    days >= day.saturating_sub(1)
                }),
            })
            .collect();

        comb.eval(&holds)
    }
}

fn h5_watcher(id: u32) -> WatcherId {
    WatcherId::new(WatcherKind::H5Activity, id)
}

/// Official `recordWatcherProgressBeforeContentClose`, for each record of the watcher's event.
fn on_progressed(world: &mut World, event: &WatcherProgressed) {
    if event.watcher_id.kind != WatcherKind::H5Activity {
        return;
    }
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().h5;
    let Some(row) = tables.watchers.get(event.watcher_id.id) else {
        return;
    };
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let Some(held) = world.get::<H5Activities>(player).cloned() else {
        return;
    };
    let now = world.resource::<WallClock>().now();

    let mut records = held.clone();
    let mut delete = false;
    let owners = records
        .0
        .iter_mut()
        .filter(|(_, record)| record.activity_id == row.h5_activity_id);
    for (&schedule_id, record) in owners {
        let Some(schedule) = tables.schedules.get(schedule_id) else {
            continue;
        };
        if now >= schedule.content_close_time {
            delete = true;
            continue;
        }
        if record.finished.contains(&row.id) {
            continue;
        }
        if event.status != WatcherStatus::Finished {
            record.progress.insert(row.id, event.cur);
            continue;
        }
        info!(
            "web event {} schedule {schedule_id} finished watcher {}",
            row.h5_activity_id, row.id
        );
        record.progress.remove(&row.id);
        record.finished.insert(row.id);
        delete = true;
    }

    if records != held {
        world.entity_mut(player).insert(records);
    }
    if delete {
        watcher::delete(world, player, event.watcher_id);
    }
}

/// Official `notifyH5ActivityIdList`: schedule id to event id, sent even when empty.
fn notify_ids(world: &mut World, player: Entity) {
    let red_dot = world.get::<H5RedDot>(player).copied().unwrap_or_default();
    let records = world
        .get::<H5Activities>(player)
        .cloned()
        .unwrap_or_default();
    let ids = records
        .0
        .iter()
        .map(|(&schedule_id, record)| (schedule_id, record.activity_id));

    let notify = H5ActivityIdsNotify {
        h5_activity_map: ids.collect(),
        client_red_dot_timestamp: red_dot.0,
        ..H5ActivityIdsNotify::default()
    };
    send_to(world, player, notify);
}

/// Official `getAllH5ActivityInfo`: a record whose schedule is gone sends only its ids.
fn on_get_all_h5_activity_info(
    world: &mut World,
    ctx: &HandlerCtx,
    _: GetAllH5ActivityInfoReq,
) -> GetAllH5ActivityInfoRsp {
    let data = world.resource::<GameData>().0.clone();
    let schedules = &data.activity().h5.schedules;
    let red_dot = world
        .get::<H5RedDot>(ctx.player)
        .copied()
        .unwrap_or_default();
    let records = world
        .get::<H5Activities>(ctx.player)
        .cloned()
        .unwrap_or_default();

    let infos = records.0.iter().map(|(&schedule_id, record)| {
        let ids = H5ActivityInfo {
            h5_schedule_id: schedule_id,
            h5_activity_id: record.activity_id,
            ..H5ActivityInfo::default()
        };
        match schedules.get(schedule_id) {
            Some(schedule) => H5ActivityInfo {
                prefab_path: schedule.prefab_path.clone(),
                url: schedule.url_os.clone(),
                begin_time: secs(schedule.begin_time),
                content_close_time: secs(schedule.content_close_time),
                end_time: secs(schedule.end_time),
                is_entrance_open: schedule.is_entrance_open,
                ..ids
            },
            None => ids,
        }
    });
    GetAllH5ActivityInfoRsp {
        h5_activity_info_list: infos.collect(),
        client_red_dot_timestamp: red_dot.0,
        ..GetAllH5ActivityInfoRsp::default()
    }
}

pub(crate) const H5_ACTIVITIES: PersistEntry = PersistEntry {
    tag: "feature-activity/h5-activities",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<H5RedDot>(cx) || changed_on_root::<H5Activities>(cx),
    save,
    load,
};

fn save(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let red_dot = cx.root().get::<H5RedDot>().copied().unwrap_or_default();
    let records = cx.root().get::<H5Activities>().cloned().unwrap_or_default();
    to_bin(red_dot, &records).encode(out);
    Ok(())
}

fn load(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let root = cx.root();
    let world = cx.world();
    let data = world.resource::<GameData>().0.clone();
    let bin = H5ActivitiesCompBin::decode(bytes)?;
    let (red_dot, records) = from_bin(bin, &data.activity().h5.schedules);
    world.entity_mut(root).insert((red_dot, records));
    Ok(())
}

fn to_bin(red_dot: H5RedDot, records: &H5Activities) -> H5ActivitiesCompBin {
    let activities = records
        .0
        .iter()
        .map(|(&schedule_id, record)| H5ActivityBin {
            schedule_id,
            activity_id: record.activity_id,
            last_refresh_ms: record.last_refresh.0,
            finished_watchers: record.finished.iter().copied().collect(),
            watcher_progress: record
                .progress
                .iter()
                .map(|(&id, &cur)| (id, cur))
                .collect(),
            ..H5ActivityBin::default()
        });
    H5ActivitiesCompBin {
        client_red_dot_timestamp: red_dot.0,
        activities: activities.collect(),
        ..H5ActivitiesCompBin::default()
    }
}

fn from_bin(
    bin: H5ActivitiesCompBin,
    schedules: &Table<H5ActivityScheduleRow>,
) -> (H5RedDot, H5Activities) {
    let records = bin.activities.into_iter().map(|activity| {
        // Official re-reads the event; a gone row's record stays for the login refresh to clear.
        let activity_id = schedules
            .get(activity.schedule_id)
            .map_or(activity.activity_id, |row| row.activity_id);
        let record = H5Activity {
            activity_id,
            last_refresh: UnixMillis(activity.last_refresh_ms),
            finished: activity.finished_watchers.into_iter().collect(),
            progress: activity.watcher_progress.into_iter().collect(),
        };
        (activity.schedule_id, record)
    });

    (
        H5RedDot(bin.client_red_dot_timestamp),
        H5Activities(records.collect()),
    )
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::basic::daily::next_boundary;
    use open_shen_player_core::event::emit_player;
    use open_shen_player_watcher::report;
    use open_shen_resources::{
        H5ActivityRow, H5ActivityWatcherRow, TriggerConfig, TypeName, WatcherTriggerType,
    };

    use super::*;
    use crate::testing::*;

    const GOLDEN: &[u8] =
        b"\x08\xd2\x09\x12\x17\x08\x91\x94\x3d\x10\xea\x07\x18\x80\xe4\x9c\xf4\x9e\x34\
        \x22\x01\x05\x2a\x04\x08\x06\x10\x01";
    const EVENT: u32 = 1002;
    const SCHEDULE: u32 = 1_002_001;
    /// Daily, from the first day.
    const DAILY: u32 = 5_002_005;
    /// Once, from the first day.
    const ONCE: u32 = 5_002_006;
    /// Once, from the second day.
    const LATER: u32 = 5_002_007;
    const HOUR_MS: u64 = 3_600_000;

    fn watcher_row(id: u32, daily: bool, day: u32) -> H5ActivityWatcherRow {
        H5ActivityWatcherRow {
            id,
            h5_activity_id: EVENT,
            cond_comb: LogicType::And,
            cond_list: vec![H5ActivityCond::DayCountGreatEqual(day)],
            is_daily_refresh: daily,
            trigger_config: TriggerConfig {
                trigger: TypeName::Known(WatcherTriggerType::GachaNum),
                ..TriggerConfig::default()
            },
            progress: 2,
        }
    }

    fn schedule(begin: u64, end: u64, close: u64) -> H5ActivityScheduleRow {
        H5ActivityScheduleRow {
            schedule_id: SCHEDULE,
            activity_id: EVENT,
            begin_time: UnixMillis(begin),
            end_time: UnixMillis(end),
            content_close_time: UnixMillis(close),
            prefab_path: "UI_H5".to_owned(),
            url_cn: "https://cn.invalid".to_owned(),
            url_os: "https://os.invalid".to_owned(),
            is_entrance_open: true,
        }
    }

    /// `EVENT` at level `level`, its three watchers, and the given schedules.
    fn tables(level: u32, schedules: Vec<H5ActivityScheduleRow>) -> H5ActivityTables {
        let event = H5ActivityRow {
            h5_activity_id: EVENT,
            cond_comb: LogicType::And,
            cond_list: vec![H5ActivityCond::PlayerLevel(level)],
            watcher_ids: vec![DAILY, ONCE, LATER],
        };
        let watchers = vec![
            watcher_row(DAILY, true, 1),
            watcher_row(ONCE, false, 1),
            watcher_row(LATER, false, 2),
        ];
        H5ActivityTables {
            activities: Table::from_rows("activities", vec![event]).unwrap(),
            watchers: Table::from_rows("watchers", watchers).unwrap(),
            schedules: Table::from_rows("schedules", schedules).unwrap(),
            red_points: Table::default(),
        }
    }

    fn week() -> H5ActivityScheduleRow {
        let end = BEGIN.0 + 7 * DAY_MS;
        schedule(BEGIN.0, end, end)
    }

    fn live(harness: &Harness, id: u32) -> Option<u32> {
        let id = WatcherId::new(WatcherKind::H5Activity, id);
        watcher::progress(&harness.world, harness.player, id).map(|progress| progress.cur)
    }

    fn records(harness: &Harness) -> H5Activities {
        let records = harness.world.get::<H5Activities>(harness.player);
        records.cloned().unwrap_or_default()
    }

    fn gacha(harness: &mut Harness) {
        let player = harness.player;
        report(
            &mut harness.world,
            player,
            WatcherTriggerType::GachaNum,
            0,
            1,
        );
        harness.settle();
    }

    fn next_day(harness: &mut Harness) -> UnixMillis {
        let reset = next_boundary(NOW, DailyRules::default());
        harness.world.resource_mut::<WallClock>().set(reset);
        let player = harness.player;
        emit_player(
            &mut harness.world,
            player,
            PlayerEventKind::DailyRefresh { boundaries: 1 },
        );
        harness.settle();
        reset
    }

    #[test]
    fn an_open_schedule_whose_conds_hold_adds_its_first_day_watchers() {
        let harness = Harness::with_h5(tables(10, vec![week()]));

        let record = &records(&harness).0[&SCHEDULE];
        assert_eq!(record.activity_id, EVENT);
        assert_eq!(record.last_refresh, NOW);
        assert_eq!(live(&harness, DAILY), Some(0));
        assert_eq!(live(&harness, ONCE), Some(0));
        assert_eq!(live(&harness, LATER), None);
    }

    #[test]
    fn an_unmet_event_cond_or_a_closed_window_opens_nothing() {
        let too_high = Harness::with_h5(tables(31, vec![week()]));
        let later = schedule(NOW.0 + HOUR_MS, NOW.0 + DAY_MS, NOW.0 + DAY_MS);
        let not_yet = Harness::with_h5(tables(10, vec![later]));

        for harness in [too_high, not_yet] {
            assert!(records(&harness).0.is_empty());
            assert_eq!(live(&harness, DAILY), None);
        }
    }

    #[test]
    fn a_day_count_cond_holds_from_that_day_of_the_schedule() {
        let mut harness = Harness::with_h5(tables(10, vec![week()]));

        next_day(&mut harness);

        assert_eq!(live(&harness, LATER), Some(0));
    }

    #[test]
    fn a_finished_watcher_goes_and_only_a_daily_one_comes_back_the_next_day() {
        let mut harness = Harness::with_h5(tables(10, vec![week()]));

        gacha(&mut harness);
        gacha(&mut harness);
        let finished = records(&harness).0[&SCHEDULE].finished.clone();
        let gone = (live(&harness, DAILY), live(&harness, ONCE));
        next_day(&mut harness);

        assert_eq!(finished, BTreeSet::from([DAILY, ONCE]));
        assert_eq!(gone, (None, None));
        assert_eq!(live(&harness, DAILY), Some(0));
        assert_eq!(live(&harness, ONCE), None);
        assert_eq!(
            records(&harness).0[&SCHEDULE].finished,
            BTreeSet::from([ONCE])
        );
    }

    #[test]
    fn a_daily_watcher_starts_over_the_next_day() {
        let mut harness = Harness::with_h5(tables(10, vec![week()]));

        gacha(&mut harness);
        next_day(&mut harness);

        assert_eq!(live(&harness, DAILY), Some(0));
        assert_eq!(live(&harness, ONCE), Some(1));
    }

    #[test]
    fn the_content_close_takes_the_watchers_and_the_end_the_record() {
        let close = NOW.0 + HOUR_MS;
        let end = NOW.0 + 2 * HOUR_MS;
        let mut harness = Harness::with_h5(tables(10, vec![schedule(BEGIN.0, end, close)]));

        harness.advance_to(UnixMillis(close));
        let closed = (live(&harness, DAILY), records(&harness).0.len());
        harness.advance_to(UnixMillis(end));

        assert_eq!(closed, (None, 1));
        assert!(records(&harness).0.is_empty());
    }

    #[test]
    fn a_schedule_opening_mid_session_adds_its_watchers_and_sends_the_ids_at_its_begin() {
        let begin = NOW.0 + HOUR_MS;
        let row = schedule(begin, begin + DAY_MS, begin + DAY_MS);
        let mut harness = Harness::with_h5(tables(10, vec![row]));
        harness.sent();

        harness.advance_to(UnixMillis(begin));

        let notifies: Vec<H5ActivityIdsNotify> = harness.sent_of();
        assert_eq!(notifies.len(), 1);
        let ids: Vec<(u32, u32)> = notifies[0].h5_activity_map.clone().into_iter().collect();
        assert_eq!(ids, [(SCHEDULE, EVENT)]);
        assert_eq!(live(&harness, ONCE), Some(0));
    }

    #[test]
    fn a_level_up_meeting_the_event_cond_opens_it() {
        let mut harness = Harness::with_h5(tables(31, vec![week()]));
        harness.sent();

        harness.set_level(31);

        let notifies: Vec<H5ActivityIdsNotify> = harness.sent_of();
        assert_eq!(notifies.len(), 1);
        assert_eq!(live(&harness, DAILY), Some(0));
    }

    #[test]
    fn the_ids_list_each_record_with_the_red_dot() {
        let mut harness = Harness::with_h5(tables(10, vec![week()]));
        harness.deliver(
            SetH5ActivityRedDotTimestampReq {
                client_red_dot_timestamp: 1234,
                ..SetH5ActivityRedDotTimestampReq::default()
            }
            .into(),
        );
        harness.sent();

        let player = harness.player;
        notify_ids(&mut harness.world, player);

        let notifies: Vec<H5ActivityIdsNotify> = harness.sent_of();
        assert_eq!(notifies[0].client_red_dot_timestamp, 1234);
        assert_eq!(notifies[0].h5_activity_map.get(&SCHEDULE), Some(&EVENT));
    }

    #[test]
    fn the_info_request_answers_each_record_with_its_window_and_link() {
        let mut harness = Harness::with_h5(tables(10, vec![week()]));

        let rsp: GetAllH5ActivityInfoRsp =
            harness.request(GetAllH5ActivityInfoReq::default().into());

        let row = week();
        let info = H5ActivityInfo {
            prefab_path: row.prefab_path,
            url: row.url_os,
            h5_activity_id: EVENT,
            begin_time: secs(row.begin_time),
            content_close_time: secs(row.content_close_time),
            h5_schedule_id: SCHEDULE,
            end_time: secs(row.end_time),
            is_entrance_open: true,
            ..H5ActivityInfo::default()
        };
        assert_eq!(rsp.retcode, 0);
        assert_eq!(rsp.h5_activity_info_list, [info]);
    }

    #[test]
    fn a_finished_watcher_stays_finished_across_a_relog() {
        let mut harness = Harness::with_h5(tables(10, vec![week()]));
        gacha(&mut harness);
        gacha(&mut harness);

        harness.relog();

        assert_eq!(live(&harness, ONCE), None);
        assert_eq!(live(&harness, LATER), None);
        assert!(records(&harness).0[&SCHEDULE].finished.contains(&ONCE));
    }

    #[test]
    fn a_relog_keeps_an_unfinished_watcher_s_progress() {
        let mut harness = Harness::with_h5(tables(10, vec![week()]));
        gacha(&mut harness);

        harness.relog();

        assert_eq!(live(&harness, ONCE), Some(1));
    }

    #[test]
    fn h5_activities_part_matches_the_golden_bytes() {
        let record = H5Activity {
            activity_id: EVENT,
            last_refresh: NOW,
            finished: BTreeSet::from([5]),
            progress: BTreeMap::from([(6, 1)]),
        };
        let records = H5Activities(BTreeMap::from([(SCHEDULE, record)]));
        let schedules = tables(10, vec![week()]).schedules;
        let mut bytes = Vec::new();
        to_bin(H5RedDot(1234), &records).encode(&mut bytes);

        assert_eq!(bytes, GOLDEN);
        let decoded = from_bin(H5ActivitiesCompBin::decode(GOLDEN).unwrap(), &schedules);
        assert_eq!(decoded, (H5RedDot(1234), records));
    }

    #[test]
    fn a_loaded_record_takes_its_event_from_the_schedule_row() {
        let bin = H5ActivitiesCompBin {
            activities: vec![H5ActivityBin {
                schedule_id: SCHEDULE,
                activity_id: EVENT + 1,
                ..H5ActivityBin::default()
            }],
            ..H5ActivitiesCompBin::default()
        };
        let schedules = tables(10, vec![week()]).schedules;

        let (_, records) = from_bin(bin, &schedules);

        assert_eq!(records.0[&SCHEDULE].activity_id, EVENT);
    }

    #[test]
    fn a_schedule_gone_from_the_pack_takes_its_watchers_and_their_progress() {
        let mut harness = Harness::with_h5(tables(10, Vec::new()));
        let record = H5Activity {
            activity_id: EVENT,
            ..H5Activity::default()
        };
        let player = harness.player;
        harness
            .world
            .entity_mut(player)
            .insert(H5Activities(BTreeMap::from([(SCHEDULE, record)])));
        let config = WatcherConfig::new(&watcher_row(ONCE, false, 1).trigger_config, 2);
        watcher::add(&mut harness.world, player, h5_watcher(ONCE), &config);
        gacha(&mut harness);

        harness.relog();

        let saved = watcher::saved_progress(&harness.world, harness.player, h5_watcher(ONCE));
        assert!(records(&harness).0.is_empty());
        assert_eq!((live(&harness, ONCE), saved), (None, None));
    }

    #[test]
    fn a_watcher_of_a_schedule_opening_in_another_s_closed_tail_finishes_across_refreshes() {
        let closed = BEGIN.0 + HOUR_MS;
        let end = NOW.0 + 7 * DAY_MS;
        let tail = schedule(BEGIN.0, end, closed);
        let open = H5ActivityScheduleRow {
            schedule_id: SCHEDULE + 1,
            ..schedule(closed, end, end)
        };
        let mut h5 = tables(10, vec![tail, open]);
        let three_steps = H5ActivityWatcherRow {
            progress: 3,
            ..watcher_row(ONCE, false, 1)
        };
        let watchers = vec![
            watcher_row(DAILY, true, 1),
            three_steps,
            watcher_row(LATER, false, 2),
        ];
        h5.watchers = Table::from_rows("watchers", watchers).unwrap();
        let mut harness = Harness::with_h5(h5);

        gacha(&mut harness);
        let dropped = live(&harness, ONCE);
        harness.set_level(31);
        let first = live(&harness, ONCE);
        gacha(&mut harness);
        harness.relog();
        let second = live(&harness, ONCE);
        gacha(&mut harness);

        assert_eq!((dropped, first, second), (None, Some(1), Some(2)));
        let record = &records(&harness).0[&(SCHEDULE + 1)];
        assert!(record.finished.contains(&ONCE));
        assert!(!record.progress.contains_key(&ONCE));
        assert_eq!(live(&harness, ONCE), None);
    }

    #[test]
    fn a_set_red_dot_timestamp_is_kept_across_a_relog() {
        let mut harness = Harness::new();
        let req = SetH5ActivityRedDotTimestampReq {
            client_red_dot_timestamp: 1_700_000_000,
            ..SetH5ActivityRedDotTimestampReq::default()
        };

        harness.deliver(req.into());
        harness.relog();

        let red_dot = harness.world.get::<H5RedDot>(harness.player).copied();
        assert_eq!(red_dot, Some(H5RedDot(1_700_000_000)));
    }

    #[test]
    fn a_later_red_dot_timestamp_replaces_the_kept_one_even_when_older() {
        let mut harness = Harness::new();
        let set = |client_red_dot_timestamp| SetH5ActivityRedDotTimestampReq {
            client_red_dot_timestamp,
            ..SetH5ActivityRedDotTimestampReq::default()
        };

        harness.deliver(set(1_700_000_000).into());
        harness.deliver(set(1_600_000_000).into());

        let red_dot = harness.world.get::<H5RedDot>(harness.player).copied();
        assert_eq!(red_dot, Some(H5RedDot(1_600_000_000)));
    }

    #[test]
    fn the_burst_rank_matches_the_game_table() {
        let burst = include_str!("../../../src/open-shen-game/src/login/burst.rs");

        let line = format!(
            "pub const RANK_H5_ACTIVITY: LoginRank = LoginRank({});",
            RANK_H5_ACTIVITY.0
        );
        assert!(burst.contains(&line), "{line}");
    }
}
