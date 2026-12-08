//! `TowerTeamSelectReq`: the teams for a floor.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::DailyRules;
use open_shen_player_core::{avatar, basic};
use open_shen_proto::game::{TowerTeam, TowerTeamSelectReq, TowerTeamSelectRsp};
use open_shen_resources::{TowerFloorRow, TowerTables};
use open_shen_types::{Guid, Retcode, UnixMillis};

use crate::progress::{RunState, TowerProgress};
use crate::record::schedule;
use crate::record::{self, TowerRecords};
use crate::{OPEN_STATE, TowerFloorId, handlers};

/// A select within this long of the last accepted one is refused.
pub const SELECT_COOLDOWN_MS: u64 = 3000;

const MAX_TEAM_SIZE: usize = 4;

/// Teams go by `tower_team_id`, which must run 1 to n with no repeat.
pub fn order_teams(teams: &[TowerTeam]) -> Result<Vec<Vec<Guid>>, Retcode> {
    let mut ordered: Vec<_> = teams.iter().collect();
    ordered.sort_by_key(|team| team.tower_team_id);
    let numbered = ordered
        .iter()
        .zip(1..)
        .all(|(team, id)| team.tower_team_id == id);
    if !numbered {
        return Err(Retcode::FAIL);
    }

    let guids = |team: &TowerTeam| team.avatar_guid_list.iter().copied().map(Guid).collect();

    Ok(ordered.into_iter().map(guids).collect())
}

/// Team count, team sizes, owned formal avatars, then no avatar twice.
pub fn check_teams(
    world: &World,
    player: Entity,
    floor: &TowerFloorRow,
    teams: &[Vec<Guid>],
) -> Result<(), Retcode> {
    if teams.len() != floor.team_num as usize {
        return Err(Retcode::TOWER_TEAM_NUM_ERROR);
    }

    let mut seen = BTreeSet::new();
    let mut total = 0;
    for team in teams {
        if team.is_empty() || team.len() > MAX_TEAM_SIZE {
            return Err(Retcode::FAIL);
        }

        total += team.len();
        seen.extend(team.iter().copied());
        if team
            .iter()
            .any(|guid| avatar::by_guid(world, player, *guid).is_none())
        {
            return Err(Retcode::CAN_NOT_FIND_AVATAR);
        }
    }

    if seen.len() != total {
        return Err(Retcode::DUPLICATE_AVATAR);
    }

    Ok(())
}

/// The run restarts at level 1 of the floor with these teams.
pub fn select_teams(
    world: &mut World,
    player: Entity,
    req: &TowerTeamSelectReq,
) -> Result<(), Retcode> {
    let now = world.resource::<WallClock>().now();
    let run = world
        .get::<TowerProgress>(player)
        .cloned()
        .unwrap_or_default();
    let last = run.last_team_select;
    if last.0 != 0 && now.0 <= last.0 + SELECT_COOLDOWN_MS {
        return Err(Retcode::FREQUENT);
    }

    let teams = order_teams(&req.tower_team_list)?;

    let data = world.resource::<GameData>().0.clone();
    let tables = data.tower();
    let floor = TowerFloorId(req.floor_id);
    check_floor_entry(world, player, tables, floor, now, &run)?;
    if run.floor.is_some() {
        reset_run(world, player);
        handlers::notify_cur_level(world, player);
    }

    let row = tables
        .floors
        .get(floor.0)
        .ok_or(Retcode::NOT_FOUND_CONFIG)?;
    check_teams(world, player, row, &teams)?;

    let chosen = TowerProgress {
        floor: Some(floor),
        level_index: 1,
        teams,
        buffs: Vec::new(),
        state: RunState::TeamsChosen,
        reset_pending: false,
        last_team_select: now,
        ..TowerProgress::default()
    };

    world.entity_mut(player).insert(chosen);
    handlers::notify_cur_level(world, player);

    Ok(())
}

/// The tower must be open, the floor enterable and no level running.
fn check_floor_entry(
    world: &World,
    player: Entity,
    tables: &TowerTables,
    floor: TowerFloorId,
    now: UnixMillis,
    run: &TowerProgress,
) -> Result<(), Retcode> {
    let records = world
        .get::<TowerRecords>(player)
        .cloned()
        .unwrap_or_default();
    if !basic::is_open(world, player, OPEN_STATE) {
        return Err(Retcode::OPEN_STATE_NOT_OPEN);
    }

    if records.schedule.is_none() {
        return Err(Retcode::TOWER_NOT_OPEN);
    }

    let rules = *world.resource::<DailyRules>();
    let (sched, entrance) = record::lookup(tables, rules, now);
    let lineup = schedule::lineup(&entrance, sched.as_ref());
    let index = schedule::floor_index(&lineup, floor).ok_or(Retcode::NOT_FOUND_CONFIG)?;
    schedule::check_floor_enterable(&records, sched.as_ref(), &entrance, tables, index, true)?;
    if run.state == RunState::InLevel {
        return Err(Retcode::IS_IN_DUNGEON);
    }

    Ok(())
}

