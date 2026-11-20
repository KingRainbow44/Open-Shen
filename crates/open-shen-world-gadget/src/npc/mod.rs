//! The NPC entity: `spawn_npc`, the group builder and `SceneNpcInfo`.

use open_shen_ecs::prelude::*;
use open_shen_lua::NpcScript;
use open_shen_proto::game::{SceneEntityInfo, SceneNpcInfo, scene_entity_info};
use open_shen_types::{BlockId, EntityCategory, MainQuestId, NpcId, Vec3};
use open_shen_world_group::group::Group;
use open_shen_world_group::spawn::SpawnError as GroupSpawnError;
use open_shen_world_group::spawn::SpawnSpec as MemberSpec;
use open_shen_world_scene::aoi::{SceneSight, Slot, Visibility, VisionLevel};
use open_shen_world_scene::authority::AuthorityRule;
use open_shen_world_scene::entity::{SpawnId, SpawnSpec, Transform, spawn_entities};
use open_shen_world_scene::ids::InScene;

use crate::error::SpawnError;
use crate::gadget::BORN;

/// NPCs never die; a group removes them silently.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Npc {
    pub npc_id: NpcId,
    pub block_id: BlockId,
    /// 0 for a group NPC; a quest's create request names its parent.
    pub parent_quest: MainQuestId,
}

pub struct NpcSpawn {
    pub entity: Option<Entity>,
    pub scene: Entity,
    pub npc_id: NpcId,
    pub pos: Vec3,
    pub rot: Vec3,
    pub block_id: BlockId,
    pub parent_quest: MainQuestId,
}

pub fn spawn_npc(world: &mut World, spawn: NpcSpawn) -> Result<Entity, SpawnError> {
    let data = world.resource::<GameData>().0.clone();
    if !data.npc().npcs.contains(spawn.npc_id) {
        return Err(SpawnError::UnknownNpc(spawn.npc_id));
    }
    let npc = Npc {
        npc_id: spawn.npc_id,
        block_id: spawn.block_id,
        parent_quest: spawn.parent_quest,
    };
    let entity = match spawn.entity {
        Some(entity) => world.entity_mut(entity).insert(npc).id(),
        None => world.spawn(npc).id(),
    };
    let spec = SpawnSpec {
        scene: spawn.scene,
        category: EntityCategory::Npc,
        transform: Transform {
            pos: spawn.pos,
            rot: spawn.rot,
        },
        visibility: Visibility::Range(VisionLevel::Normal),
        authority: AuthorityRule::Viewer,
        id: SpawnId::Allocate,
    };
    match spawn_entities(world, vec![(Some(entity), spec)], BORN) {
        Ok(spawned) => Ok(spawned[0]),
        Err(error) => {
            if spawn.entity.is_none() {
                world.despawn(entity);
            } else {
                world.entity_mut(entity).remove::<Npc>();
            }
            Err(error.into())
        }
    }
}

/// `MemberBuilders::spawn` for an NPC entry.
pub(crate) fn build_member(
    world: &mut World,
    spec: &MemberSpec,
    script: &NpcScript,
) -> Result<Entity, GroupSpawnError> {
    let block_id = world
        .get::<Group>(spec.group)
        .map_or(BlockId(0), |group| group.block);
    let spawn = NpcSpawn {
        entity: Some(spec.entity),
        scene: spec.scene,
        npc_id: script.npc_id,
        pos: script.pos,
        rot: script.rot,
        block_id,
        parent_quest: MainQuestId(0),
    };
    Ok(spawn_npc(world, spawn)?)
}

/// 039's `InfoHooks::entity`: the NPC member of appear notifies.
pub(crate) fn scene_npc_info(world: &World, entity: Entity, info: &mut SceneEntityInfo) {
    let Some(npc) = world.get::<Npc>(entity) else {
        return;
    };
    let npc_info = SceneNpcInfo {
        npc_id: npc.npc_id.0,
        room_id: room_of(world, entity),
        parent_quest_id: npc.parent_quest.0,
        block_id: npc.block_id.0,
        ..SceneNpcInfo::default()
    };
    info.entity = Some(scene_entity_info::Entity::Npc(npc_info));
}

