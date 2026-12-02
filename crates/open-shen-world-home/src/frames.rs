//! Coop picture frames and custom furniture: what each frame shows, what each piece holds.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    CustomCommonNodeInfo, HomeCustomFurnitureInfo, HomeCustomFurnitureInfoNotify,
    HomePictureFrameInfo,
};
use open_shen_resources::{HomeTables, ResourcePack};
use open_shen_types::{GadgetId, ItemId, Retcode, SceneId, Uid};
use open_shen_world_gadget::custom_tree::{TreeNode, TreeParts, check_tree};

use crate::arrangement::SceneArrangement;
use crate::module::HomeModules;
use crate::root::home_root;
use crate::visitors::{HomeRole, role};

const PICTURE_FRAME: &str = "CoopPictureFrame";
const CUSTOM_BASE: &str = "CustomBaseFurnitrue";
const PARTS_MAX: &str = "CONST_VALUE_CUSTOM_GADGET_PARTS_MAX_NUM";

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

/// `HomeUpdatePictureFrameInfoReq` world half; `check` is the seam's picture check on the owner.
pub fn update_frame(
    world: &mut World,
    uid: Uid,
    info: &HomePictureFrameInfo,
    check: impl FnOnce(&World) -> Result<(), Retcode>,
) -> Result<(), Retcode> {
    if role(world, uid) != HomeRole::Owner {
        return Err(Retcode::HOME_PLAYER_NOT_IN_SELF_HOME_WORLD);
    }
    let root = home_root(world).ok_or(Retcode::HOME_PLAYER_NOT_IN_SELF_HOME_WORLD)?;
    let current = world
        .get::<HomeModules>(root)
        .and_then(|modules| modules.current);
    let frames = world.get::<HomePictureFrames>(root).ok_or(Retcode::FAIL)?;
    let key = frames
        .0
        .keys()
        .find(|(module, _, guid)| Some(*module) == current && *guid == info.guid)
        .copied()
        .ok_or(Retcode::HOME_FURNITURE_GUID_ERROR)?;
    check(world)?;

    let mut frames = world
        .get_mut::<HomePictureFrames>(root)
        .ok_or(Retcode::FAIL)?;
    frames.0.insert(key, info.picture_id);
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

/// Official `HomeOneCustomFurnitureData`; `parts` is rechecked from `nodes` on restore.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CustomFurniture {
    pub scene_id: SceneId,
    pub furniture_id: ItemId,
    pub nodes: Vec<TreeNode>,
    pub parts: TreeParts,
}

/// Module id and piece guid to its parts, saved in `world-home/custom-furniture`.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct HomeCustomFurniture(pub BTreeMap<(u32, u32), CustomFurniture>);

/// Guids for `HomeCustomFurnitureInfoNotify`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct CustomChange {
    pub(crate) updated: BTreeSet<u32>,
    pub(crate) deleted: BTreeSet<u32>,
}

impl CustomChange {
    pub(crate) fn merge(&mut self, other: Self) {
        self.updated.extend(other.updated);
        self.deleted.extend(other.deleted);
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.updated.is_empty() && self.deleted.is_empty()
    }
}

/// Official `fromData`: a new or swapped piece starts empty, one gone from the scene is dropped.
pub(crate) fn sync_custom(
    custom: &mut HomeCustomFurniture,
    tables: &HomeTables,
    module_id: u32,
    arrangement: &SceneArrangement,
) -> CustomChange {
    let scene_id = arrangement.scene_id;
    let mut change = CustomChange {
        deleted: custom
            .0
            .iter()
            .filter(|((module, _), piece)| *module == module_id && piece.scene_id == scene_id)
            .map(|((_, guid), _)| *guid)
            .collect(),
        ..CustomChange::default()
    };

    let pieces = arrangement
        .blocks
        .values()
        .flat_map(|block| &block.deployed);
    for piece in pieces.filter(|piece| is_custom_base(tables, piece.furniture_id)) {
        change.deleted.remove(&piece.guid);
        let entry = custom.0.entry((module_id, piece.guid)).or_default();
        if entry.furniture_id != piece.furniture_id {
            *entry = CustomFurniture {
                scene_id,
                furniture_id: piece.furniture_id,
                ..CustomFurniture::default()
            };
            change.updated.insert(piece.guid);
        }
    }
    for guid in &change.deleted {
        custom.0.remove(&(module_id, *guid));
    }

    change
}

