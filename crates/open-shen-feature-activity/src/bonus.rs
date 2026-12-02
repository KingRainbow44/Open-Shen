//! Bonus activities (official `BonusActivityRecord`): their records, tags, finish and claim.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_player_core::item::{self, ActionReason};
use open_shen_player_watcher::{
    self as watcher, WatcherConfig, WatcherId, WatcherKind, WatcherProgressed, WatcherStatus,
};
use open_shen_proto::game::{
    ActionReasonType, BonusActivityInfo, BonusActivityInfoReq, BonusActivityInfoRsp,
    BonusActivityUpdateNotify, GetBonusActivityRewardReq, GetBonusActivityRewardRsp,
    OpActivityTagBriefInfo,
};
use open_shen_protobuf::Message;
use open_shen_resources::{BonusActivityRow, OpActivityTables};
use open_shen_types::{ItemLimitType, Retcode, UnixMillis};
use tracing::{debug, warn};

use crate::op::is_open;
use crate::proto::{BonusActivitiesCompBin, BonusActivityRecordBin};
use crate::sign_in::{conds_met, notify_tags};
use crate::{ActivityRules, send_to};

/// Official `OpActivityTagBriefInfo.op_activity_type` of a bonus activity.
const BONUS_TAG: u32 = 2;

/// Official `BonusActivityState`; a row without a record is official's `NONE`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BonusState {
    Unstarted = 1,
    Unfinished = 2,
    Unrewarded = 3,
    Rewarded = 4,
}

impl BonusState {
    fn from_bin(state: u32) -> Option<Self> {
        match state {
            1 => Some(Self::Unstarted),
            2 => Some(Self::Unfinished),
            3 => Some(Self::Unrewarded),
            4 => Some(Self::Rewarded),
            _ => None,
        }
    }
}

/// Official `bonus_activity_record_map_`, by bonus activity id.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct BonusActivities(pub BTreeMap<u32, BonusState>);

/// What a refresh may move: official's login and event checks open too, its requests only revert.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Check {
    OpenAndRevert,
    RevertOnly,
}

pub(crate) fn register(r: &mut Registrar) {
    r.persist(BONUS_ACTIVITIES);
    r.on_event(on_progressed);
    r.on_request(on_bonus_activity_info);
    r.on_request(on_get_bonus_activity_reward);
}

/// Official `checkAndAddNewBonusActivity`, `checkAndOpenBonusActivity` and `checkRevertBonusActivity`.
pub(crate) fn refresh(world: &mut World, player: Entity) -> bool {
    update(world, player, Check::OpenAndRevert)
}

/// Official `checkRevertBonusActivityAndNotify`.
fn revert_and_notify(world: &mut World, player: Entity) {
    if update(world, player, Check::RevertOnly) {
        notify_tags(world, player);
    }
}

/// Moves the records as `check` allows and keeps each unfinished one's watcher; whether any moved.
fn update(world: &mut World, player: Entity, check: Check) -> bool {
    let level = world.get::<PlayerLevel>(player).map_or(0, |level| level.0);
    let now = world.resource::<WallClock>().now();
    let rules = world.get_resource::<ActivityRules>().copied();
    let windows = rules.unwrap_or_default().bonus_activity_windows;
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().op;

    let mut records = world
        .get::<BonusActivities>(player)
        .cloned()
        .unwrap_or_default();
    for row in tables.bonus_activities.iter() {
        records.0.entry(row.id).or_insert(BonusState::Unstarted);
    }
    let mut changed = false;
    let mut reverted = Vec::new();
    for (&id, state) in &mut records.0 {
        let Some(row) = tables.bonus_activities.get(id) else {
            continue;
        };
        let open = opens(tables, row, level, now, windows);
        match *state {
            BonusState::Unstarted if open && check == Check::OpenAndRevert => {
                *state = BonusState::Unfinished;
                changed = true;
            }
            BonusState::Unfinished if !open => {
                *state = BonusState::Unstarted;
                reverted.push(id);
                changed = true;
            }
            _ => {}
        }
    }
    if world.get::<BonusActivities>(player) != Some(&records) {
        world.entity_mut(player).insert(records.clone());
    }

    for (&id, &state) in &records.0 {
        let Some(row) = tables.bonus_activities.get(id) else {
            continue;
        };
        if state == BonusState::Unfinished {
            let config = WatcherConfig::new(&row.trigger_config, row.progress);
            watcher::add(world, player, watcher_id(id), &config);
        }
    }
    for id in reverted {
        watcher::delete(world, player, watcher_id(id));
    }

    changed
}