/// 0 outside a room scene, as official `Entity::getRoomId` for a scene that has no rooms.
fn room_of(world: &World, entity: Entity) -> u32 {
    let placement = world
        .get::<InScene>(entity)
        .and_then(|in_scene| world.get::<SceneSight>(in_scene.scene))
        .and_then(|sight| sight.placement(entity));
    match placement.map(|placement| placement.at) {
        Some(Slot::Room(room)) => room,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use open_shen_world_group::spawn::{RemoveMode, remove_member};
    use open_shen_world_scene::aoi::move_room;

    use super::*;
    use crate::testing::{Harness, NPC};

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);

    fn loaded() -> (Harness, Entity, Entity) {
        let source = format!(
            "npcs = {{ {{ config_id = 1, npc_id = {NPC}, pos = {{ x = 150, y = 0, z = 152 }} }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ npcs = {{ 1 }}, rand_weight = 100 }} }}\n"
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        let npc = harness.npc(group, 1).expect("spawned by the builder");
        (harness, group, npc)
    }

    #[test]
    fn a_group_npc_stands_where_its_group_places_it() {
        let (harness, _, npc) = loaded();
        assert_eq!(
            harness.world.get::<Npc>(npc),
            Some(&Npc {
                npc_id: NPC,
                block_id: BlockId(1),
                parent_quest: MainQuestId(0),
            })
        );
        let transform = harness.world.get::<Transform>(npc).unwrap();
        assert_eq!(transform.pos, Vec3::new(150.0, 0.0, 152.0));
        assert_eq!(harness.entity_id(npc).category(), Some(EntityCategory::Npc));
        let mut info = SceneEntityInfo::default();
        scene_npc_info(&harness.world, npc, &mut info);
        let expected = SceneNpcInfo {
            npc_id: NPC.0,
            block_id: 1,
            ..SceneNpcInfo::default()
        };
        assert_eq!(info.entity, Some(scene_entity_info::Entity::Npc(expected)));
    }

    #[test]
    fn an_unknown_npc_id_fails_to_spawn() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        let before = harness.world.entities().len();
        let spawn = NpcSpawn {
            entity: None,
            scene,
            npc_id: NpcId(9),
            pos: AT,
            rot: Vec3::ZERO,
            block_id: BlockId(1),
            parent_quest: MainQuestId(0),
        };
        let error = spawn_npc(&mut harness.world, spawn).unwrap_err();
        assert!(matches!(error, SpawnError::UnknownNpc(NpcId(9))));
        assert_eq!(harness.world.entities().len(), before);
    }

    #[test]
    fn a_quest_npc_reports_its_parent_and_the_room_it_stands_in() {
        let mut harness = Harness::new(&[]);
        let scene = harness.room();
        let spawn = NpcSpawn {
            entity: None,
            scene,
            npc_id: NPC,
            pos: AT,
            rot: Vec3::ZERO,
            block_id: BlockId(0),
            parent_quest: MainQuestId(355),
        };
        let npc = spawn_npc(&mut harness.world, spawn).unwrap();
        move_room(&mut harness.world, npc, 2);

        let mut info = SceneEntityInfo::default();
        scene_npc_info(&harness.world, npc, &mut info);
        let expected = SceneNpcInfo {
            npc_id: NPC.0,
            room_id: 2,
            parent_quest_id: 355,
            ..SceneNpcInfo::default()
        };
        assert_eq!(info.entity, Some(scene_entity_info::Entity::Npc(expected)));
    }

    #[test]
    fn kill_if_alive_leaves_an_npc_in_its_group() {
        let (mut harness, group, npc) = loaded();
        remove_member(&mut harness.world, npc, RemoveMode::KillIfAlive);
        harness.settle();
        assert_eq!(harness.npc(group, 1), Some(npc));
    }
}
