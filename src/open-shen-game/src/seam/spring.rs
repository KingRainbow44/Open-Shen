//! Statues of The Seven: the spring heal, its pool and the region revive.

use std::collections::BTreeMap;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::prop;
use open_shen_player_core::basic::props::PlayerProp;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_player_core::scene_progress::is_point_unlocked;
use open_shen_proto::game::{
    EnterTransPointRegionNotify, ExitTransPointRegionNotify, MsgParam, PlayerPropNotify,
    PropChangeReason, PropValue, ShowMessageNotify, SpringUseReq, SpringUseRsp, SvrMsgId,
    msg_param, prop_value,
};
use open_shen_resources::{ResourcePack, ScenePoint, TransPointType};
use open_shen_types::{Guid, LifeState, PointId, Retcode, SceneId, UnixMillis, Vec3};
use open_shen_world_combat::{
    Blocked, FightProps, HpChange, HpOutcome, HpReason, Life, PropChangeParam, ReviveHp,
    ReviveRules, change_hp, revive,
};
use open_shen_world_scene::area::CurrentArea;
use open_shen_world_scene::default_main_scene;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::entity::Transform;
use open_shen_world_scene::events::{EnteredScene, LeftScene};
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::scene::SceneRoot;
use open_shen_world_scene::team::{current_avatar, on_field};
use open_shen_world_scene::world::WorldState;
use open_shen_world_scene::world::spring::{
    SpringRules, SpringUse, change_pool, edit_spring_pool, recover, spring_heal, spring_pool,
};
use tracing::{debug, warn};

const STATE_PERIOD: Duration = Duration::from_secs(1);
/// Plane distance to a statue that counts as nearby.
const NEARBY_TOWER_M: f32 = 30.0;
/// Slot 0 is the distance in metres.
///
/// The slot order is a guess.
const CHECK_DISTANCE: &str = "CONST_VALUE_DISTANCE_CHECK";
/// Used when the row is unreadable.
const CHECK_DISTANCE_FALLBACK_M: f32 = 50.0;

/// The statue region the client reported entering, and when.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
struct StatueRegion {
    point: PointId,
    entered_at: UnixMillis,
}

#[derive(Resource, Clone, Copy, Debug)]
struct SpringCheckDistance(f32);

/// Cached max per scene.
///
/// Dropped on the owner's statue unlock and on each entry.
#[derive(Resource, Clone, Debug, Default)]
struct SpringMaxVolumes(BTreeMap<SceneId, f32>);

pub(super) fn register(r: &mut Registrar) {
    r.init_world(init);

    r.on_request(spring_use);

    r.on_notify(enter_trans_point_region);
    r.on_notify(exit_trans_point_region);

    r.on_event(point_unlocked);
    r.on_event(entered_scene);
    r.on_event(left_scene);
}

fn init(world: &mut World, init: &WorldInit) {
    let consts = &init.data.item().const_values;
    let rules = SpringRules::from_consts(consts).unwrap_or_else(|| {
        warn!("the pack's spring consts are unreadable, the 7.2 values stand in");
        SpringRules::default()
    });
    let distance = consts
        .u32_at(CHECK_DISTANCE, 0)
        .map_or(CHECK_DISTANCE_FALLBACK_M, |metres| metres as f32);
    world.insert_resource(rules);
    world.insert_resource(SpringCheckDistance(distance));
    world.init_resource::<SpringMaxVolumes>();

    let spec = TimerSpec {
        clock: Clock::Wall,
        delay: STATE_PERIOD,
        repeat: Repeat::Every(STATE_PERIOD),
        owner: world.resource::<WorldState>().root,
        callback: on_state_timer,
        payload: 0,
    };
    if let Err(error) = schedule(world, spec) {
        warn!("the spring timer is not scheduled, statues neither refill nor heal: {error}");
    }
}

fn spring_use(world: &mut World, ctx: &HandlerCtx, req: SpringUseReq) -> SpringUseRsp {
    let retcode = match use_at_statue(world, ctx.player, Guid(req.guid)) {
        Ok(()) => Retcode::SUCC,
        Err(retcode) => retcode,
    };

    SpringUseRsp {
        retcode: retcode.0,
        guid: req.guid,
        ..SpringUseRsp::default()
    }
}

