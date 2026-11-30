//! With world-play and feature-activity, the Vintage booth edit the 7.2 client cannot send.

use std::collections::BTreeSet;

use open_shen_ecs::ids::PlayerUid;
use open_shen_ecs::prelude::*;
use open_shen_feature_activity::vintage_booth::{
    BoothDecoration, check_content_open, check_edit_group, decorate_booth,
};
use open_shen_proto::game::{CustomGadgetTreeInfo, VintageDecorateBoothReq};
use open_shen_resources::{GadgetTables, HomeTables};
use open_shen_types::{EntityId, GadgetId, GroupId, Retcode};
use open_shen_world_gadget::Gadget;
use open_shen_world_gadget::custom_gadget::{CustomGadgetTree, update_tree};
use open_shen_world_gadget::custom_tree::{TreeNode, TreeParts, check_tree, converts};
use open_shen_world_group::group::FromGroup;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::ids::entity_by_id;
use open_shen_world_scene::world::WorldState;

use crate::console::args::ArgReader;

const PARTS_MAX: &str = "CONST_VALUE_CUSTOM_GADGET_PARTS_MAX_NUM";

pub(crate) const VINTAGE_USAGE: &str =
    "vintage booth <entity_id> [<parent_index>:<config_id>:<slot>...]";

#[derive(Debug, PartialEq)]
enum VintageAction {
    Booth(VintageDecorateBoothReq),
}

/// The requests the 7.2 client has no command id for, as their handlers run them.
pub(crate) fn console(
    world: &mut World,
    player: Entity,
    args: &[String],
) -> Result<Vec<String>, String> {
    match console_arg(args)? {
        VintageAction::Booth(req) => {
            let entity_id = req.entity_id;
            decorate(world, player, &req)
                .map_err(|retcode| format!("booth {entity_id} refused: {retcode:?}"))?;
            Ok(vec![format!("decorated booth {entity_id}")])
        }
    }
}

fn console_arg(args: &[String]) -> Result<VintageAction, String> {
    let usage = || format!("usage: {VINTAGE_USAGE}");
    let [action, entity_id, nodes @ ..] = args else {
        return Err(usage());
    };
    if !action.eq_ignore_ascii_case("booth") {
        return Err(usage());
    }

    let mut reader = ArgReader::new(std::slice::from_ref(entity_id));
    let entity_id = reader.u32("entity_id").map_err(|error| error.to_string())?;
    let nodes = nodes.iter().map(|word| node_arg(word)).collect::<Result<Vec<_>, _>>()?;
    Ok(VintageAction::Booth(VintageDecorateBoothReq {
        entity_id,
        combination_info: Some(CustomGadgetTreeInfo {
            node_list: nodes.iter().map(TreeNode::to_client).collect(),
            ..CustomGadgetTreeInfo::default()
        }),
        ..VintageDecorateBoothReq::default()
    }))
}

fn node_arg(word: &str) -> Result<TreeNode, String> {
    let bad = || format!("node must look like <parent_index>:<config_id>:<slot>, got {word}");
    let mut parts = word.splitn(3, ':');
    let (Some(parent), Some(config), Some(slot)) = (parts.next(), parts.next(), parts.next())
    else {
        return Err(bad());
    };

    Ok(TreeNode {
        parent_index: parent.parse().map_err(|_| bad())?,
        config_id: config.parse().map_err(|_| bad())?,
        slot: slot.to_owned(),
    })
}

/// Official `onVintageDecorateBoothReq`, every check in its order.
fn decorate(
    world: &mut World,
    player: Entity,
    req: &VintageDecorateBoothReq,
) -> Result<(), Retcode> {
    check_content_open(world, player)?;
    let scene = world.get::<ScenePresence>(player).ok_or(Retcode::CUR_SCENE_IS_NULL)?.scene;
    let uid = world.get::<PlayerUid>(player).map(|uid| uid.0);
    if uid != Some(world.resource::<WorldState>().owner) {
        return Err(Retcode::NOT_IN_SELF_SCENE);
    }
    let booth = entity_by_id(world, scene, EntityId::from_raw(req.entity_id))
        .filter(|&entity| world.get::<Gadget>(entity).is_some())
        .ok_or(Retcode::ENTITY_NOT_EXIST)?;
    if world.get::<CustomGadgetTree>(booth).is_none() {
        return Err(Retcode::FAIL);
    }
    let from = world.get::<FromGroup>(booth).copied();
    let group_id = from.map_or(GroupId(0), |from| from.group_id);
    check_edit_group(world, player, group_id)?;

    let nodes: Vec<TreeNode> = req
        .combination_info
        .iter()
        .flat_map(|info| &info.node_list)
        .map(TreeNode::from_client)
        .collect();
    let data = world.resource::<GameData>().0.clone();
    let root = world.get::<Gadget>(booth).map_or(GadgetId(0), |gadget| gadget.gadget_id);
    let max_parts = data.item().const_values.u32(PARTS_MAX).unwrap_or(0);
    let parts = check_booth_tree(data.home(), data.gadget(), max_parts as usize, root, &nodes)?;

    let decoration = BoothDecoration {
        group_id,
        gadget_config_id: from.map_or(0, |from| from.config_id.0),
        used_items: parts.needed,
        node_count: u32::try_from(nodes.len()).unwrap_or(u32::MAX),
    };
    decorate_booth(world, player, &decoration)?;
    update_tree(world, booth, nodes);
    Ok(())
}

