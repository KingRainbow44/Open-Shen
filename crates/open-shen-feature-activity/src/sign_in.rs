//! Sign-in schedules from the pack and the player's record of each open one.

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::DailyRules;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_player_core::item::{self, ActionReason};
use open_shen_player_quest::event::{ParentQuestStateChanged, QuestStateChanged};
use open_shen_player_quest::state::{ParentQuestState, QuestState};
use open_shen_proto::game::{
    ActionReasonType, GetSignInRewardReq, GetSignInRewardRsp, ItemParam, OpActivityStateNotify,
    OpActivityTagBriefInfo, SignInData, SignInInfo, SignInInfoReq, SignInInfoRsp,
};
use open_shen_protobuf::Message;
use open_shen_resources::{
    OpActivityTables, SignInCond, SignInCondType, SignInDayRow, SignInScheduleRow, TypeName,
};
use open_shen_types::{ItemLimitType, Retcode, UnixMillis};

use crate::info::secs;
use crate::op::{is_open, same_day};
use crate::proto::{SignInRecordBin, SignInsCompBin};
use crate::{ActivityRules, bonus, send_to};

/// Official `OpActivityTagBriefInfo.op_activity_type` of a sign-in; 2 is a bonus activity.
const SIGN_IN_TAG: u32 = 1;

/// The game's burst rank; a test pins it to its table.
pub(crate) const RANK_SIGN_IN: LoginRank = LoginRank(2700);

/// Official `SignInRecord`; a new one has signed no day.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct SignInRecord {
    pub sign_in_count: u32,
    pub last_sign_in: UnixMillis,
    /// Claimed days, in claim order.
    pub reward_days: Vec<u32>,
}

/// Official `sign_in_record_map_`: a record per open schedule, by schedule id.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct SignIns(pub BTreeMap<u32, SignInRecord>);

pub(crate) fn register(r: &mut Registrar) {
    r.persist(SIGN_INS);
    r.on_player(PlayerPhase::Login, on_login);
    r.on_event::<PlayerEvent>(on_player_event);
    r.on_event::<QuestStateChanged>(on_quest_state_changed);
    r.on_event::<ParentQuestStateChanged>(on_parent_quest);
    r.on_request(on_sign_in_info);
    r.on_request(on_get_sign_in_reward);
    r.login_notify(RANK_SIGN_IN, notify_tags);
}

/// Official `onLogin`; the burst sends the tags.
fn on_login(world: &mut World, player: Entity) {
    refresh(world, player);
    bonus::refresh(world, player);
}

/// Official `onDailyRefresh`, and the level and avatar events' re-check.
fn on_player_event(world: &mut World, event: &PlayerEvent) {
    let player = event.player;
    match event.kind {
        PlayerEventKind::DailyRefresh { .. } => {
            if refresh(world, player) {
                notify_tags(world, player);
            }
        }
        PlayerEventKind::LevelUp { .. }
        | PlayerEventKind::AvatarLevelUp { .. }
        | PlayerEventKind::AvatarObtained { .. } => check_can_open_and_notify(world, player),
        _ => {}
    }
}

/// Official `onFinishQuestEvent`.
fn on_quest_state_changed(world: &mut World, event: &QuestStateChanged) {
    if event.state != QuestState::Finished {
        return;
    }
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };

    check_can_open_and_notify(world, player);
}

/// Official `onFinishParentQuestEvent`.
fn on_parent_quest(world: &mut World, event: &ParentQuestStateChanged) {
    if event.state != ParentQuestState::Finished {
        return;
    }
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };

    check_can_open_and_notify(world, player);
}

/// Official `checkIsAnyOpActivityCanOpenAndNotify`.
fn check_can_open_and_notify(world: &mut World, player: Entity) {
    if update(world, player, sign_in_all) | bonus::refresh(world, player) {
        notify_tags(world, player);
    }
}

/// Official `checkRefreshScheduleAndTryNotify` (timer, claim); bonuses only with their windows on.
pub(crate) fn refresh_and_notify(world: &mut World, player: Entity) {
    let rules = world.get_resource::<ActivityRules>().copied();
    let windows = rules.unwrap_or_default().bonus_activity_windows;

    let changed = refresh(world, player);
    let bonuses_changed = windows && bonus::refresh(world, player);
    if changed || bonuses_changed {
        notify_tags(world, player);
    }
}