/// Official keys the watcher by the bonus row's id, the row being its own watcher config.
fn watcher_id(bonus_activity_id: u32) -> WatcherId {
    WatcherId::new(WatcherKind::BonusActivity, bonus_activity_id)
}

/// Official `isOpenCondSatisfied`; with `windows`, only inside its schedule row's window too.
fn opens(
    tables: &OpActivityTables,
    row: &BonusActivityRow,
    level: u32,
    now: UnixMillis,
    windows: bool,
) -> bool {
    let in_window = || {
        let schedule = tables.bonus_activity_schedules.get(row.id);
        schedule.is_some_and(|window| is_open(window.begin_time, window.end_time, now))
    };

    conds_met(&row.cond_list, level) && (!windows || in_window())
}

/// Official `onWatcherProgressUpdate`: a finished bonus activity waits for its claim.
fn on_progressed(world: &mut World, event: &WatcherProgressed) {
    let finished = event.status == WatcherStatus::Finished;
    if event.watcher_id.kind != WatcherKind::BonusActivity || !finished {
        return;
    }
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let id = event.watcher_id.id;
    let Some(mut records) = world.get::<BonusActivities>(player).cloned() else {
        return;
    };
    let Some(state) = records.0.get_mut(&id) else {
        return;
    };
    if *state != BonusState::Unfinished {
        debug!("bonus activity {id} finished its watcher while {state:?}");
        watcher::delete(world, player, event.watcher_id);
        return;
    }
    let data = world.resource::<GameData>().0.clone();
    if data.activity().op.bonus_activities.get(id).is_none() {
        warn!("bonus activity {id} finished its watcher without a row");
        return;
    }

    *state = BonusState::Unrewarded;
    world.entity_mut(player).insert(records);
    let notify = BonusActivityUpdateNotify {
        bonus_activity_info_list: vec![info(id, BonusState::Unrewarded)],
        ..BonusActivityUpdateNotify::default()
    };
    send_to(world, player, notify);
    notify_tags(world, player);
    watcher::delete(world, player, event.watcher_id);
}

/// Official `getOpActivityTagBriefInfoVec`'s bonus half: the tags, then the claimed ids.
pub(crate) fn bonus_tags(world: &World, player: Entity) -> (Vec<OpActivityTagBriefInfo>, Vec<u32>) {
    let Some(records) = world.get::<BonusActivities>(player) else {
        return (Vec::new(), Vec::new());
    };

    let mut tags = Vec::new();
    let mut finished = Vec::new();
    for (&config_id, &state) in &records.0 {
        match state {
            BonusState::Unfinished | BonusState::Unrewarded => tags.push(OpActivityTagBriefInfo {
                config_id,
                op_activity_type: BONUS_TAG,
                has_reward: state == BonusState::Unrewarded,
                ..OpActivityTagBriefInfo::default()
            }),
            BonusState::Rewarded => finished.push(config_id),
            BonusState::Unstarted => {}
        }
    }

    (tags, finished)
}

fn info(bonus_activity_id: u32, state: BonusState) -> BonusActivityInfo {
    BonusActivityInfo {
        bonus_activity_id,
        state: state as u32,
        ..BonusActivityInfo::default()
    }
}

/// Official `onBonusActivityInfoReq`: every record, after the revert check.
fn on_bonus_activity_info(
    world: &mut World,
    ctx: &HandlerCtx,
    _: BonusActivityInfoReq,
) -> BonusActivityInfoRsp {
    revert_and_notify(world, ctx.player);

    let records = world.get::<BonusActivities>(ctx.player).cloned();
    let records = records.unwrap_or_default().0;
    BonusActivityInfoRsp {
        bonus_activity_info_list: records
            .into_iter()
            .map(|(id, state)| info(id, state))
            .collect(),
        ..BonusActivityInfoRsp::default()
    }
}

