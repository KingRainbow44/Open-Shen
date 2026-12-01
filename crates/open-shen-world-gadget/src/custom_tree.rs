//! A custom gadget's part tree, as official `convertCustomTreeInfo` and `checkCustomTreeInfo`.

use std::collections::{BTreeMap, VecDeque};

use open_shen_proto::game::CustomCommonNodeInfo;
use open_shen_resources::{CustomSlotRow, GadgetTables, HomeTables};
use open_shen_types::{GadgetId, ItemId};

pub(crate) const CUSTOM_GADGET: &str = "CustomGadget";

/// Official `CustomCommonNodeInfo`; a `parent_index` of -1 is the root piece.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TreeNode {
    pub parent_index: i32,
    pub config_id: u32,
    pub slot: String,
}

impl TreeNode {
    pub fn from_client(info: &CustomCommonNodeInfo) -> Self {
        Self {
            parent_index: info.parent_index,
            config_id: info.config_id,
            slot: info.slot_identifier.clone(),
        }
    }

    pub fn to_client(&self) -> CustomCommonNodeInfo {
        CustomCommonNodeInfo {
            parent_index: self.parent_index,
            config_id: self.config_id,
            slot_identifier: self.slot.clone(),
            ..CustomCommonNodeInfo::default()
        }
    }
}

/// Items a tree's parts use, by item id: `needed` by count, `pass` parts only need owning.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TreeParts {
    pub needed: BTreeMap<ItemId, u32>,
    pub pass: BTreeMap<ItemId, u32>,
}

struct Node {
    gadget_id: GadgetId,
    config_id: u32,
    children: BTreeMap<String, usize>,
    checked: bool,
}

impl Node {
    fn new(gadget_id: GadgetId, config_id: u32) -> Self {
        Self {
            gadget_id,
            config_id,
            children: BTreeMap::new(),
            checked: false,
        }
    }
}

/// `None` where official refuses the tree; `max_parts` is `CUSTOM_GADGET_PARTS_MAX_NUM`.
pub fn check_tree(
    home: &HomeTables,
    gadgets: &GadgetTables,
    max_parts: usize,
    root: GadgetId,
    nodes: &[TreeNode],
) -> Option<TreeParts> {
    let mut tree = build(root, nodes)?;
    if tree.len() > max_parts + 1 {
        return None;
    }

    let mut parts = TreeParts::default();
    let mut checked_children = 0;
    let mut queue = VecDeque::from([0]);
    while let Some(index) = queue.pop_front() {
        let row = gadgets.gadgets.get(tree[index].gadget_id)?;
        let slots = gadgets.configs.custom_slots(&row.json_name);
        for (slot, slot_id) in slots.into_iter().flatten() {
            let slot_row = home.custom_slots.get(*slot_id)?;
            let Some(&child) = tree[index].children.get(slot) else {
                if slot_row.is_necessary {
                    return None;
                }
                continue;
            };
            let filled = fill_slot(home, gadgets, slot_row, &mut tree[child], &mut parts)?;
            if filled {
                queue.push_back(child);
            }
            checked_children += 1;
        }
    }

    (checked_children + 1 == tree.len()).then_some(parts)
}

/// Official `convertCustomTreeInfo` alone: each node's parent is the root or an earlier node.
pub fn converts(nodes: &[TreeNode]) -> bool {
    build(GadgetId(0), nodes).is_some()
}

/// Official `convertCustomTreeInfo`: the root first, each node under an earlier one.
fn build(root: GadgetId, nodes: &[TreeNode]) -> Option<Vec<Node>> {
    let mut tree = vec![Node::new(root, 0)];
    for node in nodes {
        let parent = usize::try_from(node.parent_index.checked_add(1)?).ok()?;
        if parent >= tree.len() {
            return None;
        }
        let index = tree.len();
        tree[parent].children.insert(node.slot.clone(), index);
        tree.push(Node::new(GadgetId(0), node.config_id));
    }

    Some(tree)
}

