//! Coop picture frames: the picture shown in each frame of a module.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::HomePictureFrameInfo;
use open_shen_resources::HomeTables;
use open_shen_types::{Retcode, SceneId, Uid};

use crate::arrangement::SceneArrangement;
use crate::module::HomeModules;
use crate::root::home_root;
use crate::visitors::{HomeRole, role};

const PICTURE_FRAME: &str = "CoopPictureFrame";

/// Module id, scene id and frame guid to its picture id, saved in `world-home/picture-frame`.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct HomePictureFrames(pub BTreeMap<(u32, SceneId, u32), u32>);

/// Official `refreshData`: deployed frames keep their picture, new ones start empty.
pub(crate) fn sync_frames(
    frames: &mut HomePictureFrames,
    tables: &HomeTables,
    module_id: u32,
    arrangement: &SceneArrangement,
) {
    let scene_id = arrangement.scene_id;
    let is_frame = |id| {
        tables
            .furniture
            .get(id)
            .is_some_and(|row| row.special_furniture_type == PICTURE_FRAME)
    };
    let deployed: Vec<u32> = arrangement
        .blocks
        .values()
        .flat_map(|block| &block.deployed)
        .filter(|piece| is_frame(piece.furniture_id))
        .map(|piece| piece.guid)
        .collect();
    frames.0.retain(|(module, scene, guid), _| {
        (*module, *scene) != (module_id, scene_id) || deployed.contains(guid)
    });
    for guid in deployed {
        frames.0.entry((module_id, scene_id, guid)).or_insert(0);
    }
}

/// `HomeUpdatePictureFrameInfoReq` world half; the seam checks the picture against the owner.
pub fn update_frame(
    world: &mut World,
    uid: Uid,
    info: &HomePictureFrameInfo,
) -> Result<(), Retcode> {
    if role(world, uid) != HomeRole::Owner {
        return Err(Retcode::HOME_PLAYER_NOT_IN_SELF_HOME_WORLD);
    }
    let root = home_root(world).ok_or(Retcode::HOME_PLAYER_NOT_IN_SELF_HOME_WORLD)?;
    let current = world
        .get::<HomeModules>(root)
        .and_then(|modules| modules.current);
    let mut frames = world
        .get_mut::<HomePictureFrames>(root)
        .ok_or(Retcode::FAIL)?;
    let picture = frames
        .0
        .iter_mut()
        .find(|((module, _, guid), _)| Some(*module) == current && *guid == info.guid)
        .map(|(_, picture)| picture)
        .ok_or(Retcode::HOME_FURNITURE_GUID_ERROR)?;
    *picture = info.picture_id;
    Ok(())
}

/// `HomePictureFrameInfoNotify`: every frame of the current module.
pub fn frame_list(world: &World) -> Vec<HomePictureFrameInfo> {
    let Some(root) = home_root(world) else {
        return Vec::new();
    };
    let current = world
        .get::<HomeModules>(root)
        .and_then(|modules| modules.current);
    let Some(frames) = world.get::<HomePictureFrames>(root) else {
        return Vec::new();
    };
    frames
        .0
        .iter()
        .filter(|((module, _, _), _)| Some(*module) == current)
        .map(|((_, _, guid), picture)| HomePictureFrameInfo {
            guid: *guid,
            picture_id: *picture,
            ..HomePictureFrameInfo::default()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::module::choose_first_module;
    use crate::testing::{EXTERIOR, FRAME, GUEST, OWNER, piece, tables, world};

    fn framed(guids: &[u32]) -> SceneArrangement {
        let mut arrangement = crate::testing::sample();
        arrangement.scene_id = EXTERIOR;
        let block = arrangement.blocks.values_mut().next().unwrap();
        block.deployed = guids.iter().map(|guid| piece(FRAME, *guid)).collect();
        arrangement
    }

    fn info(guid: u32, picture_id: u32) -> HomePictureFrameInfo {
        HomePictureFrameInfo {
            guid,
            picture_id,
            ..HomePictureFrameInfo::default()
        }
    }

    #[test]
    fn deployed_frames_keep_their_picture_and_removed_ones_go() {
        let tables = tables();
        let mut frames = HomePictureFrames::default();
        sync_frames(&mut frames, &tables, 1, &framed(&[10, 11]));
        frames.0.insert((1, EXTERIOR, 10), 5);

        sync_frames(&mut frames, &tables, 1, &framed(&[10, 12]));

        assert_eq!(
            frames.0,
            BTreeMap::from([((1, EXTERIOR, 10), 5), ((1, EXTERIOR, 12), 0)])
        );
    }

    #[test]
    fn only_the_owner_sets_a_known_frame() {
        let mut world = world();
        choose_first_module(&mut world, 1).unwrap();
        let root = home_root(&world).unwrap();
        world
            .get_mut::<HomePictureFrames>(root)
            .unwrap()
            .0
            .insert((1, EXTERIOR, 10), 0);

        assert_eq!(
            update_frame(&mut world, GUEST, &info(10, 3)),
            Err(Retcode::HOME_PLAYER_NOT_IN_SELF_HOME_WORLD)
        );
        assert_eq!(
            update_frame(&mut world, OWNER, &info(11, 3)),
            Err(Retcode::HOME_FURNITURE_GUID_ERROR)
        );
        update_frame(&mut world, OWNER, &info(10, 3)).unwrap();
        assert_eq!(frame_list(&world), [info(10, 3)]);
    }
}
