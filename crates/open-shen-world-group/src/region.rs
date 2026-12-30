use std::collections::BTreeSet;

use bevy_ecs::lifecycle::HookContext;
use bevy_ecs::query::QueryState;
use bevy_ecs::world::DeferredWorld;
use open_shen_ecs::prelude::*;
use open_shen_lua::{RegionScript, ScriptEvent};
use open_shen_types::{ConfigId, EntityCategory, Uid, Vec2, Vec3};
use open_shen_world_scene::aoi::{
    EyePointSpec, GroupVisionTypes, Visibility, VisionTypeMutex, add_region_group_vision_types,
    clear_eye_point, del_region_group_vision_types, eye_point, set_eye_point,
};
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::entity::{EntityKind, Transform};
use open_shen_world_scene::error::SceneError;
use open_shen_world_scene::ids::{InScene, entity_id_order, sort_by_entity_id};
use open_shen_world_scene::team::CurrentAvatar;
use tracing::debug;

use crate::consts::{EventType, RegionShape};
use crate::event::{GroupEvent, GroupTarget, PlayerEnteredRegion, RegionMove, raise};
use crate::group::{FromGroup, Group};
use crate::load::{GroupReload, scene_groups};
use crate::region_ability::{RegionAbilityGroups, drop_gone_regions, lend, take_back};

#[derive(Component, Clone, Debug, PartialEq)]
pub struct ScriptRegion {
    pub shape: RegionShape,
    pub center: Vec3,
    pub radius: f32,
    pub size: Vec3,
    pub height: f32,
    /// Absolute `x` and `z`, as the script's `point_array`.
    pub points: Vec<Vec2>,
    /// The script's `is_trigger_reload_group`: an avatar entering reloads the scene's groups.
    pub reload_groups: bool,
    /// The script's `vision_type_list`, held by a player while its avatar stands inside.
    pub vision_types: BTreeSet<u32>,
    pub ability_groups: RegionAbilityGroups,
}

/// A non-avatar entity a player drives.
///
/// It enters regions as itself, with the player's uid.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
#[component(on_remove = remember_release)]
pub struct PlayerControlled(pub Uid);

/// Entities that lost `PlayerControlled` since the last region pass, with the former controller.
#[derive(Resource, Debug, Default)]
pub(crate) struct ReleasedControls(Vec<(Entity, Uid)>);

fn remember_release(mut world: DeferredWorld, context: HookContext) {
    let uid = world
        .get::<PlayerControlled>(context.entity)
        .map(|controlled| controlled.0);
    if let (Some(uid), Some(mut released)) = (uid, world.get_resource_mut::<ReleasedControls>()) {
        released.0.push((context.entity, uid));
    }
}

/// On the player: the big region of the eye point set from region `small`.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct EyeBigRegion {
    pub small: Entity,
    pub shape: ScriptRegion,
}

static NO_MUTEX: VisionTypeMutex = VisionTypeMutex::new();

/// Entities inside the region.
#[derive(Component, Debug, Default)]
pub struct RegionMembers(pub(crate) BTreeSet<Entity>);

impl RegionMembers {
    pub fn iter(&self) -> impl Iterator<Item = Entity> + '_ {
        self.0.iter().copied()
    }
}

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
            reload_groups: script.is_trigger_reload_group,
            vision_types: script.vision_type_list.iter().copied().collect(),
            ability_groups: RegionAbilityGroups::from_script(script),
        })
    }

    /// Whether the shape holds `pos`.
    ///
    /// `None` contains nothing.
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

type MovedQuery = (
    Entity,
    &'static InScene,
    &'static Transform,
    &'static EntityKind,
    Has<CurrentAvatar>,
    Option<&'static PlayerControlled>,
    Option<&'static Visibility>,
);

/// A hide or show moves an entity off or on the scene for regions, as a walk does.
type MovedFilter = Or<(Changed<Transform>, Changed<Visibility>)>;

/// An entity that may have crossed a region border this tick.
struct Candidate {
    entity: Entity,
    scene: Entity,
    pos: Vec3,
    kind: EntityCategory,
    controller: Option<Uid>,
    /// Hidden (a goto's old spot, a scene entry) stands in no region.
    shown: bool,
}

/// Tick system, `Phase::World`: current avatars and player-controlled entities cross regions.
pub fn update_regions(
    world: &mut World,
    moved: &mut QueryState<MovedQuery, MovedFilter>,
    added: &mut QueryState<Entity, Added<ScriptRegion>>,
) {
    let fresh_regions = added.iter(world).next().is_some();
    let mut candidates: Vec<Candidate> = if fresh_regions {
        let mut all = world.query::<MovedQuery>();
        all.iter(world).filter_map(candidate).collect()
    } else {
        moved.iter(world).filter_map(candidate).collect()
    };

    candidates.sort_unstable_by_key(|candidate| entity_id_order(world, candidate.entity));

    let released = std::mem::take(&mut world.resource_mut::<ReleasedControls>().0);
    drop_departed(world, &released);
    drop_gone_vision_regions(world);
    drop_gone_regions(world);
    if candidates.is_empty() {
        return;
    }

    let moves = crossings(world, &candidates);
    for (region, candidate, movement) in moves {
        apply_move(world, region, &candidates[candidate], movement);
    }

    for candidate in &candidates {
        check_big_region(world, candidate);
    }
}