fn is_custom_base(tables: &HomeTables, id: ItemId) -> bool {
    tables
        .furniture
        .get(id)
        .is_some_and(|row| row.special_furniture_type == CUSTOM_BASE)
}

/// Official `initCustomFurnitureData` on a restored home: trees rechecked, every scene synced.
pub(crate) fn init_custom(world: &mut World) {
    let Some(root) = home_root(world) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let modules = world.get::<HomeModules>(root).cloned().unwrap_or_default();
    let before = world.get::<HomeCustomFurniture>(root).cloned();

    let mut custom = before.clone().unwrap_or_default();
    for piece in custom.0.values_mut() {
        recheck(&data, piece);
    }
    for module in modules.modules.values() {
        for arrangement in module.scenes.values() {
            sync_custom(&mut custom, data.home(), module.module_id, arrangement);
        }
    }

    if before.as_ref() != Some(&custom) {
        world.entity_mut(root).insert(custom);
    }
}

/// Official `checkAndInitSubFurnitureData`: a tree the data no longer allows is emptied.
fn recheck(data: &ResourcePack, piece: &mut CustomFurniture) {
    let checked = check_piece(data, piece.furniture_id, &piece.nodes);
    if checked.is_none() {
        piece.nodes.clear();
    }
    piece.parts = checked.unwrap_or_default();
}

/// The tree under the piece's first `furnitureGadgetID`, official `getFurnitureGadgetId`.
fn check_piece(data: &ResourcePack, furniture_id: ItemId, nodes: &[TreeNode]) -> Option<TreeParts> {
    let home = data.home();
    let root = home
        .furniture
        .get(furniture_id)
        .and_then(|row| row.furniture_gadget_ids.first().copied())
        .unwrap_or(GadgetId(0));
    let max_parts = data.item().const_values.u32(PARTS_MAX).unwrap_or(0);
    check_tree(home, data.gadget(), max_parts as usize, root, nodes)
}

/// A `HomeEditCustomFurnitureReq` past its checks, applied with the owner's item counts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomEdit {
    guid: u32,
    nodes: Vec<TreeNode>,
    parts: TreeParts,
}

/// Official `onHomeEditCustomFurnitureReq`'s checks: the owner at home, a module piece, its tree.
pub fn check_custom_edit(
    world: &World,
    uid: Uid,
    info: &HomeCustomFurnitureInfo,
) -> Result<CustomEdit, Retcode> {
    let root = home_root(world).ok_or(Retcode::HOME_PLAYER_NOT_IN_SELF_HOME_WORLD)?;
    if role(world, uid) != HomeRole::Owner {
        return Err(Retcode::HOME_PLAYER_NOT_IN_SELF_HOME_WORLD);
    }
    let module = world
        .get::<HomeModules>(root)
        .and_then(|modules| modules.current);
    let piece = world
        .get::<HomeCustomFurniture>(root)
        .zip(module)
        .and_then(|(custom, module)| custom.0.get(&(module, info.guid)))
        .ok_or(Retcode::HOME_FURNITURE_GUID_ERROR)?;

    let nodes: Vec<TreeNode> = info
        .sub_furniture_list
        .iter()
        .map(node_from_client)
        .collect();
    let data = &world.resource::<GameData>().0;
    let parts = check_piece(data, piece.furniture_id, &nodes)
        .ok_or(Retcode::HOME_CUSTOM_FURNITURE_INVALID)?;

    Ok(CustomEdit {
        guid: info.guid,
        nodes,
        parts,
    })
}