/// Heals the avatar at the statue of the player's area, which they must stand near.
///
/// The avatar switch feature gate is not modelled.
fn use_at_statue(world: &mut World, player: Entity, guid: Guid) -> Result<(), Retcode> {
    let avatar = world
        .resource::<GuidIndex>()
        .get(guid)
        .filter(|&avatar| owner_of(world, avatar).map(|(owner, _)| owner) == Some(player))
        .ok_or(Retcode::CAN_NOT_FIND_AVATAR)?;
    let presence = world
        .get::<ScenePresence>(player)
        .filter(|presence| presence.kind == SceneKind::BigWorld)
        .copied()
        .ok_or(Retcode::FAIL)?;
    let current = current_avatar(world, player).ok_or(Retcode::FAIL)?;

    let scene = presence.scene_id;
    let tower_pos = area_statue_pos(world, player, scene)?;
    check_reach(world, player, current, tower_pos)?;

    use_spring(world, scene, avatar, SpringUse::Manual, PointId(0))
}

fn area_statue_pos(world: &World, player: Entity, scene: SceneId) -> Result<Vec3, Retcode> {
    let level1 = world
        .get::<CurrentArea>(player)
        .map_or(0, |area| area.level1.0);
    let data = world.resource::<GameData>().0.clone();
    let tables = data.scene();

    let area = tables.first_level_area(level1).ok_or(Retcode::FAIL)?;
    if area.tower_point_id.0 == 0 {
        return Err(Retcode::NO_SPRING_IN_AREA);
    }

    let tower = trans_point(&data, scene, area.tower_point_id).ok_or(Retcode::FAIL)?;
    if tower.trans_type != TransPointType::Tower || tower.is_forbid_avatar_auto_use_spring {
        return Err(Retcode::FAIL);
    }

    Ok(tower.pos)
}

fn check_reach(
    world: &World,
    player: Entity,
    current: Entity,
    tower_pos: Vec3,
) -> Result<(), Retcode> {
    let reach = world.resource::<SpringCheckDistance>().0;
    let pos = world
        .get::<Transform>(current)
        .map_or(Vec3::ZERO, |at| at.pos);
    if pos.distance(tower_pos) > reach {
        debug!(
            "{player} uses the spring {} m from the statue",
            pos.distance(tower_pos)
        );
        return Err(Retcode::DISTANCE_LONG);
    }

    Ok(())
}

/// The pool pays, then the avatar heals.
///
/// A manual use names point 0.
fn use_spring(
    world: &mut World,
    scene: SceneId,
    avatar: Entity,
    how: SpringUse,
    point: PointId,
) -> Result<(), Retcode> {
    let pool = spring_pool(world, scene).cur;
    let Some((cur_hp, max_hp)) = world
        .get::<FightProps>(avatar)
        .map(|props| (props.cur_hp(), props.max_hp()))
    else {
        return Err(Retcode::FAIL);
    };

    let rules = *world.resource::<SpringRules>();
    let Some(heal) = spring_heal(pool, cur_hp, max_hp, &rules, how) else {
        return Ok(());
    };

    change_scene_pool(world, scene, -heal.volume);

    let statue = PropChangeParam {
        reason: PropChangeReason::STATUE_RECOVER,
        params: vec![point.0],
    };
    let change = HpChange {
        prop_change: Some(statue),
        ..HpChange::new(heal.hp, HpReason::AddStatue)
    };
    match change_hp(world, avatar, change) {
        HpOutcome::Unchanged(Blocked::NotACreature | Blocked::Dead | Blocked::NotFinite) => {
            Err(Retcode::FAIL)
        }
        _ => Ok(()),
    }
}

/// The scene owner hears the new pool.
fn change_scene_pool(world: &mut World, scene: SceneId, delta: f32) {
    let max = max_volume(world, scene);
    if edit_spring_pool(world, scene, |pool| change_pool(pool, delta, max)) {
        let cur = spring_pool(world, scene).cur;
        notify_owner(world, &[(PlayerProp::CurSpringVolume, cur)]);
    }
}

