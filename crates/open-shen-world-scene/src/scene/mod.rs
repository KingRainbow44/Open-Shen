pub mod cutscene;
pub mod level_config;
pub mod tags;

use std::collections::HashMap;
use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_proto::ENTITY_MAX_INDEX;
use open_shen_types::{PeerId, SceneId, Uid, UnixMillis, Vec2, Vec3};
use tracing::warn;

use crate::aoi::{SceneSight, Visibility, VisionTable};
use crate::authority::Authority;
use crate::enter::ScenePresence;
use crate::error::SceneError;
use crate::ids::{EntityIdAlloc, InScene};
use crate::info::{InfoHooks, ServerEntity, run_spawned_hooks};
use crate::kind::{SceneBigWorld, SceneDungeon, SceneHome, SceneKind, SceneLifetime, SceneRoom};
use crate::peer::Peer;
use crate::scene::level_config::init_level_configs;
use crate::scene::tags::{SceneTagOp, take_instance_tags};
use crate::weather::init_scene_weather;
use crate::world::time;
use crate::world::{OwnedScene, WorldState, owned_world, owned_world_mut};

/// Scene time runs on the `PausableClock` inserted beside it.
#[derive(Component, Clone, Copy, Debug)]
pub struct SceneRoot {
    pub id: SceneId,
    pub kind: SceneKind,
    pub owner: Uid,
}

/// `"{scene_id}-{owner_uid}-{unix_seconds}-{n}"`, `n` a random five-digit number.
fn scene_transaction(scene_id: SceneId, owner: Uid, unix_seconds: u64, n: u32) -> String {
    format!("{}-{}-{unix_seconds}-{n}", scene_id.0, owner.0)
}

/// A begin time and a transaction: one pair per scene instance.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct SceneStamp {
    pub begin: UnixMillis,
    pub transaction: String,
}

#[derive(Component, Debug)]
struct RetiredTags(Vec<SceneTagOp>);

#[derive(Resource, Default, Debug)]
pub struct SceneIndex(HashMap<SceneId, Entity>);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SceneLayout {
    /// `x` and `z` of the rectangle's corner, as the scene script's `begin_pos` has them.
    pub begin: Vec2,
    pub size: Vec2,
    pub born_pos: Vec3,
    pub born_rot: Vec3,
    pub die_y: f32,
}

/// Filled by the game from the scene scripts.
///
/// A scene without one has no bounds.
#[derive(Resource, Clone, Default)]
pub struct SceneLayouts(pub Arc<HashMap<SceneId, SceneLayout>>);