/// Items whose owned counts `apply_custom_edit` reads: the module's parts and the edit's.
pub fn custom_edit_items(world: &World, edit: &CustomEdit) -> BTreeSet<ItemId> {
    let mut items: BTreeSet<ItemId> = parts_items(&edit.parts).collect();
    let module = home_root(world)
        .and_then(|root| world.get::<HomeModules>(root))
        .and_then(|modules| modules.current);
    let custom = home_root(world).and_then(|root| world.get::<HomeCustomFurniture>(root));
    if let (Some(custom), Some(module)) = (custom, module) {
        let pieces = custom.0.iter().filter(|((of, _), _)| *of == module);
        items.extend(pieces.flat_map(|(_, piece)| parts_items(&piece.parts)));
    }

    items
}

fn parts_items(parts: &TreeParts) -> impl Iterator<Item = ItemId> + '_ {
    parts.needed.keys().chain(parts.pass.keys()).copied()
}

/// Official `fromClient`, then the repair against `owned` and the notify to the whole home.
pub fn apply_custom_edit(world: &mut World, edit: CustomEdit, owned: &BTreeMap<ItemId, u32>) {
    let Some(root) = home_root(world) else {
        return;
    };
    let Some(module) = world
        .get::<HomeModules>(root)
        .and_then(|modules| modules.current)
    else {
        return;
    };
    let Some(mut custom) = world.get_mut::<HomeCustomFurniture>(root) else {
        return;
    };

    if let Some(piece) = custom.0.get_mut(&(module, edit.guid)) {
        piece.nodes = edit.nodes;
        piece.parts = edit.parts;
    }
    let mut updated = repair(&mut custom, module, owned);
    updated.insert(edit.guid);

    let change = CustomChange {
        updated,
        ..CustomChange::default()
    };
    notify_custom_change(world, &change);
}

/// Official `checkAndRepaireCustomFurniture`: pieces in guid order share the owned counts.
fn repair(
    custom: &mut HomeCustomFurniture,
    module_id: u32,
    owned: &BTreeMap<ItemId, u32>,
) -> BTreeSet<u32> {
    let mut used = BTreeMap::new();
    let mut repaired = BTreeSet::new();
    for ((module, guid), piece) in &mut custom.0 {
        if *module != module_id {
            continue;
        }
        if needs_repair(&piece.parts, &used, owned) {
            repair_piece(piece, &mut used, owned);
            repaired.insert(*guid);
        } else {
            for (item, count) in &piece.parts.needed {
                *used.entry(*item).or_default() += count;
            }
        }
    }

    repaired
}

/// Official `isCustomFurnitureNeedRepaire`.
fn needs_repair(
    parts: &TreeParts,
    used: &BTreeMap<ItemId, u32>,
    owned: &BTreeMap<ItemId, u32>,
) -> bool {
    let short = parts
        .needed
        .iter()
        .any(|(item, needed)| count_of(owned, *item) < count_of(used, *item) + needed);
    short || parts.pass.keys().any(|item| count_of(owned, *item) == 0)
}

fn count_of(counts: &BTreeMap<ItemId, u32>, item: ItemId) -> u32 {
    counts.get(&item).copied().unwrap_or(0)
}

/// Official `doCustomFurnitureRepaire`: a part past the owned count goes with everything under it.
fn repair_piece(
    piece: &mut CustomFurniture,
    used: &mut BTreeMap<ItemId, u32>,
    owned: &BTreeMap<ItemId, u32>,
) {
    let mut kept: Vec<TreeNode> = Vec::new();
    let mut parts = TreeParts::default();
    let mut removed = BTreeSet::new();
    let mut new_index = BTreeMap::new();
    for (index, node) in piece.nodes.iter().enumerate() {
        let item = ItemId(node.config_id);
        let have = count_of(owned, item);
        let parent = usize::try_from(node.parent_index).ok();
        let needed = piece.parts.needed.contains_key(&item);
        let gone = parent.is_some_and(|parent| removed.contains(&parent))
            || (needed && count_of(used, item) >= have)
            || (piece.parts.pass.contains_key(&item) && have == 0);
        if gone {
            removed.insert(index);
            continue;
        }

        if needed {
            *used.entry(item).or_default() += 1;
            *parts.needed.entry(item).or_default() += 1;
        }
        if let Some(count) = piece.parts.pass.get(&item) {
            parts.pass.insert(item, *count);
        }
        let mut node = node.clone();
        if let Some(parent) = parent.and_then(|parent| new_index.get(&parent)) {
            node.parent_index = *parent;
        }
        new_index.insert(index, kept.len() as i32);
        kept.push(node);
    }

    piece.nodes = kept;
    piece.parts = parts;
}