/// Official `checkRefreshSchedule`.
fn refresh(world: &mut World, player: Entity) -> bool {
    update(world, player, |sign_ins, tables, level, now, rules| {
        let synced = sync_schedules(sign_ins, tables, now);
        sign_in_all(sign_ins, tables, level, now, rules) | synced
    })
}

type Update = fn(&mut SignIns, &OpActivityTables, u32, UnixMillis, DailyRules) -> bool;

/// Runs `step` on the player's records, written back only when it reports a change.
fn update(world: &mut World, player: Entity, step: Update) -> bool {
    let level = world.get::<PlayerLevel>(player).map_or(0, |level| level.0);
    let now = world.resource::<WallClock>().now();
    let rules = *world.resource::<DailyRules>();
    let data = world.resource::<GameData>().0.clone();

    let mut sign_ins = world.get::<SignIns>(player).cloned().unwrap_or_default();
    let changed = step(&mut sign_ins, &data.activity().op, level, now, rules);
    if changed {
        world.entity_mut(player).insert(sign_ins);
    }

    changed
}

/// Official `checkRefreshSchedule`'s first half: closed schedules lose their record, open gain one.
fn sync_schedules(sign_ins: &mut SignIns, tables: &OpActivityTables, now: UnixMillis) -> bool {
    let open: Vec<u32> = tables
        .sign_in_schedules
        .iter()
        .filter(|row| sign_in_open(row, now))
        .map(|row| row.schedule_id)
        .collect();
    let before = sign_ins.0.len();
    sign_ins.0.retain(|id, _| open.contains(id));
    let mut changed = sign_ins.0.len() != before;
    for id in open {
        if let Entry::Vacant(vacant) = sign_ins.0.entry(id) {
            vacant.insert(SignInRecord::default());
            changed = true;
        }
    }

    changed
}

/// Official `tryAutoSignInAllActivity`.
fn sign_in_all(
    sign_ins: &mut SignIns,
    tables: &OpActivityTables,
    level: u32,
    now: UnixMillis,
    rules: DailyRules,
) -> bool {
    let mut changed = false;
    for (&schedule_id, record) in &mut sign_ins.0 {
        let Some(row) = tables.sign_in_schedules.get(schedule_id) else {
            continue;
        };
        changed |= auto_sign_in(record, tables, row.config_id, level, now, rules);
    }

    changed
}

/// Official `tryAutoSignIn`: once a reset day, while the next day has a row and the conds hold.
fn auto_sign_in(
    record: &mut SignInRecord,
    tables: &OpActivityTables,
    config_id: u32,
    level: u32,
    now: UnixMillis,
    rules: DailyRules,
) -> bool {
    if same_day(record.last_sign_in, now, rules) {
        return false;
    }
    let next = record.sign_in_count + 1;
    if day_row(tables, config_id, next).is_none() || !conds_hold(tables, config_id, level) {
        return false;
    }

    record.last_sign_in = now;
    record.sign_in_count = next;
    true
}

/// Official `notifyAllOpActivityTagBriefInfo`, sent even when nothing is open.
pub(crate) fn notify_tags(world: &mut World, player: Entity) {
    let level = world.get::<PlayerLevel>(player).map_or(0, |level| level.0);
    let data = world.resource::<GameData>().0.clone();
    let sign_ins = world.get::<SignIns>(player).cloned().unwrap_or_default();

    let mut tags = sign_in_tags(&data.activity().op, &sign_ins, level);
    let (bonus_tags, finished_bonuses) = bonus::bonus_tags(world, player);
    tags.extend(bonus_tags);
    let notify = OpActivityStateNotify {
        opened_op_activity_info_list: tags,
        finished_bonus_activity_id_list: finished_bonuses,
        ..OpActivityStateNotify::default()
    };
    send_to(world, player, notify);
}

/// Official `onSignInInfoReq`, over the records as they stand.
fn on_sign_in_info(world: &mut World, ctx: &HandlerCtx, _: SignInInfoReq) -> SignInInfoRsp {
    let level = world
        .get::<PlayerLevel>(ctx.player)
        .map_or(0, |level| level.0);
    let now = world.resource::<WallClock>().now();
    let data = world.resource::<GameData>().0.clone();
    let sign_ins = world
        .get::<SignIns>(ctx.player)
        .cloned()
        .unwrap_or_default();
    SignInInfoRsp {
        sign_in_info_list: sign_in_infos(&data.activity().op, &sign_ins, level, now),
        ..SignInInfoRsp::default()
    }
}

