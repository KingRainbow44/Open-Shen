//! An angler's steps, official `playerEnterFishing` to `doExitFishing`, and the cast filter.

use open_shen_ecs::prelude::*;
use open_shen_lua::ScriptEvent;
use open_shen_proto::game::{
    ExitFishingRsp, FishAttractNotify, FishBaitGoneNotify, FishBattleEndRsp, FishBattleResult,
    FishChosenNotify, FishEscapeNotify, FishEscapeReason, VisionType,
};
use open_shen_resources::FishBaitFeature;
use open_shen_types::{ConfigId, EntityId, ItemId, Retcode, Uid};
use open_shen_world_ability::{
    GroupTarget as AbilityTarget, attach_ability_groups, detach_ability_groups,
};
use open_shen_world_combat::InCombat;
use open_shen_world_group::consts::EventType;
use open_shen_world_group::group::FromGroup;
use open_shen_world_scene::authority::force_authority;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::entity::despawn_entities;
use open_shen_world_scene::ids::{InScene, entity_by_id};
use open_shen_world_scene::peer::peer_of;
use open_shen_world_scene::team::current_avatar;

use super::upkeep::{notify_pool_data, refresh_daily};
use super::{
    Angler, AnglerExited, BattleEnd, BattleEnded, Cast, Catch, Enter, Fish, FishPool, FishPoolSave,
    FishState, FishingRules, Notify, PoolFish, PoolLimit, STATE_EMPTY, angler_of, angling_pool,
    fish_feature_tags, is_live_fish, kill_fish, live_fish, occupied_fish, plane_distance,
    player_uid, position, raise_pool_event, send_scene, set_pool_state, with_angler,
};
use crate::client::ClientGadget;
use crate::gadget::{MISS, now_s};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Filter {
    Cast,
    Wait,
}

/// Official `playerEnterFishing` up to the team swap, which the seam runs between this and `enter`.
pub fn check_enter(world: &World, player: Entity, pool_id: EntityId) -> Result<Enter, Retcode> {
    let uid = player_uid(world, player).ok_or(Retcode::FAIL)?;
    let scene = world
        .get::<ScenePresence>(player)
        .ok_or(Retcode::FAIL)?
        .scene;
    let pool = entity_by_id(world, scene, pool_id).ok_or(Retcode::FAIL)?;
    let held = world.get::<FishPool>(pool).ok_or(Retcode::FAIL)?;
    let data = &world.resource::<GameData>().0;
    if data.gadget().fish_pools.get(held.pool_id).is_none() {
        return Err(Retcode::FAIL);
    }

    let avatar = current_avatar(world, player).ok_or(Retcode::FAIL)?;
    let rules = world.resource::<FishingRules>();
    if plane_distance(world, avatar, pool) > rules.max_distance {
        return Err(Retcode::FISHING_MAX_DISTANCE);
    }
    if world.get::<InCombat>(avatar).is_some() {
        return Err(Retcode::FISHING_IN_COMBAT);
    }
    if held.anglers.contains_key(&uid) {
        return Ok(Enter::Angling);
    }

    Ok(Enter::New(pool))
}

/// The rest of `playerEnterFishing`: the angler, the old pool left, the ability groups.
pub fn enter(world: &mut World, player: Entity, pool: Entity) {
    let Some(uid) = player_uid(world, player) else {
        return;
    };
    let before = angling_pool(world, uid).filter(|before| *before != pool);
    let now = now_s(world);
    let Some(mut held) = world.get_mut::<FishPool>(pool) else {
        return;
    };
    let pool_id = held.pool_id;
    held.anglers.insert(uid, Angler::new(now));

    if let Some(before) = before {
        exit_pool(world, before, uid, Notify::Send);
    }

    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.gadget().fish_pools.get(pool_id) else {
        return;
    };
    if !row.ability_group.is_empty() {
        let names = [row.ability_group.as_str()];
        attach_ability_groups(world, player, AbilityTarget::Avatars, names);
    }
    if !row.team_ability_group.is_empty() {
        let names = [row.team_ability_group.as_str()];
        attach_ability_groups(world, player, AbilityTarget::Team, names);
    }
}

