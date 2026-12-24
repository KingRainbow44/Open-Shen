//! `TowerAllDataReq`, `TowerRecordHandbookReq` and the brief, floor and run notifies.

use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic;
use open_shen_player_core::basic::daily::DailyRules;
use open_shen_proto::game::{
    TowerAllDataReq, TowerAllDataRsp, TowerBriefDataNotify, TowerCurLevelRecord,
    TowerCurLevelRecordChangeNotify, TowerFightRecordPair, TowerFloorRecord,
    TowerFloorRecordChangeNotify, TowerLevelRecord, TowerMonthlyBrief, TowerMonthlyCombatRecord,
    TowerMonthlyDetail, TowerRecordHandbookReq, TowerRecordHandbookRsp, TowerTeam,
};
use open_shen_resources::{ResourcePack, TowerTables};
use open_shen_types::{Retcode, UnixMillis};

use crate::progress::TowerProgress;
use crate::record::schedule;
use crate::record::skip::{self, FirstVisit};
use crate::record::{self, FightPair, FloorRecord, MonthlySummary, TowerRecords};
use crate::{OPEN_STATE, TowerFloorId, TowerScheduleId};

/// Answers every tower record.
///
/// Refreshes the schedule and runs the first interact before it reads them.
pub(crate) fn on_all_data(
    world: &mut World,
    ctx: &HandlerCtx,
    req: TowerAllDataReq,
) -> TowerAllDataRsp {
    let player = ctx.player;

    // Step 1: Refresh the schedule and run the first interact.
    record::check_and_refresh(world, player);

    let is_first_interact = req.is_interact && !first_interact_done(world, player);
    let visit = match first_interact_visit(world, player, is_first_interact) {
        Ok(visit) => visit,
        Err(retcode) => {
            return TowerAllDataRsp {
                retcode: retcode.0,
                is_first_interact,
                ..TowerAllDataRsp::default()
            };
        }
    };

    open_next_floor(world, player);

    // Step 2: Read the schedule and the floor open times.
    let view = View::of(world, player);
    let tables = view.data.tower();
    let sched = schedule::current(tables, view.rules, view.now);
    let next_change = schedule::next_change(tables, view.rules, view.now);
    let upcoming = || schedule::current(tables, view.rules, next_change?);
    let shown = sched.clone().or_else(upcoming);
    let floor_open_time_map = shown
        .iter()
        .flat_map(|sched| sched.floors.iter())
        .map(|(floor, open)| (floor.0, secs(*open)))
        .collect();

    // Step 3: Read the finished months.
    let corridor = schedule::entrance(tables).len() as u32;
    let finished: Vec<_> = finished_summaries(&view.records, corridor).collect();
    let latest_brief = finished
        .last()
        .map(|(id, summary)| monthly_brief(*id, summary));
    let previous = view.records.schedule.and_then(|id| id.0.checked_sub(1));
    let last_schedule_monthly_brief = finished
        .iter()
        .find(|(id, _)| Some(id.0) == previous)
        .map(|(id, summary)| monthly_brief(*id, summary));
    let (skip_floor_state, skip_to_floor_index) = skip::skip_answer(&view.records, &visit);

    TowerAllDataRsp {
        tower_schedule_id: view.records.schedule.map_or(0, |id| id.0),
        tower_floor_record_list: floor_records(tables, &view.records),
        cur_level_record: Some(cur_level_to_client(&view.run)),
        next_schedule_change_time: next_change.map_or(0, secs),
        schedule_start_time: sched.as_ref().map_or(0, |sched| secs(sched.start)),
        floor_open_time_map,
        is_finished_entrance_floor: finished_entrance(tables, &view.records),
        valid_tower_record_num: finished.len() as u32,
        is_first_interact,
        monthly_brief: latest_brief,
        last_schedule_monthly_brief,
        skip_to_floor_index,
        skip_floor_granted_reward_item_map: visit.skip_rewards.into_iter().collect(),
        skip_floor_state,
        commemorative_reward_id: visit.commemorative_reward.map_or(0, |reward| reward.0),
        ..TowerAllDataRsp::default()
    }
}