/// Leaves at once, so a show in the same pass enters again.
pub(crate) fn leave_on_disappear(world: &mut World, avatar: Entity) {
    let mut avatars = world.query::<MovedQuery>();
    // A switch drops `CurrentAvatar` before the hide, so `switched_to` still hands over silently.
    let Some(candidate) = avatars.get(world, avatar).ok().and_then(candidate) else {
        return;
    };

    let mut regions = world.query::<(Entity, &RegionMembers)>();
    let mut inside: Vec<Entity> = regions
        .iter(world)
        .filter(|(_, members)| members.0.contains(&avatar))
        .map(|(region, _)| region)
        .collect();
    sort_by_entity_id(world, &mut inside);
    for region in inside {
        apply_move(world, region, &candidate, RegionMove::Leave);
    }
}

/// Keeps a dummy copy of the big region, so an unload can't strand the eye point.
pub fn hold_eye_point(
    world: &mut World,
    player: Entity,
    spec: EyePointSpec,
    big: ScriptRegion,
) -> Result<Entity, SceneError> {
    let small = spec.region.entity;
    let kept = eye_point(world, player).is_some_and(|held| held.spec.region.entity == small);
    let eye = set_eye_point(world, player, spec)?;
    if !kept {
        world
            .entity_mut(player)
            .insert(EyeBigRegion { small, shape: big });
    }

    Ok(eye)
}

/// The config's shape, never spawned.
pub fn dummy_region(world: &World, group: Entity, config_id: ConfigId) -> Option<ScriptRegion> {
    let script = &world.get::<Group>(group)?.script;
    let region = script
        .regions
        .iter()
        .find(|region| region.config_id == config_id)?;

    ScriptRegion::from_script(region)
}

/// A current avatar outside the big region ends the eye point.
fn check_big_region(world: &mut World, candidate: &Candidate) {
    if candidate.kind != EntityCategory::Avatar {
        return;
    }

    let Some((player, _)) = owner_of(world, candidate.entity) else {
        return;
    };

    let Some(held) = eye_point(world, player) else {
        world.entity_mut(player).remove::<EyeBigRegion>();
        return;
    };

    let (small, group_id, big) = (
        held.spec.region.entity,
        held.spec.region.group_id,
        held.spec.big_region,
    );
    let inside = match world.get::<EyeBigRegion>(player) {
        Some(region) if region.small == small => region.shape.contains(candidate.pos),
        _ => return,
    };

    if !inside {
        debug!(
            "{player}'s avatar left big region {} of group {group_id}",
            big.0
        );
        clear_eye_point(world, player, small);
        world.entity_mut(player).remove::<EyeBigRegion>();
    }
}

/// A despawned region's vision types leave every player that held them.
fn drop_gone_vision_regions(world: &mut World) {
    let Some(mut holders) = world.try_query::<(Entity, &GroupVisionTypes)>() else {
        return;
    };

    let mut gone: Vec<(Entity, Entity)> = holders
        .iter(world)
        .flat_map(|(player, types)| types.regions().map(move |region| (player, region)))
        .filter(|(_, region)| world.get::<ScriptRegion>(*region).is_none())
        .collect();
    // A gone region has no entity id left to sort by, so its own entity breaks the tie.
    gone.sort_unstable_by_key(|&(player, region)| {
        let uid = world.get::<PlayerUid>(player).map(|uid| uid.0);
        (uid, region)
    });

    for (player, region) in gone {
        let scene = world
            .get::<ScenePresence>(player)
            .map(|presence| presence.scene);
        let groups = scene.and_then(|scene| scene_groups(world, scene));
        let mutex = groups
            .as_ref()
            .map_or(&NO_MUTEX, |groups| &groups.vision_mutex);
        del_region_group_vision_types(world, player, region, mutex);
    }
}

/// Avatars only, keyed by the region.
fn move_vision_types(world: &mut World, region: Entity, avatar: Entity, movement: RegionMove) {
    let types = match world.get::<ScriptRegion>(region) {
        Some(shape) if !shape.vision_types.is_empty() => shape.vision_types.clone(),
        _ => return,
    };

    let Some((player, _)) = owner_of(world, avatar) else {
        return;
    };

    let groups = world
        .get::<InScene>(region)
        .and_then(|in_scene| scene_groups(world, in_scene.scene));
    let mutex = groups
        .as_ref()
        .map_or(&NO_MUTEX, |groups| &groups.vision_mutex);

    match movement {
        RegionMove::Enter => add_region_group_vision_types(world, player, region, types, mutex),
        RegionMove::Leave => del_region_group_vision_types(world, player, region, mutex),
    }
}

/// Avatars only. A switched avatar hands over without a move, so the groups stay.
fn move_ability_groups(world: &mut World, region: Entity, avatar: Entity, movement: RegionMove) {
    let Some((player, _)) = owner_of(world, avatar) else {
        return;
    };

    match movement {
        RegionMove::Enter => lend(world, player, region),
        RegionMove::Leave => take_back(world, player, region),
    }
}

/// Avatars only.
///
/// 7.2 players can also drive other entities.
fn candidate(
    (entity, in_scene, transform, kind, current, controlled, visibility): (
        Entity,
        &InScene,
        &Transform,
        &EntityKind,
        bool,
        Option<&PlayerControlled>,
        Option<&Visibility>,
    ),
) -> Option<Candidate> {
    let enters = current || controlled.is_some();
    enters.then_some(Candidate {
        entity,
        scene: in_scene.scene,
        pos: transform.pos,
        kind: kind.0,
        controller: controlled.map(|controlled| controlled.0),
        shown: visibility != Some(&Visibility::Hidden),
    })
}