/// Official `onGetBonusActivityRewardReq`: the revert check, then the claim.
fn on_get_bonus_activity_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GetBonusActivityRewardReq,
) -> GetBonusActivityRewardRsp {
    revert_and_notify(world, ctx.player);

    match claim(world, ctx.player, req.bonus_activity_id) {
        Ok(()) => GetBonusActivityRewardRsp {
            bonus_activity_info_list: Some(info(req.bonus_activity_id, BonusState::Rewarded)),
            ..GetBonusActivityRewardRsp::default()
        },
        Err(code) => GetBonusActivityRewardRsp {
            retcode: code.0,
            ..GetBonusActivityRewardRsp::default()
        },
    }
}

/// Official `getBonusActivityReward`.
fn claim(world: &mut World, player: Entity, bonus_activity_id: u32) -> Result<(), Retcode> {
    let mut records = world
        .get::<BonusActivities>(player)
        .cloned()
        .unwrap_or_default();
    match records.0.get(&bonus_activity_id) {
        None => return Err(Retcode::FAIL),
        Some(&state) if state != BonusState::Unrewarded => {
            return Err(Retcode::BONUS_ACTIVITY_NOT_UNREWARDED);
        }
        Some(_) => {}
    }
    let data = world.resource::<GameData>().0.clone();
    let row = data.activity().op.bonus_activities.get(bonus_activity_id);
    let row = row.ok_or(Retcode::NOT_FOUND_CONFIG)?;
    let reason = ActionReason::limited(
        ActionReasonType::BONUS_ACTIVITY_REWARD,
        ItemLimitType::BONUS_ACTIVITY,
    );
    let items = &row.reward_item_list;
    item::check_grant(world, player, items, reason).map_err(|code| Retcode(code.0))?;

    records.0.insert(bonus_activity_id, BonusState::Rewarded);
    world.entity_mut(player).insert(records);
    item::grant(world, player, items, reason);
    notify_tags(world, player);
    Ok(())
}

pub(crate) const BONUS_ACTIVITIES: PersistEntry = PersistEntry {
    tag: "feature-activity/bonus-activities",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<BonusActivities>(cx),
    save,
    load,
};

fn save(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let records = cx
        .root()
        .get::<BonusActivities>()
        .cloned()
        .unwrap_or_default();
    to_bin(&records).encode(out);
    Ok(())
}

fn load(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let root = cx.root();
    let records = from_bin(BonusActivitiesCompBin::decode(bytes)?);
    cx.world().entity_mut(root).insert(records);
    Ok(())
}

fn to_bin(records: &BonusActivities) -> BonusActivitiesCompBin {
    let records = records
        .0
        .iter()
        .map(|(&bonus_activity_id, &state)| BonusActivityRecordBin {
            bonus_activity_id,
            state: state as u32,
            ..BonusActivityRecordBin::default()
        });

    BonusActivitiesCompBin {
        records: records.collect(),
        ..BonusActivitiesCompBin::default()
    }
}

