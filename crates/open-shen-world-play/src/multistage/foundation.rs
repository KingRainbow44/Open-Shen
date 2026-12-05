//! Official `FoundationComp` and the tower hooks of the chess and Irodori chess plays.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_lua::GadgetScript;
use open_shen_proto::game::{
    FoundationInfo, FoundationNotify, FoundationOpType, FoundationReq, FoundationRsp,
    FoundationStatus, SceneEntityInfo, scene_entity_info, scene_gadget_info,
};
use open_shen_resources::{
    IrodoriChessCardEffectRow, IrodoriChessCardEffectType, IrodoriChessCardTarget,
    IrodoriChessMapRow,
};
use open_shen_types::{ConfigId, EntityId, GadgetId, LifeState, Retcode, Uid, Vec3};
use open_shen_world_combat::{CreatureDied, HpOutcome, HpReason, Life, kill};
use open_shen_world_dungeon::DungeonScene;
use open_shen_world_gadget::gadget::Gadget;
use open_shen_world_gadget::interact::{INTERACT_REJECT_FALLBACK_M, InteractDistance};
use open_shen_world_gadget::platform::{Platform, rotate_by_speed_and_angle};
use open_shen_world_group::group::{FromGroup, Group, MemberKind};
use open_shen_world_group::remove_by_config;
use open_shen_world_group::spawn::{RemoveMode, SpawnSource, spawn_member_with_values};
use open_shen_world_scene::aoi::viewers_of;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::entity::Transform;
use open_shen_world_scene::ids::{InScene, entity_by_id};
use open_shen_world_scene::scene::players_in_scene;
use tracing::warn;

use super::MultistagePlay;
use super::chess::{self, ChessPlay};
use super::irodori_chess::{self, IrodoriChessPlay};

#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct Foundation {
    pub point_config_id: u32,
    /// The chess or Irodori chess play; none under a mechanicus play, which builds nothing.
    pub play: Option<Entity>,
    pub status: FoundationStatus,
    pub locked_by: Option<Uid>,
    /// The builder, the only uid the foundation answers once built.
    pub only_op_uid: Option<Uid>,
    pub tower_id: u32,
    pub gear: Option<Entity>,
    /// Official `last_rotate_scene_time_ms_`, kept through demolishes like official's.
    pub last_rotate_ms: u64,
}

/// The row a tower op reads, from either play's gear table.
struct Gear {
    gadget_id: u32,
    init_level: u32,
    enable_rotate: bool,
    cost: u32,
    refund: u32,
}

/// Speed in degrees a second, then the angle added to the tower's yaw.
const MECHANICUS_ROTATION_PARAM: &str = "CONST_VALUE_MECHANICUS_ROTATION_PARAM";

/// Official `MOD_REFUND_BY_COST`'s factor is in ten-thousandths.
const REFUND_FACTOR_SCALE: i32 = 10_000;

/// One request, for its check pass and then for real.
struct Op {
    uid: Uid,
    gadget: Entity,
    group: Entity,
    tower_id: u32,
    check_only: bool,
}

/// Official `FoundationComp`'s construction; one with a play tells its viewers.
pub fn attach(world: &mut World, gadget: Entity, point_config_id: u32, play: Option<Entity>) {
    let foundation = Foundation {
        point_config_id,
        play,
        status: FoundationStatus::INIT,
        locked_by: None,
        only_op_uid: None,
        tower_id: 0,
        gear: None,
        last_rotate_ms: 0,
    };
    world.entity_mut(gadget).insert(foundation);

    broadcast(world, gadget);
}

pub(crate) fn on_foundation_req(
    world: &mut World,
    ctx: &HandlerCtx,
    req: FoundationReq,
) -> FoundationRsp {
    let retcode = match operate(world, ctx, &req) {
        Ok(()) => Retcode::SUCC,
        Err(retcode) => retcode,
    };

    FoundationRsp {
        retcode: retcode.0,
        gadget_entity_id: req.gadget_entity_id,
        op_type: req.op_type,
        ..FoundationRsp::default()
    }
}

/// 039's `InfoHooks::entity`: official `toClient` fills nothing without a play.
pub(crate) fn foundation_content(world: &World, entity: Entity, info: &mut SceneEntityInfo) {
    let Some(foundation) = foundation_info(world, entity) else {
        return;
    };
    if let Some(scene_entity_info::Entity::Gadget(gadget)) = &mut info.entity {
        gadget.content = Some(scene_gadget_info::Content::FoundationInfo(foundation));
    }
}

/// Official `onFoundationReq`: its own checks, then `interactCheck` and `interact`.
fn operate(world: &mut World, ctx: &HandlerCtx, req: &FoundationReq) -> Result<(), Retcode> {
    let scene = world
        .get::<ScenePresence>(ctx.player)
        .ok_or(Retcode::FAIL)?
        .scene;
    let gadget = entity_by_id(world, scene, EntityId::from_raw(req.gadget_entity_id))
        .filter(|entity| world.get::<Gadget>(*entity).is_some())
        .ok_or(Retcode::ENTITY_NOT_EXIST)?;
    let avatar = world
        .get::<ActiveTeam>(ctx.player)
        .ok_or(Retcode::FAIL)?
        .current;
    let reach = world
        .get_resource::<InteractDistance>()
        .map_or(INTERACT_REJECT_FALLBACK_M, |distance| distance.reject_m);
    let (Some(from), Some(to)) = (position(world, avatar), position(world, gadget)) else {
        return Err(Retcode::FAIL);
    };
    if from.distance(to) > reach {
        return Err(Retcode::DISTANCE_LONG);
    }
    if world.get::<Foundation>(gadget).is_none() {
        return Err(Retcode::ENTITY_NOT_EXIST);
    }
    free_dead_gear(world, gadget);

    let mut op = Op {
        uid: ctx.uid,
        gadget,
        group: Entity::PLACEHOLDER,
        tower_id: req.building_id,
        check_only: true,
    };
    interact(world, &mut op, req.op_type)?;
    op.check_only = false;
    interact(world, &mut op, req.op_type)
}

fn position(world: &World, entity: Entity) -> Option<Vec3> {
    world
        .get::<Transform>(entity)
        .map(|transform| transform.pos)
}

/// Official `procInteract`; the real pass tells the viewers whatever it answers.
fn interact(world: &mut World, op: &mut Op, kind: FoundationOpType) -> Result<(), Retcode> {
    let held = world
        .get::<Foundation>(op.gadget)
        .cloned()
        .ok_or(Retcode::ENTITY_NOT_EXIST)?;
    let in_scene = scene_uids(world, op.gadget).contains(&op.uid);
    if !in_scene || held.only_op_uid.is_some_and(|only| only != op.uid) {
        return Err(Retcode::GADGET_FOUNDATION_UNAUTHORIZED);
    }
    match (kind, locker(world, op.gadget, &held)) {
        (FoundationOpType::LOCK, Some(_)) => return Err(Retcode::GADGET_FOUNDATION_DUPLICATE_LOCK),
        (FoundationOpType::LOCK, None) => {}
        (_, None) => return Err(Retcode::GADGET_FOUNDATION_NOT_LOCKED),
        (_, Some(locker)) if locker != op.uid => {
            return Err(Retcode::GADGET_FOUNDATION_LOCKED_BY_ANOTHER_PLAYER);
        }
        _ => {}
    }
    op.group = world
        .get::<FromGroup>(op.gadget)
        .map(|from| from.group)
        .ok_or(Retcode::GROUP_NOT_EXIST)?;

    let result = match kind {
        FoundationOpType::BUILD => build(world, op, &held),
        FoundationOpType::DEMOLITION => demolish(world, op, &held),
        FoundationOpType::REBUILD => rebuild(world, op, &held),
        FoundationOpType::ROTATE => rotate(world, op, &held),
        FoundationOpType::LOCK | FoundationOpType::UNLOCK => {
            if !op.check_only {
                let locker = (kind == FoundationOpType::LOCK).then_some(op.uid);
                update(world, op.gadget, |foundation| foundation.locked_by = locker);
            }
            Ok(())
        }
        _ => Err(Retcode::GADGET_FOUNDATION_OP_NOT_SUPPORTED),
    };

    if !op.check_only {
        broadcast(world, op.gadget);
    }
    result
}