impl SceneLayout {
    /// Edges count as inside.
    ///
    /// At or below `die_y` is the void.
    pub fn contains(&self, pos: Vec3) -> bool {
        let end = self.begin + self.size;
        (self.begin.x..=end.x).contains(&pos.x)
            && (self.begin.y..=end.y).contains(&pos.z)
            && pos.y > self.die_y
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DummyPoint {
    pub pos: Vec3,
    pub rot: Vec3,
}

/// The dummy point config of every scene, filled by the game.
#[derive(Resource, Clone, Default)]
pub struct SceneDummyPoints(pub Arc<HashMap<SceneId, HashMap<Arc<str>, DummyPoint>>>);

/// Each scene's first `born_point_list` pose, filled by the game.
///
/// Only a dungeon enters at it.
#[derive(Resource, Clone, Default)]
pub struct SceneBornPoints(pub Arc<HashMap<SceneId, DummyPoint>>);

pub fn dummy_point(world: &World, scene_id: SceneId, name: &str) -> Option<DummyPoint> {
    let points = world.get_resource::<SceneDummyPoints>()?;
    points.0.get(&scene_id)?.get(name).copied()
}

pub fn scene_entity(world: &World, scene_id: SceneId) -> Option<Entity> {
    world.resource::<SceneIndex>().0.get(&scene_id).copied()
}

/// The kind from the scene row's type.
///
/// A type this server does not run is refused.
pub fn get_or_spawn_scene(world: &mut World, scene_id: SceneId) -> Result<Entity, SceneError> {
    let scene_type = world
        .resource::<GameData>()
        .0
        .scene()
        .scenes
        .get(scene_id)
        .map(|row| row.scene_type)
        .ok_or(SceneError::UnknownScene(scene_id))?;
    let kind = SceneKind::from_type(scene_id, scene_type)?;

    get_or_spawn_scene_of_kind(world, scene_id, kind)
}

/// As `get_or_spawn_scene` with the kind given.
///
/// Tests and fixtures pick one the row lacks.
pub fn get_or_spawn_scene_of_kind(
    world: &mut World,
    scene_id: SceneId,
    kind: SceneKind,
) -> Result<Entity, SceneError> {
    if let Some(scene) = scene_entity(world, scene_id) {
        return Ok(scene);
    }

    check_spawnable(world, scene_id, kind)?;

    let scene = spawn_scene_root(world, scene_id, kind);
    world.resource_mut::<SceneIndex>().0.insert(scene_id, scene);
    let known = owned_world(world).is_none_or(|owned| owned.scenes.contains_key(&scene_id));
    if !known && let Some(mut owned) = owned_world_mut(world) {
        owned.scenes.insert(scene_id, OwnedScene::default());
    }

    init_scene_weather(world, scene_id);
    time::sync_clocks(world);
    init_level_configs(world, scene);
    run_spawned_hooks(world, scene, ServerEntity::Scene);

    Ok(scene)
}

/// The scene must have a row and belong to this world's kind.
fn check_spawnable(world: &World, scene_id: SceneId, kind: SceneKind) -> Result<(), SceneError> {
    if !world
        .resource::<GameData>()
        .0
        .scene()
        .scenes
        .contains(scene_id)
    {
        return Err(SceneError::UnknownScene(scene_id));
    }

    if kind.world_kind() != world.resource::<WorldOwner>().kind {
        return Err(SceneError::OtherWorld(scene_id, kind.world_kind()));
    }

    Ok(())
}

/// Spawns the scene root with its clock, id allocator, sight index and stamp.
fn spawn_scene_root(world: &mut World, scene_id: SceneId, kind: SceneKind) -> Entity {
    let owner = world.resource::<WorldState>().owner;
    let now = world.resource::<WallClock>().now();

    let origin = world
        .resource::<SceneLayouts>()
        .0
        .get(&scene_id)
        .map(|layout| layout.begin)
        .unwrap_or_default();
    let sight = SceneSight::new(kind.sight(), origin, world.get_resource::<VisionTable>());

    let nonce = 10_000 + world.resource_mut::<WorldRng>().next_u32() % 90_000;
    let stamp = SceneStamp {
        begin: now,
        transaction: scene_transaction(scene_id, owner, now.0 / 1000, nonce),
    };

    let mut spawned = world.spawn((
        SceneRoot { id: scene_id, kind, owner },
        PausableClock::new(0, now),
        EntityIdAlloc::new(ENTITY_MAX_INDEX),
        sight,
        stamp,
    ));
    match kind {
        SceneKind::BigWorld => spawned.insert(SceneBigWorld),
        SceneKind::Dungeon => spawned.insert(SceneDungeon),
        SceneKind::Room => spawned.insert(SceneRoom),
        SceneKind::HomeWorld | SceneKind::HomeRoom => spawned.insert(SceneHome),
    };

    spawned.id()
}

/// A new scene per dungeon entry: the next spawn of this id is a fresh instance.
pub fn retire_scene(world: &mut World, scene: Entity) {
    let Some(root) = world.get::<SceneRoot>(scene).copied() else {
        return;
    };

    if root.kind.lifetime() != SceneLifetime::WhileOccupied {
        warn!("scene {} never despawns, so it is not retired", root.id);
        return;
    }

    if is_retired(world, scene) {
        return;
    }

    if let Some(tags) = take_instance_tags(world, root.id) {
        world.entity_mut(scene).insert(RetiredTags(tags));
    }

    world.resource_mut::<SceneIndex>().0.remove(&root.id);
}

/// A scene root its id no longer finds: `retire_scene` made way for a fresh instance.
pub fn is_retired(world: &World, scene: Entity) -> bool {
    world
        .get::<SceneRoot>(scene)
        .is_some_and(|root| scene_entity(world, root.id) != Some(scene))
}

/// Undoes `retire_scene`, tags included, unless a fresh instance has taken the id since.
pub fn reinstate_scene(world: &mut World, scene: Entity) {
    let Some(root) = world.get::<SceneRoot>(scene).copied() else {
        return;
    };

    if world.resource::<SceneIndex>().0.contains_key(&root.id) {
        return;
    }

    world.resource_mut::<SceneIndex>().0.insert(root.id, scene);
    let retired = world.entity_mut(scene).take::<RetiredTags>();
    if let Some(RetiredTags(tags)) = retired
        && let Some(mut owned) = owned_world_mut(world)
    {
        owned.scenes.entry(root.id).or_default().tag_ops = tags;
    }
}

/// Despawns the scene's entities, but avatars only lose `InScene`: they belong to a player.
pub fn despawn_scene(world: &mut World, scene: Entity) {
    let hooks = world.resource::<InfoHooks>().despawning.clone();
    for hook in hooks {
        hook(world, scene);
    }

    // A retired instance took its tags along when it retired; these are the fresh one's.
    if let Some(root) = world.get::<SceneRoot>(scene).copied()
        && !is_retired(world, scene)
    {
        take_instance_tags(world, root.id);
    }

    let mut members = world.query::<(Entity, &InScene, Has<Avatar>)>();
    let members: Vec<(Entity, bool)> = members
        .iter(world)
        .filter(|(_, in_scene, _)| in_scene.scene == scene)
        .map(|(entity, _, avatar)| (entity, avatar))
        .collect();
    for (entity, avatar) in members {
        if avatar {
            world
                .entity_mut(entity)
                .remove::<(InScene, Authority, Visibility)>();
        } else {
            world.despawn(entity);
        }
    }

    if let Some(root) = world.get::<SceneRoot>(scene).copied() {
        let mut index = world.resource_mut::<SceneIndex>();
        if index.0.get(&root.id) == Some(&scene) {
            index.0.remove(&root.id);
        }
    }

    world.despawn(scene);
}

/// Players whose `ScenePresence` is `scene`, by peer id.
///
/// A world holds four at most.
pub fn players_in_scene(world: &World, scene: Entity) -> Vec<Uid> {
    let Some(mut players) = world.try_query::<(&PlayerUid, &ScenePresence, Option<&Peer>)>() else {
        return Vec::new();
    };

    let mut members: Vec<(Option<PeerId>, Uid)> = players
        .iter(world)
        .filter(|(_, presence, _)| presence.scene == scene)
        .map(|(uid, _, peer)| (peer.map(|peer| peer.0), uid.0))
        .collect();
    members.sort_by_key(|(peer, uid)| (peer.is_none(), *peer, *uid));

    members.into_iter().map(|(_, uid)| uid).collect()
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::Avatar;
    use open_shen_proto::game::{EnterType, PlayerEnterSceneNotify};
    use open_shen_types::EntityCategory;

    use super::*;
    use crate::enter::{TransferDest, TransferReason, begin_transfer};
    use crate::entity::EntityKind;
    use crate::ids::{EntityIndex, InScene};
    use crate::kind::SceneDungeon;
    use crate::scene::tags::TagOp;
    use crate::testing;

    #[test]
    fn get_or_spawn_scene_returns_the_same_entity_for_one_scene_id() {
        let mut harness = testing::harness();
        let world = &mut harness.world;
        let first = get_or_spawn_scene_of_kind(world, SceneId(3), SceneKind::BigWorld).unwrap();
        let again = get_or_spawn_scene_of_kind(world, SceneId(3), SceneKind::BigWorld).unwrap();
        let dungeon =
            get_or_spawn_scene_of_kind(world, testing::DUNGEON, SceneKind::Dungeon).unwrap();

        assert_eq!(first, again);
        assert_ne!(first, dungeon);
        assert_eq!(scene_entity(world, SceneId(3)), Some(first));
        assert!(world.get::<SceneDungeon>(dungeon).is_some());
        assert!(world.get::<PausableClock>(dungeon).is_some());
        let owned = crate::world::owned_world(world).unwrap();
        assert!(owned.scenes.contains_key(&testing::DUNGEON));
        assert!(matches!(
            get_or_spawn_scene_of_kind(world, SceneId(404), SceneKind::BigWorld),
            Err(SceneError::UnknownScene(SceneId(404)))
        ));
    }

    #[test]
    fn get_or_spawn_scene_takes_the_kind_from_the_scene_row() {
        let mut harness = testing::harness();
        let world = &mut harness.world;

        let dungeon = get_or_spawn_scene(world, testing::DUNGEON).unwrap();
        let room = get_or_spawn_scene(world, testing::ROOM).unwrap();
        assert!(world.get::<SceneDungeon>(dungeon).is_some());
        assert_eq!(world.get::<SceneRoot>(room).unwrap().kind, SceneKind::Room);
        assert!(matches!(
            get_or_spawn_scene(world, testing::HOME),
            Err(SceneError::OtherWorld(testing::HOME, WorldKind::Home))
        ));
        assert!(matches!(
            get_or_spawn_scene(world, SceneId(404)),
            Err(SceneError::UnknownScene(SceneId(404)))
        ));
    }

    #[test]
    fn a_home_scene_cannot_spawn_in_a_big_world() {
        let mut harness = testing::harness();
        assert!(matches!(
            get_or_spawn_scene_of_kind(&mut harness.world, SceneId(3), SceneKind::HomeWorld),
            Err(SceneError::OtherWorld(SceneId(3), WorldKind::Home))
        ));
        assert_eq!(scene_entity(&harness.world, SceneId(3)), None);
    }

    #[test]
    fn despawning_a_scene_keeps_avatars_but_removes_monsters() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let avatar = harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        let monster = harness.spawn_in(scene, EntityCategory::Monster, Vec3::ZERO);

        despawn_scene(&mut harness.world, scene);
        let world = &harness.world;
        assert!(world.get_entity(monster).is_err());
        assert!(world.get_entity(scene).is_err());
        assert!(world.get::<InScene>(avatar).is_none());
        assert!(world.get::<Avatar>(avatar).is_some());
        assert!(world.resource::<EntityIndex>().is_empty());
        assert_eq!(scene_entity(world, SceneId(3)), None);
    }

    #[test]
    fn spawned_entities_carry_their_kind() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let monster = harness.spawn_in(scene, EntityCategory::Monster, Vec3::ZERO);
        let world = &harness.world;
        assert_eq!(
            world.get::<EntityKind>(monster),
            Some(&EntityKind(EntityCategory::Monster))
        );
        let id = world.get::<InScene>(monster).unwrap().id;
        assert_eq!(id.category(), Some(EntityCategory::Monster));
    }

