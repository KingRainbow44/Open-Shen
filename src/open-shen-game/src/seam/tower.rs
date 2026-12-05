//! The tower glue: `TowerEnterLevelReq`, buff and surrender executors, a refused entry, the settle,
//! and the mirror avatar values on the real avatars.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_feature_tower::mirror::{AvatarState, OverworldAvatars};
use open_shen_feature_tower::progress::{
    self, EnterTowerLevel, SelectTowerBuff, SurrenderTowerLevel, TowerProgress, on_enter_failed,
};
use open_shen_feature_tower::record::{FightPair, FightStatistic, TowerRecords};
use open_shen_feature_tower::settle::{LevelOutcome, TowerSettle, on_dungeon_settled};
use open_shen_feature_tower::{StarMask, TowerScheduleId};
use open_shen_player_core::avatar;
use open_shen_player_core::team::lock;
use open_shen_proto::game::dungeon_settle_notify::Detail;
use open_shen_proto::game::{PropChangeReason, TowerEnterLevelReq, TowerEnterLevelRsp};
use open_shen_resources::TowerTables;
use open_shen_types::{Guid, LifeState, PointId, Retcode, SceneId, Uid};
use open_shen_world_ability::set_allow_use_skill;
use open_shen_world_combat::{
    BuffId, DieInfo, DungeonFightStatistic, EnergyGain, FightProps, HpReason, Life, ReviveHp,
    add_energy, revive, set_hp_ratio, set_life_state,
};
use open_shen_world_dungeon::{
    DungeonLeft, DungeonOutcome, DungeonSettled, StarCond, TowerEnterFailed, TowerLevelPlan,
    TowerOutcome, TowerRun, TowerTeamSetUp, dungeon_of, tower,
};
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::events::TransferFinished;
use tracing::{debug, warn};

pub(super) fn register(r: &mut Registrar) {
    r.on_request(tower_enter_level);
    r.on_intent(select_tower_buff);
    r.on_intent(surrender_tower_level);
    r.on_event(tower_enter_failed);
    r.on_event(tower_team_set_up);
    r.on_event(dungeon_left);
    r.on_event(tower_arrived);
    r.on_player(PlayerPhase::Leaving, put_back_overworld);
}

/// Runtime only, on the player: the seam put the tower team on through the quest team lock.
#[derive(Component)]
struct TowerTeamLocked;

/// 050's plan from 070's intent; a buff with no `TowerBuffExcelConfigData` row is dropped.
fn level_plan(
    tables: &TowerTables,
    intent: &EnterTowerLevel,
    schedule: Option<TowerScheduleId>,
    entry_point: Option<(SceneId, PointId)>,
) -> TowerLevelPlan {
    let stars = tables
        .levels
        .get(intent.level_id)
        .map(|level| level.conds.iter().map(StarCond::from_row).collect())
        .unwrap_or_default();
    let buffs = intent
        .buffs
        .iter()
        .filter_map(|buff| tables.buffs.get(buff.0))
        .map(|row| BuffId(row.buff_id))
        .collect();
    let monthly_level_config_id = schedule
        .and_then(|id| tables.schedules.get(id.0))
        .map_or(0, |row| row.monthly_level_config_id);
    let floor_level_config_id = tables
        .floors
        .get(intent.floor.0)
        .map_or(0, |row| row.floor_level_config_id);

    TowerLevelPlan {
        attempt: intent.attempt,
        dungeon_id: intent.dungeon_id,
        floor_id: intent.floor.0,
        level_index: intent.level_index,
        entry_point,
        buffs,
        stars,
        monster_level: intent.monster_level,
        teams: intent.teams.clone(),
        monthly_level_config_id,
        floor_level_config_id,
    }
}

pub(super) fn in_tower_level(world: &World, player: Entity) -> bool {
    dungeon_of(world, player).is_some_and(|scene| world.get::<TowerRun>(scene).is_some())
}

/// From the spire, the request's point in the player's scene; from a level, none, 050 keeps it.
fn entry_point(world: &World, player: Entity, point_id: u32) -> Option<(SceneId, PointId)> {
    if in_tower_level(world, player) || point_id == 0 {
        return None;
    }
    let presence = world.get::<ScenePresence>(player)?;
    Some((presence.scene_id, PointId(point_id)))
}

