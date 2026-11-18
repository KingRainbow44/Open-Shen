use std::collections::BTreeSet;

use bevy_ecs::query::QueryState;
use open_shen_ecs::prelude::*;
use open_shen_lua::{RegionScript, ScriptEvent};
use open_shen_types::{EntityCategory, Uid, Vec2, Vec3};
use open_shen_world_scene::entity::{EntityKind, Transform};
use open_shen_world_scene::ids::InScene;

use crate::consts::{EventType, RegionShape};
use crate::event::{GroupEvent, GroupTarget, PlayerEnteredRegion, RegionMove, raise};
use crate::group::{FromGroup, Group};

#[derive(Component, Clone, Debug, PartialEq)]
pub struct ScriptRegion {
    pub shape: RegionShape,
    pub center: Vec3,
    pub radius: f32,
    pub size: Vec3,
    pub height: f32,
    /// Absolute `x` and `z`, as the script's `point_array`.
    pub points: Vec<Vec2>,
}

/// Entities inside the region.
#[derive(Component, Debug, Default)]
pub struct RegionMembers(pub(crate) BTreeSet<Entity>);

impl ScriptRegion {
    pub fn from_script(script: &RegionScript) -> Option<Self> {
        let shape = RegionShape::from_code(script.shape)?;
        Some(Self {
            shape,
            center: script.pos,
            radius: script.radius.unwrap_or_default(),
            size: script.size.unwrap_or_default(),
            height: script.height.unwrap_or_default(),
            points: script.point_array.clone(),
        })
    }

    /// Official `isInRegion` of each shape; `None` contains nothing.
    pub fn contains(&self, pos: Vec3) -> bool {
        let within_height = |half: f32| (pos.y - self.center.y).abs() <= half;
        match self.shape {
            RegionShape::None => false,
            RegionShape::Sphere => pos.distance(self.center) <= self.radius,
            RegionShape::Cubic => {
                (pos.x - self.center.x).abs() <= self.size.x / 2.0
                    && within_height(self.size.y / 2.0)
                    && (pos.z - self.center.z).abs() <= self.size.z / 2.0
            }
            RegionShape::Cylinder => {
                let (dx, dz) = (pos.x - self.center.x, pos.z - self.center.z);
                (dx * dx + dz * dz).sqrt() <= self.radius && within_height(self.height / 2.0)
            }
            RegionShape::Polygon => {
                within_height(self.height / 2.0) && in_polygon(&self.points, pos.x, pos.z)
            }
        }
    }
}

type AvatarQuery = (
    Entity,
    &'static InScene,
    &'static Transform,
    &'static EntityKind,
);

/// Tick system, `Phase::World`: avatar enter and leave against the regions of its scene.
pub fn update_regions(
    world: &mut World,
    moved: &mut QueryState<AvatarQuery, Changed<Transform>>,
    added: &mut QueryState<Entity, Added<ScriptRegion>>,
) {
    let fresh_regions = !added.iter(world).collect::<Vec<_>>().is_empty();
    let avatars: Vec<(Entity, InScene, Vec3)> = if fresh_regions {
        let mut all = world.query::<AvatarQuery>();
        all.iter(world)
            .filter(|(.., kind)| kind.0 == EntityCategory::Avatar)
            .map(|(entity, in_scene, transform, _)| (entity, *in_scene, transform.pos))
            .collect()
    } else {
        moved
            .iter(world)
            .filter(|(.., kind)| kind.0 == EntityCategory::Avatar)
            .map(|(entity, in_scene, transform, _)| (entity, *in_scene, transform.pos))
            .collect()
    };
    drop_departed(world);
    if avatars.is_empty() {
        return;
    }
    let mut regions = world.query::<(Entity, &InScene, &ScriptRegion, &RegionMembers)>();
    let mut moves = Vec::new();
    for (region, region_scene, shape, members) in regions.iter(world) {
        for (avatar, in_scene, pos) in &avatars {
            let was = members.0.contains(avatar);
            let inside = in_scene.scene == region_scene.scene && shape.contains(*pos);
            match (was, inside) {
                (false, true) => moves.push((region, *avatar, RegionMove::Enter)),
                (true, false) => moves.push((region, *avatar, RegionMove::Leave)),
                _ => {}
            }
        }
    }
    for (region, avatar, movement) in moves {
        apply_move(world, region, avatar, movement);
    }
}