fn max_volume(world: &mut World, scene: SceneId) -> f32 {
    if let Some(&max) = world.resource::<SpringMaxVolumes>().0.get(&scene) {
        return max;
    }

    let Some(max) = owner_max_volume(world, scene) else {
        return 0.0;
    };

    world
        .resource_mut::<SpringMaxVolumes>()
        .0
        .insert(scene, max);

    max
}

/// The owner's unlocked `TOWER` points.
///
/// `None` while the owner is away.
fn owner_max_volume(world: &World, scene: SceneId) -> Option<f32> {
    let owner = world.resource::<WorldState>().owner;
    let owner = world.resource::<PlayerIndex>().get(owner)?;
    let data = &world.resource::<GameData>().0;
    let Some(points) = data.scene().points.get(&scene) else {
        return Some(0.0);
    };

    let towers = points.points.iter().filter(|(_, point)| {
        point.kind.is_trans_point() && point.trans_type == TransPointType::Tower
    });
    let unlocked = towers.filter(|(id, _)| is_point_unlocked(world, owner, scene, **id));
    let max = unlocked.map(|(_, point)| point.max_spring_volume as f32);

    Some(max.sum())
}

fn trans_point(data: &ResourcePack, scene: SceneId, point: PointId) -> Option<&ScenePoint> {
    let point = data.scene().points.get(&scene)?.get(point)?;
    point.kind.is_trans_point().then_some(point)
}

fn notify_owner(world: &mut World, props: &[(PlayerProp, f32)]) {
    let owner = world.resource::<WorldState>().owner;
    if world.resource::<PlayerIndex>().get(owner).is_some() {
        send(world, Recipient::Player(owner), spring_props(props));
    }
}

/// The client reads the pool in hundredths.
fn spring_props(props: &[(PlayerProp, f32)]) -> PlayerPropNotify {
    let prop_map = props.iter().map(|&(prop, volume)| {
        let value = (volume * 100.0) as i64;
        let entry = PropValue {
            r#type: prop.id(),
            val: value,
            value: Some(prop_value::Value::Ival(value)),
            ..PropValue::default()
        };
        (prop.id(), entry)
    });

    PlayerPropNotify {
        prop_map: prop_map.collect::<BTreeMap<_, _>>(),
        ..PlayerPropNotify::default()
    }
}

/// A moved pool's notify goes first, then the max's.
fn unlock_notifies(max: f32, cur: Option<f32>) -> Vec<PlayerPropNotify> {
    let cur = cur.map(|cur| spring_props(&[(PlayerProp::CurSpringVolume, cur)]));
    let max = spring_props(&[(PlayerProp::MaxSpringVolume, max)]);

    cur.into_iter().chain([max]).collect()
}

/// The entering player hears the scene's pool.
fn entered_scene(world: &mut World, event: &EnteredScene) {
    if event.kind != SceneKind::BigWorld {
        return;
    }

    let scene = event.scene_id;
    world.resource_mut::<SpringMaxVolumes>().0.remove(&scene);

    let max = max_volume(world, scene);
    let cur = spring_pool(world, scene).cur;
    let props = [
        (PlayerProp::MaxSpringVolume, max),
        (PlayerProp::CurSpringVolume, cur),
    ];

    send(world, Recipient::Player(event.uid), spring_props(&props));
}

/// The owner unlocking a statue of its world grows the max and notifies the owner.
fn point_unlocked(world: &mut World, event: &PlayerEvent) {
    let PlayerEventKind::PointUnlocked { scene_id, point_id } = event.kind else {
        return;
    };

    if world.resource::<WorldState>().owner != event.uid {
        return;
    }

    let data = world.resource::<GameData>().0.clone();
    let added = trans_point(&data, scene_id, point_id)
        .filter(|point| point.trans_type == TransPointType::Tower)
        .map_or(0.0, |point| point.max_spring_volume as f32);
    if added <= 0.0 {
        return;
    }

    world.resource_mut::<SpringMaxVolumes>().0.remove(&scene_id);
    let max = max_volume(world, scene_id);
    let moved = edit_spring_pool(world, scene_id, |pool| change_pool(pool, added, max));
    let cur = moved.then(|| spring_pool(world, scene_id).cur);
    let owner = event.uid;
    if world.resource::<PlayerIndex>().get(owner).is_none() {
        return;
    }

    for notify in unlock_notifies(max, cur) {
        send(world, Recipient::Player(owner), notify);
    }
}