/// Official `procBuild` over the play's `checkBuildTower`.
fn build(world: &mut World, op: &Op, held: &Foundation) -> Result<(), Retcode> {
    if held.status != FoundationStatus::INIT {
        return Err(Retcode::GADGET_FOUNDATION_NOT_IN_INIT_STATE);
    }
    let play = tower_play(world, held)?;
    let gear = gear(world, play, op.tower_id).ok_or(Retcode::NOT_FOUND_CONFIG)?;
    if banned(world, play, op.tower_id) {
        return Err(Retcode::NOT_FOUND_CONFIG);
    }
    if single_limit_reached(world, play, op.tower_id, &gear) {
        return Err(Retcode::GADGET_FOUNDATION_REACH_SINGLE_GEAR_LIMIT);
    }
    if count_towers(world, play, None) >= total_limit(world, play) {
        return Err(Retcode::GADGET_FOUNDATION_REACH_DUNGEON_GEAR_LIMIT);
    }
    if points(world, play, op.uid) < gear.cost {
        return Err(Retcode::GADGET_FOUNDATION_BILDING_POINT_NOT_ENOUGHT);
    }
    if op.check_only {
        return Ok(());
    }

    create_gear(world, op, play, &gear)
}

/// Official `procDemolish` over the play's `checkDemolishTower`.
fn demolish(world: &mut World, op: &Op, held: &Foundation) -> Result<(), Retcode> {
    if held.status != FoundationStatus::BUILT {
        return Err(Retcode::GADGET_FOUNDATION_NOT_IN_BUILT_STATE);
    }
    let play = tower_play(world, held)?;
    let gear = gear(world, play, held.tower_id).ok_or(Retcode::NOT_FOUND_CONFIG)?;
    if op.check_only {
        return Ok(());
    }

    demolish_gear(world, op, play, &gear)
}

/// Official `procRebuild` over the play's `checkRebuildTower`: the refund pays toward the cost.
fn rebuild(world: &mut World, op: &Op, held: &Foundation) -> Result<(), Retcode> {
    if held.status != FoundationStatus::BUILT {
        return Err(Retcode::GADGET_FOUNDATION_NOT_IN_BUILT_STATE);
    }
    let play = tower_play(world, held)?;
    let new = gear(world, play, op.tower_id).ok_or(Retcode::NOT_FOUND_CONFIG)?;
    let old = gear(world, play, held.tower_id).ok_or(Retcode::NOT_FOUND_CONFIG)?;
    if banned(world, play, op.tower_id) {
        return Err(Retcode::NOT_FOUND_CONFIG);
    }
    let other_gadget = new.gadget_id != old.gadget_id;
    if other_gadget && single_limit_reached(world, play, op.tower_id, &new) {
        return Err(Retcode::GADGET_FOUNDATION_REACH_SINGLE_GEAR_LIMIT);
    }
    if count_towers(world, play, None) > total_limit(world, play) {
        return Err(Retcode::GADGET_FOUNDATION_REACH_DUNGEON_GEAR_LIMIT);
    }
    let short = new.cost > old.refund && points(world, play, op.uid) < new.cost - old.refund;
    if short {
        return Err(Retcode::GADGET_FOUNDATION_BILDING_POINT_NOT_ENOUGHT);
    }
    if op.check_only {
        return Ok(());
    }

    demolish_gear(world, op, play, &old)?;
    create_gear(world, op, play, &new)
}

/// Official `procRotate` and `rotateBuildingGagdet`: one turn at a time, even on the check pass.
fn rotate(world: &mut World, op: &Op, held: &Foundation) -> Result<(), Retcode> {
    if held.status != FoundationStatus::BUILT {
        return Err(Retcode::GADGET_FOUNDATION_NOT_IN_BUILT_STATE);
    }
    let play = tower_play(world, held)?;
    let gear = gear(world, play, held.tower_id).ok_or(Retcode::NOT_FOUND_CONFIG)?;
    if !gear.enable_rotate {
        return Err(Retcode::GADGET_FOUNDATION_ROTAION_DISABLED);
    }
    let tower = live_gear(world, held)
        .filter(|tower| world.get::<Platform>(*tower).is_some())
        .ok_or(Retcode::FAIL)?;

    let (degrees_per_s, angle) = mechanicus_rotation(world);
    let turn_ms = if degrees_per_s == 0.0 {
        0.0
    } else {
        f64::from((angle / degrees_per_s).abs()) * 1000.0
    };
    let now = scene_time_ms(world, op.gadget);
    if held.last_rotate_ms as f64 + turn_ms > now as f64 {
        return Err(Retcode::GADGET_FOUNDATION_ROTATION_ON_GOING);
    }
    if op.check_only {
        return Ok(());
    }

    if let Err(error) = rotate_by_speed_and_angle(world, tower, degrees_per_s, angle) {
        warn!("foundation gear {tower} not turned: {error}");
        return Err(Retcode::FAIL);
    }
    update(world, op.gadget, |foundation| {
        foundation.last_rotate_ms = now
    });
    Ok(())
}

/// Official `getMechanicusRotation1Speed` and `getMechanicusRotation1Angle`; the slots are a guess.
fn mechanicus_rotation(world: &World) -> (f32, f32) {
    let consts = &world.resource::<GameData>().0.item().const_values;
    let slot = |index: usize| {
        consts
            .get(MECHANICUS_ROTATION_PARAM)
            .and_then(|slots| slots.get(index)?.parse().ok())
            .unwrap_or(0.0)
    };

    (slot(0), slot(1))
}

fn scene_time_ms(world: &World, gadget: Entity) -> u64 {
    world
        .get::<InScene>(gadget)
        .and_then(|in_scene| world.get::<PausableClock>(in_scene.scene))
        .map_or(0, PausableClock::now_ms)
}

/// Official `createBuildingGadget`, but the points go only once the gear stands on the point.
fn create_gear(world: &mut World, op: &Op, play: Entity, gear: &Gear) -> Result<(), Retcode> {
    let cost = i32::try_from(gear.cost).map_err(|_| Retcode::FAIL)?;
    let point_config_id = world
        .get::<Foundation>(op.gadget)
        .ok_or(Retcode::FAIL)?
        .point_config_id;
    let (pos, rot) = point_pose(world, op.group, point_config_id)
        .or_else(|| {
            let transform = world.get::<Transform>(op.gadget)?;
            Some((transform.pos, transform.rot))
        })
        .ok_or(Retcode::FAIL)?;
    let script = gear_script(ConfigId(point_config_id), gear, pos, rot);
    let values = tower_values(world, play, gear.gadget_id);

    let source = SpawnSource::Gadget(&script);
    let spawned = spawn_member_with_values(world, op.group, gear.init_level, source, &values);
    let entity = spawned.map_err(|error| {
        warn!("foundation gear {} not created: {error}", gear.gadget_id);
        Retcode::FAIL
    })?;
    if spend(world, play, op.uid, -cost).is_err() {
        remove_gear(world, op.gadget, entity, HpReason::SubGear);
        return Err(Retcode::FAIL);
    }

    let (uid, tower_id) = (op.uid, op.tower_id);
    update(world, op.gadget, |foundation| {
        foundation.tower_id = tower_id;
        foundation.gear = Some(entity);
        foundation.only_op_uid = Some(uid);
        foundation.status = FoundationStatus::BUILT;
    });
    Ok(())
}