/// Official `enterTowerLevelDungeon`: 070's checks, then 050's entry, whose refusal is the Rsp's.
fn tower_enter_level(
    world: &mut World,
    ctx: &HandlerCtx,
    req: TowerEnterLevelReq,
) -> TowerEnterLevelRsp {
    let entered = progress::enter_level(world, ctx.player, req.enter_point_id)
        .and_then(|(rsp, intent)| enter_tower_level(world, ctx.player, &intent).map(|()| rsp));
    entered.unwrap_or_else(|retcode| TowerEnterLevelRsp {
        retcode: retcode.0,
        ..TowerEnterLevelRsp::default()
    })
}

/// The first chosen team leads into the level with the run's values; the real ones are kept.
fn enter_tower_level(
    world: &mut World,
    player: Entity,
    intent: &EnterTowerLevel,
) -> Result<(), Retcode> {
    let entry_point = entry_point(world, player, intent.enter_point_id);
    let data = world.resource::<GameData>().0.clone();
    let schedule = world
        .get::<TowerRecords>(player)
        .and_then(|records| records.schedule);
    let plan = level_plan(data.tower(), intent, schedule, entry_point);

    let guids = intent.avatars.iter().map(|(guid, _)| *guid);
    let overworld = read_avatars(world, player, guids);

    let team = intent.teams.first().cloned().unwrap_or_default();
    lock_team(world, player, intent.uid, &team);
    tower::enter_level(world, player, plan).map_err(|error| {
        debug!(
            "{} cannot enter tower level {}: {error}",
            intent.uid, intent.level_id
        );
        error.retcode()
    })?;

    world
        .entity_mut(player)
        .entry::<OverworldAvatars>()
        .or_default()
        .into_mut()
        .keep(overworld);
    for (guid, state) in &intent.avatars {
        put_on(world, player, *guid, *state);
    }

    // Official sets team 1 only after `enterDungeon`, so a refused entry keeps the live half.
    progress::set_up_team(world, player, intent.attempt, 1);

    Ok(())
}

/// The avatars' values now; a guid that is not one of the player's avatars is left out.
fn read_avatars(
    world: &World,
    player: Entity,
    guids: impl IntoIterator<Item = Guid>,
) -> BTreeMap<Guid, AvatarState> {
    guids
        .into_iter()
        .filter_map(|guid| Some((guid, read_avatar(world, player, guid)?)))
        .collect()
}

fn read_avatar(world: &World, player: Entity, guid: Guid) -> Option<AvatarState> {
    let avatar = avatar::by_guid(world, player, guid)?;
    let props = world.get::<FightProps>(avatar)?;
    let alive = world
        .get::<Life>(avatar)
        .is_some_and(|life| life.state == LifeState::Alive);
    let energy = props.energy().map(|(_, cur, max)| (cur, max));

    Some(AvatarState::read(
        props.cur_hp(),
        props.max_hp(),
        alive,
        energy,
    ))
}

/// Official `resetMirrorAvatarCurProp`: energy, then HP with a revive or a death by it.
fn put_on(world: &mut World, player: Entity, guid: Guid, state: AvatarState) {
    let Some(avatar) = avatar::by_guid(world, player, guid) else {
        return;
    };
    let Some(props) = world.get::<FightProps>(avatar) else {
        return;
    };
    let (max_hp, energy) = (props.max_hp(), props.energy());
    let alive = world
        .get::<Life>(avatar)
        .is_some_and(|life| life.state == LifeState::Alive);

    if let Some((_, cur, max)) = energy {
        let delta = state.energy_at(max) - cur;
        if delta.abs() > f32::EPSILON {
            let gain = EnergyGain::Flat(delta);
            add_energy(world, avatar, gain, PropChangeReason::NONE, &[]);
        }
    }

    let changed = match (alive, state.alive_at(max_hp)) {
        (true, true) => {
            set_hp_ratio(world, avatar, state.hp);
            Ok(())
        }
        (false, true) => revive(
            world,
            avatar,
            ReviveHp::Ratio(state.hp),
            HpReason::AddRevive,
        ),
        (true, false) => set_life_state(world, avatar, LifeState::Dead, DieInfo::default()),
        (false, false) => Ok(()),
    };
    if let Err(error) = changed {
        debug!("tower avatar {guid:?} keeps its life state: {error}");
    }
}