/// A despawned entity, or one that left the scene, leaves silently.
fn drop_departed(world: &mut World) {
    let mut regions = world.query::<(Entity, &InScene, &RegionMembers)>();
    let stale: Vec<(Entity, Entity)> = regions
        .iter(world)
        .flat_map(|(region, region_scene, members)| {
            members
                .0
                .iter()
                .filter(|member| {
                    world
                        .get::<InScene>(**member)
                        .map(|in_scene| in_scene.scene)
                        != Some(region_scene.scene)
                })
                .map(move |member| (region, *member))
                .collect::<Vec<_>>()
        })
        .collect();
    for (region, member) in stale {
        if let Some(mut members) = world.get_mut::<RegionMembers>(region) {
            members.0.remove(&member);
        }
    }
}

fn apply_move(world: &mut World, region: Entity, avatar: Entity, movement: RegionMove) {
    let (Some(from), Some(region_id), Some(avatar_id)) = (
        world.get::<FromGroup>(region).copied(),
        world.get::<InScene>(region).map(|in_scene| in_scene.id),
        world.get::<InScene>(avatar).map(|in_scene| in_scene.id),
    ) else {
        return;
    };
    if let Some(mut members) = world.get_mut::<RegionMembers>(region) {
        match movement {
            RegionMove::Enter => members.0.insert(avatar),
            RegionMove::Leave => members.0.remove(&avatar),
        };
    }
    let uid = avatar_uid(world, avatar);
    let kind = match movement {
        RegionMove::Enter => EventType::EnterRegion,
        RegionMove::Leave => EventType::LeaveRegion,
    };
    let evt = ScriptEvent {
        param1: from.config_id.0.into(),
        param2: EntityCategory::Avatar.code().into(),
        source_eid: Some(region_id),
        target_eid: Some(avatar_id),
        uid,
        ..ScriptEvent::default()
    };
    raise(
        world,
        GroupEvent::new(kind, GroupTarget::Group(from.group), evt),
    );
    let (Some(uid), Some(group)) = (uid, world.get::<Group>(from.group)) else {
        return;
    };
    let entered = PlayerEnteredRegion {
        uid,
        scene_id: group.scene_id,
        group_id: from.group_id,
        region_config_id: from.config_id,
        movement,
    };
    emit(world, entered);
}

fn avatar_uid(world: &World, avatar: Entity) -> Option<Uid> {
    owner_of(world, avatar).map(|(_, uid)| uid)
}

/// Even-odd ray cast on the x-z plane.
fn in_polygon(points: &[Vec2], x: f32, z: f32) -> bool {
    let mut inside = false;
    let mut previous = match points.last() {
        Some(last) => *last,
        None => return false,
    };
    for point in points {
        let crosses = (point.y > z) != (previous.y > z);
        if crosses && x < (previous.x - point.x) * (z - point.y) / (previous.y - point.y) + point.x
        {
            inside = !inside;
        }
        previous = *point;
    }
    inside
}

#[cfg(test)]
mod tests {
    use super::*;

    fn region(shape: RegionShape) -> ScriptRegion {
        ScriptRegion {
            shape,
            center: Vec3::new(10.0, 5.0, 10.0),
            radius: 5.0,
            size: Vec3::new(4.0, 2.0, 6.0),
            height: 4.0,
            points: vec![
                Vec2::new(0.0, 0.0),
                Vec2::new(10.0, 0.0),
                Vec2::new(10.0, 10.0),
                Vec2::new(0.0, 10.0),
            ],
        }
    }