/// Official `playerStartFishing`; a second start is 0 and raises nothing.
pub fn start(world: &mut World, player: Entity, rod: EntityId) -> Result<(), Retcode> {
    let uid = player_uid(world, player).ok_or(Retcode::FAIL)?;
    let pool = angling_pool(world, uid).ok_or(Retcode::FAIL)?;
    let started = with_angler(world, pool, uid, |angler| {
        let first = !angler.started;
        angler.started = true;
        if first {
            angler.rod = Some(rod);
        }
        first
    });
    if started != Some(true) {
        return Ok(());
    }

    let pool_id = world.get::<FishPool>(pool).map_or(0, |held| held.pool_id);
    let config_id = world
        .get::<FromGroup>(pool)
        .map_or(ConfigId(0), |from| from.config_id);
    let evt = ScriptEvent {
        param1: config_id.0.into(),
        param2: pool_id.into(),
        uid: Some(uid),
        ..ScriptEvent::default()
    };
    raise_pool_event(world, pool, EventType::FishingStart, evt);
    Ok(())
}

/// Official `playerCastRod`; `has_bait` is the seam's bag check. Returns the fish it shocked.
pub fn cast(world: &mut World, player: Entity, cast: Cast, has_bait: bool) -> Result<u32, Retcode> {
    let uid = player_uid(world, player).ok_or(Retcode::FAIL)?;
    let pool = angling_pool(world, uid).ok_or(Retcode::FAIL)?;
    let angler = angler_of(world, pool, uid).ok_or(Retcode::NOT_IN_FISHING)?;
    if angler.state == FishState::Cast {
        return Err(Retcode::FISH_STATE_ERROR);
    }

    let pool_id = world.get::<FishPool>(pool).map_or(0, |held| held.pool_id);
    let data = world.resource::<GameData>().0.clone();
    let bait = data
        .gadget()
        .fish_baits
        .get(cast.bait.0)
        .ok_or(Retcode::FAIL)?;
    if !bait.pool_id_list.is_empty() && !bait.pool_id_list.contains(&pool_id) {
        return Err(Retcode::FISH_BAIT_LIMIT);
    }
    if !has_bait {
        return Err(Retcode::ITEM_COUNT_NOT_ENOUGH);
    }
    let pool_pos = position(world, pool).ok_or(Retcode::FAIL)?;
    if cast.pos.xz().distance(pool_pos.xz()) > world.resource::<FishingRules>().max_distance {
        return Err(Retcode::FISHING_MAX_DISTANCE);
    }

    let now = now_s(world);
    with_angler(world, pool, uid, |angler| {
        angler.set_state(FishState::Cast, now);
        angler.cast_pos = cast.pos;
        angler.bait = cast.bait;
        angler.bladder = Some(cast.bladder);
    });

    Ok(filter(world, pool, uid, Filter::Cast))
}

/// Official `castRodByGm`, `target` else the first fish; also mid-cast, as 7.2 bites only then.
pub fn cast_by_gm(
    world: &mut World,
    player: Entity,
    bait: ItemId,
    has_bait: bool,
    target: Option<EntityId>,
) -> Result<EntityId, Retcode> {
    let uid = player_uid(world, player).ok_or(Retcode::FAIL)?;
    let pool = angling_pool(world, uid).ok_or(Retcode::NOT_IN_FISHING)?;
    let angler = angler_of(world, pool, uid).ok_or(Retcode::NOT_IN_FISHING)?;
    if !matches!(
        angler.state,
        FishState::None | FishState::Cast | FishState::End
    ) {
        return Err(Retcode::FISH_STATE_ERROR);
    }
    if !has_bait {
        return Err(Retcode::ITEM_COUNT_NOT_ENOUGH);
    }
    let fish = live_fish(world, pool)
        .into_iter()
        .find(|fish| target.is_none_or(|target| fish.id == target))
        .ok_or(Retcode::FISH_GONE_AWAY)?;

    let now = now_s(world);
    let cast_pos = match angler.state {
        FishState::Cast => angler.cast_pos,
        _ => position(world, pool).unwrap_or_default(),
    };
    with_angler(world, pool, uid, |angler| {
        angler.set_state(FishState::Choose, now);
        angler.cast_pos = cast_pos;
        angler.bait = bait;
        angler.fish = Some(fish.entity);
    });
    if let Some(peer) = peer_of(world, uid) {
        force_authority(world, fish.entity, peer);
    }

    let chosen = FishChosenNotify {
        fish_id: fish.id.raw(),
        ..FishChosenNotify::default()
    };
    send(world, Recipient::Player(uid), chosen);
    Ok(fish.id)
}