    #[test]
    fn layout_contains_its_edges_and_nothing_at_or_below_die_y() {
        let layout = SceneLayout {
            begin: Vec2::new(-100.0, -50.0),
            size: Vec2::new(200.0, 100.0),
            born_pos: Vec3::ZERO,
            born_rot: Vec3::ZERO,
            die_y: -500.0,
        };

        assert!(layout.contains(Vec3::new(-100.0, 0.0, -50.0)));
        assert!(layout.contains(Vec3::new(100.0, 9000.0, 50.0)));
        assert!(layout.contains(Vec3::new(0.0, -499.5, 0.0)));
        assert!(!layout.contains(Vec3::new(0.0, -500.0, 0.0)));
        assert!(!layout.contains(Vec3::new(0.0, -9000.0, 0.0)));
        assert!(!layout.contains(Vec3::new(100.5, 0.0, 0.0)));
        assert!(!layout.contains(Vec3::new(0.0, 0.0, -50.5)));
    }

    #[test]
    fn a_dummy_point_is_found_only_in_its_own_scene() {
        let harness = testing::harness();
        let world = &harness.world;

        let found = dummy_point(world, SceneId(3), testing::DUMMY_POINT);
        assert_eq!(found, Some(testing::dummy_point()));
        assert_eq!(
            dummy_point(world, testing::DUNGEON, testing::DUMMY_POINT),
            None
        );
        assert_eq!(dummy_point(world, SceneId(3), "Q10101BookRoute9"), None);
    }