/// The real values kept at the entry go back on; nothing while none are kept.
fn put_back_overworld(world: &mut World, player: Entity) {
    let Some(mut kept) = world.get_mut::<OverworldAvatars>(player) else {
        return;
    };
    if kept.0.is_empty() {
        return;
    }

    let overworld = kept.take();
    for (guid, state) in overworld {
        put_on(world, player, guid, state);
    }
}

/// A relog or crash leaves a level without `DungeonLeft`; the next arrival outside one restores.
fn tower_arrived(world: &mut World, finished: &TransferFinished) {
    let Some(player) = world.resource::<PlayerIndex>().get(finished.uid) else {
        return;
    };
    if !in_tower_level(world, player) {
        progress::leave_finished_floor(world, player);
        unlock_team(world, player);
        put_back_overworld(world, player);
    }
}

/// A quest lock already held is left alone, as at entry; false when the team was not locked.
fn lock_team(world: &mut World, player: Entity, uid: Uid, team: &[Guid]) -> bool {
    let ours = world.get::<TowerTeamLocked>(player).is_some();
    if !ours && lock::is_locked(world, player) {
        return false;
    }
    match lock::lock_guids(world, player, team) {
        Ok(()) => {
            world.entity_mut(player).insert(TowerTeamLocked);
            true
        }
        Err(retcode) => {
            warn!("{uid} keeps their own team in the tower: {retcode:?}");
            false
        }
    }
}

/// 050's `set_up_team` chose the next tower team; a team already on the field is kept.
fn tower_team_set_up(world: &mut World, set_up: &TowerTeamSetUp) {
    let Some(player) = world.resource::<PlayerIndex>().get(set_up.uid) else {
        return;
    };
    let fielded = lock::locked_guids(world, player) == Some(set_up.guids.as_slice());
    if fielded || !lock_team(world, player, set_up.uid, &set_up.guids) {
        tower::keep_team(world, player);
    } else if let Err(error) = tower::field_team(world, player) {
        warn!(
            "{} takes the next tower team where they stand: {error}",
            set_up.uid
        );
    }

    // Official `forceSetUpTowerTeam`; the level's script calls `SetIsAllowUseSkill(1)` later.
    set_allow_use_skill(world, player, false);

    let half = dungeon_of(world, player)
        .and_then(|scene| world.get::<TowerRun>(scene))
        .map(|run| (run.attempt, run.team));
    if let Some((attempt, tower_team)) = half {
        progress::set_up_team(world, player, attempt, tower_team);
    }
}

fn select_tower_buff(world: &mut World, intent: SelectTowerBuff) {
    let Some(player) = world.resource::<PlayerIndex>().get(intent.uid) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.tower().buffs.get(intent.buff.0) else {
        return;
    };
    let lasting = row.lasting_type != progress::LASTING_IMMEDIATE;
    if let Err(error) = tower::add_buff(world, player, BuffId(row.buff_id), lasting) {
        debug!(
            "{} tower buff {:?} not added: {error}",
            intent.uid, intent.buff
        );
    }
}

fn surrender_tower_level(world: &mut World, intent: SurrenderTowerLevel) {
    let Some(player) = world.resource::<PlayerIndex>().get(intent.uid) else {
        return;
    };
    if let Err(error) = tower::surrender(world, player) {
        debug!("{} surrenders outside a tower level: {error}", intent.uid);
    }
}

fn tower_enter_failed(world: &mut World, failed: &TowerEnterFailed) {
    let Some(player) = world.resource::<PlayerIndex>().get(failed.uid) else {
        return;
    };
    on_enter_failed(world, player, failed.attempt, failed.live);
    // A live level keeps its team; one still standing in a settled level unlocks on leaving.
    if failed.live.is_none() && dungeon_of(world, player).is_none() {
        unlock_team(world, player);
    }
}