/// Official `fishBite` before its bait cost, which the seam pays; the bait to pay.
pub fn check_bite(world: &World, player: Entity) -> Result<ItemId, Retcode> {
    let uid = player_uid(world, player).ok_or(Retcode::FAIL)?;
    let pool = angling_pool(world, uid).ok_or(Retcode::FAIL)?;
    let angler = angler_of(world, pool, uid).ok_or(Retcode::NOT_IN_FISHING)?;
    if angler.state != FishState::Choose {
        return Err(Retcode::FISH_STATE_ERROR);
    }
    if !angler.fish.is_some_and(|fish| is_live_fish(world, fish)) {
        return Err(Retcode::FISH_GONE_AWAY);
    }

    Ok(angler.bait)
}

/// The rest of `fishBite`, once the bait is paid.
pub fn bite(world: &mut World, player: Entity) {
    let Some(uid) = player_uid(world, player) else {
        return;
    };
    let Some(pool) = angling_pool(world, uid) else {
        return;
    };
    let now = now_s(world);
    with_angler(world, pool, uid, |angler| {
        angler.set_state(FishState::Bite, now)
    });

    let gone = FishBaitGoneNotify {
        uid: uid.0,
        ..FishBaitGoneNotify::default()
    };
    send_scene(world, pool, gone);
}

/// Official `fishBattleBegin`.
pub fn begin_battle(world: &mut World, player: Entity) -> Result<(), Retcode> {
    let uid = player_uid(world, player).ok_or(Retcode::FAIL)?;
    let pool = angling_pool(world, uid).ok_or(Retcode::FAIL)?;
    let angler = angler_of(world, pool, uid).ok_or(Retcode::NOT_IN_FISHING)?;
    if angler.state != FishState::Bite {
        return Err(Retcode::FISH_STATE_ERROR);
    }

    let now = now_s(world);
    with_angler(world, pool, uid, |angler| {
        angler.set_state(FishState::Qte, now)
    });
    Ok(())
}

/// Official `fishBattleEnd`'s checks; out of the QTE it fails the cast as `CANCEL`.
pub fn check_battle_end(world: &mut World, player: Entity) -> Result<BattleEnd, Retcode> {
    let uid = player_uid(world, player).ok_or(Retcode::FAIL)?;
    let pool = angling_pool(world, uid).ok_or(Retcode::FAIL)?;
    let mut angler = angler_of(world, pool, uid).ok_or(Retcode::NOT_IN_FISHING)?;
    let pool_id = world.get::<FishPool>(pool).map_or(0, |held| held.pool_id);
    let data = world.resource::<GameData>().0.clone();
    if data.gadget().fish_pools.get(pool_id).is_none() {
        return Err(Retcode::FAIL);
    }
    if angler.state != FishState::Qte {
        fail(
            world,
            pool,
            uid,
            &mut angler,
            Notify::Silent,
            FishBattleResult::CANCEL,
        );
        with_angler(world, pool, uid, |held| *held = angler);
        return Ok(BattleEnd::Cancelled);
    }

    let now = now_s(world);
    let battle_min_s = world.resource::<FishingRules>().battle_min_s;
    if angler.changed_s.saturating_add(battle_min_s) > now {
        return Err(Retcode::FISHING_BATTLE_TOO_SHORT);
    }
    let fish = angler
        .fish
        .filter(|fish| is_live_fish(world, *fish))
        .ok_or(Retcode::FAIL)?;
    let fish_id = world.get::<Fish>(fish).map_or(0, |held| held.fish_id);

    Ok(BattleEnd::Hooked(Catch {
        pool,
        pool_id,
        fish,
        fish_id,
    }))
}