/// Official `checkCustomSlotInfo` for a filled slot; `Some(true)` when the part has slots too.
fn fill_slot(
    home: &HomeTables,
    gadgets: &GadgetTables,
    slot: &CustomSlotRow,
    child: &mut Node,
    parts: &mut TreeParts,
) -> Option<bool> {
    if child.checked || !slot.optional_parts.contains(&child.config_id) {
        return None;
    }
    let config = home.custom_configs.get(child.config_id)?;
    if !slot.default_parts.contains(&child.config_id) {
        let counts = if slot.pass_parts.contains(&child.config_id) {
            &mut parts.pass
        } else {
            &mut parts.needed
        };
        *counts.entry(config.item_id).or_default() += 1;
    }

    child.gadget_id = config.gadget_id;
    child.checked = true;
    let gadget = gadgets.gadgets.get(config.gadget_id)?;

    Some(gadget.gadget_type == CUSTOM_GADGET)
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{CustomConfigRow, GadgetConfigs, GadgetRow, Table};

    use super::*;

    /// Custom base furniture: slot `Base` takes a base, `Flower1` a flower.
    const POT_GADGET: GadgetId = GadgetId(77215027);
    /// The `Base` slot's default part, which uses no item.
    const BASE_PLAIN: ItemId = ItemId(373702);
    /// A custom gadget part whose own `Top` slot takes a flower.
    const BASE_SHELF: ItemId = ItemId(373703);
    const FLOWER: ItemId = ItemId(373801);
    /// A pass part of the `Flower1` slot: owning one is enough.
    const KEY_PART: ItemId = ItemId(10092);
    const CUSTOM_PARTS_MAX: usize = 20;

    fn tables() -> HomeTables {
        HomeTables {
            custom_slots: custom_slots(),
            custom_configs: custom_configs(),
            ..HomeTables::default()
        }
    }

    fn custom_slots() -> Table<CustomSlotRow> {
        let slot = |slot_id, optional: &[ItemId]| CustomSlotRow {
            slot_id,
            optional_parts: optional.iter().map(|part| part.0).collect(),
            ..CustomSlotRow::default()
        };
        let rows = vec![
            CustomSlotRow {
                default_parts: vec![BASE_PLAIN.0],
                is_necessary: true,
                ..slot(1000, &[BASE_PLAIN, BASE_SHELF])
            },
            CustomSlotRow {
                pass_parts: vec![KEY_PART.0],
                ..slot(1, &[FLOWER, KEY_PART])
            },
            slot(2, &[FLOWER]),
        ];
        Table::from_rows("custom slots", rows).unwrap()
    }

    fn custom_configs() -> Table<CustomConfigRow> {
        let config = |item: ItemId, gadget| CustomConfigRow {
            config_id: item.0,
            gadget_id: GadgetId(gadget),
            item_id: item,
        };
        let rows = vec![
            config(BASE_PLAIN, 77215028),
            config(BASE_SHELF, 70290175),
            config(FLOWER, 77215030),
            config(KEY_PART, 77215031),
        ];
        Table::from_rows("custom configs", rows).unwrap()
    }

    /// The pot and shelf custom gadgets with their slots, and plain gadgets for the other parts.
    fn custom_gadgets() -> GadgetTables {
        let gadget = |id, kind: &str, json_name: &str| GadgetRow {
            id: GadgetId(id),
            gadget_type: kind.to_owned(),
            json_name: json_name.to_owned(),
            ..GadgetRow::default()
        };
        let rows = vec![
            gadget(POT_GADGET.0, "CustomGadget", "Pot"),
            gadget(70290175, "CustomGadget", "Shelf"),
            gadget(77215028, "Gadget", "Base"),
            gadget(77215030, "Gadget", "Flower"),
            gadget(77215031, "Gadget", "Key"),
        ];
        let configs = GadgetConfigs::default()
            .with_custom_slots("Pot", &[("Base", 1000), ("Flower1", 1)])
            .with_custom_slots("Shelf", &[("Top", 2)]);

        GadgetTables {
            gadgets: Table::from_rows("gadgets", rows).unwrap(),
            configs,
            ..GadgetTables::default()
        }
    }

    fn node(parent_index: i32, config: ItemId, slot: &str) -> TreeNode {
        TreeNode {
            parent_index,
            config_id: config.0,
            slot: slot.to_owned(),
        }
    }

    fn check(nodes: &[TreeNode]) -> Option<TreeParts> {
        check_tree(
            &tables(),
            &custom_gadgets(),
            CUSTOM_PARTS_MAX,
            POT_GADGET,
            nodes,
        )
    }

    #[test]
    fn a_tree_counts_its_parts_but_not_a_slots_default() {
        let parts = check(&[node(-1, BASE_PLAIN, "Base"), node(-1, FLOWER, "Flower1")]);
        let parts = parts.unwrap();
        assert_eq!(parts.needed, BTreeMap::from([(FLOWER, 1)]));
        assert!(parts.pass.is_empty());
    }

    #[test]
    fn a_pass_part_is_counted_apart_from_the_needed_ones() {
        let parts = check(&[node(-1, BASE_PLAIN, "Base"), node(-1, KEY_PART, "Flower1")]);
        let parts = parts.unwrap();
        assert!(parts.needed.is_empty());
        assert_eq!(parts.pass, BTreeMap::from([(KEY_PART, 1)]));
    }

    #[test]
    fn a_custom_gadget_part_has_its_own_slots_checked() {
        let shelf = node(-1, BASE_SHELF, "Base");

        let filled = check(&[shelf.clone(), node(0, FLOWER, "Top")]);
        let wrong_part = check(&[shelf, node(0, KEY_PART, "Top")]);

        assert_eq!(
            filled.unwrap().needed,
            BTreeMap::from([(BASE_SHELF, 1), (FLOWER, 1)])
        );
        assert_eq!(wrong_part, None);
    }

    #[test]
    fn an_empty_necessary_slot_is_refused() {
        assert_eq!(check(&[node(-1, FLOWER, "Flower1")]), None);
        assert!(check(&[node(-1, BASE_PLAIN, "Base")]).is_some());
    }

    #[test]
    fn a_part_outside_its_slots_optional_list_is_refused() {
        assert_eq!(check(&[node(-1, FLOWER, "Base")]), None);
    }

    #[test]
    fn a_node_in_a_slot_the_gadget_lacks_or_filled_twice_is_refused() {
        let base = node(-1, BASE_PLAIN, "Base");

        let unknown_slot = check(&[base.clone(), node(-1, FLOWER, "Nowhere")]);
        let twice = check(&[
            base,
            node(-1, FLOWER, "Flower1"),
            node(-1, FLOWER, "Flower1"),
        ]);

        assert_eq!(unknown_slot, None);
        assert_eq!(twice, None);
    }

    #[test]
    fn a_parent_index_naming_a_later_node_is_refused() {
        let nodes = [node(1, FLOWER, "Top"), node(-1, BASE_SHELF, "Base")];
        assert_eq!(check(&nodes), None);
        assert_eq!(check(&[node(-2, BASE_PLAIN, "Base")]), None);
    }

    #[test]
    fn converts_needs_every_parent_earlier() {
        let shelf = node(-1, BASE_SHELF, "Base");

        assert!(converts(&[]));
        assert!(converts(&[shelf.clone(), node(0, FLOWER, "Top")]));
        assert!(!converts(&[node(0, FLOWER, "Top"), shelf]));
        assert!(!converts(&[node(-2, FLOWER, "Top")]));
    }

    #[test]
    fn a_node_reads_from_and_back_to_the_client_shape() {
        let held = node(0, FLOWER, "Top");

        let shown = held.to_client();

        assert_eq!(shown.parent_index, 0);
        assert_eq!(shown.config_id, FLOWER.0);
        assert_eq!(shown.slot_identifier, "Top");
        assert_eq!(TreeNode::from_client(&shown), held);
    }

    #[test]
    fn more_parts_than_the_limit_are_refused() {
        let nodes = [node(-1, BASE_PLAIN, "Base"), node(-1, FLOWER, "Flower1")];
        let refused = check_tree(&tables(), &custom_gadgets(), 1, POT_GADGET, &nodes);
        assert_eq!(refused, None);
        assert!(check(&nodes).is_some());
    }
}