fn dungeon_left(world: &mut World, left: &DungeonLeft) {
    if let Some(player) = world.resource::<PlayerIndex>().get(left.uid) {
        unlock_team(world, player);
        put_back_overworld(world, player);
    }
}

fn unlock_team(world: &mut World, player: Entity) {
    if world.entity_mut(player).take::<TowerTeamLocked>().is_some() {
        lock::unlock(world, player);
    }
}

/// 070's half of `TowerSettle`; a fail ignores the stars and the avatars.
fn tower_settle(
    outcome: DungeonOutcome,
    tower: &TowerOutcome,
    avatars: BTreeMap<Guid, AvatarState>,
) -> TowerSettle {
    let outcome = match outcome {
        DungeonOutcome::Success => LevelOutcome::Success,
        DungeonOutcome::Fail(_) => LevelOutcome::Fail,
        DungeonOutcome::Cancel => LevelOutcome::Cancel,
    };
    let bits = tower
        .finished_conds
        .iter()
        .filter(|index| (1..=8).contains(*index))
        .fold(0, |bits, index| bits | 1 << (index - 1));
    TowerSettle {
        attempt: tower.attempt,
        outcome,
        stars: StarMask(bits),
        avatars,
        hurt: tower.hurt,
        hurt_gadgets: tower.hurt_gadgets.clone(),
        fight: level_fight(&tower.fight),
    }
}

/// 050's statistic as 070 keeps it: damage taken truncated per avatar, as official.
fn level_fight(fight: &DungeonFightStatistic) -> FightStatistic {
    let (avatar, value) = fight.highest_hit;
    let damage_taken = fight.damage_taken.iter();
    FightStatistic {
        kills: fight.kills.clone(),
        highest_hit: FightPair { avatar, value },
        damage_taken: damage_taken
            .map(|(&avatar, &damage)| (avatar, damage as u32))
            .collect(),
        normal_skills: fight.normal_skills.clone(),
        bursts: fight.bursts.clone(),
        ..FightStatistic::default()
    }
}

