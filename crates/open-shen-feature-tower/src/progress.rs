//! `TowerProgress`, the official `cur_level_record`: the chosen teams and the level to fight.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    TowerBuffSelectReq, TowerBuffSelectRsp, TowerEnterLevelRsp, TowerSurrenderReq,
    TowerSurrenderRsp,
};
use open_shen_resources::{TowerLevelRow, TowerTables};
use open_shen_types::{DungeonId, Guid, Retcode, Uid, UnixMillis};

use crate::mirror::{self, AvatarState};
use crate::record::TowerRecords;
use crate::{TowerBuffId, TowerFloorId, handlers, schedule, team};

const LASTING_FLOOR: &str = "TOWER_BUFF_LASTING_FLOOR";
pub const LASTING_IMMEDIATE: &str = "TOWER_BUFF_LASTING_IMMEDIATE";

#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct TowerProgress {
    pub floor: Option<TowerFloorId>,
    /// The next level to fight, 1 to 3; once the floor is finished, the last one passed.
    pub level_index: u32,
    /// One team per half, in tower team id order.
    pub teams: Vec<Vec<Guid>>,
    /// Picks that last the floor, carried from the levels already passed.
    pub buffs: Vec<TowerBuffId>,
    pub state: RunState,
    /// A rollover found the run inside a level on a schedule floor; it resets once out of it.
    pub reset_pending: bool,
    /// Official `mirror_avatar_prop_map`: values at the next level's start; missing is full.
    pub mirror: BTreeMap<Guid, AvatarState>,
    /// Runtime only: the last accepted `TowerTeamSelectReq`.
    pub last_team_select: UnixMillis,
    /// Runtime only: the entry 050 runs, 0 for none; a settle of another one is stale.
    pub attempt: u32,
    /// Runtime only: official `cur_tower_buff_id`, cleared on every entry, a retry included.
    pub level_buff: Option<TowerBuffId>,
    /// Runtime only: official `cur_tower_team_id`, 1 from every accepted entry to the half change.
    pub tower_team: u32,
}

