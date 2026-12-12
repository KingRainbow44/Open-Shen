use std::collections::{HashMap, HashSet};

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{MotionState, VisionType, scene_entity_info};
use open_shen_types::{ConfigId, EntityCategory, EntityId, GroupId, SceneId, Uid, Vec3};

use crate::aoi::{Visibility, place_spawned, remove_despawned, set_visibility};
use crate::authority::{Authority, AuthorityRule, seat_spawned};
use crate::error::SceneError;
use crate::events::{EntitiesDespawned, EntitiesSpawned, PlacedEntity};
use crate::ids::{EntityIdAlloc, EntityIndex, InScene, unmarked};
use crate::info::{
    InfoHooks, build_entity_info, run_avatar_entered_hooks, run_avatar_hidden_hooks,
    run_avatar_left_hooks, run_leaving_hooks,
};
use crate::scene::SceneRoot;

#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct Transform {
    pub pos: Vec3,
    pub rot: Vec3,
}

#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct Motion {
    pub state: MotionState,
    pub speed: Vec3,
    pub last_scene_time_ms: u32,
    pub last_reliable_seq: u32,
}

#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct BornPos(pub Vec3);

/// Group entities only.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConfigRef {
    pub group: GroupId,
    pub config: ConfigId,
}

/// Team entity, client gadgets, summons.
///
/// Avatars hang off their player with `ChildOf` instead.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayerOwned(pub Uid);

/// Inserted from `SpawnSpec.category`.
///
/// Crates below world-gadget filter by it.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct EntityKind(pub EntityCategory);

#[derive(Clone, Copy, Debug)]
pub struct SpawnSpec {
    pub scene: Entity,
    pub category: EntityCategory,
    pub transform: Transform,
    pub visibility: Visibility,
    pub authority: AuthorityRule,
    pub id: SpawnId,
}

