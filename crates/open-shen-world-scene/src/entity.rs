use std::collections::{HashMap, HashSet};

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    MotionState, SceneEntityAppearNotify, SceneEntityDisappearNotify, VisionType,
};
use open_shen_types::{ConfigId, EntityCategory, EntityId, GroupId, Uid, Vec3};

use crate::aoi::viewers_of;
use crate::authority::{Authority, AuthorityRule, initial_authority};
use crate::error::SceneError;
use crate::ids::{EntityIdAlloc, EntityIndex, InScene};
use crate::info::build_entity_info;
use crate::invoke::group_receivers;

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

/// Team entity, client gadgets, summons; avatars hang off their player with `ChildOf` instead.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayerOwned(pub Uid);

/// Inserted from `SpawnSpec.category`; crates below world-gadget filter by it.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct EntityKind(pub EntityCategory);

#[derive(Clone, Copy, Debug)]
pub struct SpawnSpec {
    pub scene: Entity,
    pub category: EntityCategory,
    pub transform: Transform,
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

/// All or nothing; inserts onto the given entity when Some, and sends one appear batch per viewer.
pub fn spawn_entities(
    world: &mut World,
    specs: Vec<(Option<Entity>, SpawnSpec)>,
    vision: VisionContext,
) -> Result<Vec<Entity>, SceneError> {
    let (ids, allocs) = allocate_ids(world, &specs)?;
    for (scene, alloc) in allocs {
        world.entity_mut(scene).insert(alloc);
    }
    let mut spawned = Vec::with_capacity(specs.len());
    for ((target, spec), id) in specs.into_iter().zip(ids) {
        let base = (
            InScene {
                scene: spec.scene,
                id,
            },
            EntityKind(spec.category),
            spec.transform,
            Motion::default(),
            spec.authority,
        );
        let entity = match target {
            Some(entity) => world.entity_mut(entity).insert(base).id(),
            None => world.spawn(base).id(),
        };
        match initial_authority(world, entity) {
            Some(peer) => world.entity_mut(entity).insert(Authority(peer)),
            None => world.entity_mut(entity).remove::<Authority>(),
        };
        spawned.push(entity);
    }
    let viewers: Vec<Vec<Uid>> = spawned
        .iter()
        .map(|entity| viewers_of(world, *entity))
        .collect();
    for (receivers, indexes) in group_receivers(&viewers) {
        let entity_list = indexes
            .iter()
            .map(|index| build_entity_info(world, spawned[*index]))
            .collect();
        let notify = SceneEntityAppearNotify {
            entity_list,
            appear_type: vision.kind,
            param: vision.param,
            ..SceneEntityAppearNotify::default()
        };
        send(world, Recipient::Players(receivers), notify);
    }
    Ok(spawned)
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
                if id.category() != Some(spec.category)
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

/// Sends one disappear batch per viewer, then removes `InScene`; despawns all but avatars.
pub fn despawn_entities(world: &mut World, entities: &[Entity], vision: VisionContext) {
    let mut leaving = Vec::with_capacity(entities.len());
    let mut viewers = Vec::with_capacity(entities.len());
    for entity in entities {
        if leaving.iter().any(|(listed, _)| listed == entity) {
            continue;
        }
        let Some(in_scene) = world.get::<InScene>(*entity) else {
            continue;
        };
        leaving.push((*entity, in_scene.id));
        viewers.push(viewers_of(world, *entity));
    }
    for (receivers, indexes) in group_receivers(&viewers) {
        let notify = SceneEntityDisappearNotify {
            entity_list: indexes
                .iter()
                .map(|index| leaving[*index].1.raw())
                .collect(),
            disappear_type: vision.kind,
            param: vision.param,
            ..SceneEntityDisappearNotify::default()
        };
        send(world, Recipient::Players(receivers), notify);
    }
    for (entity, _) in leaving {
        if world.get::<Avatar>(entity).is_some() {
            world.entity_mut(entity).remove::<(InScene, Authority)>();
        } else {
            world.despawn(entity);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;

    fn meet() -> VisionContext {
        VisionContext {
            kind: VisionType::MEET,
            param: 0,
        }
    }

    fn spec(scene: Entity, category: EntityCategory, id: SpawnId) -> SpawnSpec {
        SpawnSpec {
            scene,
            category,
            transform: Transform::default(),
            authority: AuthorityRule::Host,
            id,
        }
    }

    #[test]
    fn spawning_sends_one_appear_batch_per_viewer() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let dungeon = harness.scene(testing::DUNGEON, crate::kind::SceneKind::Dungeon);
        let owner = harness.player(harness.owner);
        harness.join(owner, scene);
        let guest = harness.add_player(Uid(20));
        harness.join(guest, scene);
        let elsewhere = harness.add_player(Uid(30));
        harness.join(elsewhere, dungeon);
        harness.sent::<SceneEntityAppearNotify>();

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
        let sent = harness.sent::<SceneEntityAppearNotify>();
        assert_eq!(sent.len(), 2);
        let (to, notify) = &sent[0];
        assert_eq!(*to, Recipient::Players(vec![harness.owner, Uid(20)]));
        let listed: Vec<u32> = notify
            .entity_list
            .iter()
            .map(|info| info.entity_id)
            .collect();
        assert_eq!(listed, ids[..2]);
        assert_eq!(notify.appear_type, VisionType::MEET);
        let (to, notify) = &sent[1];
        assert_eq!(*to, Recipient::Players(vec![Uid(30)]));
        assert_eq!(notify.entity_list[0].entity_id, ids[2]);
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
        let owner = harness.player(harness.owner);
        harness.join(owner, scene);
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

        let vision = VisionContext {
            kind: VisionType::REMOVE,
            param: 0,
        };
        despawn_entities(&mut harness.world, &[avatar, monster], vision);

        let sent = harness.sent::<SceneEntityDisappearNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, Recipient::Players(vec![harness.owner]));
        assert_eq!(sent[0].1.entity_list, ids.map(EntityId::raw));
        assert_eq!(sent[0].1.disappear_type, VisionType::REMOVE);
        assert!(harness.world.get_entity(monster).is_err());
        assert!(harness.world.get::<InScene>(avatar).is_none());
        assert!(harness.world.resource::<EntityIndex>().is_empty());
    }
}