/// Official `demolishBuildingGadget`: a gear already gone only frees the foundation.
fn demolish_gear(world: &mut World, op: &Op, play: Entity, gear: &Gear) -> Result<(), Retcode> {
    let alive = world
        .get::<Foundation>(op.gadget)
        .and_then(|held| live_gear(world, held));
    let Some(entity) = alive else {
        update(world, op.gadget, reset);
        return Err(Retcode::FAIL);
    };

    remove_gear(world, op.gadget, entity, HpReason::SubGear);

    refund(world, play, op.uid, gear.refund).map_err(|_| Retcode::FAIL)
}

/// Official `randomKillGears`: `count` random towers of the play die, their foundations freed.
pub(super) fn kill_random_gears(world: &mut World, play: Entity, count: u32) {
    let Some(mut foundations) = world.try_query::<(Entity, &Foundation)>() else {
        return;
    };
    let mut built: Vec<(u32, Entity, Entity)> = foundations
        .iter(world)
        .filter(|(_, held)| held.play == Some(play))
        .filter_map(|(gadget, held)| Some((held.point_config_id, gadget, live_gear(world, held)?)))
        .collect();
    built.sort_unstable();

    for _ in 0..count {
        if built.is_empty() {
            break;
        }
        let len = u32::try_from(built.len()).unwrap_or(u32::MAX);
        let at = world.resource_mut::<WorldRng>().below(len) as usize;
        let (_, gadget, gear) = built.swap_remove(at);
        remove_gear(world, gadget, gear, HpReason::SubKillSelf);
        broadcast(world, gadget);
    }
}

/// Official `procFoundationOnDie`: a gear dead by anything but a demolish frees its foundation.
pub(crate) fn on_gear_died(world: &mut World, died: &CreatureDied) {
    if died.reason == HpReason::SubGear {
        return;
    }
    let Some(mut foundations) = world.try_query::<(Entity, &Foundation)>() else {
        return;
    };
    let gadget = foundations
        .iter(world)
        .find(|(_, held)| held.gear == Some(died.entity))
        .map(|(gadget, _)| gadget);
    let Some(gadget) = gadget else {
        return;
    };

    update(world, gadget, reset);
    broadcast(world, gadget);
}

/// A gear gone without a death has no reason to read, so the next ask frees its foundation.
fn free_dead_gear(world: &mut World, gadget: Entity) {
    let dead = world
        .get::<Foundation>(gadget)
        .is_some_and(|held| gear_gone(world, held));
    if dead {
        update(world, gadget, reset);
        broadcast(world, gadget);
    }
}

fn gear_gone(world: &World, held: &Foundation) -> bool {
    held.status == FoundationStatus::BUILT && live_gear(world, held).is_none()
}

/// The gear, while it still stands: a killed one waits on its despawn with `Life` dead.
fn live_gear(world: &World, held: &Foundation) -> Option<Entity> {
    held.gear.filter(|gear| {
        world.get::<Gadget>(*gear).is_some()
            && world
                .get::<Life>(*gear)
                .is_none_or(|life| life.state == LifeState::Alive)
    })
}

/// Kills the gear, else removes it from its group, and frees the foundation.
fn remove_gear(world: &mut World, gadget: Entity, gear: Entity, reason: HpReason) {
    let killed = matches!(kill(world, gear, reason, None), HpOutcome::Killed { .. });
    let from = world.get::<FromGroup>(gadget).copied();
    let point = world
        .get::<Foundation>(gadget)
        .map(|held| ConfigId(held.point_config_id));
    if !killed && let (Some(from), Some(point)) = (from, point) {
        remove_by_config(
            world,
            from.group,
            MemberKind::Gadget,
            point,
            RemoveMode::Kill,
        );
    }

    update(world, gadget, reset);
}

fn reset(foundation: &mut Foundation) {
    foundation.tower_id = 0;
    foundation.gear = None;
    foundation.only_op_uid = None;
    foundation.status = FoundationStatus::INIT;
}

/// Official keeps the locker as a weak pointer: one gone from the scene holds no lock.
fn locker(world: &World, gadget: Entity, held: &Foundation) -> Option<Uid> {
    held.locked_by
        .filter(|uid| scene_uids(world, gadget).contains(uid))
}

fn update(world: &mut World, gadget: Entity, change: impl FnOnce(&mut Foundation)) {
    if let Some(mut held) = world.get_mut::<Foundation>(gadget) {
        change(&mut held);
    }
}

/// Official `getTowerDefensePlayBasePtr`: 860 without one, as a mechanicus foundation.
fn tower_play(world: &World, held: &Foundation) -> Result<Entity, Retcode> {
    held.play
        .filter(|play| world.get::<MultistagePlay>(*play).is_some())
        .ok_or(Retcode::ACTIVITY_CLOSE)
}

fn gear(world: &World, play: Entity, tower_id: u32) -> Option<Gear> {
    let data = &world.resource::<GameData>().0;
    if world.get::<ChessPlay>(play).is_some() {
        let row = data.activity().chess.gears.get(tower_id)?;
        return Some(Gear {
            gadget_id: row.gadget_id,
            init_level: row.init_level,
            enable_rotate: row.is_enable_rotate,
            cost: row.build_cost,
            refund: row.demolition_refund,
        });
    }
    world.get::<IrodoriChessPlay>(play)?;
    let row = data.activity().irodori_chess.gears.get(tower_id)?;
    let cost = row.build_cost.unwrap_or(0);
    let factor = irodori_effects(world, play, IrodoriChessCardEffectType::ModRefundByCost)
        .map(|effect| effect.effect_param1)
        .filter(|factor| *factor <= REFUND_FACTOR_SCALE)
        .max();
    let refund = match factor {
        Some(factor) => refund_by_cost(cost, factor),
        None => row.demolition_refund.unwrap_or(0),
    };
    Some(Gear {
        gadget_id: row.gadget_id,
        init_level: row.init_level,
        enable_rotate: row.is_enable_rotate,
        cost,
        refund,
    })
}

/// Official `getTowerRefund` under the card, in its doubles: the cost times the factor, at most it.
fn refund_by_cost(cost: u32, factor: i32) -> u32 {
    let ratio = f64::from(factor) * (1.0 / f64::from(REFUND_FACTOR_SCALE));
    let refund = f64::from(cost) * ratio;
    refund.min(f64::from(cost)) as u32
}

/// The entry cards' effects of one kind, extras too, as official `initCardsEffect` starts them.
fn irodori_effects(
    world: &World,
    play: Entity,
    kind: IrodoriChessCardEffectType,
) -> impl Iterator<Item = &IrodoriChessCardEffectRow> {
    let cards = &world
        .resource::<GameData>()
        .0
        .activity()
        .irodori_chess
        .cards;
    let card_ids = world
        .get::<IrodoriChessPlay>(play)
        .map(|held| &held.context.card_ids);

    card_ids
        .into_iter()
        .flatten()
        .filter_map(|card_id| cards.get(*card_id))
        .flat_map(|card| std::iter::once(&card.effect).chain(&card.extra_effect_list))
        .filter(move |effect| effect.effect_type == kind && effect.effect_param1 > 0)
}