/// `Reserved`: an id allocated earlier from this scene's counter, spawned in the same settle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpawnId {
    Allocate,
    FromClient(EntityId),
    Reserved(EntityId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VisionContext {
    pub kind: VisionType,
    pub param: u32,
}

/// Spawns every entity of a batch, or none.
///
/// Inserts onto the given entity when Some, places it and shows it to its viewers.
pub fn spawn_entities(
    world: &mut World,
    specs: Vec<(Option<Entity>, SpawnSpec)>,
    vision: VisionContext,
) -> Result<Vec<Entity>, SceneError> {
    spawn(world, specs, vision, None)
}

/// As `spawn_entities`, but `except` sees them without an appear.
pub fn spawn_entities_except(
    world: &mut World,
    specs: Vec<(Option<Entity>, SpawnSpec)>,
    vision: VisionContext,
    except: Uid,
) -> Result<Vec<Entity>, SceneError> {
    spawn(world, specs, vision, Some(except))
}

fn spawn(
    world: &mut World,
    specs: Vec<(Option<Entity>, SpawnSpec)>,
    vision: VisionContext,
    except: Option<Uid>,
) -> Result<Vec<Entity>, SceneError> {
    let (ids, allocs) = allocate_ids(world, &specs)?;
    for (scene, alloc) in allocs {
        world.entity_mut(scene).insert(alloc);
    }

    let mut spawned = Vec::with_capacity(specs.len());
    for ((target, spec), id) in specs.into_iter().zip(ids) {
        let base = (
            InScene { scene: spec.scene, id },
            EntityKind(spec.category),
            spec.transform,
            Motion::default(),
            spec.authority,
            spec.visibility,
        );
        let born = born_pos(&spec);
        let entity = match target {
            Some(entity) => world.entity_mut(entity).insert(base).id(),
            None => world.spawn(base).id(),
        };

        if let Some(born) = born {
            world.entity_mut(entity).insert(born);
        }

        spawned.push(entity);
    }

    for entity in &spawned {
        if world.get::<Avatar>(*entity).is_some() {
            run_avatar_entered_hooks(world, *entity);
        }
    }

    place_spawned(world, &spawned, vision, except);
    // After placing: a viewer-ruled entity goes to its seed or whoever sees it.
    seat_spawned(world, &spawned);
    raise_placed(world, spawned.iter().copied(), |scene_id, entities| {
        EntitiesSpawned { scene_id, entities }
    });

    Ok(spawned)
}

/// One event per scene the entities stand in, built only while a plugin listens to `E`.
fn raise_placed<E: Event>(
    world: &mut World,
    entities: impl IntoIterator<Item = Entity>,
    batch: fn(SceneId, Vec<PlacedEntity>) -> E,
) {
    if !listened::<E>(world) {
        return;
    }

    let mut scenes: Vec<(SceneId, Vec<PlacedEntity>)> = Vec::new();
    for entity in entities {
        let Some((scene_id, placed)) = placed_entity(world, entity) else {
            continue;
        };

        match scenes.iter_mut().find(|(listed, _)| *listed == scene_id) {
            Some((_, listed)) => listed.push(placed),
            None => scenes.push((scene_id, vec![placed])),
        }
    }

    for (scene_id, placed) in scenes {
        emit(world, batch(scene_id, placed));
    }
}

fn placed_entity(world: &World, entity: Entity) -> Option<(SceneId, PlacedEntity)> {
    let in_scene = world.get::<InScene>(entity)?;
    let scene_id = world.get::<SceneRoot>(in_scene.scene)?.id;
    let category = world.get::<EntityKind>(entity)?.0;
    let type_id = match build_entity_info(world, entity).entity {
        Some(scene_entity_info::Entity::Avatar(avatar)) => avatar.avatar_id,
        Some(scene_entity_info::Entity::Monster(monster)) => monster.monster_id,
        Some(scene_entity_info::Entity::Gadget(gadget)) => gadget.gadget_id,
        _ => 0,
    };
    let placed = PlacedEntity {
        id: in_scene.id,
        category,
        type_id,
        config: world.get::<ConfigRef>(entity).copied(),
    };

    Some((scene_id, placed))
}

/// Set for monsters, NPCs and gadgets.
///
/// Avatars and client gadgets keep 0.
fn born_pos(spec: &SpawnSpec) -> Option<BornPos> {
    let kind = matches!(
        spec.category,
        EntityCategory::Monster | EntityCategory::Npc | EntityCategory::Gadget
    );
    let from_client = matches!(spec.id, SpawnId::FromClient(_));

    (kind && !from_client).then_some(BornPos(spec.transform.pos))
}

type Allocs = HashMap<Entity, EntityIdAlloc>;

/// Every id of the batch on copies of the counters, so a refusal leaves the world as it was.
fn allocate_ids(
    world: &World,
    specs: &[(Option<Entity>, SpawnSpec)],
) -> Result<(Vec<EntityId>, Allocs), SceneError> {
    let index = world.resource::<EntityIndex>();
    let mut allocs: Allocs = HashMap::new();
    let mut batch: HashSet<(Entity, u32)> = HashSet::new();
    let mut ids = Vec::with_capacity(specs.len());
    for (target, spec) in specs {
        let scene = spec.scene;
        if let Some(target) = target
            && world.get_entity(*target).is_err()
        {
            return Err(SceneError::UnknownEntity(*target));
        }

        let Some(scene_alloc) = world.get::<EntityIdAlloc>(scene) else {
            return Err(SceneError::UnknownEntity(scene));
        };

        let id = match spec.id {
            SpawnId::Allocate => {
                let alloc = allocs.entry(scene).or_insert_with(|| scene_alloc.clone());
                alloc.allocate_unless(spec.category, scene, |taken| {
                    index.holds_index(scene, taken) || batch.contains(&(scene, taken))
                })?
            }
            SpawnId::FromClient(id) | SpawnId::Reserved(id) => {
                if index.get(scene, id).is_some() || batch.contains(&(scene, id.index())) {
                    return Err(SceneError::IdTaken(id));
                }

                let category = match spec.id {
                    SpawnId::FromClient(_) => unmarked(id).category(),
                    _ => id.category(),
                };

                if category != Some(spec.category)
                    || id.index() == 0
                    || index.holds_index(scene, id.index())
                {
                    return Err(SceneError::InvalidId(id));
                }

                if let SpawnId::Reserved(_) = spec.id {
                    allocs
                        .entry(scene)
                        .or_insert_with(|| scene_alloc.clone())
                        .release(id.index());
                }

                id
            }
        };

        batch.insert((scene, id.index()));
        ids.push(id);
    }

    Ok((ids, allocs))
}

/// Sends each viewer its disappear, then removes `InScene`.
///
/// Despawns all but avatars.
pub fn despawn_entities(world: &mut World, entities: &[Entity], vision: VisionContext) {
    despawn(world, entities, vision, None);
}

/// As `despawn_entities`, but `except` gets no disappear.
pub fn despawn_entities_except(
    world: &mut World,
    entities: &[Entity],
    vision: VisionContext,
    except: Uid,
) {
    despawn(world, entities, vision, Some(except));
}

fn despawn(world: &mut World, entities: &[Entity], vision: VisionContext, except: Option<Uid>) {
    let mut leaving: Vec<(Entity, InScene)> = Vec::with_capacity(entities.len());
    for entity in entities {
        if leaving.iter().any(|(listed, _)| listed == entity) {
            continue;
        }

        let Some(in_scene) = world.get::<InScene>(*entity) else {
            continue;
        };

        leaving.push((*entity, *in_scene));
    }

    add_companions(world, &mut leaving);
    for (entity, _) in &leaving {
        if world.get::<Avatar>(*entity).is_none() {
            run_leaving_hooks(world, *entity);
        }
    }

    leaving.retain(|(entity, _)| world.get::<InScene>(*entity).is_some());
    let leaving_entities = leaving.iter().map(|(entity, _)| *entity);
    raise_placed(world, leaving_entities, |scene_id, entities| {
        EntitiesDespawned { scene_id, entities }
    });
    remove_despawned(world, &leaving, vision, except);
    for (entity, _) in leaving {
        if world.get::<Avatar>(entity).is_some() {
            run_avatar_left_hooks(world, entity);
            world
                .entity_mut(entity)
                .remove::<(InScene, Authority, Visibility)>();
        } else {
            world.despawn(entity);
        }
    }
}

/// Takes an avatar out of view but not out of the scene, then runs `InfoHooks::avatar_hidden`.
pub fn hide_avatar(world: &mut World, avatar: Entity, vision: VisionContext) {
    set_visibility(world, avatar, Visibility::Hidden, vision);
    run_avatar_hidden_hooks(world, avatar);
}

/// `InfoHooks::leaving_with` on every listed entity, its finds included, each listed once.
fn add_companions(world: &World, leaving: &mut Vec<(Entity, InScene)>) {
    let Some(hooks) = world
        .get_resource::<InfoHooks>()
        .map(|hooks| &hooks.leaving_with)
    else {
        return;
    };

    if hooks.is_empty() {
        return;
    }

    let mut next = 0;
    while next < leaving.len() {
        let entity = leaving[next].0;
        next += 1;
        for found in hooks.iter().flat_map(|hook| hook(world, entity)) {
            if leaving.iter().any(|(listed, _)| *listed == found) {
                continue;
            }
            if let Some(in_scene) = world.get::<InScene>(found) {
                leaving.push((found, *in_scene));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::any::TypeId;

    use open_shen_proto::game::{
        SceneEntityAppearNotify, SceneEntityDisappearNotify, SceneEntityInfo, SceneMonsterInfo,
    };

    use super::*;
    use crate::aoi::{VisionLevel, viewers_of};
    use crate::info::InfoHooks;
    use crate::kind::SceneKind;
    use crate::testing;

    fn meet() -> VisionContext {
        VisionContext { kind: VisionType::MEET, param: 0 }
    }

    fn spec(scene: Entity, category: EntityCategory, id: SpawnId) -> SpawnSpec {
        SpawnSpec {
            scene,
            category,
            transform: Transform::default(),
            visibility: Visibility::Range(VisionLevel::Normal),
            authority: AuthorityRule::Host,
            id,
        }
    }

    #[test]
    fn monsters_npcs_and_gadgets_are_born_where_they_spawn_and_client_gadgets_are_not() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let at = Vec3::new(1.0, 2.0, 3.0);
        let placed = |category, id| SpawnSpec {
            transform: Transform { pos: at, rot: Vec3::ZERO },
            ..spec(scene, category, id)
        };

        let client_id = EntityId::from_raw(0xA030_0444);
        let specs = vec![
            (None, placed(EntityCategory::Monster, SpawnId::Allocate)),
            (None, placed(EntityCategory::Npc, SpawnId::Allocate)),
            (None, placed(EntityCategory::Gadget, SpawnId::Allocate)),
            (
                None,
                placed(EntityCategory::Gadget, SpawnId::FromClient(client_id)),
            ),
        ];

        let spawned = spawn_entities(&mut harness.world, specs, meet()).unwrap();

        let born: Vec<Option<BornPos>> = spawned
            .iter()
            .map(|entity| harness.world.get::<BornPos>(*entity).copied())
            .collect();
        let expected = [
            Some(BornPos(at)),
            Some(BornPos(at)),
            Some(BornPos(at)),
            None,
        ];
        assert_eq!(born, expected);
    }

    #[test]
    fn spawning_sends_one_appear_batch_per_viewer() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let dungeon = harness.scene(testing::DUNGEON, SceneKind::Dungeon);
        harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        harness.add_player(Uid(20));
        harness.field_avatar(Uid(20), scene, Vec3::ZERO);
        harness.add_player(Uid(30));
        harness.field_avatar(Uid(30), dungeon, Vec3::ZERO);
        harness.clear_sent();

        let spawned = spawn_entities(
            &mut harness.world,
            vec![
                (
                    None,
                    spec(scene, EntityCategory::Monster, SpawnId::Allocate),
                ),
                (None, spec(scene, EntityCategory::Gadget, SpawnId::Allocate)),
                (None, spec(dungeon, EntityCategory::Npc, SpawnId::Allocate)),
            ],
            meet(),
        )
        .unwrap();

        let ids: Vec<u32> = spawned
            .iter()
            .map(|entity| harness.world.get::<InScene>(*entity).unwrap().id.raw())
            .collect();
        let sent: Vec<(Recipient, Vec<u32>)> = harness
            .sent::<SceneEntityAppearNotify>()
            .into_iter()
            .map(|(to, notify)| {
                assert_eq!(notify.appear_type, VisionType::MEET);
                let listed = notify
                    .entity_list
                    .iter()
                    .map(|info| info.entity_id)
                    .collect();
                (to, listed)
            })
            .collect();
        assert_eq!(
            sent,
            [
                (Recipient::Player(harness.owner), ids[..2].to_vec()),
                (Recipient::Player(Uid(20)), ids[..2].to_vec()),
                (Recipient::Player(Uid(30)), ids[2..].to_vec()),
            ]
        );
    }

    #[test]
    fn a_failed_spawn_allocates_nothing() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let taken = harness.spawn_in(scene, EntityCategory::Gadget, Vec3::ZERO);
        let taken_id = harness.world.get::<InScene>(taken).unwrap().id;
        let entities_before = harness.world.entities().len();

        let refused = spawn_entities(
            &mut harness.world,
            vec![
                (
                    None,
                    spec(scene, EntityCategory::Monster, SpawnId::Allocate),
                ),
                (
                    None,
                    spec(scene, EntityCategory::Gadget, SpawnId::FromClient(taken_id)),
                ),
            ],
            meet(),
        );
        assert!(matches!(refused, Err(SceneError::IdTaken(id)) if id == taken_id));
        assert_eq!(harness.world.entities().len(), entities_before);
        let next = harness.spawn_in(scene, EntityCategory::Monster, Vec3::ZERO);
        assert_eq!(harness.world.get::<InScene>(next).unwrap().id.index(), 2);
    }

    #[test]
    fn a_client_id_already_in_use_is_refused() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let client_id = EntityId::new(EntityCategory::Gadget, 0x1F_0001).unwrap();
        let first = spawn_entities(
            &mut harness.world,
            vec![(
                None,
                spec(
                    scene,
                    EntityCategory::Gadget,
                    SpawnId::FromClient(client_id),
                ),
            )],
            meet(),
        )
        .unwrap();
        assert_eq!(
            harness.world.get::<InScene>(first[0]).unwrap().id,
            client_id
        );

        let again = spawn_entities(
            &mut harness.world,
            vec![(
                None,
                spec(
                    scene,
                    EntityCategory::Gadget,
                    SpawnId::FromClient(client_id),
                ),
            )],
            meet(),
        );
        assert!(matches!(again, Err(SceneError::IdTaken(id)) if id == client_id));
        assert_eq!(harness.world.resource::<EntityIndex>().len(), 1);
    }

    #[test]
    fn a_7_2_client_id_spawns_under_the_id_the_client_gave() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        // A 7.2 arrow's id: category 4 under the top bit the client sets on its own ids.
        let client_id = EntityId::from_raw(0xA030_0444);
        let spawned = spawn_entities(
            &mut harness.world,
            vec![(
                None,
                spec(
                    scene,
                    EntityCategory::Gadget,
                    SpawnId::FromClient(client_id),
                ),
            )],
            meet(),
        )
        .unwrap();
        assert_eq!(
            harness.world.get::<InScene>(spawned[0]).unwrap().id,
            client_id
        );

        let marked_monster = EntityId::from_raw(0x9030_0001);
        let refused = spawn_entities(
            &mut harness.world,
            vec![(
                None,
                spec(
                    scene,
                    EntityCategory::Gadget,
                    SpawnId::FromClient(marked_monster),
                ),
            )],
            meet(),
        );
        assert!(matches!(refused, Err(SceneError::InvalidId(id)) if id == marked_monster));
    }

    #[test]
    fn a_7_2_client_id_holds_its_index_under_every_category() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let client_id = EntityId::from_raw(0xA030_0444);
        let gadget = |id| spec(scene, EntityCategory::Gadget, SpawnId::FromClient(id));
        spawn_entities(&mut harness.world, vec![(None, gadget(client_id))], meet()).unwrap();

        let index = harness.world.resource::<EntityIndex>();
        assert!(index.holds_index(scene, client_id.index()));
        let unmarked = EntityId::from_raw(0x2030_0444);
        let refused = spawn_entities(&mut harness.world, vec![(None, gadget(unmarked))], meet());
        assert!(matches!(refused, Err(SceneError::InvalidId(id)) if id == unmarked));
    }

    #[test]
    fn a_malformed_or_colliding_client_id_is_refused() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let monster = harness.spawn_in(scene, EntityCategory::Monster, Vec3::ZERO);
        let held = harness.world.get::<InScene>(monster).unwrap().id.index();
        let raw = |category: u32, index: u32| {
            EntityId::from_raw(category << EntityId::NEUTRAL_SHIFT | index)
        };

        let refused = [
            raw(u32::from(EntityCategory::Gadget.code()), 0),
            raw(31, 0x1F_0001),
            EntityId::new(EntityCategory::Monster, 0x1F_0001).unwrap(),
            EntityId::new(EntityCategory::Gadget, held).unwrap(),
        ];
        for id in refused {
            let spawned = spawn_entities(
                &mut harness.world,
                vec![(
                    None,
                    spec(scene, EntityCategory::Gadget, SpawnId::FromClient(id)),
                )],
                meet(),
            );
            assert!(
                matches!(spawned, Err(SceneError::InvalidId(refused)) if refused == id),
                "{id:?}"
            );
        }

        assert_eq!(harness.world.resource::<EntityIndex>().len(), 1);
    }

    #[test]
    fn a_missing_target_or_scene_fails_before_anything_is_spawned() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let gone = harness.world.spawn_empty().id();
        harness.world.despawn(gone);
        let not_a_scene = harness.world.spawn_empty().id();
        let entities_before = harness.world.entities().len();

        let batches = [
            vec![
                (
                    None,
                    spec(scene, EntityCategory::Monster, SpawnId::Allocate),
                ),
                (
                    Some(gone),
                    spec(scene, EntityCategory::Gadget, SpawnId::Allocate),
                ),
            ],
            vec![(
                None,
                spec(not_a_scene, EntityCategory::Monster, SpawnId::Allocate),
            )],
        ];
        for batch in batches {
            let refused = spawn_entities(&mut harness.world, batch, meet());
            assert!(matches!(refused, Err(SceneError::UnknownEntity(_))));
        }

        assert_eq!(harness.world.entities().len(), entities_before);
        let next = harness.spawn_in(scene, EntityCategory::Monster, Vec3::ZERO);
        assert_eq!(harness.world.get::<InScene>(next).unwrap().id.index(), 1);
    }

    #[test]
    fn an_entity_listed_twice_disappears_once() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        let monster = harness.spawn_in(scene, EntityCategory::Monster, Vec3::ZERO);
        let id = harness.world.get::<InScene>(monster).unwrap().id;
        harness.sent::<SceneEntityAppearNotify>();

        despawn_entities(&mut harness.world, &[monster, monster], meet());

        let sent = harness.sent::<SceneEntityDisappearNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].1.entity_list, [id.raw()]);
        assert!(harness.world.get_entity(monster).is_err());
    }

    #[test]
    fn despawn_reports_ids_of_entities_removed_in_the_same_call() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let owner = harness.player(harness.owner);
        harness.join(owner, scene);
        let avatar = harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        let monster = harness.spawn_in(scene, EntityCategory::Monster, Vec3::ZERO);
        let ids = [avatar, monster].map(|entity| harness.world.get::<InScene>(entity).unwrap().id);
        harness.sent::<SceneEntityAppearNotify>();

        let vision = VisionContext { kind: VisionType::REMOVE, param: 0 };
        despawn_entities(&mut harness.world, &[avatar, monster], vision);

        let sent = harness.sent::<SceneEntityDisappearNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, Recipient::Player(harness.owner));
        assert_eq!(sent[0].1.entity_list, ids.map(EntityId::raw));
        assert_eq!(sent[0].1.disappear_type, VisionType::REMOVE);
        assert!(harness.world.get_entity(monster).is_err());
        assert!(harness.world.get::<InScene>(avatar).is_none());
        assert!(harness.world.resource::<EntityIndex>().is_empty());
    }

    #[test]
    fn a_spawn_except_one_player_keeps_it_a_viewer_without_the_appear() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        harness.add_player(Uid(20));
        harness.field_avatar(Uid(20), scene, Vec3::ZERO);
        harness.clear_sent();

        let spawned = spawn_entities_except(
            &mut harness.world,
            vec![(None, spec(scene, EntityCategory::Gadget, SpawnId::Allocate))],
            meet(),
            harness.owner,
        )
        .unwrap();

        let appeared: Vec<Recipient> = harness
            .sent::<SceneEntityAppearNotify>()
            .into_iter()
            .map(|(to, _)| to)
            .collect();
        assert_eq!(appeared, [Recipient::Player(Uid(20))]);
        assert_eq!(
            viewers_of(&harness.world, spawned[0]),
            [harness.owner, Uid(20)]
        );
    }

    #[test]
    fn a_despawn_except_one_player_sends_it_no_disappear() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        harness.add_player(Uid(20));
        harness.field_avatar(Uid(20), scene, Vec3::ZERO);
        let gadget = harness.spawn_in(scene, EntityCategory::Gadget, Vec3::ZERO);
        harness.clear_sent();

        despawn_entities_except(&mut harness.world, &[gadget], meet(), harness.owner);

        let gone: Vec<Recipient> = harness
            .sent::<SceneEntityDisappearNotify>()
            .into_iter()
            .map(|(to, _)| to)
            .collect();
        assert_eq!(gone, [Recipient::Player(Uid(20))]);
        assert!(harness.world.get_entity(gadget).is_err());
    }

    #[derive(Component)]
    struct Companion(Entity);

    fn companions(world: &World, entity: Entity) -> Vec<Entity> {
        world
            .get::<Companion>(entity)
            .map(|companion| companion.0)
            .into_iter()
            .collect()
    }

    #[test]
    fn what_leaves_with_an_entity_shares_its_disappear_down_the_chain() {
        let mut harness = testing::harness();
        harness
            .world
            .resource_mut::<InfoHooks>()
            .leaving_with
            .push(companions);
        let scene = harness.big_world();
        let avatar = harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        let first = harness.spawn_in(scene, EntityCategory::Gadget, Vec3::ZERO);
        let second = harness.spawn_in(scene, EntityCategory::Gadget, Vec3::ZERO);
        let stays = harness.spawn_in(scene, EntityCategory::Gadget, Vec3::ZERO);
        harness.world.entity_mut(avatar).insert(Companion(first));
        harness.world.entity_mut(first).insert(Companion(second));
        harness.world.entity_mut(second).insert(Companion(avatar));
        let ids = [avatar, first, second]
            .map(|entity| harness.world.get::<InScene>(entity).unwrap().id.raw());
        harness.clear_sent();

        despawn_entities(&mut harness.world, &[avatar], meet());

        let sent = harness.sent::<SceneEntityDisappearNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].1.entity_list, ids);
        assert!(harness.world.get_entity(first).is_err());
        assert!(harness.world.get_entity(second).is_err());
        assert!(harness.world.get::<InScene>(stays).is_some());
    }

    #[derive(Resource, Default)]
    struct ViewersAtLeaving(Vec<Vec<Uid>>);

    fn record_viewers(world: &mut World, entity: Entity) {
        let viewers = viewers_of(world, entity);
        world.resource_mut::<ViewersAtLeaving>().0.push(viewers);
    }

    #[test]
    fn leaving_hooks_run_on_non_avatars_while_their_viewers_still_hold_them() {
        let mut harness = testing::harness();
        harness.world.init_resource::<ViewersAtLeaving>();
        harness
            .world
            .resource_mut::<InfoHooks>()
            .leaving
            .push(record_viewers);
        let scene = harness.big_world();
        let avatar = harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        let gadget = harness.spawn_in(scene, EntityCategory::Gadget, Vec3::ZERO);

        despawn_entities(&mut harness.world, &[avatar, gadget], meet());

        let seen = &harness.world.resource::<ViewersAtLeaving>().0;
        assert_eq!(*seen, [vec![harness.owner]]);
    }

    #[derive(Component)]
    struct Removes(Vec<Entity>);

    #[derive(Resource, Default)]
    struct Left(Vec<Entity>);

    fn remove_listed(world: &mut World, entity: Entity) {
        let Some(Removes(listed)) = world.entity_mut(entity).take::<Removes>() else {
            return;
        };
        despawn_entities(world, &listed, meet());
    }

    fn record_left(world: &mut World, entity: Entity) {
        world.resource_mut::<Left>().0.push(entity);
    }

    #[test]
    fn a_batch_entity_a_leaving_hook_despawns_is_skipped_by_the_outer_despawn() {
        let mut harness = testing::harness();
        harness.world.init_resource::<Left>();
        let mut hooks = harness.world.resource_mut::<InfoHooks>();
        hooks.leaving.push(remove_listed);
        hooks.leaving.push(record_left);
        let scene = harness.big_world();
        harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        let first = harness.spawn_in(scene, EntityCategory::Gadget, Vec3::ZERO);
        let second = harness.spawn_in(scene, EntityCategory::Gadget, Vec3::ZERO);
        harness
            .world
            .entity_mut(first)
            .insert(Removes(vec![first, second]));
        harness.clear_sent();

        despawn_entities(&mut harness.world, &[first, second], meet());

        assert_eq!(harness.world.resource::<Left>().0, [first, second]);
        assert_eq!(harness.sent::<SceneEntityDisappearNotify>().len(), 1);
        assert!(harness.world.get_entity(first).is_err());
        assert!(harness.world.get_entity(second).is_err());
    }

    fn listen_to_batches(world: &mut World) {
        let batches = [
            TypeId::of::<EntitiesSpawned>(),
            TypeId::of::<EntitiesDespawned>(),
        ];
        world.insert_resource(PluginListeners::new([], batches));
    }

    /// Every monster reads as monster 42, as world-gadget's hook would name it.
    fn monster_42(_: &World, _: Entity, info: &mut SceneEntityInfo) {
        let monster = SceneMonsterInfo { monster_id: 42, ..SceneMonsterInfo::default() };
        info.entity = Some(scene_entity_info::Entity::Monster(monster));
    }

    fn placed(world: &World, entity: Entity) -> PlacedEntity {
        PlacedEntity {
            id: world.get::<InScene>(entity).unwrap().id,
            category: EntityCategory::Monster,
            type_id: 42,
            config: world.get::<ConfigRef>(entity).copied(),
        }
    }

    #[test]
    fn a_spawn_no_plugin_listens_to_raises_nothing() {
        let mut harness = testing::harness();
        let scene = harness.big_world();

        harness.spawn_in(scene, EntityCategory::Monster, Vec3::ZERO);
        harness.settle();

        assert!(harness.events::<EntitiesSpawned>().is_empty());
    }

    #[test]
    fn a_listened_spawn_raises_one_batch_per_scene() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let dungeon = harness.scene(testing::DUNGEON, SceneKind::Dungeon);
        listen_to_batches(&mut harness.world);
        harness
            .world
            .resource_mut::<InfoHooks>()
            .entity
            .push(monster_42);
        let monster = |scene| {
            (
                None,
                spec(scene, EntityCategory::Monster, SpawnId::Allocate),
            )
        };

        let specs = vec![monster(scene), monster(dungeon), monster(scene)];
        let spawned = spawn_entities(&mut harness.world, specs, meet()).unwrap();
        harness.settle();

        let world = &harness.world;
        assert_eq!(
            harness.events::<EntitiesSpawned>(),
            [
                EntitiesSpawned {
                    scene_id: SceneId(3),
                    entities: vec![placed(world, spawned[0]), placed(world, spawned[2])],
                },
                EntitiesSpawned {
                    scene_id: testing::DUNGEON,
                    entities: vec![placed(world, spawned[1])],
                },
            ]
        );
    }

    #[test]
    fn a_listened_despawn_names_what_left_as_it_stood() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        listen_to_batches(&mut harness.world);
        harness
            .world
            .resource_mut::<InfoHooks>()
            .entity
            .push(monster_42);
        let monster = harness.spawn_in(scene, EntityCategory::Monster, Vec3::ZERO);
        let config = ConfigRef { group: GroupId(133_003_001), config: ConfigId(7) };
        harness.world.entity_mut(monster).insert(config);
        let expected = placed(&harness.world, monster);

        despawn_entities(&mut harness.world, &[monster], meet());
        harness.settle();

        assert_eq!(expected.config, Some(config));
        assert_eq!(
            harness.events::<EntitiesDespawned>(),
            [EntitiesDespawned { scene_id: SceneId(3), entities: vec![expected] }]
        );
    }
}