    #[test]
    fn sphere_cubic_cylinder_and_polygon_contain_their_points() {
        let sphere = region(RegionShape::Sphere);
        assert!(sphere.contains(Vec3::new(13.0, 9.0, 10.0)));
        assert!(!sphere.contains(Vec3::new(14.0, 9.0, 10.0)));

        let cubic = region(RegionShape::Cubic);
        assert!(cubic.contains(Vec3::new(12.0, 6.0, 13.0)));
        assert!(!cubic.contains(Vec3::new(12.0, 6.5, 10.0)));
        assert!(!cubic.contains(Vec3::new(10.0, 5.0, 13.5)));

        let cylinder = region(RegionShape::Cylinder);
        assert!(cylinder.contains(Vec3::new(13.0, 7.0, 14.0)));
        assert!(!cylinder.contains(Vec3::new(13.0, 7.5, 14.0)));
        assert!(!cylinder.contains(Vec3::new(14.0, 5.0, 14.0)));

        let polygon = region(RegionShape::Polygon);
        assert!(polygon.contains(Vec3::new(9.0, 3.5, 1.0)));
        assert!(!polygon.contains(Vec3::new(11.0, 5.0, 1.0)));
        assert!(!polygon.contains(Vec3::new(9.0, 7.5, 1.0)));

        assert!(!region(RegionShape::None).contains(Vec3::new(10.0, 5.0, 10.0)));
    }

    const GROUP: &str = r#"
regions = {
    { config_id = 1, shape = RegionShape.SPHERE, radius = 10, pos = { x = 500, y = 0, z = 500 } },
}
triggers = {
    { config_id = 11, name = "enter", event = EventType.EVENT_ENTER_REGION, source = "", action = "action_enter", trigger_count = 0 },
    { config_id = 12, name = "leave", event = EventType.EVENT_LEAVE_REGION, source = "", action = "action_leave", trigger_count = 0 },
}
init_config = { suite = 1 }
suites = { { regions = { 1 }, triggers = { "enter", "leave" }, rand_weight = 100 } }
function action_enter(context, evt) Record(context, "enter " .. evt.param1 .. " " .. evt.param2) end
function action_leave(context, evt) Record(context, "leave " .. evt.param1) end
"#;

    #[test]
    fn entering_and_leaving_a_region_raise_one_event_each() {
        use crate::testing::{Harness, OWNER, Setup};
        use open_shen_types::{ConfigId, GroupId};

        let setup = Setup {
            groups: &[(7, Vec3::new(500.0, 0.0, 500.0), GROUP)],
            ..Setup::default()
        };
        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, Vec3::new(100.0, 0.0, 100.0));
        let avatar = harness.avatar(OWNER, scene, Vec3::new(100.0, 0.0, 100.0));
        harness.load(scene, 7);
        harness.tick();
        harness.log();
        harness.walk(avatar, Vec3::new(505.0, 0.0, 500.0));
        harness.walk(avatar, Vec3::new(506.0, 0.0, 500.0));
        harness.walk(avatar, Vec3::new(600.0, 0.0, 500.0));
        let log: Vec<String> = harness
            .log()
            .into_iter()
            .filter(|line| line.starts_with('7'))
            .collect();
        assert_eq!(log, ["7 enter 1 1", "7 leave 1"]);
        let moves: Vec<(RegionMove, ConfigId, GroupId)> = harness
            .events::<PlayerEnteredRegion>()
            .into_iter()
            .map(|entered| (entered.movement, entered.region_config_id, entered.group_id))
            .collect();
        assert_eq!(
            moves,
            [
                (RegionMove::Enter, ConfigId(1), GroupId(7)),
                (RegionMove::Leave, ConfigId(1), GroupId(7)),
            ]
        );
    }
}
