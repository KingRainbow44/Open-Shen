//! Point array routes a script gives a monster, official `Monster::setupMonsterRoute`.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{self, MonsterPointArrayRouteUpdateNotify};
use open_shen_resources::PlatformPoint;
use open_shen_world_scene::aoi::viewers_of;
use open_shen_world_scene::entity::Transform;
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::scene::SceneRoot;

use crate::error::GadgetError;
use crate::monster::Monster;
use crate::platform::{PointArraySetup, RouteType, array_points, build_route};

/// Official `Monster::route_ptr_`; the client walks it, the server only holds and shows it.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct MonsterRoute {
    pub point_array_id: u32,
    /// One per `route` point, a `Reciprocate` route's way back included.
    pub point_ids: Vec<u32>,
    pub route: game::MonsterRoute,
}

/// Replaces the route and sends it to the monster's viewers, an unchanged route included.
pub fn set_monster_route(
    world: &mut World,
    monster: Entity,
    setup: PointArraySetup,
) -> Result<(), GadgetError> {
    let (Some(_), Some(transform), Some(in_scene)) = (
        world.get::<Monster>(monster),
        world.get::<Transform>(monster),
        world.get::<InScene>(monster),
    ) else {
        return Err(GadgetError::NotAMonster(monster));
    };
    let Some(scene) = world.get::<SceneRoot>(in_scene.scene).map(|root| root.id) else {
        return Err(GadgetError::NotAMonster(monster));
    };
    let (at, entity_id) = (transform.pos, in_scene.id.raw());

    let data = world.resource::<GameData>().0.clone();
    let points = array_points(&data, scene, &setup)?;
    let built = build_route(&points, setup.route_type, setup.turn_mode, at)
        .ok_or(GadgetError::UnknownRoute(setup.point_array_id))?;
    let mut route_points = built.route_points;
    for (point, has_reach_event) in route_points
        .iter_mut()
        .zip(reach_events(&points, setup.route_type))
    {
        point.has_reach_event = has_reach_event;
    }
    let route = game::MonsterRoute {
        route_points,
        speed_level: setup.speed_level,
        route_type: setup.route_type.code(),
        arrive_range: setup.arrive_range,
        ..game::MonsterRoute::default()
    };

    world.entity_mut(monster).insert(MonsterRoute {
        point_array_id: setup.point_array_id,
        point_ids: mirrored(setup.point_ids, setup.route_type),
        route: route.clone(),
    });

    let viewers = viewers_of(world, monster);
    let notify = MonsterPointArrayRouteUpdateNotify {
        entity_id,
        monster_route: Some(route),
        ..MonsterPointArrayRouteUpdateNotify::default()
    };
    if !viewers.is_empty() {
        send(world, Recipient::Players(viewers), notify);
    }

    Ok(())
}

/// Official `PLATFORM_ARRIVAL` check: only a route point with a reach event counts.
pub(crate) fn arrival_point(world: &World, monster: Entity, index: i64) -> Option<(u32, u32)> {
    let route = world.get::<MonsterRoute>(monster)?;
    let index = usize::try_from(index).ok()?;
    let point = route.route.route_points.get(index)?;
    let point_id = *route.point_ids.get(index)?;

    point
        .has_reach_event
        .then_some((route.point_array_id, point_id))
}

/// Official `initByPointArray`'s `has_reach_event`, in the order `build_route` lays the points.
fn reach_events(points: &[&PlatformPoint], route_type: RouteType) -> Vec<bool> {
    let last = points.len().saturating_sub(1);
    let reach = points
        .iter()
        .enumerate()
        .map(|(index, point)| {
            point.is_reach_event || (route_type == RouteType::OneWay && index == last)
        })
        .collect();

    mirrored(reach, route_type)
}