/// Official `onGetSignInRewardReq`: the schedules refreshed first, the record back on success.
fn on_get_sign_in_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GetSignInRewardReq,
) -> GetSignInRewardRsp {
    refresh_and_notify(world, ctx.player);
    if let Err(retcode) = claim(world, ctx.player, req.schedule_id, req.reward_day) {
        return GetSignInRewardRsp {
            retcode: retcode.0,
            ..GetSignInRewardRsp::default()
        };
    }

    let level = world
        .get::<PlayerLevel>(ctx.player)
        .map_or(0, |level| level.0);
    let data = world.resource::<GameData>().0.clone();
    let sign_ins = world
        .get::<SignIns>(ctx.player)
        .cloned()
        .unwrap_or_default();
    let record = sign_ins.0.get(&req.schedule_id);
    let info =
        record.and_then(|record| record_info(&data.activity().op, req.schedule_id, record, level));

    GetSignInRewardRsp {
        sign_in_info: info,
        ..GetSignInRewardRsp::default()
    }
}

/// Official `doGetSignInReward`: bag check, day marked, its items, the tags once all are claimed.
fn claim(world: &mut World, player: Entity, schedule_id: u32, day: u32) -> Result<(), Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let mut sign_ins = world.get::<SignIns>(player).cloned().unwrap_or_default();
    let day_row = claimable(&data.activity().op, &sign_ins, schedule_id, day)?;
    let reason = ActionReason::limited(ActionReasonType::SIGN_IN_REWARD, ItemLimitType::SIGN_IN);
    item::check_grant(world, player, &day_row.reward_item_list, reason)
        .map_err(|code| Retcode(code.0))?;

    let record = sign_ins
        .0
        .get_mut(&schedule_id)
        .expect("claimable found the record");
    record.reward_days.push(day);
    let all_claimed = record.reward_days.len() >= record.sign_in_count as usize;
    world.entity_mut(player).insert(sign_ins);
    item::grant(world, player, &day_row.reward_item_list, reason);
    if all_claimed {
        notify_tags(world, player);
    }

    Ok(())
}

/// Official `doGetSignInReward`'s checks, in its order: a signed, unclaimed day's row.
fn claimable<'a>(
    tables: &'a OpActivityTables,
    sign_ins: &SignIns,
    schedule_id: u32,
    day: u32,
) -> Result<&'a SignInDayRow, Retcode> {
    let record = sign_ins
        .0
        .get(&schedule_id)
        .ok_or(Retcode::SIGN_IN_RECORD_NOT_FOUND)?;
    let schedule = tables
        .sign_in_schedules
        .get(schedule_id)
        .ok_or(Retcode::NOT_FOUND_CONFIG)?;
    let day_row = day_row(tables, schedule.config_id, day).ok_or(Retcode::NOT_FOUND_CONFIG)?;
    if record.sign_in_count < day {
        return Err(Retcode::FAIL);
    }
    if record.reward_days.contains(&day) {
        return Err(Retcode::SIGN_IN_REWARDED);
    }

    Ok(day_row)
}

/// Official `getOpActivityTagBriefInfoVec`'s sign-in tags: each record whose conds hold.
fn sign_in_tags(
    tables: &OpActivityTables,
    sign_ins: &SignIns,
    level: u32,
) -> Vec<OpActivityTagBriefInfo> {
    let mut tags = Vec::new();
    for (&schedule_id, record) in &sign_ins.0 {
        let Some(row) = tables.sign_in_schedules.get(schedule_id) else {
            continue;
        };
        if !conds_hold(tables, row.config_id, level) {
            continue;
        }
        tags.push(OpActivityTagBriefInfo {
            config_id: row.config_id,
            op_activity_type: SIGN_IN_TAG,
            has_reward: record.reward_days.len() < record.sign_in_count as usize,
            ..OpActivityTagBriefInfo::default()
        });
    }

    tags
}