/// Grants the skip rewards on the first interact, then marks it done.
fn first_interact_visit(
    world: &mut World,
    player: Entity,
    is_first_interact: bool,
) -> Result<FirstVisit, Retcode> {
    if !is_first_interact {
        return Ok(FirstVisit::default());
    }

    let visit = skip::try_skip_floor_and_grant_reward(world, player)?;
    set_first_interact_done(world, player);

    Ok(visit)
}

/// Finished months past the corridor.
pub(crate) fn on_record_handbook(
    world: &mut World,
    ctx: &HandlerCtx,
    _: TowerRecordHandbookReq,
) -> TowerRecordHandbookRsp {
    let records = world
        .get::<TowerRecords>(ctx.player)
        .cloned()
        .unwrap_or_default();
    let tables = world.resource::<GameData>().0.clone();
    let corridor = schedule::entrance(tables.tower()).len() as u32;
    let monthly_detail_list = finished_summaries(&records, corridor)
        .map(|(id, summary)| TowerMonthlyDetail {
            monthly_brief: Some(monthly_brief(id, summary)),
            monthly_combat_record: Some(combat_to_client(summary)),
            ..TowerMonthlyDetail::default()
        })
        .collect();

    TowerRecordHandbookRsp {
        monthly_detail_list,
        ..TowerRecordHandbookRsp::default()
    }
}

/// This schedule's furthest floor and level by index, and the stars of its floors.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TowerProfile {
    pub floor_index: u32,
    pub level_index: u32,
    pub stars: u32,
}

/// What `TowerBriefDataNotify` and other players' view of the profile show.
pub fn tower_profile(world: &World, player: Entity) -> TowerProfile {
    let view = View::of(world, player);
    let tables = view.data.tower();
    let sched = schedule::current(tables, view.rules, view.now);
    let entrance = schedule::entrance(tables);
    let lineup = schedule::lineup(&entrance, sched.as_ref());

    let stars = view
        .records
        .floors
        .iter()
        .filter(|(floor, _)| !entrance.contains(floor))
        .map(|(_, record)| record.stars())
        .sum();
    let last = view
        .records
        .floors
        .iter()
        .filter(|(_, record)| !record.levels.is_empty())
        .filter_map(|(floor, record)| Some((schedule::floor_index(&lineup, *floor)?, record)))
        .max_by_key(|(index, _)| *index);

    TowerProfile {
        floor_index: last.map_or(0, |(index, _)| index),
        level_index: last.map_or(0, |(_, record)| record.levels.len() as u32),
        stars,
    }
}

/// The login burst's `TowerBriefDataNotify`.
pub(crate) fn notify_brief(world: &mut World, player: Entity) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let view = View::of(world, player);
    let tables = view.data.tower();
    let sched = schedule::current(tables, view.rules, view.now);
    let next_change = schedule::next_change(tables, view.rules, view.now);
    let entrance = schedule::entrance(tables);

    let profile = tower_profile(world, player);
    let notify = TowerBriefDataNotify {
        tower_schedule_id: view.records.schedule.map_or(0, |id| id.0),
        next_schedule_change_time: next_change.map_or(0, secs),
        total_star_num: profile.stars,
        last_floor_index: profile.floor_index,
        last_level_index: profile.level_index,
        is_finished_entrance_floor: schedule::is_finished_entrance_floor(&view.records, &entrance),
        schedule_start_time: sched.as_ref().map_or(0, |sched| secs(sched.start)),
        ..TowerBriefDataNotify::default()
    };

    send(world, Recipient::Player(uid), notify);
}

pub(crate) fn notify_cur_level(world: &mut World, player: Entity) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    let run = world
        .get::<TowerProgress>(player)
        .cloned()
        .unwrap_or_default();
    let notify = TowerCurLevelRecordChangeNotify {
        cur_level_record: Some(cur_level_to_client(&run)),
        ..TowerCurLevelRecordChangeNotify::default()
    };
    send(world, Recipient::Player(uid), notify);
}

