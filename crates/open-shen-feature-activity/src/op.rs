//! Op activity schedules from the pack, the player's daily bonus counts and the double drops.

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::{DailyRules, boundaries_crossed};
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_proto::game::{
    BonusActivityInfoReq, BonusActivityInfoRsp, BonusOpActivityInfo, GetBonusActivityRewardReq,
    GetBonusActivityRewardRsp, GetOpActivityInfoReq, GetOpActivityInfoRsp, OpActivityDataNotify,
    OpActivityInfo, OpActivityUpdateNotify, op_activity_info,
};
use open_shen_protobuf::Message;
use open_shen_resources::{ActivityTables, OpActivityBonusRow, OpActivityTables};
use open_shen_types::{DungeonId, Retcode, UnixMillis};
use tracing::warn;

use crate::info::secs;
use crate::proto::{OpActivitiesCompBin, OpActivityRecordBin};
use crate::{send_to, sign_in};

/// The game's burst rank; a test pins it to its table.
pub(crate) const RANK_OP_ACTIVITY: LoginRank = LoginRank(4900);

/// Official `refresh_op_activity_timer_` and `op_activity_timer`, both started at 60 s.
const REFRESH_EVERY: Duration = Duration::from_secs(60);

/// Official 3.4 `LIMIT_CONST_VALUE_DAY_BONUS_COUNT`; the pack has no `ItemLimitConstValueData`.
const DAY_BONUS_COUNT: u32 = 3;

/// Official `OpActivityRecord`; the count is spent today, reset on the first check of a day.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct OpActivityRecord {
    pub use_bonus_count: u32,
    pub last_refresh: UnixMillis,
    /// Official `SingleBonusRecord.bonus_count`, kept per schedule: extra rolls taken today.
    pub bonus_drops: u32,
}

/// Official `op_activity_record_map_`: a record per open schedule, by schedule id.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct OpActivities(pub BTreeMap<u32, OpActivityRecord>);

/// Runtime only: the player's refresh timer is running.
#[derive(Component)]
struct RefreshTimer;

/// What a double drop bonus covers: a dungeon's reward statue or a blossom chest's refresh id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpBonusSource {
    Dungeon(DungeonId),
    Blossom(u32),
}

/// The bonus a claim spends: its schedule, and the drop rolls it grants.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpBonus {
    pub schedule_id: u32,
    pub drop_count: u32,
}

pub(crate) fn register(r: &mut Registrar) {
    r.persist(OP_ACTIVITIES);
    r.on_player(PlayerPhase::Login, on_login);
    r.on_event::<PlayerEvent>(on_player_event);
    r.on_request(on_bonus_activity_info);
    r.on_request(on_get_bonus_activity_reward);
    r.on_request(on_get_op_activity_info);
    r.login_notify(RANK_OP_ACTIVITY, notify_op_activities);
}

/// Official `onLogin` and `start`; the burst sends the data.
fn on_login(world: &mut World, player: Entity) {
    refresh(world, player);
    if world.get::<RefreshTimer>(player).is_some() {
        return;
    }

    let spec = TimerSpec {
        clock: Clock::Wall,
        delay: REFRESH_EVERY,
        repeat: Repeat::Every(REFRESH_EVERY),
        owner: player,
        callback: on_timer,
        payload: 0,
    };
    match schedule(world, spec) {
        Ok(_) => {
            world.entity_mut(player).insert(RefreshTimer);
        }
        Err(error) => warn!("op activity refresh timer of {player} not started: {error}"),
    }
}

/// Official `checkOpenOpActivityOnTimer` and `onOpActivityTimer`: each notify only on a change.
fn on_timer(world: &mut World, fired: Fired) {
    sign_in::refresh_and_notify(world, fired.owner);
    refresh_and_notify(world, fired.owner);
}

/// Official `onDailyRefresh` and `onPlayerLevelupEvent`, which always send the data.
fn on_player_event(world: &mut World, event: &PlayerEvent) {
    match event.kind {
        // Only on a change: the spawn refresh lands after `on_login`, and the burst carries that.
        PlayerEventKind::DailyRefresh { .. } => refresh_and_notify(world, event.player),
        PlayerEventKind::LevelUp { .. } => notify_op_activities(world, event.player),
        _ => {}
    }
}