/// Official `onFishingSucc`'s pool half and `tryGrantFishReward`'s daily limit.
pub fn take_catch(world: &mut World, catch: &Catch) -> Result<(), PoolLimit> {
    if let Some(mut save) = world.get_mut::<FishPoolSave>(catch.pool) {
        match save.cached.get(&catch.fish_id).copied() {
            Some(owed) if owed > 1 => {
                save.cached.insert(catch.fish_id, owed - 1);
            }
            Some(_) => {
                save.cached.remove(&catch.fish_id);
            }
            None => {}
        }
    }
    let now = now_s(world);
    refresh_daily(world, catch.pool, now, Notify::Silent);

    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.gadget().fish_pools.get(catch.pool_id) else {
        return Ok(());
    };
    if row.exclude_fish.contains(&catch.fish_id) {
        return Ok(());
    }
    let today = world
        .get::<FishPoolSave>(catch.pool)
        .map_or(0, |save| save.today);
    if row.daily_limit_num != 0 && today >= row.daily_limit_num {
        return Err(PoolLimit);
    }
    if let Some(mut save) = world.get_mut::<FishPoolSave>(catch.pool) {
        save.today += 1;
    }

    notify_pool_data(world, catch.pool);
    Ok(())
}

/// Official `isFishPoolEmpty` after a host's catch: true, with state 202, when nothing is left.
pub fn empty_after_catch(world: &mut World, catch: &Catch, guest: bool) -> bool {
    let empty = world
        .get::<FishPoolSave>(catch.pool)
        .is_some_and(FishPoolSave::is_empty);
    if !empty || guest {
        return false;
    }

    set_pool_state(world, catch.pool, STATE_EMPTY);
    true
}

/// The end of `fishBattleEnd`: the fish leaves, the cast ends, `FISHING_QTE_FINISH`.
pub fn finish_battle(world: &mut World, player: Entity, catch: &Catch, end: BattleEnded) {
    let Some(uid) = player_uid(world, player) else {
        return;
    };
    let vision = if end.result == FishBattleResult::SUCC {
        VisionType::FISH_QTE_SUCC
    } else {
        VisionType::FISH_BIG_SHOCK
    };
    kill_fish(world, catch.pool, catch.fish, vision);

    let now = now_s(world);
    with_angler(world, catch.pool, uid, |angler| {
        angler.set_state(FishState::End, now);
        angler.fish = None;
    });

    let evt = ScriptEvent {
        param1: catch.fish_id.into(),
        param2: i64::from(end.result == FishBattleResult::SUCC),
        param3: i64::from(end.rewarded),
        param4: end.max_bonus_time.into(),
        source_eid: world.get::<InScene>(catch.pool).map(|at| at.id),
        uid: Some(uid),
        ..ScriptEvent::default()
    };
    raise_pool_event(world, catch.pool, EventType::FishingQteFinish, evt);
}

/// Official `playerExitFishing` on the player's current pool, if any.
pub fn exit(world: &mut World, player: Entity, notify: Notify) {
    let Some(uid) = player_uid(world, player) else {
        return;
    };
    if let Some(pool) = angling_pool(world, uid) {
        exit_pool(world, pool, uid, notify);
    }
}

/// Official `doExitFishing`, then `ExitFishingRsp` when notified.
pub(super) fn exit_pool(world: &mut World, pool: Entity, uid: Uid, notify: Notify) {
    let Some(mut angler) = world
        .get_mut::<FishPool>(pool)
        .and_then(|mut held| held.anglers.remove(&uid))
    else {
        return;
    };
    fail(
        world,
        pool,
        uid,
        &mut angler,
        Notify::Silent,
        FishBattleResult::EXIT,
    );

    let pool_id = world.get::<FishPool>(pool).map_or(0, |held| held.pool_id);
    let player = world.resource::<PlayerIndex>().get(uid);
    let data = world.resource::<GameData>().0.clone();
    if let (Some(player), Some(row)) = (player, data.gadget().fish_pools.get(pool_id)) {
        detach_ability_groups(
            world,
            player,
            AbilityTarget::Avatars,
            [row.ability_group.as_str()],
        );
        let team = [row.team_ability_group.as_str()];
        detach_ability_groups(world, player, AbilityTarget::Team, team);
    }

    if let Some(scene) = world.get::<InScene>(pool).map(|at| at.scene) {
        let rods = own_rods(world, scene, uid, [angler.rod, angler.bladder]);
        despawn_entities(world, &rods, MISS);
    }

    emit(world, AnglerExited { uid, pool, pool_id });
    let evt = ScriptEvent {
        uid: Some(uid),
        ..ScriptEvent::default()
    };
    raise_pool_event(world, pool, EventType::FishingStop, evt);
    if notify == Notify::Send {
        send(world, Recipient::Player(uid), ExitFishingRsp::default());
    }
}