/// `build_route`'s layout: a `Reciprocate` route walks its inner points back.
fn mirrored<T: Clone>(mut items: Vec<T>, route_type: RouteType) -> Vec<T> {
    if route_type == RouteType::Reciprocate && items.len() > 2 {
        let back: Vec<T> = items[1..items.len() - 1].iter().rev().cloned().collect();
        items.extend(back);
    }

    items
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{
        EntityAuthorityInfo, MonsterPointArrayRouteUpdateNotify, SceneEntityInfo, scene_entity_info,
    };
    use open_shen_types::Vec3;

    use super::*;
    use crate::monster::scene_monster_info;
    use crate::testing::{HILI, Harness, OWNER, PLAIN, POINT_ARRAY};

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);

    /// `OWNER` stands by monster 1 (at x 155) and gadget 2 and has seen them appear.
    fn watched() -> (Harness, Entity, Entity) {
        let source = format!(
            "monsters = {{ {{ config_id = 1, monster_id = {HILI}, \
               pos = {{ x = 155, y = 0, z = 150 }}, level = 1 }} }}\n\
             gadgets = {{ {{ config_id = 2, gadget_id = {PLAIN}, \
               pos = {{ x = 151, y = 0, z = 150 }}, level = 1 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ monsters = {{ 1 }}, gadgets = {{ 2 }}, rand_weight = 100 }} }}\n"
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        let monster = harness.monster(group, 1).unwrap();
        let gadget = harness.gadget(group, 2).unwrap();
        harness.sent_kinds();
        (harness, monster, gadget)
    }

    fn setup(point_ids: &[u32], route_type: RouteType) -> PointArraySetup {
        PointArraySetup {
            point_array_id: POINT_ARRAY,
            point_ids: point_ids.to_vec(),
            route_type,
            turn_mode: false,
            speed_level: 0,
            arrive_range: 0.0,
            record_mode: crate::platform::RecordMode::None,
        }
    }

    fn xs(route: &game::MonsterRoute) -> Vec<f32> {
        route
            .route_points
            .iter()
            .map(|point| point.position.as_ref().unwrap().x)
            .collect()
    }

    fn reach(route: &game::MonsterRoute) -> Vec<bool> {
        route
            .route_points
            .iter()
            .map(|point| point.has_reach_event)
            .collect()
    }

    fn held(harness: &Harness, monster: Entity) -> Option<MonsterRoute> {
        harness.world.get::<MonsterRoute>(monster).cloned()
    }

    #[test]
    fn a_monster_route_is_held_and_sent_with_its_speed_level_and_arrive_range() {
        let (mut harness, monster, _) = watched();
        let set = PointArraySetup {
            speed_level: 2,
            arrive_range: 1.5,
            ..setup(&[3, 1, 2], RouteType::OneWay)
        };
        set_monster_route(&mut harness.world, monster, set).unwrap();

        let sent = harness.sent::<MonsterPointArrayRouteUpdateNotify>();
        assert_eq!(sent.len(), 1);
        let (to, notify) = &sent[0];
        assert_eq!(*to, Recipient::Players(vec![OWNER]));
        assert_eq!(notify.entity_id, harness.entity_id(monster).raw());
        let route = notify.monster_route.as_ref().unwrap();
        assert_eq!(
            (route.route_type, route.speed_level, route.arrive_range),
            (0, 2, 1.5)
        );
        assert_eq!(xs(route), [170.0, 150.0, 160.0]);
        assert_eq!(route.route_points[0].arrive_range, 0.5);
        let stored = held(&harness, monster).unwrap();
        assert_eq!(stored.point_array_id, POINT_ARRAY);
        assert_eq!(stored.point_ids, [3, 1, 2]);
        assert_eq!(&stored.route, route);
    }

    #[test]
    fn a_one_way_route_reaches_at_its_end_and_at_reach_event_points() {
        let (mut harness, monster, _) = watched();
        set_monster_route(
            &mut harness.world,
            monster,
            setup(&[3, 1, 2], RouteType::OneWay),
        )
        .unwrap();
        let route = held(&harness, monster).unwrap().route;
        assert_eq!(reach(&route), [true, false, true]);
    }

    #[test]
    fn an_arrival_names_the_array_and_point_of_a_reach_event_index_only() {
        let (mut harness, monster, gadget) = watched();
        let world = &mut harness.world;
        set_monster_route(world, monster, setup(&[3, 1, 2], RouteType::OneWay)).unwrap();

        let world = &harness.world;
        let points: Vec<_> = (-1..=3)
            .map(|index| arrival_point(world, monster, index))
            .collect();
        assert_eq!(
            points,
            [
                None,
                Some((POINT_ARRAY, 3)),
                None,
                Some((POINT_ARRAY, 2)),
                None
            ]
        );
        assert_eq!(arrival_point(world, gadget, 0), None);
    }

    #[test]
    fn a_reciprocate_route_mirrors_its_reach_flags_and_a_loop_has_no_end() {
        let (mut harness, monster, _) = watched();
        let world = &mut harness.world;
        set_monster_route(world, monster, setup(&[1, 3, 2], RouteType::Reciprocate)).unwrap();
        let stored = held(&harness, monster).unwrap();
        assert_eq!(stored.point_ids, [1, 3, 2, 3]);
        let route = stored.route;
        assert_eq!(xs(&route), [150.0, 170.0, 160.0, 170.0]);
        assert_eq!(reach(&route), [false, true, false, true]);
        assert_eq!(route.route_type, 1);

        let world = &mut harness.world;
        set_monster_route(world, monster, setup(&[1, 2], RouteType::Loop)).unwrap();
        let route = held(&harness, monster).unwrap().route;
        assert_eq!(reach(&route), [false, false]);
        assert_eq!(route.route_type, 2);
    }

    #[test]
    fn turn_mode_puts_every_point_at_the_monster() {
        let (mut harness, monster, _) = watched();
        let set = PointArraySetup {
            turn_mode: true,
            ..setup(&[1, 3], RouteType::OneWay)
        };
        set_monster_route(&mut harness.world, monster, set).unwrap();
        let route = held(&harness, monster).unwrap().route;
        assert_eq!(xs(&route), [155.0, 155.0]);
    }

    #[test]
    fn every_call_replaces_the_route_and_sends_it_again() {
        let (mut harness, monster, _) = watched();
        let world = &mut harness.world;
        set_monster_route(world, monster, setup(&[1, 2], RouteType::OneWay)).unwrap();
        set_monster_route(world, monster, setup(&[1, 2], RouteType::OneWay)).unwrap();
        set_monster_route(world, monster, setup(&[3], RouteType::OneWay)).unwrap();
        assert_eq!(
            harness.sent::<MonsterPointArrayRouteUpdateNotify>().len(),
            3
        );
        assert_eq!(xs(&held(&harness, monster).unwrap().route), [170.0]);
    }

    #[test]
    fn an_unknown_point_array_or_point_changes_nothing() {
        let (mut harness, monster, _) = watched();
        let world = &mut harness.world;
        let unknown_array = PointArraySetup {
            point_array_id: 901,
            ..setup(&[1], RouteType::OneWay)
        };
        let error = set_monster_route(world, monster, unknown_array);
        assert!(matches!(error, Err(GadgetError::UnknownRoute(901))));
        for refused in [
            setup(&[1, 9], RouteType::OneWay),
            setup(&[1], RouteType::Loop),
            setup(&[2], RouteType::Reciprocate),
            setup(&[], RouteType::OneWay),
            setup(&[1; 1001], RouteType::OneWay),
        ] {
            let error = set_monster_route(world, monster, refused);
            assert!(matches!(error, Err(GadgetError::UnknownRoute(POINT_ARRAY))));
        }
        assert!(
            harness
                .sent::<MonsterPointArrayRouteUpdateNotify>()
                .is_empty()
        );
        assert!(held(&harness, monster).is_none());
    }

    #[test]
    fn a_gadget_is_not_a_monster() {
        let (mut harness, _, gadget) = watched();
        let set = setup(&[1], RouteType::OneWay);
        let error = set_monster_route(&mut harness.world, gadget, set);
        assert!(matches!(error, Err(GadgetError::NotAMonster(_))));
        assert!(
            harness
                .sent::<MonsterPointArrayRouteUpdateNotify>()
                .is_empty()
        );
    }

    #[test]
    fn the_route_rides_in_the_monster_info_and_the_ai_info() {
        let (mut harness, monster, _) = watched();
        let info = |harness: &Harness| {
            let mut info = SceneEntityInfo {
                entity_authority_info: Some(EntityAuthorityInfo::default()),
                ..SceneEntityInfo::default()
            };
            scene_monster_info(&harness.world, monster, &mut info);
            let Some(scene_entity_info::Entity::Monster(monster_info)) = info.entity else {
                panic!("no monster member");
            };
            let ai = info.entity_authority_info.unwrap().ai_info.unwrap();
            (monster_info.monster_route, ai.monster_route)
        };
        assert_eq!(info(&harness), (None, None));

        let set = setup(&[1, 2], RouteType::OneWay);
        set_monster_route(&mut harness.world, monster, set).unwrap();
        let route = held(&harness, monster).unwrap().route;
        assert_eq!(info(&harness), (Some(route.clone()), Some(route)));
    }
}