fn refresh_and_notify(world: &mut World, player: Entity) {
    if refresh(world, player) {
        notify_op_activities(world, player);
    }
}

/// Official `checkRefreshScheduleAndBonusCount`, written back only on a change.
fn refresh(world: &mut World, player: Entity) -> bool {
    let now = world.resource::<WallClock>().now();
    let rules = *world.resource::<DailyRules>();
    let data = world.resource::<GameData>().0.clone();

    let mut records = world
        .get::<OpActivities>(player)
        .cloned()
        .unwrap_or_default();
    let changed = refresh_records(&mut records, &data.activity().op, now, rules);
    if changed {
        world.entity_mut(player).insert(records);
    }

    changed
}

/// Closed schedules lose their record, open ones of a known activity gain one, a new day resets.
fn refresh_records(
    records: &mut OpActivities,
    tables: &OpActivityTables,
    now: UnixMillis,
    rules: DailyRules,
) -> bool {
    let open: Vec<u32> = tables
        .op_activity_schedules
        .iter()
        .filter(|row| is_open(row.begin_time, row.end_time, now))
        .filter(|row| tables.op_activities.contains(row.activity_id))
        .map(|row| row.schedule_id)
        .collect();
    let before = records.0.len();
    records.0.retain(|id, _| open.contains(id));
    let mut changed = records.0.len() != before;
    for id in open {
        if let Entry::Vacant(vacant) = records.0.entry(id) {
            vacant.insert(OpActivityRecord::default());
            changed = true;
        }
    }

    for record in records.0.values_mut() {
        if !same_day(record.last_refresh, now, rules) {
            *record = OpActivityRecord {
                last_refresh: now,
                ..OpActivityRecord::default()
            };
            changed = true;
        }
    }

    changed
}

/// Official `PlayerOpActivityComp::notifyAllData`, sent even when nothing is open.
fn notify_op_activities(world: &mut World, player: Entity) {
    let data = world.resource::<GameData>().0.clone();
    let records = world
        .get::<OpActivities>(player)
        .cloned()
        .unwrap_or_default();
    let notify = OpActivityDataNotify {
        op_activity_info_list: op_activity_infos(&data.activity().op, &records),
        ..OpActivityDataNotify::default()
    };
    send_to(world, player, notify);
}

/// Official `tryGetMaxDropCountInDungeon` and `tryGetMaxDropCountInBlossom`, after a refresh.
pub fn pick_op_bonus(
    world: &mut World,
    player: Entity,
    source: OpBonusSource,
) -> Result<OpBonus, Retcode> {
    refresh_and_notify(world, player);
    let level = world.get::<PlayerLevel>(player).map_or(0, |level| level.0);
    let data = world.resource::<GameData>().0.clone();
    let records = world
        .get::<OpActivities>(player)
        .cloned()
        .unwrap_or_default();

    best_bonus(data.activity(), &records, source, level)
}

/// Official `checkDropBonus`'s 698: the claim rolls once and spends no bonus.
pub fn over_double_limit(world: &World, player: Entity, bonus: OpBonus) -> bool {
    let data = &world.resource::<GameData>().0;
    let records = world
        .get::<OpActivities>(player)
        .cloned()
        .unwrap_or_default();

    double_limit_hit(&data.activity().op, &records, bonus)
}

/// Today's extra rolls of the bonus's activity past twice the day cap or its `bonus_value`.
fn double_limit_hit(tables: &OpActivityTables, records: &OpActivities, bonus: OpBonus) -> bool {
    let schedules = &tables.op_activity_schedules;
    let Some(activity_id) = schedules.get(bonus.schedule_id).map(|row| row.activity_id) else {
        return false;
    };
    let Some(activity) = tables.op_activities.get(activity_id) else {
        return false;
    };
    if bonus.drop_count <= 1 {
        return false;
    }

    let mut taken = bonus.drop_count - 1;
    for (&schedule_id, record) in &records.0 {
        if schedules
            .get(schedule_id)
            .is_some_and(|row| row.activity_id == activity_id)
        {
            taken = taken.saturating_add(record.bonus_drops);
        }
    }

    taken > DAY_BONUS_COUNT * 2 || taken > activity.bonus_value.saturating_mul(2)
}