/// Official `getCurOrNextSignInInfo`: the records, else the schedules open at the next change.
fn sign_in_infos(
    tables: &OpActivityTables,
    sign_ins: &SignIns,
    level: u32,
    now: UnixMillis,
) -> Vec<SignInInfo> {
    if !sign_ins.0.is_empty() {
        let records = sign_ins.0.iter();
        let infos = records.filter_map(|(&id, record)| record_info(tables, id, record, level));
        return infos.filter(|info| info.is_cond_satisfied).collect();
    }

    let schedules = &tables.sign_in_schedules;
    let changes = schedules
        .iter()
        .flat_map(|row| [row.begin_time, row.end_time]);
    let Some(next) = changes.filter(|&at| at > now).min() else {
        return Vec::new();
    };
    let opening = schedules.iter().filter(|row| sign_in_open(row, next));

    opening.map(|row| sign_in_info(tables, row)).collect()
}

/// Official `scheduleRecordToClient`.
fn record_info(
    tables: &OpActivityTables,
    schedule_id: u32,
    record: &SignInRecord,
    level: u32,
) -> Option<SignInInfo> {
    let row = tables.sign_in_schedules.get(schedule_id)?;
    Some(SignInInfo {
        sign_in_count: record.sign_in_count,
        last_sign_in_time: secs(record.last_sign_in),
        reward_day_list: record.reward_days.clone(),
        is_cond_satisfied: conds_hold(tables, row.config_id, level),
        ..sign_in_info(tables, row)
    })
}

/// Official `scheduleConfigToClient`: the window and each day's rewards.
fn sign_in_info(tables: &OpActivityTables, row: &SignInScheduleRow) -> SignInInfo {
    let mut days: Vec<&SignInDayRow> = tables.sign_in_days.get(row.config_id).iter().collect();
    days.sort_by_key(|day| day.day_count);
    SignInInfo {
        schedule_id: row.schedule_id,
        config_id: row.config_id,
        begin_time: secs(row.begin_time),
        end_time: secs(row.end_time),
        signin_data_list: days.into_iter().map(sign_in_data).collect(),
        ..SignInInfo::default()
    }
}

fn sign_in_data(day: &SignInDayRow) -> SignInData {
    let rewards = day.reward_item_list.iter().map(|reward| ItemParam {
        item_id: reward.item.0,
        count: reward.count,
        ..ItemParam::default()
    });
    SignInData {
        day_count: day.day_count,
        reward_item_list: rewards.collect(),
        ..SignInData::default()
    }
}

/// Official `findSignIdRewardItemConfig`.
fn day_row(tables: &OpActivityTables, config_id: u32, day: u32) -> Option<&SignInDayRow> {
    let days = tables.sign_in_days.get(config_id);
    days.iter().find(|row| row.day_count == day)
}

/// Official `isOpenCondSatisfied` for the player level; no params or a 3.4 type 7.2 lacks fails.
fn conds_hold(tables: &OpActivityTables, config_id: u32, level: u32) -> bool {
    let Some(row) = tables.sign_in_conds.get(config_id) else {
        return false;
    };
    conds_met(&row.cond_list, level)
}

/// Official `isOpenCondSatisfied` over a cond list, sign-in's and a bonus activity's alike.
pub(crate) fn conds_met(conds: &[SignInCond], level: u32) -> bool {
    conds.iter().all(|cond| {
        let Some(&param) = cond.param_list.first() else {
            return false;
        };
        match cond.kind {
            TypeName::Known(SignInCondType::PlayerLevel) => param <= level,
            TypeName::Unknown(_) => false,
        }
    })
}

fn sign_in_open(row: &SignInScheduleRow, now: UnixMillis) -> bool {
    is_open(row.begin_time, row.end_time, now)
}

pub(crate) const SIGN_INS: PersistEntry = PersistEntry {
    tag: "feature-activity/sign-ins",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<SignIns>(cx),
    save,
    load,
};

fn save(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let sign_ins = cx.root().get::<SignIns>().cloned().unwrap_or_default();
    to_bin(&sign_ins).encode(out);
    Ok(())
}

fn load(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let root = cx.root();
    let sign_ins = from_bin(SignInsCompBin::decode(bytes)?);
    cx.world().entity_mut(root).insert(sign_ins);
    Ok(())
}

fn to_bin(sign_ins: &SignIns) -> SignInsCompBin {
    let records = sign_ins
        .0
        .iter()
        .map(|(&schedule_id, record)| SignInRecordBin {
            schedule_id,
            sign_in_count: record.sign_in_count,
            last_sign_in_ms: record.last_sign_in.0,
            reward_days: record.reward_days.clone(),
            ..SignInRecordBin::default()
        });
    SignInsCompBin {
        records: records.collect(),
        ..SignInsCompBin::default()
    }
}