/// Region, index into `candidates`, and the border crossed.
fn crossings(world: &mut World, candidates: &[Candidate]) -> Vec<(Entity, usize, RegionMove)> {
    let mut regions = world.query::<(Entity, &InScene, &ScriptRegion, &RegionMembers)>();
    let mut moves = Vec::new();
    for (region, region_scene, shape, members) in regions.iter(world) {
        for (index, candidate) in candidates.iter().enumerate() {
            let was = members.0.contains(&candidate.entity);
            let inside = candidate.shown
                && candidate.scene == region_scene.scene
                && shape.contains(candidate.pos);
            match (was, inside) {
                (false, true) => moves.push((region_scene.id, region, index, RegionMove::Enter)),
                (true, false) => moves.push((region_scene.id, region, index, RegionMove::Leave)),
                _ => {}
            }
        }
    }

    // Triggers run in this order, so it can't be the query's.
    moves.sort_unstable_by_key(|(id, region, index, _)| (id.raw(), *region, *index));

    moves
        .into_iter()
        .map(|(_, region, index, movement)| (region, index, movement))
        .collect()
}

/// A despawned member goes silently, a switched avatar hands over, a released one raises LEAVE.
fn drop_departed(world: &mut World, released: &[(Entity, Uid)]) {
    let mut regions = world.query::<(Entity, &InScene, &RegionMembers)>();
    let mut stale: Vec<(u32, Entity, Entity)> = regions
        .iter(world)
        .flat_map(|(region, region_scene, members)| {
            members
                .0
                .iter()
                .filter(|member| !stays(world, **member, region_scene.scene))
                .map(move |member| (region_scene.id.raw(), region, *member))
                .collect::<Vec<_>>()
        })
        .collect();
    stale.sort_unstable();
    for (_, region, member) in stale {
        if let Some(candidate) = released_in_scene(world, released, member, region) {
            apply_move(world, region, &candidate, RegionMove::Leave);
            continue;
        }

        let heir = switched_to(world, member, region);
        if let Some(mut members) = world.get_mut::<RegionMembers>(region) {
            members.0.remove(&member);
            members.0.extend(heir);
        }
    }
}

/// Handles a release still in the scene: 3.4 lets no non-avatar enter, so it leaves as a walk out.
fn released_in_scene(
    world: &World,
    released: &[(Entity, Uid)],
    member: Entity,
    region: Entity,
) -> Option<Candidate> {
    let (_, uid) = released.iter().find(|(entity, _)| *entity == member)?;
    let scene = world.get::<InScene>(region)?.scene;
    let in_scene = world.get::<InScene>(member)?;
    if in_scene.scene != scene {
        return None;
    }

    Some(Candidate {
        entity: member,
        scene,
        pos: world.get::<Transform>(member)?.pos,
        kind: world.get::<EntityKind>(member)?.0,
        controller: Some(*uid),
        shown: world.get::<Visibility>(member) != Some(&Visibility::Hidden),
    })
}

fn stays(world: &World, member: Entity, scene: Entity) -> bool {
    let in_scene = world
        .get::<InScene>(member)
        .is_some_and(|in_scene| in_scene.scene == scene);
    let current = world.get::<CurrentAvatar>(member).is_some();

    in_scene && (current || world.get::<PlayerControlled>(member).is_some())
}

/// Switches to a region with `VISION_REPLACE`.
///
/// No LEAVE or ENTER, even when a team change took the old one off.
fn switched_to(world: &mut World, old: Entity, region: Entity) -> Option<Entity> {
    let scene = world.get::<InScene>(region)?.scene;
    let avatar = world
        .get::<EntityKind>(old)
        .is_some_and(|kind| kind.0 == EntityCategory::Avatar);
    if !avatar {
        return None;
    }

    let player = owner_of(world, old)?.0;
    let mut current = world.query_filtered::<(Entity, &InScene), With<CurrentAvatar>>();

    current
        .iter(world)
        .filter(|(_, in_scene)| in_scene.scene == scene)
        .map(|(avatar, _)| avatar)
        .find(|avatar| owner_of(world, *avatar).map(|(owner, _)| owner) == Some(player))
}

/// Adds or removes the candidate in the region, moving an avatar's vision types and reloads.
fn update_membership(
    world: &mut World,
    region: Entity,
    candidate: &Candidate,
    movement: RegionMove,
) {
    if let Some(mut members) = world.get_mut::<RegionMembers>(region) {
        match movement {
            RegionMove::Enter => members.0.insert(candidate.entity),
            RegionMove::Leave => members.0.remove(&candidate.entity),
        };
    }

    let avatar = candidate.kind == EntityCategory::Avatar;
    if avatar {
        move_vision_types(world, region, candidate.entity, movement);
        move_ability_groups(world, region, candidate.entity, movement);
    }

    let reloads = world
        .get::<ScriptRegion>(region)
        .is_some_and(|shape| shape.reload_groups);
    if avatar && reloads && movement == RegionMove::Enter {
        request_reload(world, candidate.scene);
    }
}

