//! Fontaine's launcher cannons: the client loads the avatar, the server flies it.

use open_shen_ecs::prelude::*;
use open_shen_types::{GadgetId, Uid, Vec3};
use open_shen_world_ability::exec::lua::{AbilityLuaCall, UnscriptedLuaCall};
use open_shen_world_group::group::{FromGroup, Group};
use open_shen_world_scene::entity::Transform;
use open_shen_world_scene::ids::entity_by_id;
use open_shen_world_scene::movement::route::{FollowRoute, RouteStop, follow_route};
use open_shen_world_scene::team::entities::TeamEntity;
use tracing::debug;

use crate::interact::stands_at;

const SHOOT: &str = "SLC_ArkheCannon_Shoot";

/// The coins some groups hang along a cannon's flight.
const COIN: GadgetId = GadgetId(70330503);

/// Assumed: half of the flights a coin trail shows are shorter, in metres.
const BARE_FLIGHT_M: f32 = 57.0;
/// Coin trails leave this much steeper than the barrel. Without it, rising ground stops a level shot.
const LIFT_DEG: f32 = 10.0;
/// Assumed. The client's flight state lasts 15 s and the longest trail is 146 m.
const FLIGHT_SPEED: f32 = 15.0;
const ARRIVE_RANGE_M: f32 = 2.0;

/// The next coin of a trail is this near, in metres, and within this turn.
const COIN_REACH_M: f32 = 25.0;
const COIN_TURN_DEG: f32 = 40.0;

/// The client's `ArkheCannon` route template. It shows no avatar on a route without a template.
const CANNON_TEMPLATE: u32 = 402;

pub(crate) fn on_unscripted_call(world: &mut World, event: &UnscriptedLuaCall) {
    let UnscriptedLuaCall(call) = event;
    if call.function != SHOOT {
        return;
    }

    let Some((uid, stops)) = flight(world, call) else {
        debug!("{SHOOT} names no cannon or no team");
        return;
    };

    let route = FollowRoute {
        uid,
        stops,
        template_id: CANNON_TEMPLATE,
        client_params: String::new(),
    };
    if let Err(retcode) = follow_route(world, call.scene, route) {
        debug!("{uid} is not shot: {retcode:?}");
    }
}

/// Who is in the cannon, and the way it shoots them.
fn flight(world: &World, call: &AbilityLuaCall) -> Option<(Uid, Vec<RouteStop>)> {
    let team = entity_by_id(world, call.scene, call.target_id?)?;
    let uid = world.get::<TeamEntity>(team)?.owner;
    let cannon = entity_by_id(world, call.scene, call.src.as_ref()?.entity_id)?;
    // The client names the team, so another's client could name one from afar.
    let player = world.resource::<PlayerIndex>().get(uid)?;
    if !stands_at(world, player, cannon) {
        return None;
    }
    let at = world.get::<Transform>(cannon)?;

    let coins: Vec<Vec3> = world
        .get::<FromGroup>(cannon)
        .and_then(|from| world.get::<Group>(from.group))
        .into_iter()
        .flat_map(|group| &group.script.gadgets)
        .filter(|gadget| gadget.gadget_id == COIN)
        .map(|gadget| gadget.pos)
        .collect();
    let stops = path(at.pos, barrel(at.rot), coins)
        .into_iter()
        .map(|position| RouteStop {
            position,
            velocity: FLIGHT_SPEED,
            arrive_range: ARRIVE_RANGE_M,
        })
        .collect();

    Some((uid, stops))
}

/// The model's back at Unity euler `rot`: the barrel points away from its forward.
fn barrel(rot: Vec3) -> Vec3 {
    let (pitch, yaw) = (rot.x.to_radians(), rot.y.to_radians());

    Vec3::new(
        -yaw.sin() * pitch.cos(),
        pitch.sin(),
        -yaw.cos() * pitch.cos(),
    )
}

/// Along the coins that lead away from the muzzle, else straight on.
fn path(muzzle: Vec3, barrel: Vec3, mut coins: Vec<Vec3>) -> Vec<Vec3> {
    let (mut at, mut heading) = (muzzle, barrel);
    let mut trail = Vec::new();
    while let Some(next) = next_coin(at, heading, &coins) {
        let coin = coins.swap_remove(next);
        heading = (coin - at) / at.distance(coin);
        at = coin;
        trail.push(coin);
    }

    // One coin ahead may belong to anything.
    if trail.len() < 2 {
        return vec![muzzle + lifted(barrel) * BARE_FLIGHT_M];
    }

    trail
}

/// `LIFT_DEG` steeper, up to straight up.
fn lifted(barrel: Vec3) -> Vec3 {
    let along = barrel.x.hypot(barrel.z);
    if along <= f32::EPSILON {
        return barrel;
    }

    let climb = barrel.y.atan2(along).to_degrees() + LIFT_DEG;
    let climb = climb.min(90.0).to_radians();
    let level = climb.cos() / along;

    Vec3::new(barrel.x * level, climb.sin(), barrel.z * level)
}