/// Official `onDungeonSettle` fills the settle notify's tower part; `None` off a tower level.
pub(super) fn settle_detail(world: &mut World, settled: &DungeonSettled) -> Option<Detail> {
    let outcome = tower::settled_outcome(world, settled.scene)?;
    let player = world.resource::<PlayerIndex>().get(outcome.uid)?;

    let run = world.get::<TowerProgress>(player);
    let guids = run.map(|run| run.teams.concat()).unwrap_or_default();
    let avatars = read_avatars(world, player, guids);

    let settle = tower_settle(settled.result.outcome, &outcome, avatars);
    let notify = on_dungeon_settled(world, player, &settle);

    Some(Detail::TowerLevelEndNotify(notify))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use open_shen_feature_tower::{TowerBuffId, TowerFloorId};
    use open_shen_resources::{
        Table, TowerBuffRow, TowerCond, TowerFloorRow, TowerLevelRow, TowerScheduleRow,
    };
    use open_shen_types::{AvatarId, DungeonId, GadgetId};
    use open_shen_world_dungeon::FailReason;
    use open_shen_world_group::challenge::ChallengeIndex;

    use super::*;

    fn tables() -> TowerTables {
        let left_time = TowerCond {
            tower_cond_type: "TOWER_COND_CHALLENGE_LEFT_TIME_MORE_THAN".to_owned(),
            argument_list: vec![1, 90],
            argument_list_upper: vec![1, 90],
        };
        let level = TowerLevelRow {
            level_id: 101,
            conds: vec![left_time],
            ..TowerLevelRow::default()
        };
        let buff = TowerBuffRow {
            tower_buff_id: 4,
            buff_id: 701_004,
            lasting_type: "TOWER_BUFF_LASTING_LEVEL".to_owned(),
        };
        let schedule = TowerScheduleRow {
            schedule_id: 126,
            monthly_level_config_id: 2209,
            ..TowerScheduleRow::default()
        };
        let floor = TowerFloorRow {
            floor_id: 1001,
            floor_level_config_id: 1313,
            ..TowerFloorRow::default()
        };
        TowerTables {
            schedules: Table::from_rows("schedules", vec![schedule]).unwrap(),
            floors: Table::from_rows("floors", vec![floor]).unwrap(),
            levels: Table::from_rows("levels", vec![level]).unwrap(),
            buffs: Table::from_rows("buffs", vec![buff]).unwrap(),
            ..TowerTables::default()
        }
    }

    fn intent() -> EnterTowerLevel {
        EnterTowerLevel {
            uid: Uid(1),
            attempt: 3,
            floor: TowerFloorId(1001),
            level_index: 1,
            level_id: 101,
            dungeon_id: DungeonId(3310),
            enter_point_id: 0,
            teams: vec![vec![Guid(7)], vec![Guid(8)]],
            buffs: vec![TowerBuffId(4), TowerBuffId(99)],
            monster_level: 24,
            avatars: Vec::new(),
        }
    }

    #[test]
    fn the_level_plan_takes_the_level_conds_and_the_buff_rows() {
        let plan = level_plan(&tables(), &intent(), None, None);

        assert_eq!(plan.buffs, [BuffId(701_004)]);
        let left_time = StarCond::LeftTime {
            lower: ChallengeIndex(1),
            upper: ChallengeIndex(1),
            seconds: 90,
        };
        assert_eq!(plan.stars, [left_time]);
        assert_eq!((plan.attempt, plan.monster_level), (3, 24));
        assert_eq!((plan.floor_id, plan.dungeon_id), (1001, DungeonId(3310)));
        assert_eq!(plan.teams, [vec![Guid(7)], vec![Guid(8)]]);
    }

    #[test]
    fn the_level_plan_takes_the_schedule_s_and_the_floor_s_level_config_ids() {
        let schedule = Some(TowerScheduleId(126));

        let plan = level_plan(&tables(), &intent(), schedule, None);
        let unscheduled = level_plan(&tables(), &intent(), None, None);

        let ids =
            |plan: &TowerLevelPlan| (plan.monthly_level_config_id, plan.floor_level_config_id);
        assert_eq!(ids(&plan), (2209, 1313));
        assert_eq!(ids(&unscheduled), (0, 1313));
    }

    #[test]
    fn tower_settle_is_built_from_the_outcome_and_the_met_conditions() {
        let outcome = TowerOutcome {
            uid: Uid(1),
            attempt: 3,
            finished_conds: vec![1, 3],
            hurt: true,
            hurt_gadgets: BTreeSet::from([GadgetId(70350035)]),
            fight: DungeonFightStatistic::default(),
        };

        let passed = tower_settle(DungeonOutcome::Success, &outcome, BTreeMap::new());
        let failed = tower_settle(
            DungeonOutcome::Fail(FailReason::TimeOut),
            &outcome,
            BTreeMap::new(),
        );

        assert_eq!(passed.stars, StarMask(0b101));
        assert_eq!((passed.attempt, passed.outcome), (3, LevelOutcome::Success));
        assert_eq!(failed.outcome, LevelOutcome::Fail);
        assert!(passed.hurt);
        assert_eq!(passed.hurt_gadgets, outcome.hurt_gadgets);
    }

    #[test]
    fn the_level_fight_truncates_the_damage_taken_per_avatar() {
        let keqing = AvatarId(10000042);
        let bennett = AvatarId(10000032);
        let fight = DungeonFightStatistic {
            kills: BTreeMap::from([(keqing, 4)]),
            highest_hit: (bennett, 9_120),
            damage_taken: BTreeMap::from([(keqing, 120.9), (bennett, 80.2)]),
            normal_skills: BTreeMap::from([(keqing, 3)]),
            bursts: BTreeMap::from([(bennett, 1)]),
        };

        let level = level_fight(&fight);

        let expected = FightStatistic {
            kills: BTreeMap::from([(keqing, 4)]),
            highest_hit: FightPair {
                avatar: bennett,
                value: 9_120,
            },
            damage_taken: BTreeMap::from([(keqing, 120), (bennett, 80)]),
            normal_skills: BTreeMap::from([(keqing, 3)]),
            bursts: BTreeMap::from([(bennett, 1)]),
            ..FightStatistic::default()
        };
        assert_eq!(level, expected);
    }
}