fn apply_move(world: &mut World, region: Entity, candidate: &Candidate, movement: RegionMove) {
    let (Some(from), Some(region_id), Some(entity_id)) = (
        world.get::<FromGroup>(region).copied(),
        world.get::<InScene>(region).map(|in_scene| in_scene.id),
        world
            .get::<InScene>(candidate.entity)
            .map(|in_scene| in_scene.id),
    ) else {
        return;
    };

    update_membership(world, region, candidate, movement);

    let avatar = candidate.kind == EntityCategory::Avatar;
    let uid = candidate.controller.or_else(|| {
        avatar
            .then(|| avatar_uid(world, candidate.entity))
            .flatten()
    });

    let kind = match movement {
        RegionMove::Enter => EventType::EnterRegion,
        RegionMove::Leave => EventType::LeaveRegion,
    };

    let evt = ScriptEvent {
        param1: from.config_id.0.into(),
        param2: candidate.kind.code().into(),
        source_eid: Some(region_id),
        target_eid: Some(entity_id),
        uid,
        ..ScriptEvent::default()
    };

    debug!(
        "{kind:?} for group {}: param1 {} param2 {} source_eid {} target_eid {} uid {}",
        from.group_id,
        evt.param1,
        evt.param2,
        region_id.raw(),
        entity_id.raw(),
        uid.map_or(0, |uid| uid.0),
    );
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

/// The scene reloads on the next eye move.
fn request_reload(world: &mut World, scene: Entity) {
    let mut reloads = world.resource_mut::<GroupReload>();
    reloads.0.entry(scene).or_default().requested = true;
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
    use open_shen_types::GroupId;
    use open_shen_world_scene::aoi::{holds_group_vision_type, reset_view};
    use open_shen_world_scene::entity::{despawn_entities, hide_avatar};

    use super::*;
    use crate::event::GroupEventHooks;
    use crate::group::{GroupViewers, MemberKind};
    use crate::spawn::MISS;
    use crate::testing::{Harness, Log, OWNER, Setup};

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
            reload_groups: false,
            vision_types: BTreeSet::new(),
            ability_groups: RegionAbilityGroups::default(),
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
    { config_id = 1, shape = RegionShape.SPHERE, radius = 10, pos = { x = 500, y = 0, z = 500 }, vision_type_list = { 9 } },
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

    const SOURCES: &str = r#"
monsters = { { config_id = 5, monster_id = 1, pos = { x = 600, y = 0, z = 600 }, level = 1 } }
regions = {
    { config_id = 1, shape = RegionShape.SPHERE, radius = 10, pos = { x = 500, y = 0, z = 500 } },
    { config_id = 2, shape = RegionShape.SPHERE, radius = 10, pos = { x = 700, y = 0, z = 700 } },
}
triggers = {
    { config_id = 11, name = "monster_in", event = EventType.EVENT_ENTER_REGION, source = "2", action = "action_enter", trigger_count = 0 },
    { config_id = 12, name = "any_in", event = EventType.EVENT_ENTER_REGION, source = "0", action = "action_any", trigger_count = 0 },
    { config_id = 13, name = "any_out", event = EventType.EVENT_LEAVE_REGION, source = "0", action = "action_out", trigger_count = 0 },
}
init_config = { suite = 1 }
suites = { { monsters = { 5 }, regions = { 1, 2 }, triggers = { "monster_in", "any_in", "any_out" }, rand_weight = 100 } }
function action_enter(context, evt) Record(context, "enter " .. evt.param1 .. " " .. evt.param2) end
function action_any(context, evt) Record(context, "any " .. evt.param1 .. " " .. evt.param2) end
function action_out(context, evt) Record(context, "out " .. evt.param1 .. " " .. evt.param2 .. " " .. evt.uid) end
"#;

    fn inside_of(harness: &Harness, group: Entity, region: u32) -> Vec<Entity> {
        let region = harness.member(group, MemberKind::Region, region).unwrap();
        let members = harness.world.get::<RegionMembers>(region).unwrap();

        members.iter().collect()
    }

    fn sources_world() -> (Harness, Entity, Entity) {
        let setup = Setup {
            groups: &[(7, Vec3::new(500.0, 0.0, 500.0), SOURCES)],
            ..Setup::default()
        };

        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        harness.tick();
        harness.log();

        (harness, scene, group)
    }

    #[test]
    fn a_monster_entering_a_source_2_region_raises_no_enter() {
        let (mut harness, _, group) = sources_world();
        let monster = harness.member(group, MemberKind::Monster, 5).unwrap();
        harness.walk(monster, Vec3::new(503.0, 0.0, 500.0));
        assert!(harness.log().is_empty());
        assert!(inside_of(&harness, group, 1).is_empty());
    }

    #[test]
    fn an_avatar_entering_a_source_2_region_raises_enter() {
        let (mut harness, scene, group) = sources_world();
        harness.enter(OWNER, scene, Vec3::new(100.0, 0.0, 100.0));
        let avatar = harness.avatar(OWNER, scene, Vec3::new(100.0, 0.0, 100.0));
        harness.tick();
        harness.log();
        harness.walk(avatar, Vec3::new(503.0, 0.0, 500.0));
        assert_eq!(harness.log(), ["7 any 1 1"]);
        assert_eq!(inside_of(&harness, group, 1), [avatar]);
    }

    #[test]
    fn a_player_controlled_monster_released_in_a_region_raises_leave_region() {
        let (mut harness, _, group) = sources_world();
        let monster = harness.member(group, MemberKind::Monster, 5).unwrap();
        harness
            .world
            .entity_mut(monster)
            .insert(PlayerControlled(OWNER));
        harness.walk(monster, Vec3::new(503.0, 0.0, 500.0));
        assert_eq!(harness.log(), ["7 any 1 2", "7 enter 1 2"]);
        let uids: Vec<Uid> = harness
            .events::<PlayerEnteredRegion>()
            .into_iter()
            .map(|entered| entered.uid)
            .collect();
        assert_eq!(uids, [OWNER]);

        harness
            .world
            .entity_mut(monster)
            .remove::<PlayerControlled>();
        harness.tick();
        assert!(inside_of(&harness, group, 1).is_empty());
        assert_eq!(harness.log(), [format!("7 out 1 2 {}", OWNER.0)]);
        let left = harness.events::<PlayerEnteredRegion>().pop().unwrap();
        assert_eq!((left.uid, left.movement), (OWNER, RegionMove::Leave));
    }

    #[test]
    fn a_player_controlled_monster_despawned_in_a_region_leaves_silently() {
        let (mut harness, _, group) = sources_world();
        let monster = harness.member(group, MemberKind::Monster, 5).unwrap();
        harness
            .world
            .entity_mut(monster)
            .insert(PlayerControlled(OWNER));
        harness.walk(monster, Vec3::new(503.0, 0.0, 500.0));
        harness.log();

        harness.world.entity_mut(monster).remove::<InScene>();
        harness.tick();

        assert!(inside_of(&harness, group, 1).is_empty());
        assert!(harness.log().is_empty());
    }

    #[test]
    fn a_source_0_region_ignores_monsters_gadgets_weapons_and_team_entities() {
        use open_shen_world_scene::aoi::Visibility;
        use open_shen_world_scene::authority::AuthorityRule;
        use open_shen_world_scene::entity::{SpawnId, SpawnSpec, spawn_entities};

        use crate::spawn::MEET;

        let (mut harness, scene, group) = sources_world();
        let inside = Vec3::new(503.0, 0.0, 500.0);
        let helper = |category| {
            let spec = SpawnSpec {
                scene,
                category,
                transform: Transform { pos: inside, rot: Vec3::ZERO },
                visibility: Visibility::Hidden,
                authority: AuthorityRule::Host,
                id: SpawnId::Allocate,
            };
            (None, spec)
        };

        let helpers = [
            EntityCategory::Gadget,
            EntityCategory::Npc,
            EntityCategory::Weapon,
            EntityCategory::Team,
            EntityCategory::MpLevel,
        ];
        let specs = helpers.into_iter().map(helper).collect();
        spawn_entities(&mut harness.world, specs, MEET).unwrap();
        harness.tick();
        let monster = harness.member(group, MemberKind::Monster, 5).unwrap();
        harness.walk(monster, inside);

        assert!(harness.log().is_empty());
        assert!(inside_of(&harness, group, 1).is_empty());
    }

    #[test]
    fn switching_avatars_inside_a_region_moves_membership_without_an_event() {
        use open_shen_types::Guid;
        use open_shen_world_scene::aoi::Visibility;
        use open_shen_world_scene::authority::AuthorityRule;
        use open_shen_world_scene::entity::{SpawnId, SpawnSpec, spawn_entities};
        use open_shen_world_scene::team::CurrentAvatar;

        use crate::spawn::MEET;

        let setup = Setup {
            groups: &[(7, Vec3::new(500.0, 0.0, 500.0), GROUP)],
            ..Setup::default()
        };

        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        let inside = Transform { pos: Vec3::new(505.0, 0.0, 500.0), rot: Vec3::ZERO };
        harness.enter(OWNER, scene, Vec3::new(100.0, 0.0, 100.0));
        let first = harness.avatar(OWNER, scene, Vec3::new(100.0, 0.0, 100.0));
        let player = harness.player(OWNER);
        let second = spawn_object(&mut harness.world, player, Guid::new(OWNER, 2)).unwrap();
        let spec = SpawnSpec {
            scene,
            category: EntityCategory::Avatar,
            transform: inside,
            visibility: Visibility::Hidden,
            authority: AuthorityRule::Owner(OWNER),
            id: SpawnId::Allocate,
        };

        spawn_entities(&mut harness.world, vec![(Some(second), spec)], MEET).unwrap();
        let group = harness.load(scene, 7);
        harness.tick();
        assert!(inside_of(&harness, group, 1).is_empty());

        harness.walk(first, inside.pos);
        harness.log();
        harness.world.entity_mut(first).remove::<CurrentAvatar>();
        harness
            .world
            .entity_mut(second)
            .insert((CurrentAvatar, inside, Visibility::Always));
        harness.tick();

        assert!(harness.log().iter().all(|line| !line.starts_with('7')));
        assert_eq!(inside_of(&harness, group, 1), [second]);
        assert_eq!(harness.events::<PlayerEnteredRegion>().len(), 1);
    }

    #[test]
    fn a_team_change_dropping_the_current_avatar_moves_membership_without_an_event() {
        use open_shen_types::{AvatarId, Guid};
        use open_shen_world_scene::aoi::Visibility;
        use open_shen_world_scene::authority::AuthorityRule;
        use open_shen_world_scene::entity::{SpawnId, SpawnSpec, despawn_entities, spawn_entities};
        use open_shen_world_scene::team::CurrentAvatar;

        use crate::spawn::MEET;

        let setup = Setup {
            groups: &[(7, Vec3::new(500.0, 0.0, 500.0), GROUP)],
            ..Setup::default()
        };

        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        let inside = Transform { pos: Vec3::new(505.0, 0.0, 500.0), rot: Vec3::ZERO };
        harness.enter(OWNER, scene, Vec3::new(100.0, 0.0, 100.0));
        let first = harness.avatar(OWNER, scene, Vec3::new(100.0, 0.0, 100.0));
        let avatar_id = AvatarId(10000007);
        harness.world.entity_mut(first).insert(Avatar { avatar_id });
        let group = harness.load(scene, 7);
        harness.tick();
        harness.walk(first, inside.pos);
        harness.log();

        let player = harness.player(OWNER);
        let second = spawn_object(&mut harness.world, player, Guid::new(OWNER, 2)).unwrap();
        let spec = SpawnSpec {
            scene,
            category: EntityCategory::Avatar,
            transform: inside,
            visibility: Visibility::Hidden,
            authority: AuthorityRule::Owner(OWNER),
            id: SpawnId::Allocate,
        };

        spawn_entities(&mut harness.world, vec![(Some(second), spec)], MEET).unwrap();
        harness.world.entity_mut(first).remove::<CurrentAvatar>();
        harness
            .world
            .entity_mut(second)
            .insert((CurrentAvatar, inside, Visibility::Always));
        despawn_entities(&mut harness.world, &[first], MEET);
        harness.tick();

        assert!(harness.log().iter().all(|line| !line.starts_with('7')));
        assert_eq!(inside_of(&harness, group, 1), [second]);
        assert_eq!(harness.events::<PlayerEnteredRegion>().len(), 1);
    }

    #[test]
    fn entering_and_leaving_a_region_raise_one_event_each() {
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

    const OVERLAPPING: &str = r#"
regions = {
    { config_id = 1, shape = RegionShape.SPHERE, radius = 10, pos = { x = 500, y = 0, z = 500 } },
    { config_id = 2, shape = RegionShape.SPHERE, radius = 10, pos = { x = 500, y = 0, z = 500 } },
}
triggers = {
    { config_id = 11, name = "enter", event = EventType.EVENT_ENTER_REGION, source = "", action = "action_enter", trigger_count = 0 },
}
init_config = { suite = 1 }
suites = { { regions = { 1, 2 }, triggers = { "enter" }, rand_weight = 100 } }
function action_enter(context, evt) Record(context, "enter " .. evt.param1) end
"#;

    #[derive(Component)]
    struct Shuffled;

    #[test]
    fn overlapping_regions_are_entered_in_entity_id_order() {
        let setup = Setup {
            groups: &[(7, Vec3::new(500.0, 0.0, 500.0), OVERLAPPING)],
            ..Setup::default()
        };

        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, Vec3::new(100.0, 0.0, 100.0));
        let avatar = harness.avatar(OWNER, scene, Vec3::new(100.0, 0.0, 100.0));
        let group = harness.load(scene, 7);
        harness.tick();
        harness.log();
        let mut regions: Vec<(u32, u32)> = [1, 2]
            .into_iter()
            .map(|config| {
                let region = harness.member(group, MemberKind::Region, config).unwrap();
                (
                    harness.world.get::<InScene>(region).unwrap().id.raw(),
                    config,
                )
            })
            .collect();
        regions.sort_unstable();
        // Out and back in moves the first region to the end of its table.
        let first = harness
            .member(group, MemberKind::Region, regions[0].1)
            .unwrap();
        harness.world.entity_mut(first).insert(Shuffled);
        harness.world.entity_mut(first).remove::<Shuffled>();

        harness.walk(avatar, Vec3::new(500.0, 0.0, 500.0));

        let expected: Vec<String> = regions
            .iter()
            .map(|(_, config)| format!("7 enter {config}"))
            .collect();
        assert_eq!(group_7_log(&mut harness), expected);
    }

    fn group_7_log(harness: &mut Harness) -> Vec<String> {
        harness
            .log()
            .into_iter()
            .filter(|line| line.starts_with('7'))
            .collect()
    }

    /// The owner's shown avatar at `pos`, group 7 not loaded yet, its region 1 at 500, 500.
    fn group_world(pos: Vec3) -> (Harness, Entity, Entity) {
        let setup = Setup {
            groups: &[(7, Vec3::new(500.0, 0.0, 500.0), GROUP)],
            ..Setup::default()
        };

        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, pos);
        let avatar = harness.avatar(OWNER, scene, pos);

        (harness, scene, avatar)
    }

    /// The owner's avatar walked into group 7's region 1, the log drained.
    fn inside_group_7() -> (Harness, Entity, Entity, Entity) {
        let (mut harness, scene, avatar) = group_world(Vec3::new(100.0, 0.0, 100.0));
        let player = harness.player(OWNER);
        let group = harness.load(scene, 7);
        harness.walk(avatar, Vec3::new(505.0, 0.0, 500.0));
        harness.log();

        (harness, player, avatar, group)
    }

    /// Logs who a packet to the group's viewers would reach as an enter's triggers have run.
    fn log_viewers(world: &mut World, _: GroupId, event: &GroupEvent) {
        let GroupTarget::Group(group) = event.target else {
            return;
        };

        if event.kind == EventType::EnterRegion {
            let viewers: Vec<u32> = world
                .get::<GroupViewers>(group)
                .unwrap()
                .uids()
                .map(|uid| uid.0)
                .collect();
            let line = format!("7 viewers {viewers:?}");
            world.resource_mut::<Log>().0.push(line);
        }
    }

    #[test]
    fn a_region_shows_the_group_of_its_vision_type_before_its_triggers_run() {
        let group = format!(
            "{GROUP}\nmonsters = {{ {{ config_id = 5, monster_id = 1, \
               pos = {{ x = 500, y = 0, z = 500 }}, level = 1 }} }}\n\
             suites[1].monsters = {{ 5 }}"
        );
        let setup = Setup {
            groups: &[(7, Vec3::new(500.0, 0.0, 500.0), &group)],
            entry_keys: &[(7, "vision_type = 9")],
            ..Setup::default()
        };
        let mut harness = Harness::new(setup);
        let mut hooks = harness.world.resource_mut::<GroupEventHooks>();
        hooks.0.push(log_viewers);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, Vec3::new(100.0, 0.0, 100.0));
        let avatar = harness.avatar(OWNER, scene, Vec3::new(100.0, 0.0, 100.0));

        harness.walk(avatar, Vec3::new(505.0, 0.0, 500.0));

        assert_eq!(group_7_log(&mut harness), ["7 enter 1 1", "7 viewers [1]"]);
    }

    /// `EnterSceneReady` of a same-scene goto: the avatar hides and the view resets.
    fn goto_ready(harness: &mut Harness, player: Entity, avatar: Entity) {
        hide_avatar(&mut harness.world, avatar, MISS);
        reset_view(&mut harness.world, player);
    }

    fn region_moves(harness: &Harness) -> Vec<RegionMove> {
        harness
            .events::<PlayerEnteredRegion>()
            .into_iter()
            .map(|entered| entered.movement)
            .collect()
    }

    #[test]
    fn a_same_scene_goto_inside_a_region_leaves_it_and_enters_it_again() {
        let (mut harness, player, avatar, group) = inside_group_7();

        goto_ready(&mut harness, player, avatar);
        harness.walk(avatar, Vec3::new(503.0, 0.0, 500.0));
        assert_eq!(group_7_log(&mut harness), ["7 leave 1"]);
        assert!(inside_of(&harness, group, 1).is_empty());
        assert!(!holds_group_vision_type(&harness.world, player, 9));

        harness.world.entity_mut(avatar).insert(Visibility::Always);
        harness.tick();
        assert_eq!(group_7_log(&mut harness), ["7 enter 1 1"]);
        assert_eq!(inside_of(&harness, group, 1), [avatar]);
        assert!(holds_group_vision_type(&harness.world, player, 9));
        let moves = [RegionMove::Enter, RegionMove::Leave, RegionMove::Enter];
        assert_eq!(region_moves(&harness), moves);
    }

    #[test]
    fn a_hide_and_show_within_one_region_pass_leaves_and_enters_again() {
        let (mut harness, player, avatar, group) = inside_group_7();

        goto_ready(&mut harness, player, avatar);
        harness.world.entity_mut(avatar).insert(Visibility::Always);
        harness.tick();

        assert_eq!(group_7_log(&mut harness), ["7 leave 1", "7 enter 1 1"]);
        assert_eq!(inside_of(&harness, group, 1), [avatar]);
        assert!(holds_group_vision_type(&harness.world, player, 9));
        let moves = [RegionMove::Enter, RegionMove::Leave, RegionMove::Enter];
        assert_eq!(region_moves(&harness), moves);
    }

    #[test]
    fn hiding_the_avatar_leaves_its_regions_before_the_next_pass() {
        let (mut harness, player, avatar, group) = inside_group_7();

        hide_avatar(&mut harness.world, avatar, MISS);
        assert!(inside_of(&harness, group, 1).is_empty());
        assert!(!holds_group_vision_type(&harness.world, player, 9));

        harness.settle();
        assert_eq!(group_7_log(&mut harness), ["7 leave 1"]);
        let moves = [RegionMove::Enter, RegionMove::Leave];
        assert_eq!(region_moves(&harness), moves);
    }

    #[test]
    fn leaving_the_scene_inside_a_region_raises_leave_region() {
        use open_shen_types::AvatarId;
        use open_shen_world_scene::enter::leave_world;

        let (mut harness, player, avatar, group) = inside_group_7();
        let avatar_id = AvatarId(10000007);
        let mut entry = harness.world.entity_mut(avatar);
        entry.insert(Avatar { avatar_id });

        leave_world(&mut harness.world, player);
        harness.settle();

        assert_eq!(group_7_log(&mut harness), ["7 leave 1"]);
        assert!(inside_of(&harness, group, 1).is_empty());
        let moves = [RegionMove::Enter, RegionMove::Leave];
        assert_eq!(region_moves(&harness), moves);
    }

    #[test]
    fn a_region_loaded_around_a_hidden_avatar_waits_for_it_to_show() {
        use open_shen_world_scene::aoi::Visibility;

        let (mut harness, scene, avatar) = group_world(Vec3::new(505.0, 0.0, 500.0));
        harness.world.entity_mut(avatar).insert(Visibility::Hidden);
        let group = harness.load(scene, 7);
        harness.tick();
        assert!(group_7_log(&mut harness).is_empty());
        assert!(inside_of(&harness, group, 1).is_empty());

        harness.world.entity_mut(avatar).insert(Visibility::Always);
        harness.tick();
        assert_eq!(group_7_log(&mut harness), ["7 enter 1 1"]);
    }

    #[test]
    fn a_region_loaded_around_a_standing_avatar_enters_it_on_the_next_pass() {
        let (mut harness, scene, avatar) = group_world(Vec3::new(505.0, 0.0, 500.0));
        let group = harness.load(scene, 7);
        harness.tick();

        assert_eq!(group_7_log(&mut harness), ["7 enter 1 1"]);
        assert_eq!(inside_of(&harness, group, 1), [avatar]);
    }

    const VISION: &str = r#"