/// Official `delRodLocalGadget`: only the angler's own client gadgets; the ids are the client's.
fn own_rods(world: &World, scene: Entity, uid: Uid, ids: [Option<EntityId>; 2]) -> Vec<Entity> {
    ids.into_iter()
        .flatten()
        .filter_map(|id| entity_by_id(world, scene, id))
        .filter(|rod| {
            world
                .get::<ClientGadget>(*rod)
                .is_some_and(|client| client.creator == uid)
        })
        .collect()
}

/// Official `failFishing` on an angler the caller holds and writes back.
pub(super) fn fail(
    world: &mut World,
    pool: Entity,
    uid: Uid,
    angler: &mut Angler,
    notify: Notify,
    result: FishBattleResult,
) {
    let now = now_s(world);
    if let Some(fish) = angler.fish.filter(|fish| is_live_fish(world, *fish)) {
        let fish_id = world.get::<Fish>(fish).map_or(0, |held| held.fish_id);
        if angler.state == FishState::Qte {
            kill_fish(world, pool, fish, VisionType::FISH_BIG_SHOCK);
        } else {
            shock_fish(world, pool, fish, now);
        }
        if result == FishBattleResult::TIMEOUT && angler.state > FishState::Choose {
            let evt = ScriptEvent {
                param1: fish_id.into(),
                uid: Some(uid),
                ..ScriptEvent::default()
            };
            raise_pool_event(world, pool, EventType::FishingTimeoutFlee, evt);
        }
    }
    if angler.state == FishState::Choose {
        let gone = FishBaitGoneNotify {
            uid: uid.0,
            ..FishBaitGoneNotify::default()
        };
        send_scene(world, pool, gone);
    }

    let need_end = angler.state > FishState::None && angler.state != FishState::End;
    angler.fish = None;
    angler.set_state(FishState::End, now);

    if notify == Notify::Send && need_end {
        let rsp = FishBattleEndRsp {
            battle_result: result,
            ..FishBattleEndRsp::default()
        };
        send(world, Recipient::Player(uid), rsp);
    }
}

/// Official `shockFish` with its notify.
fn shock_fish(world: &mut World, pool: Entity, fish: Entity, now: u32) {
    if let Some(mut held) = world.get_mut::<Fish>(fish) {
        held.last_shock_s = now;
    }
    let Some(id) = world.get::<InScene>(fish).map(|at| at.id) else {
        return;
    };

    let escape = FishEscapeNotify {
        fish_id_list: vec![id.raw()],
        pos: position(world, fish).map(to_vector),
        reason: FishEscapeReason::SHOCKED,
        ..FishEscapeNotify::default()
    };
    send_scene(world, pool, escape);
}