/// Official `addUseBonusCount` and `recordDropBonus`, then `OpActivityUpdateNotify`.
pub fn use_op_bonus(world: &mut World, player: Entity, bonus: OpBonus) {
    let schedule_id = bonus.schedule_id;
    let data = world.resource::<GameData>().0.clone();
    let Some(mut records) = world.get_mut::<OpActivities>(player) else {
        return warn!(
            "op activity bonus of schedule {schedule_id} spent by {player} without records"
        );
    };
    let Some(record) = records.0.get_mut(&schedule_id) else {
        return warn!("op activity bonus of schedule {schedule_id} spent by {player}, not open");
    };
    record.use_bonus_count = record.use_bonus_count.saturating_add(1);
    let extra = bonus.drop_count.saturating_sub(1);
    record.bonus_drops = record.bonus_drops.saturating_add(extra);
    let record = *record;

    // Official `notifyScheduleUpdate` sends nothing when the info can't be filled.
    let Some(info) = op_activity_info(&data.activity().op, schedule_id, &record) else {
        return;
    };
    let notify = OpActivityUpdateNotify {
        op_activity_info: Some(info),
        ..OpActivityUpdateNotify::default()
    };
    send_to(world, player, notify);
}

/// The highest ratio of a bonus left today, the earliest schedule end on a tie.
fn best_bonus(
    activity: &ActivityTables,
    records: &OpActivities,
    source: OpBonusSource,
    level: u32,
) -> Result<OpBonus, Retcode> {
    let covered: Vec<&OpActivityBonusRow> = activity
        .op_activity_bonuses
        .iter()
        .filter(|bonus| covers(bonus, source))
        .collect();
    if covered.is_empty() {
        return Err(Retcode::FAIL);
    }

    let tables = &activity.op;
    let mut candidate = false;
    let mut best: Option<(u32, UnixMillis, OpBonus)> = None;
    for (&schedule_id, record) in &records.0 {
        let Some(schedule) = tables.op_activity_schedules.get(schedule_id) else {
            continue;
        };
        let Some(row) = tables.op_activities.get(schedule.activity_id) else {
            continue;
        };
        if record.use_bonus_count >= row.bonus_value {
            continue;
        }
        candidate = true;
        for bonus in covered
            .iter()
            .filter(|bonus| row.bonus_list.contains(&bonus.bonus_id))
        {
            let dungeon = matches!(source, OpBonusSource::Dungeon(_));
            if dungeon && level < bonus.open_level {
                continue;
            }
            let better = match best {
                None => true,
                Some((ratio, end, _)) => {
                    bonus.bonus_ratio > ratio
                        || (bonus.bonus_ratio == ratio && schedule.end_time < end)
                }
            };
            if better {
                let pick = OpBonus {
                    schedule_id,
                    drop_count: bonus.bonus_ratio,
                };
                best = Some((bonus.bonus_ratio, schedule.end_time, pick));
            }
        }
    }

    match best {
        Some((ratio, _, pick)) if ratio > 0 => Ok(pick),
        _ if candidate => Err(Retcode::OP_ACTIVITY_BONUS_NOT_FOUND),
        _ => Err(Retcode::OP_ACTIVITY_NOT_OPEN),
    }
}

/// Official `dungeon_id_bonus_map` and `refresh_id_bonus_map`.
fn covers(bonus: &OpActivityBonusRow, source: OpBonusSource) -> bool {
    match source {
        OpBonusSource::Dungeon(dungeon_id) => bonus.dungeons().contains(&dungeon_id),
        OpBonusSource::Blossom(refresh_id) => bonus.blossom_refreshes().contains(&refresh_id),
    }
}

fn on_bonus_activity_info(
    _: &mut World,
    _: &HandlerCtx,
    _: BonusActivityInfoReq,
) -> BonusActivityInfoRsp {
    BonusActivityInfoRsp::default()
}

fn on_get_bonus_activity_reward(
    _: &mut World,
    _: &HandlerCtx,
    _: GetBonusActivityRewardReq,
) -> GetBonusActivityRewardRsp {
    GetBonusActivityRewardRsp {
        retcode: Retcode::OP_ACTIVITY_NOT_OPEN.0,
        ..GetBonusActivityRewardRsp::default()
    }
}