regions = {
    { config_id = 1, shape = RegionShape.SPHERE, radius = 10, pos = { x = 500, y = 0, z = 500 }, vision_type_list = { 9 } },
}
init_config = { suite = 1 }
suites = { { regions = { 1 }, rand_weight = 100 } }
"#;

    #[test]
    fn a_region_vision_type_list_applies_only_while_inside() {
        let setup = Setup {
            groups: &[(7, Vec3::new(500.0, 0.0, 500.0), VISION)],
            ..Setup::default()
        };

        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        let player = harness.enter(OWNER, scene, Vec3::new(100.0, 0.0, 100.0));
        let avatar = harness.avatar(OWNER, scene, Vec3::new(100.0, 0.0, 100.0));
        let group = harness.load(scene, 7);
        harness.tick();
        let holds = |harness: &Harness| holds_group_vision_type(&harness.world, player, 9);
        assert!(!holds(&harness));

        harness.walk(avatar, Vec3::new(505.0, 0.0, 500.0));
        assert!(holds(&harness));
        harness.walk(avatar, Vec3::new(600.0, 0.0, 500.0));
        assert!(!holds(&harness));

        harness.walk(avatar, Vec3::new(505.0, 0.0, 500.0));
        let region = harness.member(group, MemberKind::Region, 1).unwrap();
        despawn_entities(&mut harness.world, &[region], MISS);
        harness.tick();
        assert!(!holds(&harness));
    }

    const MUTEX_REGIONS: &str = r#"