/// Leaving the scene forgets the statue, so another scene sharing its point id never matches.
fn left_scene(world: &mut World, event: &LeftScene) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    world.entity_mut(player).remove::<StatueRegion>();
}

/// Remembers the statue region and revives the dead field avatars on entering it.
fn enter_trans_point_region(
    world: &mut World,
    ctx: &HandlerCtx,
    notify: EnterTransPointRegionNotify,
) {
    let scene = SceneId(notify.scene_id);
    let point = PointId(notify.point_id);
    let data = world.resource::<GameData>().0.clone();
    let Some(tower) = trans_point(&data, scene, point) else {
        debug!(
            "{} entered the region of {point}, no trans point of {scene}",
            ctx.uid
        );
        return;
    };

    if tower.trans_type != TransPointType::Tower {
        debug!("{} entered the region of {point}, not a statue", ctx.uid);
        return;
    }

    if !tower.is_forbid_avatar_revive {
        revive_by_statue(world, ctx.player);
    }

    let region = StatueRegion {
        point,
        entered_at: world.resource::<WallClock>().now(),
    };
    world.entity_mut(ctx.player).insert(region);
}

/// Forgets the statue region the player left.
///
/// A non-statue point changes nothing.
fn exit_trans_point_region(
    world: &mut World,
    ctx: &HandlerCtx,
    notify: ExitTransPointRegionNotify,
) {
    let scene = SceneId(notify.scene_id);
    let data = world.resource::<GameData>().0.clone();
    let tower = trans_point(&data, scene, PointId(notify.point_id));
    if tower.is_some_and(|tower| tower.trans_type == TransPointType::Tower) {
        world.entity_mut(ctx.player).remove::<StatueRegion>();
    }
}

/// Revives the dead field avatars but the current one.
fn revive_by_statue(world: &mut World, player: Entity) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    let show_message = world.get::<ScenePresence>(player).is_none_or(|presence| {
        presence.scene_id == default_main_scene(&world.resource::<GameData>().0)
    });
    let current = current_avatar(world, player);
    let percent = world.resource::<ReviveRules>().hurt_revive_hp_percent;

    for avatar in on_field(world, player) {
        let dead = world
            .get::<Life>(avatar)
            .is_some_and(|life| life.state == LifeState::Dead);
        if Some(avatar) == current || !dead {
            continue;
        }
        let hp = ReviveHp::Ratio(percent / 100.0);
        if let Err(error) = revive(world, avatar, hp, HpReason::AddStatue) {
            warn!("{player}'s avatar is not revived at the statue: {error}");
            continue;
        }
        if show_message {
            let avatar_id = world
                .get::<Avatar>(avatar)
                .map_or(0, |avatar| avatar.avatar_id.0);
            send(world, Recipient::Player(uid), revived_message(avatar_id));
        }
    }
}

fn revived_message(avatar_id: u32) -> ShowMessageNotify {
    let param = MsgParam {
        param: Some(msg_param::Param::IntParam(avatar_id)),
        ..MsgParam::default()
    };
    ShowMessageNotify {
        msg_id: SvrMsgId::AVATAR_REVIVE_BY_STATUE,
        params: vec![param],
        ..ShowMessageNotify::default()
    }
}

/// Refills the pools, then checks each player's avatar state.
fn on_state_timer(world: &mut World, _: Fired) {
    refill_pools(world);

    let players: Vec<Entity> = world
        .resource::<PlayerIndex>()
        .iter()
        .map(|(_, player)| player)
        .collect();
    for player in players {
        check_avatar_state(world, player);
    }
}