fn from_bin(bin: SignInsCompBin) -> SignIns {
    let records = bin.records.into_iter().map(|record| {
        let kept = SignInRecord {
            sign_in_count: record.sign_in_count,
            last_sign_in: UnixMillis(record.last_sign_in_ms),
            reward_days: record.reward_days,
        };
        (record.schedule_id, kept)
    });

    SignIns(records.collect())
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::basic::daily::next_boundary;
    use open_shen_player_core::event::emit_player;
    use open_shen_resources::{MultiTable, SignInDayRow};
    use open_shen_types::ItemCount;

    use super::*;
    use crate::testing::*;

    const HOUR_MS: u64 = 3_600_000;
    const SCHEDULE: u32 = 1_001_001;
    const GOLDEN: &[u8] =
        b"\x0a\x10\x08\xa9\x8c\x3d\x10\x02\x18\x80\xe4\x9c\xf4\x9e\x34\x22\x01\x01";

    /// Records for every schedule open at `now`, none signed.
    fn synced(tables: &OpActivityTables, now: UnixMillis) -> SignIns {
        let mut sign_ins = SignIns::default();
        sync_schedules(&mut sign_ins, tables, now);
        sign_ins
    }

    fn record(sign_in_count: u32, reward_days: Vec<u32>) -> SignInRecord {
        SignInRecord {
            sign_in_count,
            last_sign_in: NOW,
            reward_days,
        }
    }

    /// Schedule 1001001 of config 1001 open for a week from `BEGIN`, its two days paying gems.
    fn gem_tables() -> OpActivityTables {
        let rows = vec![sign_in(SCHEDULE, 1001, BEGIN.0, BEGIN.0 + 7 * DAY_MS)];
        let day = |day_count, count| SignInDayRow {
            config_id: 1001,
            day_count,
            reward_item_list: vec![ItemCount { item: GEM, count }],
        };
        OpActivityTables {
            sign_in_days: MultiTable::from_rows("days", vec![day(1, 5), day(2, 10)]),
            ..op_tables(rows, Vec::new())
        }
    }

    fn sign_ins(harness: &Harness) -> SignIns {
        let sign_ins = harness.world.get::<SignIns>(harness.player);
        sign_ins.cloned().unwrap_or_default()
    }

    fn claim_day(harness: &mut Harness, reward_day: u32) -> GetSignInRewardRsp {
        let ctx = harness.ctx();
        let req = GetSignInRewardReq {
            schedule_id: SCHEDULE,
            reward_day,
            ..GetSignInRewardReq::default()
        };
        let rsp = on_get_sign_in_reward(&mut harness.world, &ctx, req);
        harness.settle();
        rsp
    }

    fn daily_refresh(harness: &mut Harness, now: UnixMillis) {
        harness.world.resource_mut::<WallClock>().set(now);
        let player = harness.player;
        emit_player(
            &mut harness.world,
            player,
            PlayerEventKind::DailyRefresh { boundaries: 1 },
        );
        harness.settle();
    }

    #[test]
    fn an_open_schedule_gains_a_record_and_a_closed_one_loses_its_own() {
        let rows = vec![
            sign_in(1, 1001, BEGIN.0, NOW.0 + HOUR_MS),
            sign_in(2, 1002, NOW.0 + HOUR_MS, NOW.0 + DAY_MS),
        ];
        let tables = op_tables(rows, Vec::new());
        let mut sign_ins = synced(&tables, NOW);
        sign_ins.0.get_mut(&1).unwrap().sign_in_count = 1;

        let unchanged = sync_schedules(&mut sign_ins, &tables, NOW);
        let moved = sync_schedules(&mut sign_ins, &tables, UnixMillis(NOW.0 + HOUR_MS));

        assert!(!unchanged);
        assert!(moved);
        assert_eq!(sign_ins.0.keys().copied().collect::<Vec<_>>(), [2]);
        assert_eq!(sign_ins.0[&2], SignInRecord::default());
    }

    #[test]
    fn a_record_signs_in_once_per_reset_day() {
        let tables = op_tables(Vec::new(), Vec::new());
        let rules = DailyRules::default();
        let reset = next_boundary(NOW, rules);
        let mut record = SignInRecord::default();

        let first = auto_sign_in(&mut record, &tables, 1001, 30, NOW, rules);
        let same_day = auto_sign_in(
            &mut record,
            &tables,
            1001,
            30,
            UnixMillis(reset.0 - 1),
            rules,
        );
        let next_day = auto_sign_in(&mut record, &tables, 1001, 30, reset, rules);

        assert_eq!((first, same_day, next_day), (true, false, true));
        assert_eq!((record.sign_in_count, record.last_sign_in), (2, reset));
    }

    #[test]
    fn a_clock_moved_back_a_day_signs_nothing_new() {
        let tables = op_tables(Vec::new(), Vec::new());
        let rules = DailyRules::default();
        let reset = next_boundary(NOW, rules);
        let mut record = SignInRecord {
            sign_in_count: 1,
            last_sign_in: reset,
            ..SignInRecord::default()
        };

        let moved_back = auto_sign_in(&mut record, &tables, 1001, 30, NOW, rules);
        let back_at_the_shift = auto_sign_in(&mut record, &tables, 1001, 30, reset, rules);

        assert!(!moved_back && !back_at_the_shift);
        assert_eq!((record.sign_in_count, record.last_sign_in), (1, reset));
    }

    #[test]
    fn no_day_is_signed_past_the_last_day_row_or_with_the_conds_unmet() {
        let tables = op_tables(Vec::new(), Vec::new());
        let rules = DailyRules::default();
        let later = UnixMillis(NOW.0 + 3 * DAY_MS);
        let mut last_day = SignInRecord {
            sign_in_count: 2,
            ..SignInRecord::default()
        };
        let mut too_low = SignInRecord::default();

        let past_the_end = auto_sign_in(&mut last_day, &tables, 1001, 30, later, rules);
        let below_level = auto_sign_in(&mut too_low, &tables, 1001, 9, later, rules);

        assert!(!past_the_end && !below_level);
        assert_eq!((last_day.sign_in_count, too_low.sign_in_count), (2, 0));
    }

    #[test]
    fn a_claim_of_an_unsigned_or_already_claimed_day_is_refused() {
        let tables = gem_tables();
        let sign_ins = SignIns(BTreeMap::from([(SCHEDULE, record(1, vec![1]))]));

        let claimed = claimable(&tables, &sign_ins, SCHEDULE, 1);
        let unsigned = claimable(&tables, &sign_ins, SCHEDULE, 2);

        assert_eq!(claimed.err(), Some(Retcode::SIGN_IN_REWARDED));
        assert_eq!(unsigned.err(), Some(Retcode::FAIL));
    }

    #[test]
    fn a_claim_without_a_record_or_a_day_row_is_refused() {
        let tables = gem_tables();
        let sign_ins = SignIns(BTreeMap::from([(SCHEDULE, record(2, Vec::new()))]));

        let no_record = claimable(&tables, &SignIns::default(), SCHEDULE, 1);
        let no_day = claimable(&tables, &sign_ins, SCHEDULE, 3);
        let day_two = claimable(&tables, &sign_ins, SCHEDULE, 2).unwrap();

        assert_eq!(no_record.err(), Some(Retcode::SIGN_IN_RECORD_NOT_FOUND));
        assert_eq!(no_day.err(), Some(Retcode::NOT_FOUND_CONFIG));
        assert_eq!(day_two.day_count, 2);
    }

    #[test]
    fn a_sign_in_tag_names_each_record_whose_conds_hold() {
        let rows = vec![
            sign_in(1, 1001, BEGIN.0, BEGIN.0 + DAY_MS),
            sign_in(2, 1002, BEGIN.0, BEGIN.0 + DAY_MS),
            sign_in(3, 1003, BEGIN.0, BEGIN.0 + DAY_MS),
            sign_in(4, 1001, NOW.0 + HOUR_MS, NOW.0 + DAY_MS),
        ];
        let tables = op_tables(rows, Vec::new());
        let sign_ins = synced(&tables, NOW);

        let tags = sign_in_tags(&tables, &sign_ins, 30);

        let tag = OpActivityTagBriefInfo {
            config_id: 1001,
            op_activity_type: SIGN_IN_TAG,
            has_reward: false,
            ..OpActivityTagBriefInfo::default()
        };
        assert_eq!(tags, [tag]);
        assert!(sign_in_tags(&tables, &sign_ins, 9).is_empty());
    }

    #[test]
    fn a_tag_has_a_reward_while_a_signed_day_is_unclaimed() {
        let tables = op_tables(vec![sign_in(1, 1001, BEGIN.0, NOW.0 + DAY_MS)], Vec::new());
        let tag = |count, days| {
            let sign_ins = SignIns(BTreeMap::from([(1, record(count, days))]));
            sign_in_tags(&tables, &sign_ins, 30)[0].has_reward
        };

        assert_eq!(
            [
                tag(0, vec![]),
                tag(1, vec![]),
                tag(2, vec![2]),
                tag(2, vec![2, 1])
            ],
            [false, true, true, false]
        );
    }

    #[test]
    fn a_level_cond_without_params_is_unmet() {
        let tables = op_tables(
            vec![sign_in(1, 1004, BEGIN.0, BEGIN.0 + DAY_MS)],
            Vec::new(),
        );
        let sign_ins = synced(&tables, NOW);

        let tags = sign_in_tags(&tables, &sign_ins, 60);
        let infos = sign_in_infos(&tables, &sign_ins, 60, NOW);

        assert!(tags.is_empty());
        assert!(infos.is_empty());
    }

    #[test]
    fn a_window_opens_at_its_begin_and_closes_at_its_end() {
        let tables = op_tables(vec![sign_in(1, 1001, NOW.0, NOW.0 + HOUR_MS)], Vec::new());
        let tags = |at| sign_in_tags(&tables, &synced(&tables, UnixMillis(at)), 30).len();

        assert_eq!(
            (
                tags(NOW.0),
                tags(NOW.0 + HOUR_MS - 1),
                tags(NOW.0 + HOUR_MS)
            ),
            (1, 1, 0)
        );
    }

    #[test]
    fn an_open_sign_in_lists_its_window_record_and_each_day_reward_in_day_order() {
        let (begin, end) = (BEGIN.0, BEGIN.0 + 7 * DAY_MS);
        let tables = op_tables(vec![sign_in(SCHEDULE, 1001, begin, end)], Vec::new());
        let sign_ins = SignIns(BTreeMap::from([(SCHEDULE, record(2, vec![2]))]));

        let infos = sign_in_infos(&tables, &sign_ins, 30, NOW);

        let data = |day_count, item_id| SignInData {
            day_count,
            reward_item_list: vec![ItemParam {
                item_id,
                count: day_count * 5,
                ..ItemParam::default()
            }],
            ..SignInData::default()
        };
        let info = SignInInfo {
            schedule_id: SCHEDULE,
            config_id: 1001,
            begin_time: secs(UnixMillis(begin)),
            end_time: secs(UnixMillis(end)),
            signin_data_list: vec![data(1, 104_002), data(2, 104_012)],
            is_cond_satisfied: true,
            sign_in_count: 2,
            last_sign_in_time: secs(NOW),
            reward_day_list: vec![2],
            ..SignInInfo::default()
        };
        assert_eq!(infos, [info]);
    }

    #[test]
    fn with_records_only_those_whose_conds_hold_are_listed() {
        let rows = vec![
            sign_in(1, 1001, BEGIN.0, BEGIN.0 + DAY_MS),
            sign_in(2, 1002, BEGIN.0, BEGIN.0 + DAY_MS),
            sign_in(3, 1001, NOW.0 + HOUR_MS, NOW.0 + DAY_MS),
        ];
        let tables = op_tables(rows, Vec::new());
        let sign_ins = synced(&tables, NOW);

        let infos = sign_in_infos(&tables, &sign_ins, 30, NOW);
        let too_low = sign_in_infos(&tables, &sign_ins, 9, NOW);

        let ids: Vec<u32> = infos.iter().map(|info| info.schedule_id).collect();
        assert_eq!(ids, [1]);
        assert!(too_low.is_empty());
    }

    #[test]
    fn with_no_record_the_schedules_open_at_the_next_change_are_listed_whatever_their_conds() {
        let rows = vec![
            sign_in(1, 1001, BEGIN.0, NOW.0),
            sign_in(2, 1002, NOW.0 + HOUR_MS, NOW.0 + DAY_MS),
            sign_in(3, 1001, NOW.0 + HOUR_MS, NOW.0 + 2 * HOUR_MS),
            sign_in(4, 1001, NOW.0 + 2 * HOUR_MS, NOW.0 + DAY_MS),
        ];
        let tables = op_tables(rows, Vec::new());
        let none = SignIns::default();

        let infos = sign_in_infos(&tables, &none, 1, NOW);
        let after_all = sign_in_infos(&tables, &none, 1, UnixMillis(NOW.0 + DAY_MS));

        let ids: Vec<u32> = infos.iter().map(|info| info.schedule_id).collect();
        assert_eq!(ids, [2, 3]);
        assert!(infos.iter().all(|info| !info.is_cond_satisfied));
        assert!(after_all.is_empty());
    }

    #[test]
    fn sign_in_info_answers_an_empty_list() {
        let mut harness = Harness::new();

        let ctx = harness.ctx();
        let rsp = on_sign_in_info(&mut harness.world, &ctx, SignInInfoReq::default());

        assert!(rsp.sign_in_info_list.is_empty());
        assert_eq!(rsp.retcode, Retcode::SUCC.0);
    }

    #[test]
    fn logging_in_signs_day_one_and_claiming_it_adds_its_reward() {
        let mut harness = Harness::with_op(gem_tables());
        let before = harness.count(GEM);

        let rsp = claim_day(&mut harness, 1);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!(harness.count(GEM), before + 5);
        let info = rsp.sign_in_info.unwrap();
        assert_eq!((info.sign_in_count, info.reward_day_list), (1, vec![1]));
        let tags: Vec<OpActivityStateNotify> = harness.sent_of();
        assert!(!tags[0].opened_op_activity_info_list[0].has_reward);
        assert_eq!(
            claim_day(&mut harness, 1).retcode,
            Retcode::SIGN_IN_REWARDED.0
        );
    }

    #[test]
    fn the_daily_refresh_signs_the_next_day_and_resends_the_tags() {
        let mut harness = Harness::with_op(gem_tables());

        daily_refresh(&mut harness, next_boundary(NOW, DailyRules::default()));

        assert_eq!(sign_ins(&harness).0[&SCHEDULE].sign_in_count, 2);
        let tags: Vec<OpActivityStateNotify> = harness.sent_of();
        assert!(tags[0].opened_op_activity_info_list[0].has_reward);
        assert_eq!(
            claim_day(&mut harness, 3).retcode,
            Retcode::NOT_FOUND_CONFIG.0
        );
        assert_eq!(claim_day(&mut harness, 2).retcode, Retcode::SUCC.0);
    }

    #[test]
    fn the_spawn_daily_refresh_after_the_login_refresh_sends_no_tags() {
        let mut harness = Harness::with_op(gem_tables());
        harness.sent();

        daily_refresh(&mut harness, NOW);

        let tags: Vec<OpActivityStateNotify> = harness.sent_of();
        assert!(tags.is_empty());
        assert_eq!(sign_ins(&harness).0[&SCHEDULE].sign_in_count, 1);
    }

    #[test]
    fn a_level_up_meeting_the_cond_signs_in_and_resends_the_tags() {
        let mut harness = Harness::with_op(gem_tables());
        harness.set_level(5);
        let player = harness.player;
        harness.world.entity_mut(player).insert(SignIns::default());
        harness.login();
        harness.sent();

        harness.set_level(10);

        assert_eq!(sign_ins(&harness).0[&SCHEDULE].sign_in_count, 1);
        let tags: Vec<OpActivityStateNotify> = harness.sent_of();
        assert_eq!(tags.len(), 1);
    }

    #[test]
    fn sign_ins_survive_a_relog() {
        let mut harness = Harness::with_op(gem_tables());
        claim_day(&mut harness, 1);

        harness.relog();

        assert_eq!(sign_ins(&harness).0[&SCHEDULE], record(1, vec![1]));
    }

    #[test]
    fn sign_ins_part_matches_the_golden_bytes() {
        let sign_ins = SignIns(BTreeMap::from([(SCHEDULE, record(2, vec![1]))]));
        let mut bytes = Vec::new();
        to_bin(&sign_ins).encode(&mut bytes);

        assert_eq!(bytes, GOLDEN);
        let decoded = from_bin(SignInsCompBin::decode(GOLDEN).unwrap());
        assert_eq!(decoded, sign_ins);
    }
}