regions = {
    { config_id = 1, shape = RegionShape.SPHERE, radius = 10, pos = { x = 500, y = 0, z = 500 }, vision_type_list = { 321003 } },
    { config_id = 2, shape = RegionShape.SPHERE, radius = 10, pos = { x = 505, y = 0, z = 500 }, vision_type_list = { 321004 } },
}
init_config = { suite = 1 }
suites = { { regions = { 1, 2 }, rand_weight = 100 } }
"#;

    #[test]
    fn standing_in_a_mutex_source_region_hides_the_target_regions_type() {
        let setup = Setup {
            groups: &[(7, Vec3::new(500.0, 0.0, 500.0), MUTEX_REGIONS)],
            vision_mutex: "mutex_table = { { source = 321003, target = { 321004 } } }",
            ..Setup::default()
        };

        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        let player = harness.enter(OWNER, scene, Vec3::new(100.0, 0.0, 100.0));
        let avatar = harness.avatar(OWNER, scene, Vec3::new(100.0, 0.0, 100.0));
        harness.load(scene, 7);
        harness.tick();
        let holds = |harness: &Harness, vision_type| {
            holds_group_vision_type(&harness.world, player, vision_type)
        };

        harness.walk(avatar, Vec3::new(513.0, 0.0, 500.0));
        assert!(holds(&harness, 321004));
        harness.walk(avatar, Vec3::new(503.0, 0.0, 500.0));
        assert!(holds(&harness, 321003));
        assert!(!holds(&harness, 321004));
        harness.walk(avatar, Vec3::new(513.0, 0.0, 500.0));
        assert!(holds(&harness, 321004));
    }

    #[test]
    fn a_same_scene_goto_inside_a_vision_region_keeps_its_types() {
        use open_shen_world_scene::aoi::{Visibility, reset_view};

        let setup = Setup {
            groups: &[(7, Vec3::new(500.0, 0.0, 500.0), VISION)],
            ..Setup::default()
        };

        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        let player = harness.enter(OWNER, scene, Vec3::new(100.0, 0.0, 100.0));
        let avatar = harness.avatar(OWNER, scene, Vec3::new(100.0, 0.0, 100.0));
        harness.load(scene, 7);
        harness.tick();
        harness.walk(avatar, Vec3::new(505.0, 0.0, 500.0));

        harness.world.entity_mut(avatar).insert(Visibility::Hidden);
        reset_view(&mut harness.world, player);
        harness.tick();
        assert!(!holds_group_vision_type(&harness.world, player, 9));

        harness.world.entity_mut(avatar).insert(Visibility::Always);
        harness.tick();

        assert!(holds_group_vision_type(&harness.world, player, 9));
    }

    const EYE: &str = r#"