    #[test]
    fn players_in_scene_lists_only_that_scene_by_peer() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let dungeon = harness.scene(testing::DUNGEON, SceneKind::Dungeon);
        let guest = harness.add_player(Uid(20));
        let other = harness.add_player(Uid(30));
        harness.join(guest, scene);
        harness.join(other, dungeon);
        let owner_player = harness.player(harness.owner);
        harness.join(owner_player, scene);

        assert_eq!(
            players_in_scene(&harness.world, scene),
            [harness.owner, Uid(20)]
        );
        assert_eq!(players_in_scene(&harness.world, dungeon), [Uid(30)]);
    }

    fn dungeon() -> TransferDest {
        TransferDest::Pos {
            scene_id: testing::DUNGEON,
            pos: Vec3::ZERO,
            rot: None,
        }
    }

    #[test]
    fn an_entry_after_a_retire_makes_a_fresh_instance_and_drops_the_old_one() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        harness.transfer(owner, dungeon(), TransferReason::DungeonEnter);
        let old = scene_entity(&harness.world, testing::DUNGEON).unwrap();
        let old_stamp = harness.world.get::<SceneStamp>(old).cloned().unwrap();
        harness.clear_sent();

        retire_scene(&mut harness.world, old);
        begin_transfer(
            &mut harness.world,
            owner,
            dungeon(),
            TransferReason::DungeonEnter,
        )
        .unwrap();

        let notify = harness.sent::<PlayerEnterSceneNotify>().remove(0).1;
        assert_eq!(notify.r#type, EnterType::ENTER_DUNGEON);
        assert_ne!(notify.scene_transaction, old_stamp.transaction);
        let fresh = scene_entity(&harness.world, testing::DUNGEON).unwrap();
        assert_ne!(fresh, old);
        harness.ready_and_init(harness.owner);
        assert!(harness.world.get_entity(old).is_err());
        let presence = harness.world.get::<ScenePresence>(owner).unwrap();
        assert_eq!(presence.scene, fresh);
    }

    fn tag_ops(world: &World, scene_id: SceneId) -> Vec<SceneTagOp> {
        owned_world(world)
            .and_then(|owned| owned.scenes.get(&scene_id))
            .map(|scene| scene.tag_ops.clone())
            .unwrap_or_default()
    }

    #[test]
    fn a_reinstated_scene_takes_its_id_and_its_tags_back() {
        let mut harness = testing::harness();
        let dungeon = harness.scene(testing::DUNGEON, SceneKind::Dungeon);
        let added = SceneTagOp { tag: testing::DUNGEON_TAG, op: TagOp::Add };
        let mut owned = owned_world_mut(&mut harness.world).unwrap();
        owned.scenes.entry(testing::DUNGEON).or_default().tag_ops = vec![added];

        retire_scene(&mut harness.world, dungeon);
        let retired = scene_entity(&harness.world, testing::DUNGEON);
        let retired_tags = tag_ops(&harness.world, testing::DUNGEON);
        reinstate_scene(&mut harness.world, dungeon);

        assert_eq!(retired, None);
        assert!(retired_tags.is_empty());
        assert_eq!(
            scene_entity(&harness.world, testing::DUNGEON),
            Some(dungeon)
        );
        assert_eq!(tag_ops(&harness.world, testing::DUNGEON), [added]);
    }

    #[test]
    fn a_scene_that_lives_with_the_world_is_never_retired() {
        let mut harness = testing::harness();
        let big_world = harness.scene(SceneId(3), SceneKind::BigWorld);

        retire_scene(&mut harness.world, big_world);

        assert!(!is_retired(&harness.world, big_world));
        assert_eq!(scene_entity(&harness.world, SceneId(3)), Some(big_world));
    }
}