/// Official `notifyChangeCustomFurnitureData`: the changed pieces and the module's part counts.
pub(crate) fn notify_custom_change(world: &mut World, change: &CustomChange) {
    let mut notify = custom_info(world);
    notify
        .custom_furniture_info_list
        .retain(|info| change.updated.contains(&info.guid));
    notify.delete_custom_furniture_list = change.deleted.iter().copied().collect();
    send(world, Recipient::World { except: None }, notify);
}

/// `HomeCustomFurnitureInfoNotify` after scene init: every piece of the current module.
pub fn custom_info(world: &World) -> HomeCustomFurnitureInfoNotify {
    let module = home_root(world)
        .and_then(|root| world.get::<HomeModules>(root))
        .and_then(|modules| modules.current);
    let custom = home_root(world).and_then(|root| world.get::<HomeCustomFurniture>(root));
    let (Some(module), Some(custom)) = (module, custom) else {
        return HomeCustomFurnitureInfoNotify::default();
    };

    let mut used: BTreeMap<u32, u32> = BTreeMap::new();
    let mut infos = Vec::new();
    for ((_, guid), piece) in custom.0.iter().filter(|((of, _), _)| *of == module) {
        for (item, count) in &piece.parts.needed {
            *used.entry(item.0).or_default() += count;
        }
        infos.push(HomeCustomFurnitureInfo {
            guid: *guid,
            sub_furniture_list: piece.nodes.iter().map(node_to_client).collect(),
            ..HomeCustomFurnitureInfo::default()
        });
    }

    HomeCustomFurnitureInfoNotify {
        custom_furniture_info_list: infos,
        used_sub_furniture_count_map: used.into_iter().collect(),
        ..HomeCustomFurnitureInfoNotify::default()
    }
}

fn node_from_client(info: &CustomCommonNodeInfo) -> TreeNode {
    TreeNode {
        parent_index: info.parent_index,
        config_id: info.config_id,
        slot: info.slot_identifier.clone(),
    }
}