/// Official `anglerFilterFish`: fish in reach of the cast flee, are attracted or are chosen.
pub(super) fn filter(world: &mut World, pool: Entity, uid: Uid, mode: Filter) -> u32 {
    let Some(angler) = angler_of(world, pool, uid) else {
        return 0;
    };
    let data = world.resource::<GameData>().0.clone();
    let now = now_s(world);
    let shock_s = world.resource::<FishingRules>().shock_s;
    let occupied = occupied_fish(world, pool);
    let bait = data.gadget().fish_baits.get(angler.bait.0);

    let mut seen = Vec::new();
    let mut sightings = Vec::new();
    for PoolFish {
        entity: fish,
        id,
        fish: held,
    } in live_fish(world, pool)
    {
        if occupied.contains(&fish) {
            continue;
        }
        let (Some(row), Some(pos)) = (data.gadget().fish.get(held.fish_id), position(world, fish))
        else {
            continue;
        };
        let tags = fish_feature_tags(&data, row.monster_id);
        sightings.push(Sighting {
            distance: angler.cast_pos.xz().distance(pos.xz()),
            flee_range: row.flee_range,
            attract_range: row.attract_range,
            calm: held.last_shock_s.saturating_add(shock_s) < now,
            feature: bait.and_then(|bait| bait.feature_for(&tags)),
        });
        seen.push((fish, id));
    }
    let filtered = filter_fish(&sightings, mode == Filter::Cast);

    for &index in &filtered.flee {
        if let Some(mut held) = world.get_mut::<Fish>(seen[index].0) {
            held.last_shock_s = now;
        }
    }
    if let Some(index) = filtered.chosen {
        let (fish, id) = seen[index];
        with_angler(world, pool, uid, |angler| {
            angler.set_state(FishState::Choose, now);
            angler.fish = Some(fish);
        });
        if let Some(peer) = peer_of(world, uid) {
            force_authority(world, fish, peer);
        }
        let chosen = FishChosenNotify {
            fish_id: id.raw(),
            ..FishChosenNotify::default()
        };
        send(world, Recipient::Player(uid), chosen);
    }
    let ids = |indices: &[usize]| -> Vec<u32> {
        indices.iter().map(|index| seen[*index].1.raw()).collect()
    };
    if !filtered.attract.is_empty() {
        let attract = FishAttractNotify {
            fish_id_list: ids(&filtered.attract),
            pos: Some(to_vector(angler.cast_pos)),
            uid: uid.0,
            ..FishAttractNotify::default()
        };
        send_scene(world, pool, attract);
    }
    if mode == Filter::Cast && !filtered.flee.is_empty() {
        let escape = FishEscapeNotify {
            fish_id_list: ids(&filtered.flee),
            pos: Some(to_vector(angler.cast_pos)),
            uid: uid.0,
            reason: FishEscapeReason::SHOCKED,
            ..FishEscapeNotify::default()
        };
        send_scene(world, pool, escape);
        return u32::try_from(filtered.flee.len()).unwrap_or(u32::MAX);
    }

    0
}

/// One fish as the filter sees it from the cast point.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Sighting {
    distance: f32,
    flee_range: f32,
    attract_range: f32,
    /// Not shocked within the shock time.
    calm: bool,
    feature: Option<FishBaitFeature>,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Filtered {
    chosen: Option<usize>,
    attract: Vec<usize>,
    flee: Vec<usize>,
}

