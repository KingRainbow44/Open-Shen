//! Official `CustomGadgetComp`: a custom gadget's part tree, shown with it and saved with it.

use std::collections::{BTreeSet, VecDeque};

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{CustomGadgetTreeInfo, GadgetCustomTreeInfoNotify};
use open_shen_resources::{GadgetTables, HomeTables};
use open_shen_types::GadgetId;
use open_shen_world_scene::aoi::viewers_of;
use open_shen_world_scene::ids::InScene;

use crate::custom_tree::{CUSTOM_GADGET, TreeNode};

/// On every `CustomGadget` gadget; the client builds the gadget's parts from it.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct CustomGadgetTree(pub Vec<TreeNode>);

/// Official `initCustomGadgetInfo`: each slot's `initPartsId`, breadth first from `root`.
pub fn default_tree(home: &HomeTables, gadgets: &GadgetTables, root: GadgetId) -> Vec<TreeNode> {
    let mut nodes = Vec::new();
    let mut walked = BTreeSet::new();
    let mut queue = VecDeque::from([(root, -1)]);
    while let Some((gadget_id, index)) = queue.pop_front() {
        // Official stops at a gadget seen twice or a row it lacks, keeping the nodes so far.
        if !walked.insert(gadget_id) {
            break;
        }
        let Some(row) = gadgets.gadgets.get(gadget_id) else {
            break;
        };
        let slots = gadgets.configs.custom_slots(&row.json_name);
        for (slot, slot_id) in slots.into_iter().flatten() {
            let Some(slot_row) = home.custom_slots.get(*slot_id) else {
                return nodes;
            };
            if slot_row.init_parts_id == 0 {
                continue;
            }
            let part = home.custom_configs.get(slot_row.init_parts_id);
            let Some(child) = part.and_then(|part| gadgets.gadgets.get(part.gadget_id)) else {
                return nodes;
            };

            if child.gadget_type == CUSTOM_GADGET {
                let child_index = i32::try_from(nodes.len()).unwrap_or(i32::MAX);
                queue.push_back((child.id, child_index));
            }
            nodes.push(TreeNode {
                parent_index: index,
                config_id: slot_row.init_parts_id,
                slot: slot.clone(),
            });
        }
    }

    nodes
}

/// At spawn: the saved tree, else the default, as official `init` fills only an empty one.
pub(crate) fn attach(world: &mut World, entity: Entity, gadget_id: GadgetId) {
    let saved = world.get::<CustomGadgetTree>(entity);
    if saved.is_some_and(|tree| !tree.0.is_empty()) {
        return;
    }

    let data = world.resource::<GameData>().0.clone();
    let tree = default_tree(data.home(), data.gadget(), gadget_id);
    world.entity_mut(entity).insert(CustomGadgetTree(tree));
}

/// Official `updateCustomGadgetInfo`: the tree replaced, then shown to the gadget's viewers.
pub fn update_tree(world: &mut World, gadget: Entity, nodes: Vec<TreeNode>) {
    let tree = CustomGadgetTree(nodes);
    let info = tree_info(&tree);
    world.entity_mut(gadget).insert(tree);

    let Some(in_scene) = world.get::<InScene>(gadget) else {
        return;
    };
    let notify = GadgetCustomTreeInfoNotify {
        gadget_entity_id: in_scene.id.raw(),
        custom_gadget_tree_info: Some(info),
        ..GadgetCustomTreeInfoNotify::default()
    };
    let viewers = viewers_of(world, gadget);
    if !viewers.is_empty() {
        send(world, Recipient::Players(viewers), notify);
    }
}

pub(crate) fn tree_info(tree: &CustomGadgetTree) -> CustomGadgetTreeInfo {
    CustomGadgetTreeInfo {
        node_list: tree.0.iter().map(TreeNode::to_client).collect(),
        ..CustomGadgetTreeInfo::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::scene_gadget_info::Content;
    use open_shen_proto::game::{SceneEntityAppearNotify, scene_entity_info};
    use open_shen_types::Vec3;

    use super::*;
    use crate::testing::{BOOTH, DECO_PART, Harness, OWNER, PLAIN_PART, SHED_PART, pack};

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);

    fn node(parent_index: i32, config_id: u32, slot: &str) -> TreeNode {
        TreeNode {
            parent_index,
            config_id,
            slot: slot.to_owned(),
        }
    }

    fn booth_default() -> Vec<TreeNode> {
        vec![node(-1, SHED_PART, "Shed"), node(0, PLAIN_PART, "Deco1")]
    }

    fn loaded_booth() -> (Harness, Entity) {
        let source = format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {BOOTH}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1, persistent = true }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1 }}, rand_weight = 100 }} }}\n"
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.load(scene, 7);
        let booth = harness.gadget(group, 1).expect("spawned by the builder");
        (harness, booth)
    }

    #[test]
    fn the_default_tree_walks_each_custom_part_breadth_first() {
        let data = pack();

        let tree = default_tree(data.home(), data.gadget(), BOOTH);

        assert_eq!(tree, booth_default());
    }

    #[test]
    fn a_custom_gadget_spawns_with_its_default_tree_and_shows_it() {
        let (mut harness, booth) = loaded_booth();
        let id = harness.entity_id(booth).raw();

        let held = harness.world.get::<CustomGadgetTree>(booth).cloned();
        let appeared = harness.sent::<SceneEntityAppearNotify>();
        let info = appeared
            .iter()
            .flat_map(|(_, notify)| &notify.entity_list)
            .find(|info| info.entity_id == id)
            .expect("the booth appears to the player beside it");

        assert_eq!(held, Some(CustomGadgetTree(booth_default())));
        let Some(scene_entity_info::Entity::Gadget(gadget)) = &info.entity else {
            panic!("no gadget member");
        };
        let Some(Content::CustomGadgetTreeInfo(shown)) = &gadget.content else {
            panic!("no tree shown: {:?}", gadget.content);
        };
        assert_eq!(shown.node_list.len(), 2);
        assert_eq!(shown.node_list[1].slot_identifier, "Deco1");
    }

    #[test]
    fn an_updated_tree_is_kept_and_shown_to_its_viewers() {
        let (mut harness, booth) = loaded_booth();
        let id = harness.entity_id(booth).raw();
        harness.sent::<GadgetCustomTreeInfoNotify>();
        let mut decorated = booth_default();
        decorated.push(node(0, DECO_PART, "Deco2"));

        update_tree(&mut harness.world, booth, decorated.clone());
        harness.settle();

        let held = harness.world.get::<CustomGadgetTree>(booth);
        assert_eq!(held, Some(&CustomGadgetTree(decorated.clone())));
        let sent = harness.sent::<GadgetCustomTreeInfoNotify>();
        let [(recipient, notify)] = sent.as_slice() else {
            panic!("one notify expected, got {sent:?}");
        };
        assert_eq!(*recipient, Recipient::Players(vec![OWNER]));
        assert_eq!(notify.gadget_entity_id, id);
        let info = notify.custom_gadget_tree_info.as_ref().unwrap();
        assert_eq!(info.node_list[2].config_id, DECO_PART);
    }
}