/// A state this build does not know drops its record, which the next check adds back unstarted.
fn from_bin(bin: BonusActivitiesCompBin) -> BonusActivities {
    let mut records = BTreeMap::new();
    for record in bin.records {
        let Some(state) = BonusState::from_bin(record.state) else {
            warn!(
                "bonus activity {}: unknown saved state {}, dropped",
                record.bonus_activity_id, record.state
            );
            continue;
        };
        records.insert(record.bonus_activity_id, state);
    }

    BonusActivities(records)
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::basic::props::PlayerProp;
    use open_shen_player_core::basic::set_prop;
    use open_shen_player_core::event::{PlayerEventKind, emit_player};
    use open_shen_player_quest::event::{ParentQuestStateChanged, QuestStateChanged};
    use open_shen_player_quest::state::{ParentQuestState, QuestState};
    use open_shen_player_watcher::WatcherProgress;
    use open_shen_proto::game::OpActivityStateNotify;
    use open_shen_resources::{
        BonusActivityScheduleRow, SignInCond, SignInCondType, Table, TriggerConfig, TypeName,
        WatcherTriggerType,
    };
    use open_shen_types::{AvatarId, Guid, ItemCount, MainQuestId, QuestId};

    use super::*;
    use crate::testing::*;

    const HOUR_MS: u64 = 3_600_000;
    const MINUTE_MS: u64 = 60_000;
    const ABYSS: u32 = 50_001;
    const QUEST: u32 = 50_002;

    const GOLDEN: &[u8] = b"\x0a\x06\x08\xd1\x86\x03\x10\x04\x0a\x06\x08\xd2\x86\x03\x10\x02";

    /// `ABYSS` opens at level 10 and takes one gacha, `QUEST` at 40 and four; both pay 5 gems.
    /// `ABYSS` has a window from `begin` to `end`.
    fn bonus_tables(begin: u64, end: u64) -> OpActivityTables {
        let row = |id, level| BonusActivityRow {
            id,
            cond_list: vec![SignInCond {
                kind: TypeName::Known(SignInCondType::PlayerLevel),
                param_list: vec![level, 0],
            }],
            trigger_config: TriggerConfig {
                trigger: TypeName::Known(WatcherTriggerType::GachaNum),
                params: ["", "", "", "", ""].map(Box::from),
            },
            progress: level / 10,
            reward_item_list: vec![ItemCount {
                item: GEM,
                count: 5,
            }],
        };
        let window = BonusActivityScheduleRow {
            bonus_activity_id: ABYSS,
            begin_time: UnixMillis(begin),
            end_time: UnixMillis(end),
        };
        OpActivityTables {
            bonus_activities: Table::from_rows("bonus", vec![row(ABYSS, 10), row(QUEST, 40)])
                .unwrap(),
            bonus_activity_schedules: Table::from_rows("windows", vec![window]).unwrap(),
            ..op_tables(Vec::new(), Vec::new())
        }
    }

    fn open(tables: &OpActivityTables, level: u32, now: u64, windows: bool) -> Vec<u32> {
        let rows = tables.bonus_activities.iter();
        let open = rows.filter(|row| opens(tables, row, level, UnixMillis(now), windows));
        open.map(|row| row.id).collect()
    }

    fn tag(config_id: u32) -> OpActivityTagBriefInfo {
        OpActivityTagBriefInfo {
            config_id,
            op_activity_type: BONUS_TAG,
            has_reward: false,
            ..OpActivityTagBriefInfo::default()
        }
    }

    fn records(harness: &Harness) -> BTreeMap<u32, BonusState> {
        let records = harness.world.get::<BonusActivities>(harness.player);
        records.cloned().unwrap_or_default().0
    }

    /// A level 10 player whose `ABYSS` watcher just finished, every notify read.
    fn finished_abyss() -> Harness {
        let mut harness = Harness::with_op(bonus_tables(BEGIN.0, NOW.0 + DAY_MS));
        harness.set_level(10);
        harness.progress(0);
        harness.sent();
        harness
    }

    fn claim_rsp(harness: &mut Harness, bonus_activity_id: u32) -> GetBonusActivityRewardRsp {
        let ctx = harness.ctx();
        let req = GetBonusActivityRewardReq {
            bonus_activity_id,
            ..GetBonusActivityRewardReq::default()
        };
        let rsp = on_get_bonus_activity_reward(&mut harness.world, &ctx, req);
        harness.settle();
        rsp
    }

    fn with_windows(harness: &mut Harness) {
        let rules = ActivityRules {
            bonus_activity_windows: true,
            ..ActivityRules::default()
        };
        harness.world.insert_resource(rules);
        let player = harness.player;
        harness.world.entity_mut(player).remove::<BonusActivities>();
        harness.login();
        harness.sent();
    }

    #[test]
    fn a_bonus_activity_is_open_while_its_conds_hold_whatever_its_window() {
        let tables = bonus_tables(NOW.0 + HOUR_MS, NOW.0 + DAY_MS);

        assert_eq!(open(&tables, 9, NOW.0, false), Vec::<u32>::new());
        assert_eq!(open(&tables, 10, NOW.0, false), [ABYSS]);
        assert_eq!(open(&tables, 40, NOW.0, false), [ABYSS, QUEST]);
    }

    #[test]
    fn with_windows_on_a_bonus_activity_is_open_only_inside_its_window() {
        let tables = bonus_tables(NOW.0, NOW.0 + HOUR_MS);

        let at = |now| open(&tables, 40, now, true);

        assert_eq!(at(NOW.0 - 1), Vec::<u32>::new());
        assert_eq!(at(NOW.0), [ABYSS]);
        assert_eq!(at(NOW.0 + HOUR_MS - 1), [ABYSS]);
        assert_eq!(at(NOW.0 + HOUR_MS), Vec::<u32>::new());
        assert_eq!(open(&tables, 9, NOW.0, true), Vec::<u32>::new());
    }

    #[test]
    fn the_tags_list_each_open_bonus_activity_after_the_sign_ins_without_a_reward() {
        let rows = vec![sign_in(1, 1001, BEGIN.0, NOW.0 + DAY_MS)];
        let tables = OpActivityTables {
            sign_in_schedules: Table::from_rows("sign-ins", rows).unwrap(),
            ..bonus_tables(BEGIN.0, NOW.0 + DAY_MS)
        };
        let mut harness = Harness::with_op(tables);
        let player = harness.player;

        crate::sign_in::notify_tags(&mut harness.world, player);

        let tags: Vec<OpActivityStateNotify> = harness.sent_of();
        let tags = &tags[0].opened_op_activity_info_list;
        assert_eq!((tags.len(), tags[0].config_id), (2, 1001));
        assert_eq!(tags[1], tag(ABYSS));
    }

    #[test]
    fn a_finished_bonus_watcher_leaves_its_activity_waiting_for_the_claim() {
        let mut harness = Harness::with_op(bonus_tables(BEGIN.0, NOW.0 + DAY_MS));
        harness.set_level(10);
        harness.sent();

        harness.progress(0);

        let packets = harness.sent();
        let updates: Vec<BonusActivityUpdateNotify> = packets
            .iter()
            .filter_map(|packet| packet.clone().try_into().ok())
            .collect();
        let tags: Vec<OpActivityStateNotify> = packets
            .iter()
            .filter_map(|packet| packet.clone().try_into().ok())
            .collect();
        assert_eq!(
            updates[0].bonus_activity_info_list,
            [info(ABYSS, BonusState::Unrewarded)]
        );
        let rewarded = OpActivityTagBriefInfo {
            has_reward: true,
            ..tag(ABYSS)
        };
        assert_eq!(tags[0].opened_op_activity_info_list, [rewarded]);
        assert_eq!(bonus_watcher(&harness, ABYSS), None);
        assert_eq!(records(&harness)[&ABYSS], BonusState::Unrewarded);
    }

    #[test]
    fn a_claim_grants_the_rewards_once_and_lists_the_activity_as_finished() {
        let mut harness = finished_abyss();

        let claimed = claim_rsp(&mut harness, ABYSS);
        let tags: Vec<OpActivityStateNotify> = harness.sent_of();
        let again = claim_rsp(&mut harness, ABYSS);

        assert_eq!(claimed.retcode, Retcode::SUCC.0);
        assert_eq!(
            claimed.bonus_activity_info_list,
            Some(info(ABYSS, BonusState::Rewarded))
        );
        assert_eq!(harness.count(GEM), 5);
        assert!(tags[0].opened_op_activity_info_list.is_empty());
        assert_eq!(tags[0].finished_bonus_activity_id_list, [ABYSS]);
        assert_eq!(again.retcode, Retcode::BONUS_ACTIVITY_NOT_UNREWARDED.0);
        assert_eq!(harness.count(GEM), 5);
    }

    #[test]
    fn a_claim_before_the_finish_or_of_an_unknown_bonus_activity_is_refused() {
        let mut harness = Harness::with_op(bonus_tables(BEGIN.0, NOW.0 + DAY_MS));

        let early = claim_rsp(&mut harness, ABYSS);
        let unknown = claim_rsp(&mut harness, 1);

        assert_eq!(early.retcode, Retcode::BONUS_ACTIVITY_NOT_UNREWARDED.0);
        assert_eq!(unknown.retcode, Retcode::FAIL.0);
        assert_eq!(early.bonus_activity_info_list, None);
        assert_eq!(harness.count(GEM), 0);
    }

    #[test]
    fn the_info_request_lists_every_record_with_its_state() {
        let mut harness = Harness::with_op(bonus_tables(BEGIN.0, NOW.0 + DAY_MS));

        let ctx = harness.ctx();
        let rsp = on_bonus_activity_info(&mut harness.world, &ctx, BonusActivityInfoReq::default());

        let listed = [
            info(ABYSS, BonusState::Unfinished),
            info(QUEST, BonusState::Unstarted),
        ];
        assert_eq!(rsp.bonus_activity_info_list, listed);
    }

    #[test]
    fn a_claimed_bonus_activity_stays_claimed_and_closed_across_a_relog() {
        let mut harness = finished_abyss();
        claim_rsp(&mut harness, ABYSS);

        harness.relog();

        assert_eq!(records(&harness)[&ABYSS], BonusState::Rewarded);
        assert_eq!(bonus_watcher(&harness, ABYSS), None);
    }

    #[test]
    fn an_unfinished_bonus_watcher_keeps_its_progress_across_a_relog() {
        let mut harness = Harness::with_op(bonus_tables(BEGIN.0, NOW.0 + DAY_MS));
        harness.set_level(40);
        harness.progress(0);

        harness.relog();

        let progress = bonus_watcher(&harness, QUEST).unwrap();
        assert_eq!((progress.cur, progress.total), (1, 4));
        assert_eq!(records(&harness)[&QUEST], BonusState::Unfinished);
    }

    #[test]
    fn bonus_activities_part_matches_the_golden_bytes() {
        let records = BonusActivities(BTreeMap::from([
            (ABYSS, BonusState::Rewarded),
            (QUEST, BonusState::Unfinished),
        ]));
        let mut bytes = Vec::new();
        to_bin(&records).encode(&mut bytes);

        assert_eq!(bytes, GOLDEN);
        assert_eq!(
            from_bin(BonusActivitiesCompBin::decode(GOLDEN).unwrap()),
            records
        );
    }

    #[test]
    fn a_level_up_meeting_a_bonus_cond_resends_the_tags() {
        let mut harness = Harness::with_op(bonus_tables(BEGIN.0, NOW.0 + DAY_MS));
        harness.sent();

        harness.set_level(40);

        let tags: Vec<OpActivityStateNotify> = harness.sent_of();
        assert_eq!(tags.len(), 1);
        assert_eq!(
            tags[0].opened_op_activity_info_list,
            [tag(ABYSS), tag(QUEST)]
        );
    }

    #[test]
    fn a_bonus_window_opening_mid_session_sends_the_tags_at_the_next_minute() {
        let begin = NOW.0 + HOUR_MS + 1;
        let mut harness = Harness::with_op(bonus_tables(begin, NOW.0 + DAY_MS));
        with_windows(&mut harness);

        harness.advance_to(UnixMillis(NOW.0 + HOUR_MS));
        let before: Vec<OpActivityStateNotify> = harness.sent_of();
        harness.advance_to(UnixMillis(NOW.0 + HOUR_MS + MINUTE_MS));
        let after: Vec<OpActivityStateNotify> = harness.sent_of();

        assert!(before.is_empty());
        assert_eq!(after.len(), 1);
        assert_eq!(after[0].opened_op_activity_info_list, [tag(ABYSS)]);
    }

    /// The watcher of an open bonus activity: its row's progress as the total, none made.
    fn bonus_watcher(harness: &Harness, id: u32) -> Option<WatcherProgress> {
        watcher::progress(&harness.world, harness.player, watcher_id(id))
    }

    fn unfinished(total: u32) -> Option<WatcherProgress> {
        Some(WatcherProgress {
            cur: 0,
            total,
            status: WatcherStatus::InProgress,
        })
    }

    /// The level a bonus cond reads, with no level up event.
    fn set_level_quietly(harness: &mut Harness, level: u32) {
        let player = harness.player;
        set_prop(
            &mut harness.world,
            player,
            PlayerProp::PlayerLevel,
            i64::from(level),
        );
    }

    #[test]
    fn each_open_bonus_activity_adds_its_row_as_a_watcher() {
        let mut harness = Harness::with_op(bonus_tables(BEGIN.0, NOW.0 + DAY_MS));

        let at_login = (
            bonus_watcher(&harness, ABYSS),
            bonus_watcher(&harness, QUEST),
        );
        harness.set_level(40);

        assert_eq!(at_login, (unfinished(1), None));
        assert_eq!(bonus_watcher(&harness, QUEST), unfinished(4));
    }

    #[test]
    fn a_bonus_activity_closing_with_its_window_deletes_its_watcher() {
        let mut harness = Harness::with_op(bonus_tables(BEGIN.0, NOW.0 + HOUR_MS));
        with_windows(&mut harness);

        let open = bonus_watcher(&harness, ABYSS);
        harness.advance_to(UnixMillis(NOW.0 + HOUR_MS));

        assert_eq!(open, unfinished(1));
        assert_eq!(bonus_watcher(&harness, ABYSS), None);
    }

    #[test]
    fn a_quest_or_parent_quest_finish_meeting_a_bonus_cond_resends_the_tags() {
        let mut harness = Harness::with_op(bonus_tables(BEGIN.0, NOW.0 + DAY_MS));
        harness.sent();

        set_level_quietly(&mut harness, 40);
        let unfinished = QuestStateChanged {
            uid: UID,
            quest_id: QuestId(1001),
            state: QuestState::Unfinished,
        };
        emit(&mut harness.world, unfinished);
        harness.settle();
        let started: Vec<OpActivityStateNotify> = harness.sent_of();
        let finished = QuestStateChanged {
            state: QuestState::Finished,
            ..unfinished
        };
        emit(&mut harness.world, finished);
        harness.settle();
        let tags: Vec<OpActivityStateNotify> = harness.sent_of();

        assert!(started.is_empty());
        assert_eq!(tags.len(), 1);
        assert_eq!(
            tags[0].opened_op_activity_info_list,
            [tag(ABYSS), tag(QUEST)]
        );

        let mut harness = Harness::with_op(bonus_tables(BEGIN.0, NOW.0 + DAY_MS));
        harness.sent();
        set_level_quietly(&mut harness, 40);
        let parent = ParentQuestStateChanged {
            uid: UID,
            main_id: MainQuestId(1001),
            state: ParentQuestState::Finished,
        };
        emit(&mut harness.world, parent);
        harness.settle();
        let tags: Vec<OpActivityStateNotify> = harness.sent_of();

        assert_eq!(tags.len(), 1);
    }

    #[test]
    fn an_avatar_obtained_meeting_a_bonus_cond_resends_the_tags() {
        let mut harness = Harness::with_op(bonus_tables(BEGIN.0, NOW.0 + DAY_MS));
        harness.sent();

        set_level_quietly(&mut harness, 40);
        let obtained = PlayerEventKind::AvatarObtained {
            guid: Guid(1),
            avatar_id: AvatarId(10_000_002),
            reason: ActionReasonType::GM,
        };
        emit_player(&mut harness.world, harness.player, obtained);
        harness.settle();

        let tags: Vec<OpActivityStateNotify> = harness.sent_of();
        assert_eq!(tags.len(), 1);
        assert_eq!(
            tags[0].opened_op_activity_info_list,
            [tag(ABYSS), tag(QUEST)]
        );
    }

    #[test]
    fn with_windows_off_the_minute_timer_leaves_the_bonus_activities_alone() {
        let mut harness = Harness::with_op(bonus_tables(BEGIN.0, NOW.0 + DAY_MS));
        harness.sent();

        set_level_quietly(&mut harness, 40);
        harness.advance_to(UnixMillis(NOW.0 + MINUTE_MS));

        let tags: Vec<OpActivityStateNotify> = harness.sent_of();
        assert!(tags.is_empty());
        assert_eq!(bonus_watcher(&harness, QUEST), None);
    }
}