/// Resets the current run, the throttle surviving it.
pub(crate) fn reset_run(world: &mut World, player: Entity) {
    let mut entity = world.entity_mut(player);
    let mut run = entity.entry::<TowerProgress>().or_default().into_mut();
    *run = TowerProgress {
        last_team_select: run.last_team_select,
        ..TowerProgress::default()
    };
}

pub(crate) fn on_team_select(
    world: &mut World,
    ctx: &HandlerCtx,
    req: TowerTeamSelectReq,
) -> TowerTeamSelectRsp {
    let retcode = select_teams(world, ctx.player, &req)
        .err()
        .unwrap_or(Retcode::SUCC);
    TowerTeamSelectRsp {
        retcode: retcode.0,
        ..TowerTeamSelectRsp::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::TowerCurLevelRecordChangeNotify;
    use open_shen_resources::TowerTables;
    use open_shen_types::UnixMillis;

    use super::*;
    use crate::StarMask;
    use crate::record::FloorRecord;
    use crate::testing::*;

    fn team(tower_team_id: u32, guids: &[Guid]) -> TowerTeam {
        TowerTeam {
            tower_team_id,
            avatar_guid_list: guids.iter().map(|guid| guid.0).collect(),
            ..TowerTeam::default()
        }
    }

    fn req(floor_id: u32, teams: Vec<TowerTeam>) -> TowerTeamSelectReq {
        TowerTeamSelectReq {
            floor_id,
            tower_team_list: teams,
            ..TowerTeamSelectReq::default()
        }
    }

    fn floor_2(tables: &TowerTables) -> TowerFloorRow {
        tables.floors.get(FLOOR_2).unwrap().clone()
    }

    fn open_floor_2(harness: &mut Harness) {
        let full = FloorRecord {
            levels: [1, 2, 3].map(|index| (index, StarMask(0b111))).into(),
            star_reward_progress: 0,
        };
        let mut records = harness
            .world
            .get_mut::<TowerRecords>(harness.player)
            .unwrap();
        records.floors.insert(TowerFloorId(FLOOR_1), full);
    }

    fn run(harness: &Harness) -> TowerProgress {
        harness
            .world
            .get::<TowerProgress>(harness.player)
            .cloned()
            .unwrap_or_default()
    }

    #[test]
    fn teams_are_ordered_by_their_tower_team_id() {
        let (first, second) = (Guid(1), Guid(2));

        let ordered = order_teams(&[team(2, &[second]), team(1, &[first])]);

        assert_eq!(ordered, Ok(vec![vec![first], vec![second]]));
        assert_eq!(
            order_teams(&[team(1, &[first]), team(1, &[second])]),
            Err(Retcode::FAIL)
        );
        assert_eq!(
            order_teams(&[team(1, &[first]), team(3, &[second])]),
            Err(Retcode::FAIL)
        );
    }

    #[test]
    fn a_team_count_other_than_the_floor_team_num_is_refused() {
        let harness = Harness::new();
        let floor = floor_2(&tower_tables());
        let keqing = harness.guid(KEQING);

        let checked = check_teams(&harness.world, harness.player, &floor, &[vec![keqing]]);

        assert_eq!(checked, Err(Retcode::TOWER_TEAM_NUM_ERROR));
    }

    #[test]
    fn an_empty_or_oversized_team_fails() {
        let harness = Harness::new();
        let floor = floor_2(&tower_tables());
        let keqing = harness.guid(KEQING);
        let five = vec![keqing; 5];

        let empty = check_teams(
            &harness.world,
            harness.player,
            &floor,
            &[vec![keqing], vec![]],
        );
        let oversized = check_teams(
            &harness.world,
            harness.player,
            &floor,
            &[vec![keqing], five],
        );

        assert_eq!((empty, oversized), (Err(Retcode::FAIL), Err(Retcode::FAIL)));
    }

    #[test]
    fn an_avatar_in_both_halves_is_refused() {
        let harness = Harness::new();
        let floor = floor_2(&tower_tables());
        let (keqing, bennett) = (harness.guid(KEQING), harness.guid(BENNETT));
        let teams = [vec![keqing, bennett], vec![bennett]];

        let checked = check_teams(&harness.world, harness.player, &floor, &teams);

        assert_eq!(checked, Err(Retcode::DUPLICATE_AVATAR));
    }

    #[test]
    fn an_avatar_outside_the_roster_is_refused() {
        let harness = Harness::new();
        let floor = floor_2(&tower_tables());
        let keqing = harness.guid(KEQING);

        let checked = check_teams(
            &harness.world,
            harness.player,
            &floor,
            &[vec![keqing], vec![Guid(77)]],
        );

        assert_eq!(checked, Err(Retcode::CAN_NOT_FIND_AVATAR));
    }

    #[test]
    fn team_select_starts_the_run_at_the_first_level() {
        let mut harness = Harness::new();
        open_floor_2(&mut harness);
        let (keqing, bennett) = (harness.guid(KEQING), harness.guid(BENNETT));
        let teams = vec![team(1, &[keqing]), team(2, &[bennett])];

        let selected = select_teams(&mut harness.world, harness.player, &req(FLOOR_2, teams));

        assert_eq!(selected, Ok(()));
        let run = run(&harness);
        assert_eq!(run.floor, Some(TowerFloorId(FLOOR_2)));
        assert_eq!((run.level_index, run.state), (1, RunState::TeamsChosen));
        assert_eq!(run.teams, [vec![keqing], vec![bennett]]);
        let notify = harness.sent_of::<TowerCurLevelRecordChangeNotify>();
        let record = notify[0].cur_level_record.clone().unwrap();
        assert!(!record.is_empty && record.is_upper_part);
        assert_eq!(record.tower_team_list[1].avatar_guid_list, [bennett.0]);
    }

    #[test]
    fn a_locked_floor_answers_with_its_enterable_retcode() {
        let mut harness = Harness::new();
        let keqing = harness.guid(KEQING);
        let teams = vec![team(1, &[keqing]), team(2, &[harness.guid(BENNETT)])];

        let selected = select_teams(&mut harness.world, harness.player, &req(FLOOR_2, teams));
        let unknown = select_teams(
            &mut harness.world,
            harness.player,
            &req(404, vec![team(1, &[keqing])]),
        );

        assert_eq!(selected, Err(Retcode::TOWER_PREV_FLOOR_NOT_FINISH));
        assert_eq!(unknown, Err(Retcode::NOT_FOUND_CONFIG));
        assert_eq!(run(&harness).state, RunState::Idle);
    }

    #[test]
    fn a_second_select_within_three_seconds_is_too_frequent() {
        let mut harness = Harness::new();
        let keqing = harness.guid(KEQING);
        let select = |harness: &mut Harness| {
            let req = req(FLOOR_1, vec![team(1, &[keqing])]);
            select_teams(&mut harness.world, harness.player, &req)
        };

        assert_eq!(select(&mut harness), Ok(()));
        harness.set_now(UnixMillis(NOW.0 + SELECT_COOLDOWN_MS));
        assert_eq!(select(&mut harness), Err(Retcode::FREQUENT));
        harness.set_now(UnixMillis(NOW.0 + SELECT_COOLDOWN_MS + 1000));
        assert_eq!(select(&mut harness), Ok(()));
    }

    #[test]
    fn a_select_inside_a_level_is_refused_and_keeps_the_run() {
        let mut harness = Harness::new();
        harness.choose_teams(FLOOR_1);
        crate::progress::enter_level(&mut harness.world, harness.player, 0).unwrap();
        harness.set_now(UnixMillis(NOW.0 + 60_000));
        let req = req(FLOOR_1, vec![team(1, &[harness.guid(KEQING)])]);

        let selected = select_teams(&mut harness.world, harness.player, &req);

        assert_eq!(selected, Err(Retcode::IS_IN_DUNGEON));
        let run = run(&harness);
        assert_eq!((run.state, run.attempt), (RunState::InLevel, 1));
    }

    #[test]
    fn a_closed_tower_refuses_team_select() {
        let mut harness = Harness::new();
        harness.close_tower();
        let req = req(FLOOR_1, vec![team(1, &[harness.guid(KEQING)])]);

        let selected = select_teams(&mut harness.world, harness.player, &req);

        assert_eq!(selected, Err(Retcode::OPEN_STATE_NOT_OPEN));
    }

    #[test]
    fn the_handler_answers_with_the_retcode() {
        let mut harness = Harness::new();
        let ctx = HandlerCtx {
            uid: UID,
            player: harness.player,
            client_seq: Default::default(),
            sent_ms: None,
        };

        let rsp = on_team_select(&mut harness.world, &ctx, req(FLOOR_1, Vec::new()));

        assert_eq!(rsp.retcode, Retcode::TOWER_TEAM_NUM_ERROR.0);
    }
}