/// Official `onGetOpActivityInfoReq`: the data notify's list, with no refresh first.
fn on_get_op_activity_info(
    world: &mut World,
    ctx: &HandlerCtx,
    _: GetOpActivityInfoReq,
) -> GetOpActivityInfoRsp {
    let data = world.resource::<GameData>().0.clone();
    let records = world
        .get::<OpActivities>(ctx.player)
        .cloned()
        .unwrap_or_default();

    GetOpActivityInfoRsp {
        op_activity_info_list: op_activity_infos(&data.activity().op, &records),
        ..GetOpActivityInfoRsp::default()
    }
}

/// Official `fillOpActivityInfoList`: a record whose schedule or activity is gone is skipped.
fn op_activity_infos(tables: &OpActivityTables, records: &OpActivities) -> Vec<OpActivityInfo> {
    let records = records.0.iter();
    records
        .filter_map(|(&id, record)| op_activity_info(tables, id, record))
        .collect()
}

/// Official `fillOpActivitiInfo`: the window and the bonus count left today.
fn op_activity_info(
    tables: &OpActivityTables,
    schedule_id: u32,
    record: &OpActivityRecord,
) -> Option<OpActivityInfo> {
    let schedule = tables.op_activity_schedules.get(schedule_id)?;
    let activity = tables.op_activities.get(schedule.activity_id)?;
    let bonus = BonusOpActivityInfo {
        left_bonus_count: activity.bonus_value.saturating_sub(record.use_bonus_count),
        ..BonusOpActivityInfo::default()
    };
    Some(OpActivityInfo {
        activity_id: schedule.activity_id,
        schedule_id,
        begin_time: secs(schedule.begin_time),
        end_time: secs(schedule.end_time),
        detail: Some(op_activity_info::Detail::BonusInfo(bonus)),
        ..OpActivityInfo::default()
    })
}

/// Official `findActive*Schedules`: open from the begin up to, not at, the end.
pub(crate) fn is_open(begin: UnixMillis, end: UnixMillis, now: UnixMillis) -> bool {
    begin <= now && now < end
}

/// No reset crossed from `last` to `now`; a clock moved back counts as the same day.
pub(crate) fn same_day(last: UnixMillis, now: UnixMillis, rules: DailyRules) -> bool {
    boundaries_crossed(last, now, rules) == 0
}

pub(crate) const OP_ACTIVITIES: PersistEntry = PersistEntry {
    tag: "feature-activity/op-activities",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<OpActivities>(cx),
    save,
    load,
};

fn save(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let records = cx.root().get::<OpActivities>().cloned().unwrap_or_default();
    to_bin(&records).encode(out);
    Ok(())
}

fn load(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let root = cx.root();
    let records = from_bin(OpActivitiesCompBin::decode(bytes)?);
    cx.world().entity_mut(root).insert(records);
    Ok(())
}

fn to_bin(records: &OpActivities) -> OpActivitiesCompBin {
    let records = records
        .0
        .iter()
        .map(|(&schedule_id, record)| OpActivityRecordBin {
            schedule_id,
            use_bonus_count: record.use_bonus_count,
            last_refresh_ms: record.last_refresh.0,
            bonus_drops: record.bonus_drops,
            ..OpActivityRecordBin::default()
        });
    OpActivitiesCompBin {
        records: records.collect(),
        ..OpActivitiesCompBin::default()
    }
}

