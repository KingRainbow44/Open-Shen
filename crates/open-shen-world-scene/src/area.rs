use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_types::{SceneId, SceneType};

use open_shen_proto::game::{PlayerWorldSceneInfo, PlayerWorldSceneInfoListNotify};

use crate::ids::AreaId;
use crate::tags::active_scene_tags;
use crate::world::WorldState;

#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CurrentArea {
    pub scene: SceneId,
    pub level1: AreaId,
    pub level2: AreaId,
}

/// Official `fillPlayerWorldSceneInfoListNotify`: every big-world scene, the main one unlocked.
pub(crate) fn world_scene_info_list(world: &World) -> PlayerWorldSceneInfoListNotify {
    let state = world.resource::<WorldState>();
    let facts = world
        .resource::<PlayerIndex>()
        .get(state.owner)
        .and_then(|owner| world.get::<SceneUnlockFacts>(owner));
    let mut scenes: Vec<SceneId> = world
        .resource::<GameData>()
        .0
        .scene()
        .scenes
        .iter()
        .filter(|row| row.scene_type == SceneType::World)
        .map(|row| row.id)
        .collect();
    scenes.sort();
    let info_list = scenes
        .into_iter()
        .map(|scene_id| {
            let unlocked = state.main_scene == Some(scene_id)
                || facts.is_some_and(|facts| facts.unlocked_scenes.contains(&scene_id));
            PlayerWorldSceneInfo {
                scene_id: scene_id.0,
                is_locked: !unlocked,
                scene_tag_id_list: active_scene_tags(world, scene_id)
                    .into_iter()
                    .map(|tag| tag.0)
                    .collect(),
                ..PlayerWorldSceneInfo::default()
            }
        })
        .collect();
    PlayerWorldSceneInfoListNotify {
        info_list,
        ..PlayerWorldSceneInfoListNotify::default()
    }
}

/// Cached fact on the owner's player entity, written only by the game from the unlock events.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct SceneUnlockFacts {
    pub unlocked_scenes: BTreeSet<SceneId>,
    pub forces: BTreeMap<SceneId, BTreeSet<u32>>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;

    #[test]
    fn scene_info_list_reads_is_locked_from_the_unlock_facts() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let list = |world: &World| -> Vec<(u32, bool, Vec<u32>)> {
            world_scene_info_list(world)
                .info_list
                .into_iter()
                .map(|info| (info.scene_id, info.is_locked, info.scene_tag_id_list))
                .collect()
        };
        assert_eq!(
            list(&harness.world),
            [(3, false, vec![101, 102]), (5, true, vec![201])]
        );

        let mut facts = SceneUnlockFacts::default();
        facts.unlocked_scenes.insert(testing::LOCKED_WORLD);
        harness.world.entity_mut(owner).insert(facts);

        assert_eq!(
            list(&harness.world),
            [(3, false, vec![101, 102]), (5, false, vec![201])]
        );
    }
}