/// Official chess `isTowerBanned`: banned off a dungeon too; Irodori bans nothing.
fn banned(world: &World, play: Entity, tower_id: u32) -> bool {
    if world.get::<ChessPlay>(play).is_none() {
        return false;
    }
    let Some(dungeon_id) = dungeon_id(world, play) else {
        return true;
    };
    let data = &world.resource::<GameData>().0;
    data.activity()
        .chess
        .gears
        .get(tower_id)
        .is_some_and(|row| row.ban_dungeon_list.contains(&dungeon_id))
}

/// Chess: the row's `buildLimit` when not 0; Irodori: the map's, 0 for a gear it does not list.
fn single_limit_reached(world: &World, play: Entity, tower_id: u32, gear: &Gear) -> bool {
    let built = count_towers(world, play, Some(gear.gadget_id));
    let data = &world.resource::<GameData>().0;
    if world.get::<ChessPlay>(play).is_some() {
        let limit = data
            .activity()
            .chess
            .gears
            .get(tower_id)
            .map_or(0, |row| row.build_limit);
        return limit != 0 && limit <= built;
    }
    let added: u32 = irodori_effects(world, play, IrodoriChessCardEffectType::AddTargetGearNum)
        .filter(|effect| effect.target_type == IrodoriChessCardTarget::Gadgets)
        .filter(|effect| effect.target_param_list.contains(&gear.gadget_id))
        .map(|effect| effect.effect_param1.unsigned_abs())
        .sum();
    let limit = irodori_map(world, play).map_or(0, |map| {
        let own = map.single_gear_limits.get(&tower_id).copied().unwrap_or(0);
        own.saturating_add(added)
    });
    built >= limit
}

/// Chess `getMaxTowerNum` and Irodori `getAllTowerLimit`; a total 7.2 strips is no limit.
fn total_limit(world: &World, play: Entity) -> u32 {
    if world.get::<ChessPlay>(play).is_some() {
        let data = &world.resource::<GameData>().0;
        let map = dungeon_id(world, play).and_then(|id| data.activity().chess.map_of_dungeon(id));
        return map.map_or(0, |map| map.build_gear_limit);
    }
    irodori_map(world, play).map_or(0, |map| map.all_gear_limits.unwrap_or(u32::MAX))
}

/// Official `countTowerNum`: the play's foundations holding a gear, of one gadget or any.
pub(super) fn count_towers(world: &World, play: Entity, gadget_id: Option<u32>) -> u32 {
    let Some(mut foundations) = world.try_query::<&Foundation>() else {
        return 0;
    };
    let gear_gadget = |held: &Foundation| {
        let gear = world.get::<Gadget>(live_gear(world, held)?)?;
        Some(gear.gadget_id.0)
    };
    let counted = foundations
        .iter(world)
        .filter(|held| held.play == Some(play))
        .filter_map(gear_gadget)
        .filter(|gadget| gadget_id.is_none_or(|wanted| wanted == *gadget))
        .count();
    u32::try_from(counted).unwrap_or(u32::MAX)
}

fn dungeon_id(world: &World, play: Entity) -> Option<u32> {
    let scene = world.get::<MultistagePlay>(play)?.scene;
    Some(world.get::<DungeonScene>(scene)?.def.id.0)
}

fn irodori_map(world: &World, play: Entity) -> Option<&IrodoriChessMapRow> {
    let map_id = world.get::<IrodoriChessPlay>(play)?.map_id;
    world
        .resource::<GameData>()
        .0
        .activity()
        .irodori_chess
        .maps
        .get(map_id)
}

/// Chess: the uid's points; Irodori: the play's, its one player's.
fn points(world: &World, play: Entity, uid: Uid) -> u32 {
    if world.get::<ChessPlay>(play).is_some() {
        chess::building_points(world, play, uid)
    } else {
        irodori_chess::building_points(world, play)
    }
}

fn spend(world: &mut World, play: Entity, uid: Uid, delta: i32) -> Result<(), Retcode> {
    if world.get::<ChessPlay>(play).is_some() {
        chess::add_building_points(world, play, uid, delta)
    } else {
        irodori_chess::add_building_points(world, play, delta)
    }
}

/// Official `tryAddTowerRefundPoints`; chess's skips the co-op factor.
fn refund(world: &mut World, play: Entity, uid: Uid, refund: u32) -> Result<(), Retcode> {
    if world.get::<ChessPlay>(play).is_some() {
        return chess::refund_points(world, play, uid, refund);
    }
    let delta = i32::try_from(refund).map_err(|_| Retcode::FAIL)?;
    irodori_chess::add_building_points(world, play, delta)
}

/// Official `fillTowerGadgetParam`'s values, none below 0; chess adds every tower's (gadget 0).
fn tower_values(world: &World, play: Entity, gadget_id: u32) -> BTreeMap<String, f32> {
    let mut values: BTreeMap<String, f32> = BTreeMap::new();
    let mut add = |more: Option<&BTreeMap<String, f32>>| {
        for (key, value) in more.into_iter().flatten() {
            *values.entry(key.clone()).or_default() += value;
        }
    };
    if let Some(chess) = world.get::<ChessPlay>(play) {
        add(chess.cards.server_global_values.get(&0));
        add(chess.cards.server_global_values.get(&gadget_id));
    } else if let Some(irodori) = world.get::<IrodoriChessPlay>(play) {
        add(irodori.tower_values.get(&gadget_id));
    }

    for value in values.values_mut() {
        *value = value.max(0.0);
    }
    values
}

fn point_pose(world: &World, group: Entity, point_config_id: u32) -> Option<(Vec3, Vec3)> {
    let held = world.get::<Group>(group)?;
    let point = held
        .script
        .points
        .iter()
        .find(|point| point.config_id.0 == point_config_id)?;
    Some((point.pos, point.rot))
}

fn scene_uids(world: &World, gadget: Entity) -> Vec<Uid> {
    world
        .get::<InScene>(gadget)
        .map(|in_scene| players_in_scene(world, in_scene.scene))
        .unwrap_or_default()
}

/// Official `toClient`, nothing once the play is gone; a foundation whose gear left shows init.
fn foundation_info(world: &World, gadget: Entity) -> Option<FoundationInfo> {
    let mut held = world.get::<Foundation>(gadget)?.clone();
    tower_play(world, &held).ok()?;
    if gear_gone(world, &held) {
        reset(&mut held);
    }

    let uid_list = match held.only_op_uid {
        Some(uid) => vec![uid.0],
        None => scene_uids(world, gadget).iter().map(|uid| uid.0).collect(),
    };
    Some(FoundationInfo {
        status: held.status,
        uid_list,
        current_building_id: held.tower_id,
        locked_by_uid: locker(world, gadget, &held).map_or(0, |uid| uid.0),
        ..FoundationInfo::default()
    })
}

/// Official `broadcastFoundationInfo`, to the gadget's viewers; nothing without a play.
fn broadcast(world: &mut World, gadget: Entity) {
    let Some(info) = foundation_info(world, gadget) else {
        return;
    };
    let Some(in_scene) = world.get::<InScene>(gadget) else {
        return;
    };
    let notify = FoundationNotify {
        info: Some(info),
        gadget_entity_id: in_scene.id.raw(),
        ..FoundationNotify::default()
    };

    let viewers = viewers_of(world, gadget);
    send(world, Recipient::Players(viewers), notify);
}

