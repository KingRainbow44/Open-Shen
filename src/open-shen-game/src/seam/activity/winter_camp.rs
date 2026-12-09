//! The winter camp snowman edit, which no client sends.

use open_shen_ecs::ids::PlayerUid;
use open_shen_ecs::prelude::*;
use open_shen_feature_activity::activities::winter_camp::{
    check_snowman_group, edit_snowman, opening_winter_camp, report_snowman_edit,
};
use open_shen_proto::game::WinterCampEditSnowmanCombinationReq;
use open_shen_types::{EntityId, GadgetId, GroupId, Retcode};
use open_shen_world_gadget::Gadget;
use open_shen_world_gadget::custom_gadget::tree::{TreeNode, check_tree};
use open_shen_world_gadget::custom_gadget::{CustomGadgetTree, update_tree};
use open_shen_world_group::group::FromGroup;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::ids::entity_by_id;
use open_shen_world_scene::world::WorldState;

use super::vintage::PARTS_MAX;

/// Checks the request in order, then edits the snowman's tree.
pub(crate) fn edit(
    world: &mut World,
    player: Entity,
    req: &WinterCampEditSnowmanCombinationReq,
) -> Result<(), Retcode> {
    let snowman = checked_snowman(world, player, req.entity_id)?;

    let nodes: Vec<TreeNode> = req
        .combination_info
        .iter()
        .flat_map(|info| &info.node_list)
        .map(TreeNode::from_client)
        .collect();
    let data = world.resource::<GameData>().0.clone();
    let root = world
        .get::<Gadget>(snowman)
        .map_or(GadgetId(0), |gadget| gadget.gadget_id);
    let max_parts = data.item().const_values.u32(PARTS_MAX).unwrap_or(0);
    let parts = check_tree(data.home(), data.gadget(), max_parts as usize, root, &nodes)
        .ok_or(Retcode::GADGET_CUSTOM_COMBINATION_INVALID)?;

    edit_snowman(world, player, root, &parts.needed)?;
    update_tree(world, snowman, nodes);
    report_snowman_edit(world, player);

    Ok(())
}

fn checked_snowman(world: &mut World, player: Entity, entity_id: u32) -> Result<Entity, Retcode> {
    opening_winter_camp(world, player).ok_or(Retcode::ACTIVITY_CLOSE)?;
    let scene = world
        .get::<ScenePresence>(player)
        .ok_or(Retcode::CUR_SCENE_IS_NULL)?
        .scene;
    let uid = world.get::<PlayerUid>(player).map(|uid| uid.0);
    if uid != Some(world.resource::<WorldState>().owner) {
        return Err(Retcode::NOT_IN_SELF_SCENE);
    }

    let snowman = entity_by_id(world, scene, EntityId::from_raw(entity_id))
        .filter(|&entity| world.get::<Gadget>(entity).is_some())
        .ok_or(Retcode::ENTITY_NOT_EXIST)?;
    if world.get::<CustomGadgetTree>(snowman).is_none() {
        return Err(Retcode::WINTER_CAMP_GADGET_INVALID);
    }

    let from = world.get::<FromGroup>(snowman);
    let group_id = from.map_or(GroupId(0), |from| from.group_id);
    check_snowman_group(world, player, group_id)?;

    Ok(snowman)
}