fn refill_pools(world: &mut World) {
    let Some(mut scenes) = world.try_query::<&SceneRoot>() else {
        return;
    };
    let mut scenes: Vec<SceneId> = scenes
        .iter(world)
        .filter(|root| root.kind == SceneKind::BigWorld)
        .map(|root| root.id)
        .collect();
    // Sorted so which refilled pool notifies last, and so sticks, is stable.
    scenes.sort_unstable();
    let now = world.resource::<WallClock>().now().0;
    let rules = *world.resource::<SpringRules>();

    for scene in scenes {
        let max = max_volume(world, scene);
        let refilled = edit_spring_pool(world, scene, |pool| {
            if pool.last_recover_ms == 0 {
                pool.last_recover_ms = now;
            }
            recover(pool, max, now, &rules)
        });
        if refilled {
            let cur = spring_pool(world, scene).cur;
            notify_owner(world, &[(PlayerProp::CurSpringVolume, cur)]);
        }
    }
}

/// Near an unlocked statue: revive, then auto heal.
fn check_avatar_state(world: &mut World, player: Entity) {
    let Some(region) = world.get::<StatueRegion>(player).copied() else {
        return;
    };

    let Some(presence) = world.get::<ScenePresence>(player).copied() else {
        return;
    };

    if presence.kind != SceneKind::BigWorld {
        return;
    }

    let Some(current) = current_avatar(world, player) else {
        return;
    };

    let scene = presence.scene_id;
    let data = world.resource::<GameData>().0.clone();
    let Some(tower) = trans_point(&data, scene, region.point) else {
        return;
    };

    if !near_unlocked_statue(world, player, current, region.point, tower, scene) {
        return;
    }

    if !tower.is_forbid_avatar_revive {
        revive_by_statue(world, player);
    }

    let delay = world.resource::<SpringRules>().auto_recover_delay;
    let now = world.resource::<WallClock>().now();
    let waited = now.0.saturating_sub(region.entered_at.0) > delay.as_millis() as u64;
    if !tower.is_forbid_avatar_auto_use_spring && waited {
        auto_use_spring(world, player, scene, region.point);
    }
}

fn near_unlocked_statue(
    world: &World,
    player: Entity,
    current: Entity,
    point: PointId,
    tower: &ScenePoint,
    scene: SceneId,
) -> bool {
    let pos = world
        .get::<Transform>(current)
        .map_or(Vec3::ZERO, |at| at.pos);
    is_point_unlocked(world, player, scene, point)
        && tower.trans_type == TransPointType::Tower
        && pos.xz().distance(tower.pos.xz()) < NEARBY_TOWER_M
}

/// Heals the field avatars in order, as the owner's auto use switch and percent say.
fn auto_use_spring(world: &mut World, player: Entity, scene: SceneId, point: PointId) {
    let owner = world.resource::<WorldState>().owner;
    let Some(owner) = world.resource::<PlayerIndex>().get(owner) else {
        return;
    };

    if prop(world, owner, PlayerProp::IsSpringAutoUse) == 0 {
        return;
    }

    let percent = u32::try_from(prop(world, owner, PlayerProp::SpringAutoUsePercent)).unwrap_or(0);
    for avatar in on_field(world, player) {
        if spring_pool(world, scene).cur <= 0.0 {
            break;
        }
        let how = SpringUse::Auto { percent };
        if let Err(retcode) = use_spring(world, scene, avatar, how, point) {
            debug!("{player}'s avatar heals nothing at statue {point}: {retcode:?}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn props_of(notify: &PlayerPropNotify) -> Vec<(u32, i64)> {
        let props = notify.prop_map.values();
        props.map(|prop| (prop.r#type, prop.val)).collect()
    }

    #[test]
    fn an_unlock_sends_the_moved_pool_then_the_max_apart() {
        let moved = unlock_notifies(1500.0, Some(300.0));
        let full = unlock_notifies(1500.0, None);

        let (cur, max) = (
            PlayerProp::CurSpringVolume.id(),
            PlayerProp::MaxSpringVolume.id(),
        );
        let moved: Vec<_> = moved.iter().map(props_of).collect();
        assert_eq!(moved, [vec![(cur, 30_000)], vec![(max, 150_000)]]);
        let full: Vec<_> = full.iter().map(props_of).collect();
        assert_eq!(full, [vec![(max, 150_000)]]);
    }
}