/// The gear as official's `GadgetParam`: the point's config id, its pose and the gear's level.
fn gear_script(config_id: ConfigId, gear: &Gear, pos: Vec3, rot: Vec3) -> GadgetScript {
    GadgetScript {
        config_id,
        gadget_id: GadgetId(gear.gadget_id),
        pos,
        rot,
        level: gear.init_level,
        state: None,
        area_id: None,
        room: 0,
        drop_tag: None,
        drop_id: None,
        chest_drop_id: None,
        drop_count: None,
        boss_chest: None,
        is_blossom_chest: false,
        route_id: None,
        start_route: true,
        flow_platform: None,
        point_type: None,
        interact_id: None,
        owner: None,
        explore: None,
        is_oneoff: false,
        persistent: false,
        showcutscene: false,
        autopick: false,
        is_use_point_array: gear.enable_rotate,
        mark_flag: None,
        draft_id: None,
        offering_id: 0,
        vision_level: None,
        is_enable_interact: true,
        talk_state: 0,
        worktop_config: None,
        arguments: Vec::new(),
        is_guest_can_operate: false,
        fishing_id: None,
        fishing_areas: Vec::new(),
        guest_ban_drop: 0,
        crucible_config: None,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::time::Duration;

    use open_shen_types::FightProp;
    use open_shen_world_combat::{FightProps, HpGuards, refresh};
    use open_shen_world_dungeon::{DungeonDef, DungeonOutcome, settle};
    use open_shen_world_gadget::platform::PlatformKind;
    use open_shen_world_group::group::MemberKind;
    use open_shen_world_group::{member, spawn_by_config};
    use open_shen_world_scene::info::build_entity_info;

    use super::*;
    use crate::ChessDungeonSettled;
    use crate::multistage::chess::ChessReads;
    use crate::multistage::irodori_chess::IrodoriChessContext;
    use crate::multistage::{self, find};
    use crate::testing::*;

    const CHESS: u32 = 5;
    const IRODORI_CHESS: u32 = 6;
    const MECHANICUS_POINTS: [u32; 3] = [902, 903, 904];

    fn levels(_: &World, uid: Uid) -> Option<u32> {
        (uid == OWNER || uid == GUEST).then_some(2)
    }

    fn make_dungeon(harness: &mut Harness, team: &[Uid]) {
        let scene = harness.scene();
        let def = DungeonDef::resolve(harness.world.resource::<GameData>(), DUNGEON).unwrap();
        let mut instance = DungeonScene::new(def, OWNER, None);
        instance.team = team.iter().copied().collect();
        instance.players = team.to_vec();
        harness.world.entity_mut(scene).insert(instance);
    }

    fn init_play(harness: &mut Harness, kind: u32, params: &BTreeMap<String, u32>) -> Entity {
        let scene = harness.scene();
        let players = BTreeSet::from([OWNER]);
        let world = &mut harness.world;
        multistage::init(world, scene, CONTROL_GROUP, 1, kind, players, params).unwrap()
    }

    fn chess_play(harness: &mut Harness) -> Entity {
        harness.world.insert_resource(ChessReads { level: levels });
        harness.load_control_group();
        make_dungeon(harness, &[OWNER]);
        let rounds = BTreeMap::from([("rounds".to_owned(), 3)]);
        init_play(harness, CHESS, &rounds)
    }

    fn irodori_play(harness: &mut Harness, card_ids: BTreeSet<u32>) -> Entity {
        harness.load_control_group();
        make_dungeon(harness, &[OWNER]);
        let scene = harness.scene();
        let context = IrodoriChessContext {
            card_ids,
            level_id: 1,
            is_hard_map: false,
        };
        harness.world.entity_mut(scene).insert(context);
        init_play(harness, IRODORI_CHESS, &BTreeMap::new())
    }

    /// Foundation `index` of group 9 on point 902 plus `index`, the avatar standing next to it.
    fn foundation(harness: &mut Harness, index: usize, play: Option<Entity>) -> Entity {
        let scene = harness.scene();
        let group = open_shen_world_group::find_group(&harness.world, scene, CONTROL_GROUP);
        let group = group.unwrap();
        let gadget = spawn_by_config(
            &mut harness.world,
            group,
            MemberKind::Gadget,
            FOUNDATIONS[index],
        );
        let gadget = gadget.unwrap();
        attach(&mut harness.world, gadget, MECHANICUS_POINTS[index], play);
        harness.settle();
        stand_at(harness, OWNER, BORN_POINTS[0]);
        gadget
    }

    fn stand_at(harness: &mut Harness, uid: Uid, pos: Vec3) {
        let player = harness.player(uid);
        let avatar = harness.world.get::<ActiveTeam>(player).unwrap().current;
        let rot = Vec3::default();
        harness
            .world
            .entity_mut(avatar)
            .insert(Transform { pos, rot });
    }

    fn entity_id(harness: &Harness, gadget: Entity) -> u32 {
        harness.world.get::<InScene>(gadget).unwrap().id.raw()
    }

    fn op(
        harness: &mut Harness,
        uid: Uid,
        gadget: Entity,
        op: FoundationOpType,
        gear: u32,
    ) -> Retcode {
        let gadget_entity_id = entity_id(harness, gadget);
        let req = FoundationReq {
            op_type: op,
            building_id: gear,
            gadget_entity_id,
            ..FoundationReq::default()
        };
        let rsp: FoundationRsp = harness.request(uid, req);
        assert_eq!((rsp.gadget_entity_id, rsp.op_type), (gadget_entity_id, op));
        Retcode(rsp.retcode)
    }

    fn locked_build(harness: &mut Harness, gadget: Entity, gear: u32) -> Retcode {
        assert_eq!(
            op(harness, OWNER, gadget, FoundationOpType::LOCK, 0),
            Retcode::SUCC
        );
        op(harness, OWNER, gadget, FoundationOpType::BUILD, gear)
    }

    fn held(harness: &Harness, gadget: Entity) -> &Foundation {
        harness.world.get::<Foundation>(gadget).unwrap()
    }

    fn points(harness: &Harness, play: Entity) -> u32 {
        chess::building_points(&harness.world, play, OWNER)
    }

    fn gear_on(harness: &Harness, point: u32) -> Option<Entity> {
        let scene = harness.scene();
        let group = open_shen_world_group::find_group(&harness.world, scene, CONTROL_GROUP)?;
        member(&harness.world, group, MemberKind::Gadget, ConfigId(point))
    }

    /// The built gear, given the HP its test row's missing combat config leaves out.
    fn mortal_gear(harness: &mut Harness, gadget: Entity) -> Entity {
        let gear = held(harness, gadget).gear.unwrap();
        let mut entry = harness.world.entity_mut(gear);
        let mut props = FightProps::default();
        let mut sources = entry.entry::<PropSources>().or_default().into_mut();
        let base = PropMap(vec![(FightProp::BaseHp, 1000.0)]);
        PropSources::set(&mut sources, PropSource::Base, base);
        refresh(&mut props, &sources);

        entry.insert((props, Life::ALIVE, HpGuards::default()));
        gear
    }

    #[test]
    fn a_locked_build_spends_the_points_and_spawns_the_gear_on_the_point() {
        let mut harness = Harness::new();
        let play = chess_play(&mut harness);
        let gadget = foundation(&mut harness, 0, Some(play));
        let before = points(&harness, play);
        harness.drain();

        let built = locked_build(&mut harness, gadget, CHESS_GEARS[0]);

        assert_eq!(built, Retcode::SUCC);
        assert_eq!(points(&harness, play), before - 500);
        let gear = gear_on(&harness, MECHANICUS_POINTS[0]).expect("a gear on point 902");
        let world = &harness.world;
        assert_eq!(
            world.get::<Gadget>(gear).unwrap().gadget_id,
            GadgetId(CHESS_TOWER)
        );
        assert_eq!(world.get::<Transform>(gear).unwrap().pos, BORN_POINTS[0]);
        let foundation = held(&harness, gadget);
        assert_eq!(foundation.status, FoundationStatus::BUILT);
        assert_eq!(
            (foundation.tower_id, foundation.gear),
            (CHESS_GEARS[0], Some(gear))
        );
        assert_eq!(foundation.only_op_uid, Some(OWNER));
        let notifies = harness.sent::<FoundationNotify>();
        let info = notifies.last().unwrap().1.info.clone().unwrap();
        assert_eq!(
            (info.status, info.current_building_id),
            (FoundationStatus::BUILT, 1)
        );
        assert_eq!(
            (info.locked_by_uid, info.uid_list),
            (OWNER.0, vec![OWNER.0])
        );
    }

    #[test]
    fn every_op_but_a_lock_needs_the_requesters_own_lock() {
        let mut harness = Harness::new();
        let play = chess_play(&mut harness);
        harness.add_guest();
        let gadget = foundation(&mut harness, 0, Some(play));
        stand_at(&mut harness, GUEST, BORN_POINTS[0]);
        let build = FoundationOpType::BUILD;

        let unlocked = op(&mut harness, OWNER, gadget, build, CHESS_GEARS[0]);
        let locked = op(&mut harness, OWNER, gadget, FoundationOpType::LOCK, 0);
        let again = op(&mut harness, GUEST, gadget, FoundationOpType::LOCK, 0);
        let other = op(&mut harness, GUEST, gadget, build, CHESS_GEARS[0]);
        let unlocked_by_other = op(&mut harness, GUEST, gadget, FoundationOpType::UNLOCK, 0);
        let unknown = op(&mut harness, OWNER, gadget, FoundationOpType::NONE, 0);
        let released = op(&mut harness, OWNER, gadget, FoundationOpType::UNLOCK, 0);

        assert_eq!(unlocked, Retcode::GADGET_FOUNDATION_NOT_LOCKED);
        assert_eq!(locked, Retcode::SUCC);
        assert_eq!(again, Retcode::GADGET_FOUNDATION_DUPLICATE_LOCK);
        assert_eq!(other, Retcode::GADGET_FOUNDATION_LOCKED_BY_ANOTHER_PLAYER);
        assert_eq!(
            unlocked_by_other,
            Retcode::GADGET_FOUNDATION_LOCKED_BY_ANOTHER_PLAYER
        );
        assert_eq!(unknown, Retcode::GADGET_FOUNDATION_OP_NOT_SUPPORTED);
        assert_eq!(released, Retcode::SUCC);
        assert_eq!(held(&harness, gadget).locked_by, None);
    }

    #[test]
    fn a_build_is_refused_by_status_gear_ban_limits_and_points() {
        let mut harness = Harness::new();
        let play = chess_play(&mut harness);
        let [first, second, third] =
            [0, 1, 2].map(|index| foundation(&mut harness, index, Some(play)));

        let unknown = locked_build(&mut harness, first, 99);
        let banned = op(
            &mut harness,
            OWNER,
            first,
            FoundationOpType::BUILD,
            CHESS_GEARS[2],
        );
        let rotating = op(
            &mut harness,
            OWNER,
            first,
            FoundationOpType::BUILD,
            CHESS_GEARS[1],
        );
        let rebuilt = op(
            &mut harness,
            OWNER,
            first,
            FoundationOpType::BUILD,
            CHESS_GEARS[0],
        );
        let single = locked_build(&mut harness, second, CHESS_GEARS[1]);
        let second_built = op(
            &mut harness,
            OWNER,
            second,
            FoundationOpType::BUILD,
            CHESS_GEARS[0],
        );
        let over_total = locked_build(&mut harness, third, CHESS_GEARS[0]);

        assert_eq!(
            (unknown, banned),
            (Retcode::NOT_FOUND_CONFIG, Retcode::NOT_FOUND_CONFIG)
        );
        assert_eq!(rotating, Retcode::SUCC);
        assert_eq!(rebuilt, Retcode::GADGET_FOUNDATION_NOT_IN_INIT_STATE);
        assert_eq!(single, Retcode::GADGET_FOUNDATION_REACH_SINGLE_GEAR_LIMIT);
        assert_eq!(second_built, Retcode::SUCC);
        assert_eq!(
            over_total,
            Retcode::GADGET_FOUNDATION_REACH_DUNGEON_GEAR_LIMIT
        );
        assert!(gear_on(&harness, MECHANICUS_POINTS[2]).is_none());
    }

    #[test]
    fn a_build_past_the_players_points_is_refused_and_spends_nothing() {
        let mut harness = Harness::new();
        let play = chess_play(&mut harness);
        let gadget = foundation(&mut harness, 0, Some(play));
        let spend = i32::try_from(points(&harness, play) - 499).unwrap();
        chess::add_building_points(&mut harness.world, play, OWNER, -spend).unwrap();

        let built = locked_build(&mut harness, gadget, CHESS_GEARS[0]);

        assert_eq!(built, Retcode::GADGET_FOUNDATION_BILDING_POINT_NOT_ENOUGHT);
        assert_eq!(points(&harness, play), 499);
        assert_eq!(held(&harness, gadget).status, FoundationStatus::INIT);
    }

    #[test]
    fn demolish_kills_the_gear_refunds_its_points_and_frees_the_foundation() {
        let mut harness = Harness::new();
        let play = chess_play(&mut harness);
        let gadget = foundation(&mut harness, 0, Some(play));
        let before = points(&harness, play);
        let early = locked_build(&mut harness, gadget, 0);
        op(
            &mut harness,
            OWNER,
            gadget,
            FoundationOpType::BUILD,
            CHESS_GEARS[0],
        );
        let gear = gear_on(&harness, MECHANICUS_POINTS[0]).unwrap();

        let demolished = op(&mut harness, OWNER, gadget, FoundationOpType::DEMOLITION, 0);

        assert_eq!(early, Retcode::NOT_FOUND_CONFIG);
        assert_eq!(demolished, Retcode::SUCC);
        assert_eq!(points(&harness, play), before - 500 + 400);
        assert!(gear_on(&harness, MECHANICUS_POINTS[0]) != Some(gear));
        let foundation = held(&harness, gadget);
        assert_eq!(foundation.status, FoundationStatus::INIT);
        assert_eq!(
            (foundation.tower_id, foundation.gear, foundation.only_op_uid),
            (0, None, None)
        );
        let again = op(&mut harness, OWNER, gadget, FoundationOpType::DEMOLITION, 0);
        assert_eq!(again, Retcode::GADGET_FOUNDATION_NOT_IN_BUILT_STATE);
    }

    #[test]
    fn rebuild_swaps_the_gear_for_its_cost_less_the_refund() {
        let mut harness = Harness::new();
        let play = chess_play(&mut harness);
        let gadget = foundation(&mut harness, 0, Some(play));
        let before = points(&harness, play);
        locked_build(&mut harness, gadget, CHESS_GEARS[0]);

        let rebuilt = op(
            &mut harness,
            OWNER,
            gadget,
            FoundationOpType::REBUILD,
            CHESS_GEARS[1],
        );

        assert_eq!(rebuilt, Retcode::SUCC);
        assert_eq!(points(&harness, play), before - 500 + 400 - 300);
        let gear = gear_on(&harness, MECHANICUS_POINTS[0]).unwrap();
        let gadget_id = harness.world.get::<Gadget>(gear).unwrap().gadget_id;
        assert_eq!(gadget_id, GadgetId(CHESS_ROTATING_TOWER));
        assert_eq!(held(&harness, gadget).tower_id, CHESS_GEARS[1]);
    }

    #[test]
    fn a_rotating_gear_turns_by_the_mechanicus_angle_one_turn_at_a_time() {
        let mut harness = Harness::new();
        let play = chess_play(&mut harness);
        let [fixed, rotating] = [0, 1].map(|index| foundation(&mut harness, index, Some(play)));
        locked_build(&mut harness, fixed, CHESS_GEARS[0]);
        locked_build(&mut harness, rotating, CHESS_GEARS[1]);
        let fixed_gear = gear_on(&harness, MECHANICUS_POINTS[0]).unwrap();
        let gear = gear_on(&harness, MECHANICUS_POINTS[1]).unwrap();
        let yaw = |harness: &Harness| harness.world.get::<Transform>(gear).unwrap().rot.y;
        let before = yaw(&harness);
        harness.advance(Duration::from_secs(1));

        let refused = op(&mut harness, OWNER, fixed, FoundationOpType::ROTATE, 0);
        let turned = op(&mut harness, OWNER, rotating, FoundationOpType::ROTATE, 0);
        let early = op(&mut harness, OWNER, rotating, FoundationOpType::ROTATE, 0);
        harness.advance(Duration::from_secs(1));
        let after = yaw(&harness);
        let again = op(&mut harness, OWNER, rotating, FoundationOpType::ROTATE, 0);

        assert_eq!(refused, Retcode::GADGET_FOUNDATION_ROTAION_DISABLED);
        assert_eq!(turned, Retcode::SUCC);
        assert_eq!(early, Retcode::GADGET_FOUNDATION_ROTATION_ON_GOING);
        let quarter = (after - before).rem_euclid(360.0) - 90.0;
        assert!(quarter.abs() < 1e-3, "{before} to {after}");
        assert_eq!(again, Retcode::SUCC);
        let platform = harness.world.get::<Platform>(gear).unwrap();
        assert_eq!(platform.kind, PlatformKind::PointArray);
        assert!(harness.world.get::<Platform>(fixed_gear).is_none());
    }

    #[test]
    fn a_rotating_gear_without_its_platform_does_not_turn() {
        let mut harness = Harness::new();
        let play = chess_play(&mut harness);
        let gadget = foundation(&mut harness, 1, Some(play));
        locked_build(&mut harness, gadget, CHESS_GEARS[1]);
        let gear = gear_on(&harness, MECHANICUS_POINTS[1]).unwrap();
        harness.world.entity_mut(gear).remove::<Platform>();

        let unturned = op(&mut harness, OWNER, gadget, FoundationOpType::ROTATE, 0);

        assert_eq!(unturned, Retcode::FAIL);
        assert_eq!(held(&harness, gadget).status, FoundationStatus::BUILT);
    }

    #[test]
    fn a_foundation_without_a_tower_play_builds_nothing() {
        let mut harness = Harness::new();
        harness.load_control_group();
        let gadget = foundation(&mut harness, 0, None);

        let built = locked_build(&mut harness, gadget, CHESS_GEARS[0]);

        assert_eq!(built, Retcode::ACTIVITY_CLOSE);
        assert!(harness.sent::<FoundationNotify>().is_empty());
        let info = build_entity_info(&harness.world, gadget);
        let Some(scene_entity_info::Entity::Gadget(info)) = info.entity else {
            panic!("not a gadget");
        };
        assert!(info.content.is_none());
    }

    #[test]
    fn a_far_avatar_or_an_unknown_gadget_is_refused() {
        let mut harness = Harness::new();
        let play = chess_play(&mut harness);
        let gadget = foundation(&mut harness, 0, Some(play));
        let seal = gear_on(&harness, SEAL_CONFIG.0).unwrap();

        stand_at(&mut harness, OWNER, SEAL_POS);
        let plain = op(&mut harness, OWNER, seal, FoundationOpType::LOCK, 0);
        stand_at(&mut harness, OWNER, Vec3::new(400.0, 0.0, 400.0));
        let far = op(&mut harness, OWNER, gadget, FoundationOpType::LOCK, 0);

        assert_eq!(plain, Retcode::ENTITY_NOT_EXIST);
        assert_eq!(far, Retcode::DISTANCE_LONG);
        assert_eq!(held(&harness, gadget).locked_by, None);
    }

    #[test]
    fn the_gadget_info_carries_the_foundation_under_a_play() {
        let mut harness = Harness::new();
        let play = chess_play(&mut harness);
        let gadget = foundation(&mut harness, 0, Some(play));
        op(&mut harness, OWNER, gadget, FoundationOpType::LOCK, 0);

        let info = build_entity_info(&harness.world, gadget);

        let Some(scene_entity_info::Entity::Gadget(info)) = info.entity else {
            panic!("not a gadget");
        };
        let Some(scene_gadget_info::Content::FoundationInfo(foundation)) = info.content else {
            panic!("no foundation info: {:?}", info.content);
        };
        assert_eq!(foundation.status, FoundationStatus::INIT);
        assert_eq!(
            (foundation.locked_by_uid, foundation.uid_list),
            (OWNER.0, vec![OWNER.0])
        );
        assert_eq!(foundation.current_building_id, 0);
    }

    #[test]
    fn an_irodori_build_spends_the_plays_points_within_the_maps_gear_limits() {
        let mut harness = Harness::new();
        let play = irodori_play(&mut harness, BTreeSet::from([9, 7]));
        let [first, second] = [0, 1].map(|index| foundation(&mut harness, index, Some(play)));

        let built = locked_build(&mut harness, first, 1);
        let over = locked_build(&mut harness, second, 1);
        let unlisted = op(&mut harness, OWNER, second, FoundationOpType::BUILD, 2);

        assert_eq!(built, Retcode::SUCC);
        assert_eq!(over, Retcode::GADGET_FOUNDATION_REACH_SINGLE_GEAR_LIMIT);
        assert_eq!(unlisted, Retcode::GADGET_FOUNDATION_REACH_SINGLE_GEAR_LIMIT);
        let points = irodori_chess::building_points(&harness.world, play);
        assert_eq!(points, IRODORI_POINTS - IRODORI_GEAR_COST);
        let gear = gear_on(&harness, MECHANICUS_POINTS[0]).unwrap();
        let gadget_id = harness.world.get::<Gadget>(gear).unwrap().gadget_id;
        assert_eq!(gadget_id, GadgetId(IRODORI_TOWERS[0]));
        assert!(find(&harness.world, harness.scene(), CONTROL_GROUP, 1).is_some());
    }

    #[test]
    fn irodori_cards_raise_a_gears_limit_and_refund_by_its_cost() {
        let mut harness = Harness::new();
        let cards = BTreeSet::from([IRODORI_GEAR_NUM_CARD, IRODORI_REFUND_CARD]);
        let play = irodori_play(&mut harness, cards);
        let [first, second, third] =
            [0, 1, 2].map(|index| foundation(&mut harness, index, Some(play)));

        let built = [first, second].map(|gadget| locked_build(&mut harness, gadget, 1));
        let over = locked_build(&mut harness, third, 1);
        let demolished = op(&mut harness, OWNER, first, FoundationOpType::DEMOLITION, 0);

        assert_eq!(built, [Retcode::SUCC; 2]);
        assert_eq!(over, Retcode::GADGET_FOUNDATION_REACH_SINGLE_GEAR_LIMIT);
        assert_eq!(demolished, Retcode::SUCC);
        let points = irodori_chess::building_points(&harness.world, play);
        assert_eq!(points, IRODORI_POINTS - 2 * IRODORI_GEAR_COST + 80);
    }

    #[test]
    fn a_gear_dying_another_way_frees_its_foundation_without_a_refund() {
        let mut harness = Harness::new();
        let play = chess_play(&mut harness);
        let gadget = foundation(&mut harness, 0, Some(play));
        locked_build(&mut harness, gadget, CHESS_GEARS[0]);
        let scene = harness.scene();
        let group = open_shen_world_group::find_group(&harness.world, scene, CONTROL_GROUP);
        let point = ConfigId(MECHANICUS_POINTS[0]);
        let (world, kind) = (&mut harness.world, MemberKind::Gadget);
        remove_by_config(world, group.unwrap(), kind, point, RemoveMode::Kill);
        harness.settle();
        let after_kill = points(&harness, play);

        let info = build_entity_info(&harness.world, gadget);
        let demolished = op(&mut harness, OWNER, gadget, FoundationOpType::DEMOLITION, 0);
        let rebuilt = op(
            &mut harness,
            OWNER,
            gadget,
            FoundationOpType::BUILD,
            CHESS_GEARS[0],
        );

        let Some(scene_entity_info::Entity::Gadget(info)) = info.entity else {
            panic!("not a gadget");
        };
        let Some(scene_gadget_info::Content::FoundationInfo(info)) = info.content else {
            panic!("no foundation info");
        };
        assert_eq!(
            (info.status, info.current_building_id),
            (FoundationStatus::INIT, 0)
        );
        assert_eq!(demolished, Retcode::GADGET_FOUNDATION_NOT_IN_BUILT_STATE);
        assert_eq!(rebuilt, Retcode::SUCC);
        assert_eq!(points(&harness, play), after_kill - 500);
    }

    #[test]
    fn a_gear_killed_by_anything_but_a_demolish_frees_its_foundation_and_tells_at_once() {
        let mut harness = Harness::new();
        let play = chess_play(&mut harness);
        let gadget = foundation(&mut harness, 0, Some(play));
        locked_build(&mut harness, gadget, CHESS_GEARS[0]);
        let gear = mortal_gear(&mut harness, gadget);
        harness.drain();

        kill(&mut harness.world, gear, HpReason::SubMonster, None);
        harness.settle();

        let held = held(&harness, gadget);
        assert_eq!((held.status, held.tower_id), (FoundationStatus::INIT, 0));
        assert_eq!((held.gear, held.only_op_uid), (None, None));
        let notifies = harness.sent::<FoundationNotify>();
        let info = notifies.last().unwrap().1.info.clone().unwrap();
        assert_eq!(info.status, FoundationStatus::INIT);
    }

    #[test]
    fn a_gear_dying_by_sub_gear_is_left_to_the_demolish_and_shows_init_when_asked() {
        let mut harness = Harness::new();
        let play = chess_play(&mut harness);
        let gadget = foundation(&mut harness, 0, Some(play));
        locked_build(&mut harness, gadget, CHESS_GEARS[0]);
        let gear = mortal_gear(&mut harness, gadget);
        harness.drain();

        kill(&mut harness.world, gear, HpReason::SubGear, None);
        harness.settle();

        assert_eq!(held(&harness, gadget).status, FoundationStatus::BUILT);
        assert!(harness.sent::<FoundationNotify>().is_empty());
        let info = foundation_info(&harness.world, gadget).unwrap();
        assert_eq!(info.status, FoundationStatus::INIT);
    }

    #[test]
    fn a_lock_held_by_a_player_who_left_the_scene_is_no_lock() {
        let mut harness = Harness::new();
        let play = chess_play(&mut harness);
        harness.add_guest();
        let gadget = foundation(&mut harness, 0, Some(play));
        stand_at(&mut harness, GUEST, BORN_POINTS[0]);
        op(&mut harness, GUEST, gadget, FoundationOpType::LOCK, 0);

        harness.transfer(GUEST, OTHER_SCENE);
        let locked = op(&mut harness, OWNER, gadget, FoundationOpType::LOCK, 0);

        assert_eq!(locked, Retcode::SUCC);
        assert_eq!(held(&harness, gadget).locked_by, Some(OWNER));
    }

    #[test]
    fn a_gear_that_fails_to_spawn_spends_nothing() {
        let mut harness = Harness::new();
        let play = chess_play(&mut harness);
        let gadget = foundation(&mut harness, 0, Some(play));
        let before = points(&harness, play);

        let built = locked_build(&mut harness, gadget, CHESS_UNKNOWN_GEAR);

        assert_eq!(built, Retcode::FAIL);
        assert_eq!(points(&harness, play), before);
        assert_eq!(held(&harness, gadget).status, FoundationStatus::INIT);
    }

    #[test]
    fn a_foundation_whose_play_ended_tells_nothing() {
        let mut harness = Harness::new();
        let play = chess_play(&mut harness);
        let gadget = foundation(&mut harness, 0, Some(play));
        multistage::end(&mut harness.world, play, true);
        harness.settle();
        harness.drain();

        let locked = op(&mut harness, OWNER, gadget, FoundationOpType::LOCK, 0);

        assert_eq!(locked, Retcode::SUCC);
        assert!(harness.sent::<FoundationNotify>().is_empty());
        let info = build_entity_info(&harness.world, gadget);
        let Some(scene_entity_info::Entity::Gadget(info)) = info.entity else {
            panic!("not a gadget");
        };
        assert!(info.content.is_none());
    }

    #[test]
    fn a_chess_settle_counts_the_towers_standing_at_the_end() {
        let mut harness = Harness::new();
        let play = chess_play(&mut harness);
        let gadgets = [0, 1, 2].map(|index| foundation(&mut harness, index, Some(play)));
        for gadget in &gadgets[..2] {
            locked_build(&mut harness, *gadget, CHESS_GEARS[0]);
        }
        multistage::end(&mut harness.world, play, true);
        harness.settle();

        let scene = harness.scene();
        settle(&mut harness.world, scene, DungeonOutcome::Success);
        harness.settle();

        let settled = harness.events::<ChessDungeonSettled>();
        assert_eq!(settled.len(), 1);
        assert_eq!(settled[0].tower_count, 2);
    }

    #[test]
    fn killing_random_gears_kills_that_many_towers_and_frees_their_foundations() {
        let mut harness = Harness::new();
        let play = chess_play(&mut harness);
        let gadgets = [0, 1].map(|index| foundation(&mut harness, index, Some(play)));
        for gadget in gadgets {
            locked_build(&mut harness, gadget, CHESS_GEARS[0]);
        }
        harness.drain();

        kill_random_gears(&mut harness.world, play, 1);
        harness.settle();

        let freed = gadgets
            .iter()
            .filter(|gadget| held(&harness, **gadget).status == FoundationStatus::INIT)
            .count();
        assert_eq!(freed, 1);
        assert_eq!(count_towers(&harness.world, play, None), 1);
        let notifies = harness.sent::<FoundationNotify>();
        let info = notifies.last().unwrap().1.info.clone().unwrap();
        assert_eq!(info.status, FoundationStatus::INIT);
    }
}