fn node_to_client(node: &TreeNode) -> CustomCommonNodeInfo {
    CustomCommonNodeInfo {
        parent_index: node.parent_index,
        config_id: node.config_id,
        slot_identifier: node.slot.clone(),
        ..CustomCommonNodeInfo::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::module::choose_first_module;
    use crate::testing::{
        BASE_PLAIN, BASE_SHELF, EXTERIOR, FLOWER, FRAME, GUEST, KEY_PART, OWNER, POT, piece,
        tables, world,
    };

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
            update_frame(&mut world, GUEST, &info(10, 3), |_| Ok(())),
            Err(Retcode::HOME_PLAYER_NOT_IN_SELF_HOME_WORLD)
        );
        assert_eq!(
            update_frame(&mut world, OWNER, &info(11, 3), |_| Ok(())),
            Err(Retcode::HOME_FURNITURE_GUID_ERROR)
        );
        update_frame(&mut world, OWNER, &info(10, 3), |_| Ok(())).unwrap();
        assert_eq!(frame_list(&world), [info(10, 3)]);
    }

    #[test]
    fn a_refused_picture_leaves_the_frame_as_it_was() {
        let mut world = world();
        choose_first_module(&mut world, 1).unwrap();
        let root = home_root(&world).unwrap();
        let mut frames = world.get_mut::<HomePictureFrames>(root).unwrap();
        frames.0.insert((1, EXTERIOR, 10), 2);
        let locked = Retcode::HOME_PICTURE_FRAME_COOP_CG_NOT_UNLOCK;

        let result = update_frame(&mut world, OWNER, &info(10, 3), |_| Err(locked));

        assert_eq!(result, Err(locked));
        assert_eq!(frame_list(&world), [info(10, 2)]);
    }

    fn potted(guids: &[u32]) -> SceneArrangement {
        let mut arrangement = framed(&[]);
        let block = arrangement.blocks.values_mut().next().unwrap();
        block.deployed = guids.iter().map(|guid| piece(POT, *guid)).collect();
        arrangement
    }

    fn node(parent_index: i32, part: ItemId, slot: &str) -> TreeNode {
        TreeNode {
            parent_index,
            config_id: part.0,
            slot: slot.to_owned(),
        }
    }

    fn edit_info(guid: u32, nodes: &[TreeNode]) -> HomeCustomFurnitureInfo {
        HomeCustomFurnitureInfo {
            guid,
            sub_furniture_list: nodes.iter().map(node_to_client).collect(),
            ..HomeCustomFurnitureInfo::default()
        }
    }

    /// A home on module 1 with pots of `guids` in its exterior.
    fn pot_world(guids: &[u32]) -> World {
        let mut world = world();
        choose_first_module(&mut world, 1).unwrap();
        let root = home_root(&world).unwrap();
        let mut modules = world.get_mut::<HomeModules>(root).unwrap();
        let exterior = modules
            .modules
            .get_mut(&1)
            .unwrap()
            .scenes
            .get_mut(&EXTERIOR)
            .unwrap();
        let block = exterior.blocks.values_mut().next().unwrap();
        block
            .deployed
            .extend(guids.iter().map(|guid| piece(POT, *guid)));
        let exterior = exterior.clone();

        let mut custom = HomeCustomFurniture::default();
        sync_custom(&mut custom, &tables(), 1, &exterior);
        world.entity_mut(root).insert(custom);
        world.resource_mut::<Outbox>().take();
        world
    }

    fn custom_of(world: &World) -> &HomeCustomFurniture {
        world
            .get::<HomeCustomFurniture>(home_root(world).unwrap())
            .unwrap()
    }

    #[test]
    fn custom_pieces_follow_the_arrangement_and_a_new_one_starts_empty() {
        let tables = tables();
        let mut custom = HomeCustomFurniture::default();

        let placed = sync_custom(&mut custom, &tables, 1, &potted(&[20]));
        custom.0.get_mut(&(1, 20)).unwrap().nodes = vec![node(-1, BASE_PLAIN, "Base")];
        let kept = sync_custom(&mut custom, &tables, 1, &potted(&[20, 21]));
        let nodes = custom.0[&(1, 20)].nodes.clone();
        let removed = sync_custom(&mut custom, &tables, 1, &potted(&[21]));

        assert_eq!(placed.updated, BTreeSet::from([20]));
        assert_eq!(kept.updated, BTreeSet::from([21]));
        assert_eq!(nodes, [node(-1, BASE_PLAIN, "Base")]);
        assert_eq!(removed.deleted, BTreeSet::from([20]));
        assert_eq!(custom.0.keys().copied().collect::<Vec<_>>(), [(1, 21)]);
        assert_eq!(custom.0[&(1, 21)].scene_id, EXTERIOR);
    }

    #[test]
    fn only_the_owner_edits_a_known_piece_with_a_valid_tree() {
        let world = pot_world(&[20]);
        let valid = [node(-1, BASE_PLAIN, "Base"), node(-1, FLOWER, "Flower1")];

        let guest = check_custom_edit(&world, GUEST, &edit_info(20, &valid));
        let unknown = check_custom_edit(&world, OWNER, &edit_info(99, &valid));
        let invalid = check_custom_edit(&world, OWNER, &edit_info(20, &valid[1..]));
        let edit = check_custom_edit(&world, OWNER, &edit_info(20, &valid)).unwrap();

        assert_eq!(guest, Err(Retcode::HOME_PLAYER_NOT_IN_SELF_HOME_WORLD));
        assert_eq!(unknown, Err(Retcode::HOME_FURNITURE_GUID_ERROR));
        assert_eq!(invalid, Err(Retcode::HOME_CUSTOM_FURNITURE_INVALID));
        assert_eq!(edit.parts.needed, BTreeMap::from([(FLOWER, 1)]));
        assert_eq!(custom_edit_items(&world, &edit), BTreeSet::from([FLOWER]));
    }

    #[test]
    fn an_edit_is_stored_and_the_home_told_the_piece_and_the_part_counts() {
        let mut world = pot_world(&[20]);
        let nodes = [node(-1, BASE_PLAIN, "Base"), node(-1, FLOWER, "Flower1")];
        let edit = check_custom_edit(&world, OWNER, &edit_info(20, &nodes)).unwrap();

        apply_custom_edit(&mut world, edit, &BTreeMap::from([(FLOWER, 3)]));

        assert_eq!(custom_of(&world).0[&(1, 20)].nodes, nodes);
        let sent = world.resource_mut::<Outbox>().take();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].to, Recipient::World { except: None });
        let notify = HomeCustomFurnitureInfoNotify::try_from(sent[0].packet.clone()).unwrap();
        assert_eq!(notify.custom_furniture_info_list, [edit_info(20, &nodes)]);
        assert_eq!(
            notify
                .used_sub_furniture_count_map
                .into_iter()
                .collect::<Vec<_>>(),
            [(FLOWER.0, 1)]
        );
    }

    #[test]
    fn a_part_the_owner_lacks_goes_with_everything_under_it() {
        let mut world = pot_world(&[20, 21]);
        let flowered = [node(-1, BASE_PLAIN, "Base"), node(-1, FLOWER, "Flower1")];
        let shelved = [node(-1, BASE_SHELF, "Base"), node(0, FLOWER, "Top")];
        let first = check_custom_edit(&world, OWNER, &edit_info(20, &flowered)).unwrap();
        apply_custom_edit(&mut world, first, &BTreeMap::from([(FLOWER, 1)]));
        let second = check_custom_edit(&world, OWNER, &edit_info(21, &shelved)).unwrap();

        let owned = BTreeMap::from([(FLOWER, 1)]);
        apply_custom_edit(&mut world, second, &owned);

        let custom = custom_of(&world);
        assert_eq!(custom.0[&(1, 20)].nodes, flowered);
        assert!(custom.0[&(1, 21)].nodes.is_empty());
        assert!(custom.0[&(1, 21)].parts.needed.is_empty());
    }

    #[test]
    fn a_repair_keeps_the_parts_the_owner_still_has_and_renumbers_their_parents() {
        let mut piece = CustomFurniture {
            nodes: vec![
                node(-1, KEY_PART, "Flower1"),
                node(-1, BASE_SHELF, "Base"),
                node(1, FLOWER, "Top"),
            ],
            parts: TreeParts {
                needed: BTreeMap::from([(BASE_SHELF, 1), (FLOWER, 1)]),
                pass: BTreeMap::from([(KEY_PART, 1)]),
            },
            ..CustomFurniture::default()
        };
        let mut used = BTreeMap::new();
        let owned = BTreeMap::from([(BASE_SHELF, 1), (FLOWER, 1)]);

        repair_piece(&mut piece, &mut used, &owned);

        assert_eq!(
            piece.nodes,
            [node(-1, BASE_SHELF, "Base"), node(0, FLOWER, "Top")]
        );
        assert_eq!(piece.parts.needed, owned);
        assert!(piece.parts.pass.is_empty());
        assert_eq!(used, owned);
    }

    #[test]
    fn a_restored_tree_the_data_no_longer_allows_is_emptied() {
        let mut world = pot_world(&[20]);
        let root = home_root(&world).unwrap();
        let mut custom = custom_of(&world).clone();
        let piece = custom.0.get_mut(&(1, 20)).unwrap();
        piece.nodes = vec![node(-1, FLOWER, "Flower1")];
        world.entity_mut(root).insert(custom);

        init_custom(&mut world);

        let piece = &custom_of(&world).0[&(1, 20)];
        assert!(piece.nodes.is_empty() && piece.parts == TreeParts::default());
    }
}