pub(crate) fn notify_floor_records(world: &mut World, player: Entity, floors: &[TowerFloorId]) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let view = View::of(world, player);
    let tables = view.data.tower();
    let tower_floor_record_list = floors
        .iter()
        .filter_map(|floor| {
            Some(floor_to_client(
                tables,
                *floor,
                view.records.floors.get(floor)?,
            ))
        })
        .collect();
    let notify = TowerFloorRecordChangeNotify {
        tower_floor_record_list,
        is_finished_entrance_floor: finished_entrance(tables, &view.records),
        ..TowerFloorRecordChangeNotify::default()
    };

    send(world, Recipient::Player(uid), notify);
}

/// What every tower answer reads, copied out so the world stays free to borrow.
struct View {
    data: Arc<ResourcePack>,
    rules: DailyRules,
    now: UnixMillis,
    records: TowerRecords,
    run: TowerProgress,
}

impl View {
    fn of(world: &World, player: Entity) -> Self {
        Self {
            data: world.resource::<GameData>().0.clone(),
            rules: *world.resource::<DailyRules>(),
            now: world.resource::<WallClock>().now(),
            records: world
                .get::<TowerRecords>(player)
                .cloned()
                .unwrap_or_default(),
            run: world
                .get::<TowerProgress>(player)
                .cloned()
                .unwrap_or_default(),
        }
    }
}

/// Whether the player interacted with this schedule.
fn first_interact_done(world: &World, player: Entity) -> bool {
    world
        .get::<TowerRecords>(player)
        .is_some_and(|records| records.first_interact_done)
}

fn set_first_interact_done(world: &mut World, player: Entity) {
    let mut entity = world.entity_mut(player);
    entity
        .entry::<TowerRecords>()
        .or_default()
        .into_mut()
        .first_interact_done = true;
}

/// The floor after the highest one recorded gets a record once open.
fn open_next_floor(world: &mut World, player: Entity) {
    let view = View::of(world, player);
    let tables = view.data.tower();
    let sched = schedule::current(tables, view.rules, view.now);
    let entrance = schedule::entrance(tables);
    let lineup = schedule::lineup(&entrance, sched.as_ref());
    let last = view
        .records
        .floors
        .keys()
        .filter_map(|floor| schedule::floor_index(&lineup, *floor))
        .max()
        .unwrap_or(0);
    let Some(next) = lineup.get(last as usize).copied() else {
        return;
    };

    let open = basic::is_open(world, player, OPEN_STATE);
    let enterable = schedule::check_floor_enterable(
        &view.records,
        sched.as_ref(),
        &entrance,
        tables,
        last + 1,
        open,
    );
    if enterable.is_ok() {
        let mut entity = world.entity_mut(player);
        let mut records = entity.entry::<TowerRecords>().or_default().into_mut();
        records.floors.entry(next).or_default();
    }
}

fn finished_entrance(tables: &TowerTables, records: &TowerRecords) -> bool {
    schedule::is_finished_entrance_floor(records, &schedule::entrance(tables))
}

/// Every summary but the running schedule's, oldest first.
fn finished_summaries(
    records: &TowerRecords,
    corridor: u32,
) -> impl Iterator<Item = (TowerScheduleId, &MonthlySummary)> {
    let running = records.schedule;
    records
        .summaries
        .iter()
        .filter(move |(id, summary)| Some(**id) != running && summary.passed_corridor(corridor))
        .map(|(id, summary)| (*id, summary))
}

fn monthly_brief(id: TowerScheduleId, summary: &MonthlySummary) -> TowerMonthlyBrief {
    TowerMonthlyBrief {
        tower_schedule_id: id.0,
        best_floor_index: summary.best_floor_index,
        best_level_index: summary.best_level_index,
        total_star_count: summary.total_stars,
        ..TowerMonthlyBrief::default()
    }
}

fn pair_to_client(pair: FightPair) -> TowerFightRecordPair {
    TowerFightRecordPair {
        avatar_id: pair.avatar.0,
        data: pair.value,
        ..TowerFightRecordPair::default()
    }
}

