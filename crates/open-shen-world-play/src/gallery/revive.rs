//! Official `findGalleryRebornPosRot`: a started gallery's revive point as the scene's reborn point.

use open_shen_ecs::prelude::*;
use open_shen_types::{ConfigId, GroupId, Vec3};
use open_shen_world_group::find_group;
use open_shen_world_group::group::Group;
use open_shen_world_scene::enter::{ReviveOverride, ReviveSlot};

use crate::gallery::{Gallery, GalleryStage, SceneGalleries};

/// A `points` entry of the group's script; only a loaded group's script is at hand.
pub(super) fn point(
    world: &World,
    scene: Entity,
    group: GroupId,
    config: ConfigId,
) -> Option<(Vec3, Vec3)> {
    let group = find_group(world, scene, group)?;
    let script = &world.get::<Group>(group)?.script;
    let point = script
        .points
        .iter()
        .find(|point| point.config_id == config)?;
    Some((point.pos, point.rot))
}

/// The first started gallery by id with a point that resolves wins, as official's map order.
pub(super) fn refresh(world: &mut World, scene: Entity) {
    let Some(galleries) = world.get::<SceneGalleries>(scene) else {
        return;
    };
    let reborn = galleries
        .0
        .values()
        .filter_map(|gallery| world.get::<Gallery>(*gallery))
        .filter(|held| matches!(held.stage, GalleryStage::Started { .. }))
        .filter_map(|held| held.revive_point)
        .find_map(|(group, config)| point(world, scene, group, config));

    let mut entity = world.entity_mut(scene);
    match reborn {
        Some((pos, rot)) => {
            let slot = ReviveSlot::AfterLastValid;
            entity.insert(ReviveOverride { pos, rot, slot });
        }
        None => {
            let ours = entity
                .get::<ReviveOverride>()
                .is_some_and(|over| over.slot == ReviveSlot::AfterLastValid);
            if ours {
                entity.remove::<ReviveOverride>();
            }
        }
    }
}