/// The pure half of `anglerFilterFish`, over sightings in entity id order.
fn filter_fish(sightings: &[Sighting], cast: bool) -> Filtered {
    let mut filtered = Filtered::default();
    let mut least = f32::MAX;
    for (index, sighting) in sightings.iter().enumerate() {
        if cast && sighting.flee_range >= sighting.distance {
            filtered.flee.push(index);
            continue;
        }
        let Some(feature) = sighting.feature.filter(|_| sighting.calm) else {
            continue;
        };
        if sighting.distance > sighting.attract_range * feature.bonus_range {
            continue;
        }

        filtered.attract.push(index);
        let weight = sighting.distance * feature.weight;
        if weight > f32::EPSILON && weight < least {
            least = weight;
            filtered.chosen = Some(index);
        }
    }
    if let Some(chosen) = filtered.chosen {
        filtered.attract.retain(|index| *index != chosen);
    }

    filtered
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use open_shen_types::{UnixMillis, Vec3};
    use open_shen_world_scene::entity::Transform;
    use open_shen_world_scene::ids::EntityIndex;
    use open_shen_world_scene::peer::Peers;

    use super::*;
    use crate::client::{ClientGadgetEcho, ClientGadgetLife};

    const ANGLER: Uid = Uid(1);
    const OTHER: Uid = Uid(2);

    /// An entity of `scene` with `raw` as its id, a client gadget when it has a creator.
    fn placed(world: &mut World, scene: Entity, raw: u32, creator: Option<Uid>) -> EntityId {
        let id = EntityId::from_raw(raw);
        let entity = world.spawn(InScene { scene, id }).id();
        if let Some(creator) = creator {
            let client = ClientGadget {
                creator,
                prop_owner: None,
                life: ClientGadgetLife::UntilDestroyed,
                echo: ClientGadgetEcho::default(),
            };
            world.entity_mut(entity).insert(client);
        }

        id
    }

    #[test]
    fn exit_takes_only_the_anglers_own_client_gadgets_as_its_rods() {
        let mut world = World::new();
        world.init_resource::<EntityIndex>();
        let scene = world.spawn_empty().id();
        let rod = placed(&mut world, scene, 0x0C00_0001, Some(ANGLER));
        let foreign_rod = placed(&mut world, scene, 0x0C00_0002, Some(OTHER));
        let avatar = placed(&mut world, scene, 0x0100_0001, None);
        let pool = placed(&mut world, scene, 0x0800_0001, None);

        let rods = own_rods(&world, scene, ANGLER, [Some(rod), Some(foreign_rod)]);
        let forged = own_rods(&world, scene, ANGLER, [Some(avatar), Some(pool)]);

        let rod_entity = world.resource::<EntityIndex>().get(scene, rod).unwrap();
        assert_eq!(rods, [rod_entity]);
        assert!(forged.is_empty());
    }

    fn sighting(distance: f32, feature: Option<(f32, f32)>) -> Sighting {
        Sighting {
            distance,
            flee_range: 1.0,
            attract_range: 5.0,
            calm: true,
            feature: feature.map(|(weight, bonus_range)| FishBaitFeature {
                feature_tag: 9201,
                weight,
                bonus_range,
            }),
        }
    }

    #[test]
    fn a_cast_shocks_fish_in_flee_range_and_chooses_the_least_weighted_distance() {
        let sightings = [
            sighting(0.5, Some((1.0, 1.0))),
            sighting(4.0, Some((1.0, 1.0))),
            sighting(3.0, Some((1.0, 1.0))),
            sighting(9.0, Some((1.0, 1.0))),
        ];

        let cast = filter_fish(&sightings, true);
        assert_eq!(
            cast,
            Filtered {
                chosen: Some(2),
                attract: vec![1],
                flee: vec![0],
            }
        );
        let wait = filter_fish(&sightings, false);
        assert_eq!((wait.chosen, wait.flee.len()), (Some(0), 0));
    }

    const POOL_POS: Vec3 = Vec3::new(10.0, 0.0, 20.0);
    const BAIT: ItemId = ItemId(111_023);

    /// A pool with `ANGLER` angling at it and fish of entity ids `0x0200_0001` and `0x0200_0002`.
    fn angling() -> (World, Entity, Entity) {
        let mut world = World::new();
        world.init_resource::<Outbox>();
        world.init_resource::<Peers>();
        world.insert_resource(WallClock::new(UnixMillis(1_000_000)));
        let scene = world.spawn_empty().id();
        let player = world.spawn(PlayerUid(ANGLER)).id();
        let transform = Transform {
            pos: POOL_POS,
            rot: Vec3::ZERO,
        };
        let pool = world.spawn(transform).id();
        let mut fish = BTreeSet::new();
        for raw in [0x0200_0002, 0x0200_0001] {
            let id = EntityId::from_raw(raw);
            let held = Fish {
                fish_id: 1,
                pool,
                last_shock_s: 0,
            };
            fish.insert(world.spawn((InScene { scene, id }, held)).id());
        }
        let held = FishPool {
            pool_id: 1002,
            areas: Vec::new(),
            last_refresh_s: 0,
            last_disperse_s: 0,
            fish,
            anglers: BTreeMap::from([(ANGLER, Angler::new(0))]),
        };
        world.entity_mut(pool).insert(held);

        (world, player, pool)
    }

    fn chosen(world: &mut World) -> Vec<u32> {
        let sent = world.resource_mut::<Outbox>().take();
        let notifies = sent
            .into_iter()
            .filter_map(|outbound| FishChosenNotify::try_from(outbound.packet).ok());
        notifies.map(|notify| notify.fish_id).collect()
    }

    #[test]
    fn a_gm_cast_chooses_the_first_fish_or_the_named_one_as_if_cast_at_the_pool() {
        let (mut world, player, pool) = angling();

        let first = cast_by_gm(&mut world, player, BAIT, true, None);

        assert_eq!(first, Ok(EntityId::from_raw(0x0200_0001)));
        assert_eq!(chosen(&mut world), [0x0200_0001]);
        let angler = angler_of(&world, pool, ANGLER).unwrap();
        assert_eq!(
            (angler.state, angler.cast_pos, angler.bait),
            (FishState::Choose, POOL_POS, BAIT)
        );
        assert_eq!(check_bite(&world, player), Ok(BAIT));

        with_angler(&mut world, pool, ANGLER, |angler| {
            angler.set_state(FishState::End, 0)
        });
        let named = EntityId::from_raw(0x0200_0002);
        assert_eq!(
            cast_by_gm(&mut world, player, BAIT, true, Some(named)),
            Ok(named)
        );
        assert_eq!(chosen(&mut world), [0x0200_0002]);
    }

    #[test]
    fn a_gm_cast_while_the_rod_is_cast_chooses_at_once_at_the_bobber() {
        let (mut world, player, pool) = angling();
        let bobber = Vec3::new(12.0, 0.0, 21.0);
        with_angler(&mut world, pool, ANGLER, |angler| {
            angler.set_state(FishState::Cast, 0);
            angler.cast_pos = bobber;
        });

        let fish = cast_by_gm(&mut world, player, BAIT, true, None);

        assert_eq!(fish, Ok(EntityId::from_raw(0x0200_0001)));
        assert_eq!(chosen(&mut world), [0x0200_0001]);
        let angler = angler_of(&world, pool, ANGLER).unwrap();
        assert_eq!((angler.state, angler.cast_pos), (FishState::Choose, bobber));
        assert_eq!(check_bite(&world, player), Ok(BAIT));
    }

    #[test]
    fn a_gm_cast_refuses_a_chosen_fish_or_a_battle_and_keeps_the_bait_checks() {
        let (mut world, player, pool) = angling();
        let stranger = EntityId::from_raw(0x0200_0009);

        let no_bait = cast_by_gm(&mut world, player, BAIT, false, None);
        let no_such_fish = cast_by_gm(&mut world, player, BAIT, true, Some(stranger));
        let mut busy = Vec::new();
        for state in [FishState::Choose, FishState::Bite, FishState::Qte] {
            with_angler(&mut world, pool, ANGLER, |angler| {
                angler.set_state(state, 0)
            });
            busy.push(cast_by_gm(&mut world, player, BAIT, true, None));
        }
        let outsider = world.spawn(PlayerUid(OTHER)).id();
        let not_angling = cast_by_gm(&mut world, outsider, BAIT, true, None);

        assert_eq!(no_bait, Err(Retcode::ITEM_COUNT_NOT_ENOUGH));
        assert_eq!(no_such_fish, Err(Retcode::FISH_GONE_AWAY));
        assert_eq!(busy, [Err(Retcode::FISH_STATE_ERROR); 3]);
        assert_eq!(not_angling, Err(Retcode::NOT_IN_FISHING));
        assert!(chosen(&mut world).is_empty());
    }

    #[test]
    fn a_zero_weight_attracts_without_choosing_and_a_shocked_fish_is_ignored() {
        let mut shocked = sighting(2.0, Some((1.0, 1.0)));
        shocked.calm = false;
        let sightings = [
            sighting(2.0, Some((0.0, 1.0))),
            shocked,
            sighting(2.0, None),
            sighting(6.0, Some((1.0, 1.5))),
        ];

        let filtered = filter_fish(&sightings, true);
        assert_eq!(
            filtered,
            Filtered {
                chosen: Some(3),
                attract: vec![0],
                flee: Vec::new(),
            }
        );
    }
}