fn next_coin(at: Vec3, heading: Vec3, coins: &[Vec3]) -> Option<usize> {
    // The chord between two unit vectors that far apart.
    let widest = 2.0 * (COIN_TURN_DEG.to_radians() / 2.0).sin();

    coins
        .iter()
        .enumerate()
        .map(|(index, coin)| (index, *coin - at, at.distance(*coin)))
        .filter(|(_, way, distance)| {
            *distance > f32::EPSILON
                && *distance <= COIN_REACH_M
                && (*way / *distance).distance(heading) <= widest
        })
        .min_by(|a, b| a.2.total_cmp(&b.2))
        .map(|(index, ..)| index)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use open_shen_proto::game::AvatarFollowRouteNotify;
    use open_shen_resources::LuaCallType;
    use open_shen_world_ability::exec::lua::LuaCallSrc;

    use super::*;
    use crate::testing::{Harness, OWNER};

    fn close(left: Vec3, right: Vec3) -> bool {
        left.distance(right) < 1e-3
    }

    #[test]
    fn a_barrel_points_away_from_the_models_forward() {
        let level = barrel(Vec3::new(0.0, 90.0, 0.0));
        let upright = barrel(Vec3::new(90.0, 330.0, 0.0));

        assert!(close(level, Vec3::new(-1.0, 0.0, 0.0)), "{level:?}");
        assert!(close(upright, Vec3::new(0.0, 1.0, 0.0)), "{upright:?}");
    }

    #[test]
    fn a_flight_follows_its_coins_and_passes_by_the_others() {
        let ahead = [Vec3::new(10.0, 1.0, 0.0), Vec3::new(20.0, 4.0, 5.0)];
        let behind = Vec3::new(-10.0, 0.0, 0.0);
        let far = Vec3::new(60.0, 4.0, 5.0);
        let coins = vec![far, ahead[1], behind, ahead[0]];

        let path = path(Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0), coins);

        assert_eq!(path, ahead);
    }

    #[test]
    fn a_flight_without_a_trail_goes_straight_on_a_little_steeper() {
        let lone = vec![Vec3::new(10.0, 0.0, 0.0)];
        let along = Vec3::new(0.0, 0.0, -1.0);

        let path = path(Vec3::ZERO, along, lone);

        // 57 m at 10 degrees.
        assert_eq!(path.len(), 1);
        assert!(close(path[0], Vec3::new(0.0, 9.898, -56.134)), "{path:?}");
    }

    #[test]
    fn a_flight_never_tips_over_straight_up() {
        let up = Vec3::new(0.0, 1.0, 0.0);
        let nearly = barrel(Vec3::new(85.0, 90.0, 0.0));

        assert_eq!(lifted(up), up);
        assert!(close(lifted(nearly), up), "{:?}", lifted(nearly));
    }

    #[test]
    fn the_team_in_the_cannon_is_flown_along_the_groups_coins() {
        let source = "gadgets = {\n\
             { config_id = 1, gadget_id = 70330512, pos = { x = 150, y = 0, z = 150 }, \
               rot = { x = 0, y = 270, z = 0 } },\n\
             { config_id = 2, gadget_id = 70330503, pos = { x = 160, y = 0, z = 150 } },\n\
             { config_id = 3, gadget_id = 70330503, pos = { x = 170, y = 0, z = 150 } } }\n\
             init_config = { suite = 1 }\n\
             suites = { { gadgets = { 1 }, rand_weight = 100 } }";
        let at = Vec3::new(150.0, 0.0, 150.0);
        let mut harness = Harness::new(&[(7, at, source)]);
        let scene = harness.big_world();
        let team = harness.enter(OWNER, scene, at);
        let group = harness.load(scene, 7);
        let cannon = harness.gadget(group, 1).unwrap();
        let source_id = harness.entity_id(cannon);
        let src = LuaCallSrc {
            entity_id: source_id,
            config: None,
            gadget_id: None,
            owner_uid: None,
        };
        harness
            .world
            .entity_mut(team)
            .insert(TeamEntity { owner: OWNER });

        let call = AbilityLuaCall {
            call_type: LuaCallType::FromGroup,
            scene,
            src: Some(src),
            source_id,
            target_id: Some(harness.entity_id(team)),
            ability: None,
            source_group: None,
            function: SHOOT.to_owned(),
            params: [0.0; 3],
            param_num: 0,
            param_table: BTreeMap::new(),
            call_param_list: Vec::new(),
            uid: None,
        };
        // Named from afar, the team stays where it is.
        let far = at + Vec3::new(20.0, 0.0, 0.0);
        harness.world.get_mut::<Transform>(team).unwrap().pos = far;
        emit(&mut harness.world, UnscriptedLuaCall(call.clone()));
        harness.settle();
        assert_eq!(harness.sent::<AvatarFollowRouteNotify>(), []);

        harness.world.get_mut::<Transform>(team).unwrap().pos = at;
        emit(&mut harness.world, UnscriptedLuaCall(call));
        harness.settle();

        let sent = harness.sent::<AvatarFollowRouteNotify>();
        let points = &sent[0].1.route.as_ref().unwrap().route_points;
        let last = points.last().unwrap().position.as_ref().unwrap();
        assert_eq!((points.len(), last.x), (4, 170.0));
        assert_eq!(sent[0].1.template_id, CANNON_TEMPLATE);
    }
}