/// Official order: the conversion `FAIL`, a slot named twice `FAIL`, then the slot check.
fn check_booth_tree(
    home: &HomeTables,
    gadgets: &GadgetTables,
    max_parts: usize,
    root: GadgetId,
    nodes: &[TreeNode],
) -> Result<TreeParts, Retcode> {
    if !converts(nodes) {
        return Err(Retcode::FAIL);
    }
    let mut slots = BTreeSet::new();
    if !nodes.iter().all(|node| slots.insert(node.slot.as_str())) {
        return Err(Retcode::FAIL);
    }

    check_tree(home, gadgets, max_parts, root, nodes).ok_or(Retcode::GADGET_CUSTOM_COMBINATION_INVALID)
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{CustomConfigRow, CustomSlotRow, GadgetConfigs, GadgetRow, Table};
    use open_shen_types::ItemId;

    use super::*;

    const BOOTH: GadgetId = GadgetId(70_800_253);
    const SHED: u32 = 10_092;
    const DECO: u32 = 374_702;

    /// The booth's `Shed` slot takes the shed, whose `Deco1` slot takes booth furniture.
    fn tables() -> (HomeTables, GadgetTables) {
        let slot = |slot_id, optional: Vec<u32>| CustomSlotRow {
            slot_id,
            optional_parts: optional,
            ..CustomSlotRow::default()
        };
        let config = |config_id, gadget_id| CustomConfigRow {
            config_id,
            gadget_id: GadgetId(gadget_id),
            item_id: ItemId(config_id),
        };
        let home = HomeTables {
            custom_slots: Table::from_rows("slots", vec![slot(41, vec![SHED]), slot(51, vec![DECO])])
                .unwrap(),
            custom_configs: Table::from_rows(
                "configs",
                vec![config(SHED, 70_800_254), config(DECO, 70_800_255)],
            )
            .unwrap(),
            ..HomeTables::default()
        };
        let gadget = |id, kind: &str, json_name: &str| GadgetRow {
            id: GadgetId(id),
            gadget_type: kind.to_owned(),
            json_name: json_name.to_owned(),
            ..GadgetRow::default()
        };
        let rows = vec![
            gadget(BOOTH.0, "CustomGadget", "Booth"),
            gadget(70_800_254, "CustomGadget", "Shed"),
            gadget(70_800_255, "Gadget", "Deco"),
        ];
        let gadgets = GadgetTables {
            gadgets: Table::from_rows("gadgets", rows).unwrap(),
            configs: GadgetConfigs::default()
                .with_custom_slots("Booth", &[("Shed", 41)])
                .with_custom_slots("Shed", &[("Deco1", 51)]),
            ..GadgetTables::default()
        };
        (home, gadgets)
    }

    fn node(parent_index: i32, config_id: u32, slot: &str) -> TreeNode {
        TreeNode {
            parent_index,
            config_id,
            slot: slot.to_owned(),
        }
    }

    fn check(nodes: &[TreeNode]) -> Result<TreeParts, Retcode> {
        let (home, gadgets) = tables();
        check_booth_tree(&home, &gadgets, 20, BOOTH, nodes)
    }

    #[test]
    fn a_booth_tree_is_refused_by_officials_tree_checks_in_order() {
        let shed = node(-1, SHED, "Shed");

        let unconverted = check(&[node(1, DECO, "Deco1"), shed.clone()]);
        let twice = check(&[shed.clone(), node(0, DECO, "Shed")]);
        let wrong_part = check(&[shed.clone(), node(0, SHED, "Deco1")]);
        let decorated = check(&[shed, node(0, DECO, "Deco1")]);

        assert_eq!(unconverted, Err(Retcode::FAIL));
        assert_eq!(twice, Err(Retcode::FAIL));
        assert_eq!(wrong_part, Err(Retcode::GADGET_CUSTOM_COMBINATION_INVALID));
        let needed = decorated.unwrap().needed;
        let expected = [(ItemId(SHED), 1), (ItemId(DECO), 1)];
        assert_eq!(needed.into_iter().collect::<Vec<_>>(), expected);
    }

    #[test]
    fn the_console_line_reads_the_booth_entity_and_its_nodes() {
        let args = |line: &str| line.split(' ').map(str::to_owned).collect::<Vec<_>>();

        let parsed = console_arg(&args("booth 33554433 -1:10092:Shed 0:374702:Deco1"));

        let nodes = vec![node(-1, SHED, "Shed"), node(0, DECO, "Deco1")];
        let expected = VintageDecorateBoothReq {
            entity_id: 33_554_433,
            combination_info: Some(CustomGadgetTreeInfo {
                node_list: nodes.iter().map(TreeNode::to_client).collect(),
                ..CustomGadgetTreeInfo::default()
            }),
            ..VintageDecorateBoothReq::default()
        };
        assert_eq!(parsed, Ok(VintageAction::Booth(expected)));
        assert!(console_arg(&args("booth 1 -1:x:Shed")).is_err());
        assert!(console_arg(&args("booth")).is_err());
        assert!(console_arg(&args("paint 1")).is_err());
    }
}