fn from_bin(bin: OpActivitiesCompBin) -> OpActivities {
    let records = bin.records.into_iter().map(|record| {
        let kept = OpActivityRecord {
            use_bonus_count: record.use_bonus_count,
            last_refresh: UnixMillis(record.last_refresh_ms),
            bonus_drops: record.bonus_drops,
        };
        (record.schedule_id, kept)
    });

    OpActivities(records.collect())
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::basic::daily::next_boundary;
    use open_shen_player_core::event::emit_player;
    use open_shen_proto::game::OpActivityStateNotify;
    use open_shen_resources::{ActivityScheduleRow, OpActivityRow, Table};

    use super::*;
    use crate::sign_in::RANK_SIGN_IN;
    use crate::testing::*;

    const FIGHT: DungeonId = DungeonId(4200);
    const DOUBLE: OpBonus = OpBonus {
        schedule_id: 201_001,
        drop_count: 2,
    };
    const HOUR_MS: u64 = 3_600_000;
    const MINUTE_MS: u64 = 60_000;
    const GOLDEN: &[u8] = b"\x0a\x0d\x08\xa9\xa2\x0c\x10\x01\x18\x80\xe4\x9c\xf4\x9e\x34";

    fn bonus(
        bonus_id: u32,
        source: &str,
        param: &str,
        ratio: u32,
        level: u32,
    ) -> OpActivityBonusRow {
        OpActivityBonusRow {
            bonus_id,
            source_type: source.to_owned(),
            source_param: param.to_owned(),
            bonus_ratio: ratio,
            open_level: level,
        }
    }

    /// 201 holds 1001 (blossom 1, level 50) and 1005 (`FIGHT` x2); 202 holds 1006 (`FIGHT` x3,
    /// level 40); 203 holds only 1007, a bonus of another dungeon.
    fn bonus_tables(ops: Vec<ActivityScheduleRow>) -> ActivityTables {
        let activity = |op_activity_id, bonus_list| OpActivityRow {
            op_activity_id,
            bonus_value: 3,
            bonus_list,
        };
        let activities = vec![
            activity(201, vec![1001, 1005]),
            activity(202, vec![1006]),
            activity(203, vec![1007]),
        ];
        let bonuses = vec![
            bonus(1001, "SOURCE_TYPE_BLOSSOM", "1", 2, 50),
            bonus(1005, "SOURCE_TYPE_DUNGEON", "4200,4201", 2, 25),
            bonus(1006, "SOURCE_TYPE_DUNGEON", "4200", 3, 40),
            bonus(1007, "SOURCE_TYPE_DUNGEON", "4300", 2, 1),
        ];
        let op = OpActivityTables {
            op_activities: Table::from_rows("activities", activities).unwrap(),
            ..op_tables(Vec::new(), ops)
        };
        ActivityTables {
            op,
            op_activity_bonuses: Table::from_rows("bonuses", bonuses).unwrap(),
            ..ActivityTables::default()
        }
    }

    fn records(entries: &[(u32, u32)]) -> OpActivities {
        let record = |use_bonus_count| OpActivityRecord {
            use_bonus_count,
            last_refresh: NOW,
            ..OpActivityRecord::default()
        };
        let entries = entries.iter().map(|&(id, used)| (id, record(used)));
        OpActivities(entries.collect())
    }

    fn week(schedule_id: u32, activity_id: u32) -> ActivityScheduleRow {
        op(schedule_id, activity_id, BEGIN.0, BEGIN.0 + 7 * DAY_MS)
    }

    fn op_records(harness: &Harness) -> OpActivities {
        let records = harness.world.get::<OpActivities>(harness.player);
        records.cloned().unwrap_or_default()
    }

    #[test]
    fn an_open_schedule_of_a_known_activity_gains_a_record_and_a_new_day_resets_its_count() {
        let rules = DailyRules::default();
        let rows = vec![week(1, 201), week(2, 999), op(3, 202, BEGIN.0, NOW.0 + 1)];
        let tables = op_tables(Vec::new(), rows);
        let mut records = OpActivities::default();

        let opened = refresh_records(&mut records, &tables, NOW, rules);
        records.0.get_mut(&1).unwrap().use_bonus_count = 2;
        let same_day = refresh_records(&mut records, &tables, UnixMillis(NOW.0 + 1), rules);
        let spent = records.0[&1].use_bonus_count;
        let reset = next_boundary(NOW, rules);
        let next_day = refresh_records(&mut records, &tables, reset, rules);

        assert_eq!((opened, same_day, next_day), (true, true, true));
        assert_eq!(spent, 2);
        assert_eq!(records.0.keys().copied().collect::<Vec<_>>(), [1]);
        let fresh = OpActivityRecord {
            last_refresh: reset,
            ..OpActivityRecord::default()
        };
        assert_eq!(records.0[&1], fresh);
        assert!(!refresh_records(&mut records, &tables, reset, rules));
    }

    #[test]
    fn an_open_op_activity_lists_its_window_and_the_bonus_count_left() {
        let (begin, end) = (BEGIN.0, BEGIN.0 + DAY_MS);
        let tables = op_tables(Vec::new(), vec![op(201_001, 201, begin, end)]);

        let infos = op_activity_infos(&tables, &records(&[(201_001, 1), (7, 0)]));
        let spent = op_activity_infos(&tables, &records(&[(201_001, 4)]));

        let bonus = |left_bonus_count| {
            Some(op_activity_info::Detail::BonusInfo(BonusOpActivityInfo {
                left_bonus_count,
                ..BonusOpActivityInfo::default()
            }))
        };
        let info = OpActivityInfo {
            activity_id: 201,
            schedule_id: 201_001,
            begin_time: secs(UnixMillis(begin)),
            end_time: secs(UnixMillis(end)),
            detail: bonus(2),
            ..OpActivityInfo::default()
        };
        assert_eq!(infos, [info]);
        assert_eq!(spent[0].detail, bonus(0));
    }

    #[test]
    fn a_dungeon_claim_takes_the_highest_ratio_its_level_reaches() {
        let tables = bonus_tables(vec![week(1, 201), week(2, 202)]);
        let both = records(&[(1, 0), (2, 0)]);

        let high = best_bonus(&tables, &both, OpBonusSource::Dungeon(FIGHT), 40);
        let low = best_bonus(&tables, &both, OpBonusSource::Dungeon(FIGHT), 39);

        let pick = |schedule_id, drop_count| OpBonus {
            schedule_id,
            drop_count,
        };
        assert_eq!(high, Ok(pick(2, 3)));
        assert_eq!(low, Ok(pick(1, 2)));
    }

    #[test]
    fn an_equal_ratio_takes_the_schedule_ending_first() {
        let rows = vec![
            op(1, 201, BEGIN.0, BEGIN.0 + 7 * DAY_MS),
            op(2, 201, BEGIN.0 + 7 * DAY_MS, BEGIN.0 + 9 * DAY_MS),
            op(3, 201, BEGIN.0 - DAY_MS, BEGIN.0 + 3 * DAY_MS),
        ];
        let tables = bonus_tables(rows);

        let picked = best_bonus(
            &tables,
            &records(&[(1, 0), (2, 0), (3, 0)]),
            OpBonusSource::Dungeon(FIGHT),
            60,
        );

        assert_eq!(picked.map(|pick| pick.schedule_id), Ok(3));
    }

    #[test]
    fn a_blossom_claim_ignores_the_open_level() {
        let tables = bonus_tables(vec![week(1, 201)]);

        let picked = best_bonus(&tables, &records(&[(1, 0)]), OpBonusSource::Blossom(1), 1);

        assert_eq!(picked.map(|pick| pick.drop_count), Ok(2));
    }

    #[test]
    fn a_source_no_bonus_covers_fails_and_a_spent_or_unlisted_bonus_refuses_as_official() {
        let tables = bonus_tables(vec![week(1, 201), week(3, 203)]);
        let pick =
            |records: &OpActivities, source, level| best_bonus(&tables, records, source, level);

        let uncovered = pick(
            &records(&[(1, 0)]),
            OpBonusSource::Dungeon(DungeonId(9)),
            60,
        );
        let spent = pick(&records(&[(1, 3)]), OpBonusSource::Dungeon(FIGHT), 60);
        let none_open = pick(&OpActivities::default(), OpBonusSource::Dungeon(FIGHT), 60);
        let unlisted = pick(&records(&[(3, 0)]), OpBonusSource::Dungeon(FIGHT), 60);
        let too_low = pick(&records(&[(1, 0)]), OpBonusSource::Dungeon(FIGHT), 24);

        assert_eq!(uncovered, Err(Retcode::FAIL));
        assert_eq!(spent, Err(Retcode::OP_ACTIVITY_NOT_OPEN));
        assert_eq!(none_open, Err(Retcode::OP_ACTIVITY_NOT_OPEN));
        assert_eq!(unlisted, Err(Retcode::OP_ACTIVITY_BONUS_NOT_FOUND));
        assert_eq!(too_low, Err(Retcode::OP_ACTIVITY_BONUS_NOT_FOUND));
    }

    #[test]
    fn spending_a_bonus_counts_it_until_the_daily_refresh() {
        let mut harness = Harness::with_op(op_tables(Vec::new(), vec![week(201_001, 201)]));
        let player = harness.player;

        use_op_bonus(&mut harness.world, player, DOUBLE);
        harness.settle();
        let updates: Vec<OpActivityUpdateNotify> = harness.sent_of();
        let reset = next_boundary(NOW, DailyRules::default());
        harness.world.resource_mut::<WallClock>().set(reset);
        let refresh = PlayerEventKind::DailyRefresh { boundaries: 1 };
        emit_player(&mut harness.world, player, refresh);
        harness.settle();

        let left = |info: &OpActivityInfo| match &info.detail {
            Some(op_activity_info::Detail::BonusInfo(bonus)) => bonus.left_bonus_count,
            _ => panic!("a bonus detail"),
        };
        assert_eq!(left(updates[0].op_activity_info.as_ref().unwrap()), 2);
        let data: Vec<OpActivityDataNotify> = harness.sent_of();
        assert_eq!(left(&data[0].op_activity_info_list[0]), 3);
        assert_eq!(op_records(&harness).0[&201_001].last_refresh, reset);
    }

    #[test]
    fn the_spawn_daily_refresh_after_the_login_refresh_sends_no_data() {
        let mut harness = Harness::with_op(op_tables(Vec::new(), vec![week(201_001, 201)]));
        let player = harness.player;
        harness.sent();

        let refresh = PlayerEventKind::DailyRefresh { boundaries: 1 };
        emit_player(&mut harness.world, player, refresh);
        harness.settle();

        let data: Vec<OpActivityDataNotify> = harness.sent_of();
        assert!(data.is_empty());
    }

    #[test]
    fn the_op_activity_request_answers_the_data_notifys_list() {
        let mut harness = Harness::with_op(op_tables(Vec::new(), vec![week(201_001, 201)]));

        let rsp: GetOpActivityInfoRsp = harness.request(GetOpActivityInfoReq::default().into());

        let data = harness.world.resource::<GameData>().0.clone();
        let listed = op_activity_infos(&data.activity().op, &op_records(&harness));
        assert_eq!(rsp.retcode, 0);
        assert_eq!(rsp.op_activity_info_list, listed);
        assert_eq!(listed[0].schedule_id, 201_001);
    }

    #[test]
    fn a_clock_moved_back_a_day_resets_no_bonus() {
        let rules = DailyRules::default();
        let tables = op_tables(Vec::new(), vec![week(1, 201)]);
        let reset = next_boundary(NOW, rules);
        let spent = OpActivityRecord {
            use_bonus_count: 2,
            last_refresh: reset,
            bonus_drops: 2,
        };
        let mut records = OpActivities(BTreeMap::from([(1, spent)]));

        let moved_back = refresh_records(&mut records, &tables, NOW, rules);
        let back_at_the_shift = refresh_records(&mut records, &tables, reset, rules);

        assert!(!moved_back && !back_at_the_shift);
        assert_eq!(records.0[&1], spent);
    }

    #[test]
    fn spending_a_bonus_counts_its_extra_rolls() {
        let mut harness = Harness::with_op(op_tables(Vec::new(), vec![week(201_001, 201)]));
        let player = harness.player;
        let bonus = OpBonus {
            schedule_id: 201_001,
            drop_count: 3,
        };

        use_op_bonus(&mut harness.world, player, bonus);

        let record = op_records(&harness).0[&201_001];
        assert_eq!((record.use_bonus_count, record.bonus_drops), (1, 2));
    }

    #[test]
    fn a_double_drop_past_twice_either_daily_cap_is_refused_and_a_single_roll_never() {
        let tables = bonus_tables(vec![week(1, 201), week(2, 202), week(4, 202)]).op;
        let drops = |entries: &[(u32, u32)]| {
            let entries = entries.iter().map(|&(id, bonus_drops)| {
                let record = OpActivityRecord {
                    bonus_drops,
                    ..OpActivityRecord::default()
                };
                (id, record)
            });
            OpActivities(entries.collect())
        };
        let triple = OpBonus {
            schedule_id: 2,
            drop_count: 3,
        };
        let single = OpBonus {
            drop_count: 1,
            ..triple
        };

        let at_the_cap = double_limit_hit(&tables, &drops(&[(1, 6), (2, 2), (4, 2)]), triple);
        let past_it = double_limit_hit(&tables, &drops(&[(2, 3), (4, 2)]), triple);
        let one_roll = double_limit_hit(&tables, &drops(&[(2, 9)]), single);

        assert!(!at_the_cap);
        assert!(past_it);
        assert!(!one_roll);
    }

    #[test]
    fn op_activity_records_survive_a_relog() {
        let mut harness = Harness::with_op(op_tables(Vec::new(), vec![week(201_001, 201)]));
        let player = harness.player;
        use_op_bonus(&mut harness.world, player, DOUBLE);

        harness.relog();

        assert_eq!(op_records(&harness).0[&201_001].use_bonus_count, 1);
    }

    #[test]
    fn op_activities_part_matches_the_golden_bytes() {
        let records = records(&[(201_001, 1)]);
        let mut bytes = Vec::new();
        to_bin(&records).encode(&mut bytes);

        assert_eq!(bytes, GOLDEN);
        let decoded = from_bin(OpActivitiesCompBin::decode(GOLDEN).unwrap());
        assert_eq!(decoded, records);
    }

    #[test]
    fn a_sign_in_opening_mid_session_sends_its_tag_at_the_next_minute() {
        let rows = vec![sign_in(1, 1001, NOW.0 + HOUR_MS + 1, NOW.0 + DAY_MS)];
        let mut harness = Harness::with_op(op_tables(rows, Vec::new()));

        harness.advance_to(UnixMillis(NOW.0 + HOUR_MS));
        let before: Vec<OpActivityStateNotify> = harness.sent_of();
        harness.advance_to(UnixMillis(NOW.0 + HOUR_MS + MINUTE_MS));
        let after: Vec<OpActivityStateNotify> = harness.sent_of();

        assert!(before.is_empty());
        assert_eq!(after.len(), 1);
        assert_eq!(after[0].opened_op_activity_info_list[0].config_id, 1001);
    }

    #[test]
    fn an_op_activity_closing_mid_session_resends_the_data_and_a_quiet_minute_nothing() {
        let rows = vec![op(201_001, 201, BEGIN.0, NOW.0 + HOUR_MS)];
        let mut harness = Harness::with_op(op_tables(Vec::new(), rows));

        harness.advance_to(UnixMillis(NOW.0 + HOUR_MS - MINUTE_MS));
        let quiet: Vec<OpActivityDataNotify> = harness.sent_of();
        harness.advance_to(UnixMillis(NOW.0 + HOUR_MS));
        let closed: Vec<OpActivityDataNotify> = harness.sent_of();

        assert!(quiet.is_empty());
        assert_eq!(closed.len(), 1);
        assert!(closed[0].op_activity_info_list.is_empty());
        assert!(op_records(&harness).0.is_empty());
    }

    #[test]
    fn bonus_activity_info_answers_an_empty_list() {
        let mut harness = Harness::new();

        let ctx = harness.ctx();
        let rsp = on_bonus_activity_info(&mut harness.world, &ctx, BonusActivityInfoReq::default());

        assert!(rsp.bonus_activity_info_list.is_empty());
        assert_eq!(rsp.retcode, Retcode::SUCC.0);
    }

    #[test]
    fn bonus_rewards_answer_not_open() {
        let mut harness = Harness::new();

        let ctx = harness.ctx();
        let req = GetBonusActivityRewardReq::default();
        let bonus = on_get_bonus_activity_reward(&mut harness.world, &ctx, req);

        assert_eq!(bonus.retcode, Retcode::OP_ACTIVITY_NOT_OPEN.0);
    }

    #[test]
    fn the_burst_ranks_match_the_game_table() {
        let burst = include_str!("../../../src/open-shen-game/src/login/burst.rs");

        for (name, rank) in [("SIGN_IN", RANK_SIGN_IN), ("OP_ACTIVITY", RANK_OP_ACTIVITY)] {
            let line = format!("pub const RANK_{name}: LoginRank = LoginRank({});", rank.0);
            assert!(burst.contains(&line), "{line}");
        }
    }
}