fn combat_to_client(summary: &MonthlySummary) -> TowerMonthlyCombatRecord {
    let combat = &summary.combat;
    let most_revealed = combat.most_revealed.iter().copied();

    TowerMonthlyCombatRecord {
        most_reveal_avatar_list: most_revealed.map(pair_to_client).collect(),
        most_kill_avatar_pair: Some(pair_to_client(combat.most_kills)),
        highest_dps_avatar_pair: Some(pair_to_client(combat.highest_hit)),
        most_take_damage_avatar_pair: Some(pair_to_client(combat.most_damage_taken)),
        most_cast_normal_skill_avatar_pair: Some(pair_to_client(combat.most_normal_skills)),
        most_cast_energy_skill_avatar_pair: Some(pair_to_client(combat.most_bursts)),
        ..TowerMonthlyCombatRecord::default()
    }
}

fn floor_records(tables: &TowerTables, records: &TowerRecords) -> Vec<TowerFloorRecord> {
    let floors = records.floors.iter();
    floors
        .map(|(floor, record)| floor_to_client(tables, *floor, record))
        .collect()
}

/// `passed_level_map` is level id to star count.
fn floor_to_client(
    tables: &TowerTables,
    floor: TowerFloorId,
    record: &FloorRecord,
) -> TowerFloorRecord {
    let group = tables.floors.get(floor.0).map(|row| row.level_group_id);
    let mut passed_level_record_list = Vec::new();
    let mut passed_level_map = Vec::new();
    for (&index, &stars) in &record.levels {
        let Some(level) = group.and_then(|group| schedule::level_row(tables, group, index)) else {
            continue;
        };
        passed_level_record_list.push(TowerLevelRecord {
            level_id: level.level_id,
            satisfied_cond_list: stars.conds(),
            ..TowerLevelRecord::default()
        });
        passed_level_map.push((level.level_id, stars.count()));
    }

    TowerFloorRecord {
        floor_id: floor.0,
        passed_level_record_list,
        passed_level_map: passed_level_map.into_iter().collect(),
        floor_star_reward_progress: record.star_reward_progress,
        ..TowerFloorRecord::default()
    }
}

fn cur_level_to_client(run: &TowerProgress) -> TowerCurLevelRecord {
    let Some(floor) = run.floor else {
        return TowerCurLevelRecord { is_empty: true, ..TowerCurLevelRecord::default() };
    };
    let tower_team_list = run
        .teams
        .iter()
        .zip(1..)
        .map(|(team, tower_team_id)| TowerTeam {
            tower_team_id,
            avatar_guid_list: team.iter().map(|guid| guid.0).collect(),
            ..TowerTeam::default()
        })
        .collect();

    TowerCurLevelRecord {
        cur_floor_id: floor.0,
        cur_level_index: run.level_index,
        tower_team_list,
        buff_id_list: run.buffs.iter().map(|buff| buff.0).collect(),
        is_upper_part: run.is_upper_part(),
        ..TowerCurLevelRecord::default()
    }
}