regions = {
    { config_id = 1, shape = RegionShape.SPHERE, radius = 5, pos = { x = 500, y = 0, z = 500 } },
    { config_id = 2, shape = RegionShape.SPHERE, radius = 50, pos = { x = 500, y = 0, z = 500 } },
}
init_config = { suite = 1 }
suites = { { regions = { 1 }, rand_weight = 100 } }
"#;

    /// The owner's avatar stands at 500, 500 with an eye point from region 1, big region 2.
    fn eye_held() -> (Harness, Entity, Entity, Entity) {
        use open_shen_types::{ConfigId, GroupId};
        use open_shen_world_scene::aoi::{EyePointSpec, EyeRegion, EyeStream};

        let setup = Setup {
            groups: &[(7, Vec3::new(500.0, 0.0, 500.0), EYE)],
            ..Setup::default()
        };

        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        let player = harness.enter(OWNER, scene, Vec3::new(500.0, 0.0, 500.0));
        let avatar = harness.avatar(OWNER, scene, Vec3::new(500.0, 0.0, 500.0));
        let group = harness.load(scene, 7);
        harness.tick();

        let small = harness.member(group, MemberKind::Region, 1).unwrap();
        let spec = EyePointSpec {
            region: EyeRegion {
                entity: small,
                id: harness.world.get::<InScene>(small).unwrap().id,
                config_id: ConfigId(1),
                group_id: GroupId(7),
                pos: Vec3::new(500.0, 0.0, 500.0),
                shape: 1,
                size: None,
            },
            big_region: ConfigId(2),
            stream: EyeStream::Stream,
            fix_lod_level: -1,
        };

        let big = dummy_region(&harness.world, group, ConfigId(2)).unwrap();
        hold_eye_point(&mut harness.world, player, spec, big).unwrap();

        (harness, player, avatar, group)
    }

    #[test]
    fn an_avatar_leaving_the_big_region_clears_the_eye_point() {
        use open_shen_world_scene::aoi::eye_point;

        let (mut harness, player, avatar, _) = eye_held();
        harness.walk(avatar, Vec3::new(540.0, 0.0, 500.0));
        assert!(eye_point(&harness.world, player).is_some());
        harness.walk(avatar, Vec3::new(560.0, 0.0, 500.0));
        assert!(eye_point(&harness.world, player).is_none());
    }

    #[test]
    fn leaving_the_big_region_clears_the_eye_point_after_its_group_unloads() {
        use open_shen_world_scene::aoi::eye_point;

        use crate::load::{UnloadReason, unload_group};

        let (mut harness, player, avatar, group) = eye_held();
        unload_group(&mut harness.world, group, UnloadReason::OutOfRange);
        harness.tick();
        assert!(eye_point(&harness.world, player).is_some());

        harness.walk(avatar, Vec3::new(560.0, 0.0, 500.0));
        assert!(eye_point(&harness.world, player).is_none());
    }
}