impl TowerProgress {
    /// Official `is_upper_part`: team 1's half, and the run before any entry.
    pub fn is_upper_part(&self) -> bool {
        self.tower_team <= 1
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RunState {
    #[default]
    Idle,
    TeamsChosen,
    InLevel,
    /// Official `is_floor_finished`: the last level passed, kept until its level is left.
    FloorFinished,
}

/// Runtime only: the last attempt number handed out, which no reset takes back.
#[derive(Component, Clone, Copy, Debug, Default)]
struct Attempts(u32);

/// 032 builds 050's `TowerLevelPlan` from it and calls `enter_level` before it answers.
#[derive(Clone, Debug, PartialEq)]
pub struct EnterTowerLevel {
    pub uid: Uid,
    pub attempt: u32,
    pub floor: TowerFloorId,
    pub level_index: u32,
    pub level_id: u32,
    pub dungeon_id: DungeonId,
    pub enter_point_id: u32,
    pub teams: Vec<Vec<Guid>>,
    /// Carried floor buffs plus this level's pick.
    pub buffs: Vec<TowerBuffId>,
    pub monster_level: u32,
    /// Each team avatar's values at the level start, for 032 to put on the real avatars.
    pub avatars: Vec<(Guid, AvatarState)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SurrenderTowerLevel {
    pub uid: Uid,
}

impl Intent for SurrenderTowerLevel {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectTowerBuff {
    pub uid: Uid,
    pub buff: TowerBuffId,
}

impl Intent for SelectTowerBuff {}

/// Official `getRandomLevelBuffs`: one weighted pick from each `id:weight` list.
pub fn roll_offers(rng: &mut WorldRng, lists: &[String]) -> Vec<TowerBuffId> {
    lists
        .iter()
        .filter_map(|list| {
            let pairs: Option<Vec<(TowerBuffId, u32)>> = list.split(',').map(pair).collect();
            rng.pick_weighted(&pairs?).copied()
        })
        .collect()
}

fn pair(text: &str) -> Option<(TowerBuffId, u32)> {
    let (id, weight) = text.trim().split_once(':')?;
    Some((TowerBuffId(id.parse().ok()?), weight.parse().ok()?))
}

fn lasting(tables: &TowerTables, buff: TowerBuffId) -> Option<&str> {
    let row = tables.buffs.get(buff.0)?;
    Some(row.lasting_type.as_str())
}

/// Official `getCurrentTowerBuffs`: the carried buffs and this level's pick unless immediate.
pub fn applied_buffs(tables: &TowerTables, run: &TowerProgress) -> Vec<TowerBuffId> {
    let picked = run
        .level_buff
        .filter(|buff| lasting(tables, *buff) != Some(LASTING_IMMEDIATE));
    run.buffs.iter().copied().chain(picked).collect()
}

/// After a passed level: a pick lasting the floor is carried, the next level rolls its own.
pub(crate) fn next_level(tables: &TowerTables, run: &mut TowerProgress) {
    if let Some(buff) = run.level_buff.take()
        && lasting(tables, buff) == Some(LASTING_FLOOR)
    {
        run.buffs.push(buff);
    }
    run.level_index += 1;
}

/// Official `getRandomLevelBuffs`: the level's offers rolled today, else a roll kept for the day.
fn level_offers(world: &mut World, player: Entity, level: &TowerLevelRow) -> Vec<TowerBuffId> {
    let cached = world
        .get::<TowerRecords>(player)
        .and_then(|records| records.daily_offers.levels.get(&level.level_id).cloned());
    if let Some(offers) = cached {
        return offers;
    }

    let lists = &level.tower_buff_config_str_list;
    let offers = roll_offers(&mut world.resource_mut::<WorldRng>(), lists);
    let mut entity = world.entity_mut(player);
    let mut records = entity.entry::<TowerRecords>().or_default().into_mut();
    records
        .daily_offers
        .levels
        .insert(level.level_id, offers.clone());

    offers
}

/// Whether `buff` is among the offers the run's current level rolled today.
fn is_offered(
    world: &World,
    player: Entity,
    tables: &TowerTables,
    run: &TowerProgress,
    buff: TowerBuffId,
) -> bool {
    let level = run
        .floor
        .and_then(|floor| tables.floors.get(floor.0))
        .and_then(|row| schedule::level_row(tables, row.level_group_id, run.level_index));
    let Some(level) = level else {
        return false;
    };

    let records = world.get::<TowerRecords>(player);
    let offers = records.and_then(|records| records.daily_offers.levels.get(&level.level_id));

    offers.is_some_and(|offers| offers.contains(&buff))
}

/// Official `enterTowerLevelDungeon`'s checks; 032 answers the request and runs 050's entry.
pub fn enter_level(
    world: &mut World,
    player: Entity,
    enter_point_id: u32,
) -> Result<(TowerEnterLevelRsp, EnterTowerLevel), Retcode> {
    let uid = world.get::<PlayerUid>(player).ok_or(Retcode::FAIL)?.0;
    if world.resource::<WorldOwner>().uid != uid {
        return Err(Retcode::NOT_IN_SELF_SCENE);
    }
    let mut run = world
        .get::<TowerProgress>(player)
        .cloned()
        .unwrap_or_default();
    let floor = run.floor.ok_or(Retcode::TOWER_NOT_RECORD)?;
    if matches!(run.state, RunState::Idle | RunState::FloorFinished) || run.reset_pending {
        return Err(Retcode::TOWER_NOT_RECORD);
    }
    let data = world.resource::<GameData>().0.clone();
    let tables = data.tower();
    let floor_row = tables.floors.get(floor.0).ok_or(Retcode::FAIL)?;
    let level = schedule::level_row(tables, floor_row.level_group_id, run.level_index)
        .ok_or(Retcode::FAIL)?;

    let offers = level_offers(world, player, level);
    let mut entity = world.entity_mut(player);
    let mut attempts = entity.entry::<Attempts>().or_default().into_mut();
    attempts.0 += 1;
    run.attempt = attempts.0;
    run.state = RunState::InLevel;
    run.level_buff = None;
    let enter = EnterTowerLevel {
        uid,
        attempt: run.attempt,
        floor,
        level_index: run.level_index,
        level_id: level.level_id,
        dungeon_id: level.dungeon_id,
        enter_point_id,
        teams: run.teams.clone(),
        buffs: applied_buffs(tables, &run),
        monster_level: level.monster_level,
        avatars: mirror::level_start(&run),
    };
    let rsp = TowerEnterLevelRsp {
        tower_buff_id_list: offers.iter().map(|buff| buff.0).collect(),
        floor_id: floor.0,
        level_index: run.level_index,
        ..TowerEnterLevelRsp::default()
    };

    world.entity_mut(player).insert(run);
    Ok((rsp, enter))
}

/// Official `selectTowerBuff`.
pub fn select_buff(world: &mut World, player: Entity, buff: TowerBuffId) -> Result<(), Retcode> {
    let uid = world.get::<PlayerUid>(player).ok_or(Retcode::FAIL)?.0;
    let mut run = world
        .get::<TowerProgress>(player)
        .cloned()
        .unwrap_or_default();
    if run.state != RunState::InLevel {
        return Err(Retcode::NOT_IN_TOWER_LEVEL);
    }
    if run.floor.is_none() {
        return Err(Retcode::TOWER_NOT_RECORD);
    }
    if run.level_buff.is_some() {
        return Err(Retcode::ALREADY_HAS_TOWER_BUFF);
    }
    let data = world.resource::<GameData>().0.clone();
    let tables = data.tower();
    if !is_offered(world, player, tables, &run, buff) {
        return Err(Retcode::FAIL);
    }
    if !tables.buffs.contains(buff.0) {
        return Err(Retcode::NOT_FOUND_CONFIG);
    }

    run.level_buff = Some(buff);
    world.entity_mut(player).insert(run);
    request(world, SelectTowerBuff { uid, buff });
    Ok(())
}

/// Official `surrenderTowerProgress`: a running level settles as a cancel, the run resets.
pub fn surrender(world: &mut World, player: Entity) {
    let in_level = world
        .get::<TowerProgress>(player)
        .is_some_and(|run| run.state == RunState::InLevel);
    if in_level && let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) {
        request(world, SurrenderTowerLevel { uid });
    }

    team::reset_run(world, player);
    handlers::notify_cur_level(world, player);
}

/// Official `onPostEnterSceneEvent` outside the level: a finished floor's run ends, unnotified.
pub fn leave_finished_floor(world: &mut World, player: Entity) {
    let finished = world
        .get::<TowerProgress>(player)
        .is_some_and(|run| run.state == RunState::FloorFinished);
    if finished {
        team::reset_run(world, player);
    }
}

/// 050 fielded `tower_team` in `attempt`: team 1 at the entry, then `forceSetUpTowerTeam`'s.
pub fn set_up_team(world: &mut World, player: Entity, attempt: u32, tower_team: u32) {
    let Some(mut run) = world.get_mut::<TowerProgress>(player) else {
        return;
    };
    let chosen = tower_team
        .checked_sub(1)
        .is_some_and(|index| (index as usize) < run.teams.len());
    if run.attempt == attempt && run.state == RunState::InLevel && chosen {
        run.tower_team = tower_team;
    }
}

/// 050 could not run the attempt; it goes back to the `live` level, else to the chosen teams.
pub fn on_enter_failed(world: &mut World, player: Entity, attempt: u32, live: Option<u32>) {
    let Some(mut run) = world.get_mut::<TowerProgress>(player) else {
        return;
    };
    if run.attempt != attempt || run.state != RunState::InLevel {
        return;
    }
    match live {
        Some(live) => run.attempt = live,
        None => run.state = RunState::TeamsChosen,
    }
}

pub(crate) fn on_buff_select(
    world: &mut World,
    ctx: &HandlerCtx,
    req: TowerBuffSelectReq,
) -> TowerBuffSelectRsp {
    let buff = TowerBuffId(req.tower_buff_id);
    let retcode = select_buff(world, ctx.player, buff)
        .err()
        .unwrap_or(Retcode::SUCC);
    TowerBuffSelectRsp {
        retcode: retcode.0,
        tower_buff_id: req.tower_buff_id,
        ..TowerBuffSelectRsp::default()
    }
}

pub(crate) fn on_surrender(
    world: &mut World,
    ctx: &HandlerCtx,
    _: TowerSurrenderReq,
) -> TowerSurrenderRsp {
    surrender(world, ctx.player);
    TowerSurrenderRsp::default()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use open_shen_proto::game::TowerCurLevelRecordChangeNotify;

    use super::*;
    use crate::StarMask;
    use crate::record::{FightStatistic, FloorRecord};
    use crate::settle::{LevelOutcome, TowerSettle, on_dungeon_settled};
    use crate::testing::*;

    #[test]
    fn each_offer_list_gives_one_weighted_pick() {
        let mut rng = WorldRng::from_seed(7);
        let lists = ["4:100,23:0".to_owned(), "25:0,28:5".to_owned()];

        let offers = roll_offers(&mut rng, &lists);

        assert_eq!(offers, [TowerBuffId(4), TowerBuffId(28)]);
    }

    #[test]
    fn an_offer_list_that_does_not_parse_offers_nothing() {
        let mut rng = WorldRng::from_seed(7);
        let lists = ["four".to_owned(), "6:100".to_owned()];

        assert_eq!(roll_offers(&mut rng, &lists), [TowerBuffId(6)]);
    }

    #[test]
    fn an_immediate_pick_is_not_applied_again() {
        let tables = tower_tables();
        let run = |level_buff| TowerProgress {
            buffs: vec![FLOOR_BUFF],
            level_buff: Some(level_buff),
            ..TowerProgress::default()
        };

        let level = applied_buffs(&tables, &run(LEVEL_BUFF));
        let immediate = applied_buffs(&tables, &run(IMMEDIATE_BUFF));

        assert_eq!(level, [FLOOR_BUFF, LEVEL_BUFF]);
        assert_eq!(immediate, [FLOOR_BUFF]);
    }

    fn run(harness: &Harness) -> TowerProgress {
        harness
            .world
            .get::<TowerProgress>(harness.player)
            .cloned()
            .unwrap_or_default()
    }

    #[test]
    fn entering_answers_the_offers_and_the_level_to_enter() {
        let mut harness = Harness::new();
        harness.choose_teams(FLOOR_1);

        let (rsp, entered) = enter_level(&mut harness.world, harness.player, 7).unwrap();

        assert_eq!(
            (rsp.floor_id, rsp.level_index, rsp.tower_buff_id_list),
            (FLOOR_1, 1, vec![FLOOR_BUFF.0, LEVEL_BUFF.0])
        );
        assert_eq!((entered.uid, entered.attempt), (UID, 1));
        assert_eq!(entered.dungeon_id, DungeonId(9101));
        assert_eq!((entered.level_id, entered.enter_point_id), (LEVEL_1, 7));
        assert_eq!(entered.monster_level, 21);
        assert_eq!(entered.teams, run(&harness).teams);
        assert_eq!(run(&harness).state, RunState::InLevel);
    }

    fn cache_offers(harness: &mut Harness, offers: Vec<TowerBuffId>) {
        let mut records = harness
            .world
            .get_mut::<TowerRecords>(harness.player)
            .unwrap();
        records.daily_offers.levels.insert(LEVEL_1, offers);
    }

    #[test]
    fn entering_keeps_the_offers_by_level_id() {
        let mut harness = Harness::new();
        harness.choose_teams(FLOOR_1);

        let (rsp, _) = enter_level(&mut harness.world, harness.player, 0).unwrap();

        let records = harness.world.get::<TowerRecords>(harness.player).unwrap();
        let cached = &records.daily_offers.levels;
        assert_eq!(cached.len(), 1);
        assert_eq!(cached[&LEVEL_1], [FLOOR_BUFF, LEVEL_BUFF]);
        assert_eq!(rsp.tower_buff_id_list, [FLOOR_BUFF.0, LEVEL_BUFF.0]);
    }

    #[test]
    fn a_new_team_select_the_same_day_offers_the_same_buffs() {
        let mut harness = Harness::new();
        cache_offers(&mut harness, vec![LEVEL_BUFF]);
        harness.choose_teams(FLOOR_1);
        let (first, _) = enter_level(&mut harness.world, harness.player, 0).unwrap();
        surrender(&mut harness.world, harness.player);
        harness.choose_teams(FLOOR_1);

        let (again, _) = enter_level(&mut harness.world, harness.player, 0).unwrap();

        assert_eq!(first.tower_buff_id_list, [LEVEL_BUFF.0]);
        assert_eq!(again.tower_buff_id_list, first.tower_buff_id_list);
    }

    #[test]
    fn a_pick_must_be_among_the_cached_offers() {
        let mut harness = Harness::new();
        cache_offers(&mut harness, vec![LEVEL_BUFF]);
        harness.choose_teams(FLOOR_1);
        let player = harness.player;
        enter_level(&mut harness.world, player, 0).unwrap();

        let not_cached = select_buff(&mut harness.world, player, FLOOR_BUFF);
        let cached = select_buff(&mut harness.world, player, LEVEL_BUFF);

        assert_eq!((not_cached, cached), (Err(Retcode::FAIL), Ok(())));
    }

    #[test]
    fn entering_needs_a_run() {
        let mut harness = Harness::new();

        let refused = enter_level(&mut harness.world, harness.player, 0);

        assert_eq!(refused.unwrap_err(), Retcode::TOWER_NOT_RECORD);
    }

    #[test]
    fn a_run_a_rollover_marked_cannot_enter() {
        let mut harness = Harness::new();
        harness.choose_teams(FLOOR_1);
        harness
            .world
            .get_mut::<TowerProgress>(harness.player)
            .unwrap()
            .reset_pending = true;

        let refused = enter_level(&mut harness.world, harness.player, 0);

        assert_eq!(refused.unwrap_err(), Retcode::TOWER_NOT_RECORD);
    }

    /// Teams on floor 1 with its last level passed.
    fn finish_floor(harness: &mut Harness) {
        harness.choose_teams(FLOOR_1);
        let mut run = harness
            .world
            .get_mut::<TowerProgress>(harness.player)
            .unwrap();
        (run.level_index, run.state) = (3, RunState::FloorFinished);
    }

    #[test]
    fn a_finished_floor_cannot_enter() {
        let mut harness = Harness::new();
        finish_floor(&mut harness);

        let refused = enter_level(&mut harness.world, harness.player, 0);

        assert_eq!(refused.unwrap_err(), Retcode::TOWER_NOT_RECORD);
    }

    #[test]
    fn leaving_a_finished_floor_ends_its_run_without_a_notify() {
        let mut harness = Harness::new();
        finish_floor(&mut harness);

        leave_finished_floor(&mut harness.world, harness.player);
        harness.settle();

        assert_eq!(run(&harness).floor, None);
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn leaving_keeps_a_run_whose_floor_is_not_finished() {
        let mut harness = Harness::new();
        harness.choose_teams(FLOOR_1);

        leave_finished_floor(&mut harness.world, harness.player);

        assert_eq!(run(&harness).state, RunState::TeamsChosen);
    }

    #[test]
    fn a_guest_world_refuses_the_entry() {
        let mut harness = Harness::new();
        harness.choose_teams(FLOOR_1);
        harness.world.resource_mut::<WorldOwner>().uid = Uid(2);

        let refused = enter_level(&mut harness.world, harness.player, 0);

        assert_eq!(refused.unwrap_err(), Retcode::NOT_IN_SELF_SCENE);
    }

    #[test]
    fn a_retry_keeps_the_offers_and_takes_a_new_attempt() {
        let mut harness = Harness::new();
        harness.choose_teams(FLOOR_1);
        let (first, first_entry) = enter_level(&mut harness.world, harness.player, 0).unwrap();

        let (again, again_entry) = enter_level(&mut harness.world, harness.player, 0).unwrap();

        assert_eq!(first.tower_buff_id_list, again.tower_buff_id_list);
        assert_eq!((first_entry.attempt, again_entry.attempt), (1, 2));
    }

    #[test]
    fn a_retry_drops_the_pick_and_takes_a_new_one() {
        let mut harness = Harness::new();
        harness.choose_teams(FLOOR_1);
        let player = harness.player;
        enter_level(&mut harness.world, player, 0).unwrap();
        select_buff(&mut harness.world, player, LEVEL_BUFF).unwrap();

        let (_, retry) = enter_level(&mut harness.world, player, 0).unwrap();
        let dropped = run(&harness).level_buff;
        let picked = select_buff(&mut harness.world, player, FLOOR_BUFF);

        assert_eq!(dropped, None);
        assert!(!retry.buffs.contains(&LEVEL_BUFF));
        assert_eq!(picked, Ok(()));
        assert_eq!(run(&harness).level_buff, Some(FLOOR_BUFF));
    }

    #[test]
    fn a_buff_is_picked_once_per_level_from_the_offers() {
        let mut harness = Harness::new();
        harness.choose_teams(FLOOR_1);
        let player = harness.player;
        let not_in_level = select_buff(&mut harness.world, player, FLOOR_BUFF);
        enter_level(&mut harness.world, player, 0).unwrap();

        let not_offered = select_buff(&mut harness.world, player, IMMEDIATE_BUFF);
        let picked = select_buff(&mut harness.world, player, LEVEL_BUFF);
        let again = select_buff(&mut harness.world, player, FLOOR_BUFF);
        harness.settle();

        assert_eq!(not_in_level, Err(Retcode::NOT_IN_TOWER_LEVEL));
        assert_eq!(not_offered, Err(Retcode::FAIL));
        assert_eq!(picked, Ok(()));
        assert_eq!(again, Err(Retcode::ALREADY_HAS_TOWER_BUFF));
        assert_eq!(run(&harness).level_buff, Some(LEVEL_BUFF));
        let selected = harness.pushed().selects;
        assert_eq!(
            selected,
            [SelectTowerBuff {
                uid: UID,
                buff: LEVEL_BUFF
            }]
        );
    }

    #[test]
    fn surrender_in_a_level_cancels_it_and_resets_the_run() {
        let mut harness = Harness::new();
        harness.choose_teams(FLOOR_1);
        enter_level(&mut harness.world, harness.player, 0).unwrap();
        harness.sent();

        surrender(&mut harness.world, harness.player);
        harness.settle();

        assert_eq!(
            harness.pushed().surrenders,
            [SurrenderTowerLevel { uid: UID }]
        );
        assert_eq!(run(&harness).floor, None);
        let notifies = harness.sent_of::<TowerCurLevelRecordChangeNotify>();
        assert!(notifies[0].cur_level_record.as_ref().unwrap().is_empty);
    }

    #[test]
    fn surrender_outside_a_level_only_resets_the_run() {
        let mut harness = Harness::new();
        harness.choose_teams(FLOOR_1);

        surrender(&mut harness.world, harness.player);
        harness.settle();

        assert!(harness.pushed().surrenders.is_empty());
        assert_eq!(run(&harness).floor, None);
    }

    #[test]
    fn a_failed_entry_goes_back_to_the_chosen_teams_unless_stale() {
        let mut harness = Harness::new();
        harness.choose_teams(FLOOR_1);
        let player = harness.player;
        enter_level(&mut harness.world, player, 0).unwrap();
        enter_level(&mut harness.world, player, 0).unwrap();

        on_enter_failed(&mut harness.world, player, 1, None);
        let stale = run(&harness).state;
        on_enter_failed(&mut harness.world, player, 2, None);

        assert_eq!(stale, RunState::InLevel);
        assert_eq!(run(&harness).state, RunState::TeamsChosen);
    }

    #[test]
    fn a_failed_entry_from_a_live_level_goes_back_to_that_level() {
        let mut harness = Harness::new();
        harness.choose_teams(FLOOR_1);
        let player = harness.player;
        enter_level(&mut harness.world, player, 0).unwrap();
        enter_level(&mut harness.world, player, 0).unwrap();

        on_enter_failed(&mut harness.world, player, 2, Some(1));
        let back = run(&harness);
        let settle = TowerSettle {
            attempt: 1,
            outcome: LevelOutcome::Success,
            stars: StarMask(0b1),
            avatars: BTreeMap::new(),
            hurt: false,
            hurt_gadgets: BTreeSet::new(),
            fight: FightStatistic::default(),
        };
        let notify = on_dungeon_settled(&mut harness.world, player, &settle);

        assert_eq!((back.state, back.attempt), (RunState::InLevel, 1));
        assert!(notify.is_success);
        assert_eq!(run(&harness).level_index, 2);
    }

    /// The seam's entry once 050 accepted it.
    fn enter_accepted(harness: &mut Harness) -> EnterTowerLevel {
        let (_, entered) = enter_level(&mut harness.world, harness.player, 0).unwrap();
        set_up_team(&mut harness.world, harness.player, entered.attempt, 1);
        entered
    }

    /// Floor 1 passed, then both teams chosen for floor 2 and its first level entered.
    fn in_two_team_level(harness: &mut Harness) -> u32 {
        let full = FloorRecord {
            levels: [1, 2, 3].map(|index| (index, StarMask(0b111))).into(),
            star_reward_progress: 0,
        };
        let mut records = harness
            .world
            .get_mut::<TowerRecords>(harness.player)
            .unwrap();
        records.floors.insert(TowerFloorId(FLOOR_1), full);
        harness.choose_teams(FLOOR_2);

        let entered = enter_accepted(harness);
        harness.settle();
        harness.sent();
        entered.attempt
    }

    fn settle(harness: &mut Harness, attempt: u32, outcome: LevelOutcome) {
        let settle = TowerSettle {
            attempt,
            outcome,
            stars: StarMask(0b1),
            avatars: BTreeMap::new(),
            hurt: false,
            hurt_gadgets: BTreeSet::new(),
            fight: FightStatistic::default(),
        };
        on_dungeon_settled(&mut harness.world, harness.player, &settle);
        harness.settle();
    }

    #[test]
    fn an_entry_starts_the_upper_half_and_team_2_flips_it() {
        let mut harness = Harness::new();
        let attempt = in_two_team_level(&mut harness);
        let entered = run(&harness);

        set_up_team(&mut harness.world, harness.player, attempt, 2);

        assert_eq!(entered.teams.len(), 2);
        assert!(entered.is_upper_part());
        assert!(!run(&harness).is_upper_part());
    }

    #[test]
    fn a_stale_attempt_or_an_unchosen_team_keeps_the_half() {
        let mut harness = Harness::new();
        let attempt = in_two_team_level(&mut harness);
        let player = harness.player;

        set_up_team(&mut harness.world, player, attempt + 1, 2);
        set_up_team(&mut harness.world, player, attempt, 0);
        set_up_team(&mut harness.world, player, attempt, 3);

        assert_eq!(run(&harness).tower_team, 1);
    }

    #[test]
    fn passing_the_lower_half_keeps_it_until_the_next_entry() {
        let mut harness = Harness::new();
        let attempt = in_two_team_level(&mut harness);
        let player = harness.player;
        set_up_team(&mut harness.world, player, attempt, 2);

        settle(&mut harness, attempt, LevelOutcome::Success);
        let passed = run(&harness);
        let notifies = harness.sent_of::<TowerCurLevelRecordChangeNotify>();
        enter_accepted(&mut harness);

        assert_eq!(passed.level_index, 2);
        assert!(!passed.is_upper_part());
        assert!(!notifies[0].cur_level_record.as_ref().unwrap().is_upper_part);
        assert!(run(&harness).is_upper_part());
    }

    #[test]
    fn a_fail_in_the_lower_half_retries_the_level_from_the_upper_half() {
        let mut harness = Harness::new();
        let attempt = in_two_team_level(&mut harness);
        let player = harness.player;
        set_up_team(&mut harness.world, player, attempt, 2);

        settle(&mut harness, attempt, LevelOutcome::Fail);
        let failed = run(&harness);
        let retry = enter_accepted(&mut harness);

        assert_eq!(
            (failed.state, failed.level_index),
            (RunState::TeamsChosen, 1)
        );
        assert_eq!(retry.level_index, 1);
        assert_eq!(retry.teams, failed.teams);
        assert!(run(&harness).is_upper_part());
    }

    #[test]
    fn a_refused_entry_from_the_lower_half_keeps_it() {
        let mut harness = Harness::new();
        let attempt = in_two_team_level(&mut harness);
        let player = harness.player;
        set_up_team(&mut harness.world, player, attempt, 2);

        let (_, refused) = enter_level(&mut harness.world, player, 0).unwrap();
        on_enter_failed(&mut harness.world, player, refused.attempt, Some(attempt));
        let back = run(&harness);

        assert_eq!((back.state, back.attempt), (RunState::InLevel, attempt));
        assert_eq!(back.tower_team, 2);
    }

    #[test]
    fn the_handlers_answer_with_the_retcodes() {
        let mut harness = Harness::new();

        let select: TowerBuffSelectRsp = harness.request(TowerBuffSelectReq {
            tower_buff_id: 4,
            ..TowerBuffSelectReq::default()
        });
        let surrender: TowerSurrenderRsp = harness.request(TowerSurrenderReq::default());

        assert_eq!(
            (select.retcode, select.tower_buff_id),
            (Retcode::NOT_IN_TOWER_LEVEL.0, 4)
        );
        assert_eq!(surrender.retcode, 0);
    }
}