/// Unix seconds, as every tower time on the wire.
fn secs(at: UnixMillis) -> u32 {
    u32::try_from(at.0 / 1000).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::StarMask;
    use crate::testing::*;

    fn ctx(harness: &Harness) -> HandlerCtx {
        HandlerCtx {
            uid: UID,
            player: harness.player,
            client_seq: Default::default(),
            sent_ms: None,
        }
    }

    fn all_data(harness: &mut Harness, is_interact: bool) -> TowerAllDataRsp {
        let ctx = ctx(harness);
        let req = TowerAllDataReq { is_interact, ..TowerAllDataReq::default() };

        on_all_data(&mut harness.world, &ctx, req)
    }

    fn full() -> FloorRecord {
        FloorRecord {
            levels: [1, 2, 3].map(|index| (index, StarMask(0b111))).into(),
            star_reward_progress: 0,
        }
    }

    fn set_floor(harness: &mut Harness, floor_id: u32, record: FloorRecord) {
        let mut records = harness
            .world
            .get_mut::<TowerRecords>(harness.player)
            .unwrap();
        records.floors.insert(TowerFloorId(floor_id), record);
    }

    fn secs(at: UnixMillis) -> u32 {
        (at.0 / 1000) as u32
    }

    #[test]
    fn all_data_lists_the_schedule_and_its_floor_open_times() {
        let mut harness = Harness::new();

        let rsp = all_data(&mut harness, false);

        assert_eq!(rsp.retcode, 0);
        assert_eq!(rsp.tower_schedule_id, SCHEDULE);
        assert_eq!(rsp.schedule_start_time, secs(at("2026-11-16 04:00:00")));
        assert_eq!(
            rsp.next_schedule_change_time,
            secs(at("2026-12-16 03:59:59"))
        );
        let open = secs(at("2026-11-16 04:00:00"));
        let opens: BTreeMap<_, _> = rsp.floor_open_time_map.into_iter().collect();
        assert_eq!(opens, BTreeMap::from([(FLOOR_3, open), (FLOOR_4, open)]));
        let floors: Vec<_> = rsp
            .tower_floor_record_list
            .iter()
            .map(|record| record.floor_id)
            .collect();
        assert_eq!(floors, [FLOOR_1]);
        assert!(!rsp.is_finished_entrance_floor);
        assert!(rsp.cur_level_record.unwrap().is_empty);
    }

    #[test]
    fn the_first_interact_is_reported_once_per_schedule() {
        let mut harness = Harness::new();

        let looked = all_data(&mut harness, false);
        let first = all_data(&mut harness, true);
        let second = all_data(&mut harness, true);

        assert!(!looked.is_first_interact);
        assert!(first.is_first_interact);
        assert!(!second.is_first_interact);
    }

    #[test]
    fn all_data_opens_the_next_enterable_floor() {
        let mut harness = Harness::new();
        set_floor(&mut harness, FLOOR_1, full());
        set_floor(&mut harness, FLOOR_2, full());

        let rsp = all_data(&mut harness, false);

        let floors: Vec<_> = rsp
            .tower_floor_record_list
            .iter()
            .map(|record| record.floor_id)
            .collect();
        assert_eq!(floors, [FLOOR_1, FLOOR_2, FLOOR_3]);
        assert!(rsp.is_finished_entrance_floor);
        let again = all_data(&mut harness, false);
        assert_eq!(again.tower_floor_record_list.len(), 3);
    }

    #[test]
    fn a_floor_record_lists_each_passed_level_with_its_stars() {
        let mut harness = Harness::new();
        let record = FloorRecord {
            levels: BTreeMap::from([(1, StarMask(0b101)), (2, StarMask(0b001))]),
            star_reward_progress: 3,
        };

        set_floor(&mut harness, FLOOR_1, record);

        let rsp = all_data(&mut harness, false);

        let floor = &rsp.tower_floor_record_list[0];
        assert_eq!(floor.floor_star_reward_progress, 3);
        let levels: Vec<_> = floor
            .passed_level_record_list
            .iter()
            .map(|level| (level.level_id, level.satisfied_cond_list.clone()))
            .collect();
        assert_eq!(
            levels,
            [
                (GROUP_1 * 100 + 1, vec![1, 3]),
                (GROUP_1 * 100 + 2, vec![1])
            ]
        );
        let stars: BTreeMap<_, _> = floor.passed_level_map.clone().into_iter().collect();
        assert_eq!(
            stars,
            BTreeMap::from([(GROUP_1 * 100 + 1, 2), (GROUP_1 * 100 + 2, 1)])
        );
    }

    #[test]
    fn the_handbook_lists_finished_months_past_the_corridor() {
        let mut harness = Harness::new();
        let month = |best_floor_index, best_level_index| MonthlySummary {
            best_floor_index,
            best_level_index,
            total_stars: 7,
            combat: record::FightSummary {
                most_kills: FightPair { avatar: KEQING, value: 30 },
                ..record::FightSummary::default()
            },
            ..MonthlySummary::default()
        };

        {
            let mut records = harness
                .world
                .get_mut::<TowerRecords>(harness.player)
                .unwrap();
            records.summaries.insert(TowerScheduleId(0), month(2, 3));
            records
                .summaries
                .insert(TowerScheduleId(PREVIOUS_SCHEDULE), month(10, 2));
            records
                .summaries
                .insert(TowerScheduleId(SCHEDULE), month(12, 3));
        }

        let ctx = ctx(&harness);

        let rsp = on_record_handbook(&mut harness.world, &ctx, TowerRecordHandbookReq::default());

        assert_eq!(rsp.monthly_detail_list.len(), 1);
        let detail = &rsp.monthly_detail_list[0];
        let brief = detail.monthly_brief.clone().unwrap();
        assert_eq!(brief.tower_schedule_id, PREVIOUS_SCHEDULE);
        assert_eq!((brief.best_floor_index, brief.best_level_index), (10, 2));
        assert_eq!(brief.total_star_count, 7);
        let combat = detail.monthly_combat_record.clone().unwrap();
        let kills = combat.most_kill_avatar_pair.unwrap();
        assert_eq!((kills.avatar_id, kills.data), (KEQING.0, 30));
    }

    #[test]
    fn the_brief_counts_the_stars_of_schedule_floors_only() {
        let mut harness = Harness::new();
        set_floor(&mut harness, FLOOR_1, full());
        set_floor(&mut harness, FLOOR_2, full());
        let mut two = full();
        two.levels.remove(&3);
        set_floor(&mut harness, FLOOR_3, two);

        notify_brief(&mut harness.world, harness.player);

        let brief = harness.sent_of::<TowerBriefDataNotify>().remove(0);
        assert_eq!(brief.tower_schedule_id, SCHEDULE);
        assert_eq!(brief.total_star_num, 6);
        assert_eq!((brief.last_floor_index, brief.last_level_index), (3, 2));
        assert!(brief.is_finished_entrance_floor);
        assert_eq!(brief.schedule_start_time, secs(at("2026-11-16 04:00:00")));
        assert_eq!(
            brief.next_schedule_change_time,
            secs(at("2026-12-16 03:59:59"))
        );
    }

    #[test]
    fn the_monthly_briefs_name_finished_schedules() {
        let mut harness = Harness::new();
        {
            let mut records = harness
                .world
                .get_mut::<TowerRecords>(harness.player)
                .unwrap();
            let done = MonthlySummary {
                best_floor_index: 9,
                best_level_index: 1,
                ..MonthlySummary::default()
            };
            records
                .summaries
                .insert(TowerScheduleId(PREVIOUS_SCHEDULE), done);
        }

        let rsp = all_data(&mut harness, false);

        let latest = rsp.monthly_brief.unwrap();
        let last = rsp.last_schedule_monthly_brief.unwrap();
        assert_eq!(
            (latest.tower_schedule_id, latest.best_floor_index),
            (PREVIOUS_SCHEDULE, 9)
        );
        assert_eq!(last.tower_schedule_id, PREVIOUS_SCHEDULE);
    }

    #[test]
    fn a_finished_month_short_of_the_corridor_gives_no_brief() {
        let mut harness = Harness::new();
        let corridor_only = MonthlySummary {
            best_floor_index: 2,
            best_level_index: 3,
            ..MonthlySummary::default()
        };

        harness
            .world
            .get_mut::<TowerRecords>(harness.player)
            .unwrap()
            .summaries
            .insert(TowerScheduleId(PREVIOUS_SCHEDULE), corridor_only);

        let rsp = all_data(&mut harness, false);

        assert_eq!(rsp.monthly_brief, None);
        assert_eq!(rsp.last_schedule_monthly_brief, None);
    }

    #[test]
    fn all_data_counts_the_finished_months_past_the_corridor() {
        let mut harness = Harness::new();
        let month = |best_floor_index| MonthlySummary {
            best_floor_index,
            best_level_index: 1,
            ..MonthlySummary::default()
        };

        {
            let mut records = harness
                .world
                .get_mut::<TowerRecords>(harness.player)
                .unwrap();
            records.summaries.insert(TowerScheduleId(0), month(3));
            records
                .summaries
                .insert(TowerScheduleId(PREVIOUS_SCHEDULE), month(2));
            records
                .summaries
                .insert(TowerScheduleId(SCHEDULE), month(4));
        }

        let rsp = all_data(&mut harness, false);

        assert_eq!(rsp.valid_tower_record_num, 1);
    }
}
