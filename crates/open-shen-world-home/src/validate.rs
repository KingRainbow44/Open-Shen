//! Checks a client arrangement update in official order; the first failure decides the retcode.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_resources::{HomeGroupConfig, HomeTables, SceneTables};
use open_shen_types::{AvatarId, ItemId, Retcode, SceneId, SceneType, Vec3};

use crate::arrangement::{BlockArrangement, Furniture, Pose, SceneArrangement};
use crate::bgm::check_bgm;
use crate::error::ArrangementError;
use crate::module::ModuleState;

const DOOR: &str = "Door";
const STAIR: &str = "Stair";
const GROUP_FURNITURE: &str = "GroupFurnitrue";
/// Official `checkFurnitureItemCount` never asks the bag for these special furniture types.
const NOT_OWNED: [&str; 3] = ["NPC", "FurnitureSuite", "Paimon"];
/// Official `checkArrangeLimit` refuses these special furniture types outright.
const NOT_ARRANGED: [&str; 2] = ["Fish", "CustomNodeFurnitrue"];

/// What the owner's player side knows, passed in by the seam's transaction.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ArrangementFacts {
    /// 075: owned furniture items.
    pub owned_furniture: BTreeMap<ItemId, u32>,
    pub owned_avatars: BTreeSet<AvatarId>,
    /// 075.
    pub unlocked_suites: BTreeSet<u32>,
    /// 075: bgms unlocked by item; a row's default unlock is read from the table.
    pub unlocked_bgms: BTreeSet<u32>,
    pub home_level: u32,
    /// 054: `OPEN_STATE_HOME_AVATAR`.
    pub home_avatar_open: bool,
    /// 075: the module's scenes the owner entered, with the blocks granted to the owner.
    pub entered_scenes: BTreeMap<SceneId, BTreeSet<u32>>,
}

pub fn validate(
    tables: &HomeTables,
    scenes: &SceneTables,
    module: &ModuleState,
    current: &SceneArrangement,
    proposed: &SceneArrangement,
    facts: &ArrangementFacts,
) -> Result<(), ArrangementError> {
    check_scene(module, current, proposed)?;
    check_blocks(current, proposed)?;
    check_persistent(tables, proposed)?;
    check_doors(tables, proposed)?;
    check_main_house(tables, scenes, module, proposed)?;
    check_each_block(tables, proposed)?;
    check_ids(tables, proposed)?;
    check_counts(tables, module, proposed, facts)?;
    check_npcs(tables, module, proposed, facts)?;
    check_suites_unlocked(proposed, facts)?;
    check_bgm_usable(tables, module, proposed, facts)
}

/// Official `checkFurnitureItemCount` input: pieces of `proposed` and the other live scene.
pub fn furniture_needed(
    tables: &HomeTables,
    module: &ModuleState,
    proposed: &SceneArrangement,
    entered: &BTreeMap<SceneId, BTreeSet<u32>>,
) -> BTreeMap<ItemId, u32> {
    let mut counts = live_counts(module, proposed, entered);
    counts.retain(|id, _| !is_special(tables, *id, &NOT_OWNED));
    counts
}

/// Every piece of `proposed` and of the module's other live scene in the owner's granted blocks.
fn live_counts(
    module: &ModuleState,
    proposed: &SceneArrangement,
    entered: &BTreeMap<SceneId, BTreeSet<u32>>,
) -> BTreeMap<ItemId, u32> {
    let mut counts = BTreeMap::new();
    for scene in live_pair(module, proposed) {
        if let Some(granted) = entered.get(&scene.scene_id) {
            count_granted_pieces(scene, granted, &mut counts);
        }
    }
    counts
}

fn is_special(tables: &HomeTables, id: ItemId, types: &[&str]) -> bool {
    tables
        .furniture
        .get(id)
        .is_some_and(|row| types.contains(&row.special_furniture_type.as_str()))
}

/// Official `getBlockLoadCost`: `cost + discountCost * (n - 1)` per furniture id of the block.
pub(crate) fn block_load_cost(tables: &HomeTables, block: &BlockArrangement) -> u32 {
    let mut counts: BTreeMap<ItemId, u32> = BTreeMap::new();
    for piece in block.persistent.iter().chain(&block.deployed) {
        *counts.entry(piece.furniture_id).or_default() += 1;
    }
    counts
        .iter()
        .filter_map(|(id, n)| Some((tables.furniture.get(*id)?, n)))
        .map(|(row, n)| row.cost + row.discount_cost * (n - 1))
        .sum()
}

fn check_scene(
    module: &ModuleState,
    current: &SceneArrangement,
    proposed: &SceneArrangement,
) -> Result<(), ArrangementError> {
    let ours = module.live_scenes().contains(&proposed.scene_id);
    if ours && proposed.scene_id == current.scene_id {
        Ok(())
    } else {
        Err(ArrangementError::scene(Retcode::HOME_CLIENT_PARAM_INVALID))
    }
}

/// The block set is fixed, and a locked block holds only its persistent pieces.
fn check_blocks(
    current: &SceneArrangement,
    proposed: &SceneArrangement,
) -> Result<(), ArrangementError> {
    if !current.blocks.keys().eq(proposed.blocks.keys()) {
        return Err(ArrangementError::scene(Retcode::HOME_BLOCK_FURNITURE_LIMIT));
    }
    for (id, block) in &proposed.blocks {
        let empty = block.deployed.is_empty()
            && block.npcs.is_empty()
            && block.animals.is_empty()
            && block.fields.is_empty();
        if !current.blocks[id].unlocked && !empty {
            return Err(ArrangementError::block(
                Retcode::HOME_BLOCK_FURNITURE_LIMIT,
                *id,
            ));
        }
    }
    Ok(())
}

/// Official `HomeBlockData::checkValid` against `ConfigHomeBlock`, the default save's block.
fn check_persistent(
    tables: &HomeTables,
    proposed: &SceneArrangement,
) -> Result<(), ArrangementError> {
    let surface = |id: ItemId| {
        tables
            .furniture
            .get(id)
            .map(|row| row.surface_type.as_str())
    };
    let Some(save) = tables.default_saves.get(&proposed.scene_id) else {
        return Err(ArrangementError::scene(Retcode::HOME_PERSISTENT_CHECK_FAIL));
    };

    for config in &save.block_arrangement_info_list {
        let Some(block) = proposed.blocks.get(&config.block_id) else {
            continue;
        };
        let refused = |index| {
            ArrangementError::at(Retcode::HOME_PERSISTENT_CHECK_FAIL, config.block_id, index)
        };
        if block.persistent.len() != config.persistent_furniture_list.len() {
            return Err(ArrangementError::block(
                Retcode::HOME_PERSISTENT_CHECK_FAIL,
                config.block_id,
            ));
        }
        let pairs = block
            .persistent
            .iter()
            .zip(&config.persistent_furniture_list);
        for (index, (piece, default)) in pairs.enumerate() {
            let same = surface(piece.furniture_id).is_some()
                && surface(piece.furniture_id) == surface(default.furniture_id);
            if !same {
                return Err(refused(index));
            }
        }
    }

    Ok(())
}

/// Official scene `checkValid`: the default save's door count; doors and stairs keep their surface.
fn check_doors(tables: &HomeTables, proposed: &SceneArrangement) -> Result<(), ArrangementError> {
    let surface = |piece: &Furniture| {
        tables
            .furniture
            .get(piece.furniture_id)
            .map(|row| row.surface_type.as_str())
    };
    let doors = tables
        .default_saves
        .get(&proposed.scene_id)
        .map(|save| save.door_list.len());
    let doors_kept = proposed
        .doors
        .iter()
        .all(|door| surface(door) == Some(DOOR));
    let stairs_kept = proposed
        .stairs
        .iter()
        .all(|stair| surface(stair) == Some(STAIR));
    if doors == Some(proposed.doors.len()) && doors_kept && stairs_kept {
        Ok(())
    } else {
        Err(ArrangementError::scene(Retcode::HOME_PERSISTENT_CHECK_FAIL))
    }
}

/// The exterior needs a main house that opens a home room; a room may not have one (official -1).
fn check_main_house(
    tables: &HomeTables,
    scenes: &SceneTables,
    module: &ModuleState,
    proposed: &SceneArrangement,
) -> Result<(), ArrangementError> {
    match (proposed.scene_id == module.exterior, proposed.main_house) {
        (true, None) => Err(ArrangementError::scene(Retcode::HOME_SAVE_NO_MAIN_HOUSE)),
        (true, Some(house)) if !opens_home_room(tables, scenes, house.furniture_id) => {
            Err(ArrangementError::scene(Retcode::FAIL))
        }
        (false, Some(_)) => Err(ArrangementError::scene(Retcode::FAIL)),
        _ => Ok(()),
    }
}

fn opens_home_room(tables: &HomeTables, scenes: &SceneTables, house: ItemId) -> bool {
    tables
        .furniture
        .get(house)
        .and_then(|row| scenes.scenes.get(row.room_scene_id))
        .is_some_and(|room| room.scene_type == SceneType::HomeRoom)
}

fn check_ids(tables: &HomeTables, proposed: &SceneArrangement) -> Result<(), ArrangementError> {
    let fields = proposed.blocks.values().flat_map(|block| &block.fields);
    let known = proposed
        .all_furniture()
        .map(|piece| piece.furniture_id)
        .chain(fields.map(|field| field.furniture_id))
        .all(|id| tables.furniture.get(id).is_some());
    if known {
        Ok(())
    } else {
        Err(ArrangementError::scene(Retcode::HOME_CLIENT_PARAM_INVALID))
    }
}

/// Official `checkArrangementData`, block by block in its order; guids are unique scene-wide.
fn check_each_block(
    tables: &HomeTables,
    proposed: &SceneArrangement,
) -> Result<(), ArrangementError> {
    let mut guids: BTreeMap<u32, ItemId> = BTreeMap::new();
    for (&id, block) in &proposed.blocks {
        let suites = block.suites.iter().map(|suite| suite.included.as_slice());
        let custom = block
            .custom_suites
            .iter()
            .map(|suite| suite.included.as_slice());

        check_pieces(id, block, &mut guids)?;
        check_load(tables, proposed.scene_id, id, block)?;
        check_placed(tables, id, block)?;
        check_suite_indexes(id, block, suites)?;
        check_fields(tables, id, block, &guids)?;
        check_groups(tables, proposed.scene_id, id, block)?;
        check_suite_indexes(id, block, custom)?;
    }

    Ok(())
}

/// Persistent then deployed, each piece's pose before its guid.
fn check_pieces(
    block_id: u32,
    block: &BlockArrangement,
    guids: &mut BTreeMap<u32, ItemId>,
) -> Result<(), ArrangementError> {
    for piece in block.persistent.iter().chain(&block.deployed) {
        if !is_finite(piece.pose) {
            return Err(ArrangementError::block(Retcode::POS_ROT_INVALID, block_id));
        }
        if guids.insert(piece.guid, piece.furniture_id).is_some() {
            return Err(ArrangementError::block(
                Retcode::HOME_CLIENT_PARAM_INVALID,
                block_id,
            ));
        }
    }

    Ok(())
}

/// Each field on a piece of its own furniture id, with its row's slot count of sub fields.
fn check_fields(
    tables: &HomeTables,
    block_id: u32,
    block: &BlockArrangement,
    guids: &BTreeMap<u32, ItemId>,
) -> Result<(), ArrangementError> {
    for (index, field) in block.fields.iter().enumerate() {
        let twin = guids.get(&field.guid) == Some(&field.furniture_id);
        let slots = tables
            .farm_fields
            .get(field.furniture_id)
            .map(|row| row.slot_count as usize);
        if !twin || slots != Some(field.sub_fields.len()) {
            return Err(ArrangementError::at(
                Retcode::HOME_CLIENT_PARAM_INVALID,
                block_id,
                index,
            ));
        }
    }

    Ok(())
}

/// Official `checkFurnitureGroupValid`: index, duplicate, row type, then what the config allows.
fn check_groups(
    tables: &HomeTables,
    scene_id: SceneId,
    block_id: u32,
    block: &BlockArrangement,
) -> Result<(), ArrangementError> {
    let refused = |code| Err(ArrangementError::block(code, block_id));

    let mut pieces = BTreeSet::new();
    for group in &block.groups {
        let Some(root) = block.deployed.get(group.group_furniture_index as usize) else {
            return refused(Retcode::HOME_INVALID_ARRANGE_GROUP_PARAM);
        };
        let grouped = is_special(tables, root.furniture_id, &[GROUP_FURNITURE]);
        if !pieces.insert(root.furniture_id) || !grouped {
            return refused(Retcode::HOME_INVALID_ARRANGE_GROUP_PARAM);
        }
        // Agent: official refuses a piece with no json config; without the overlay only poses run.
        let Some(config) = tables.furniture_groups.get(&root.furniture_id) else {
            if group
                .virtual_furniture
                .iter()
                .all(|unit| is_finite(unit.pose))
            {
                continue;
            }
            return refused(Retcode::POS_ROT_INVALID);
        };
        let placeable = config.scene_groups.contains_key(&scene_id)
            && group.virtual_furniture.len() == config.units.len();
        if !placeable {
            return refused(Retcode::HOME_INVALID_ARRANGE_GROUP_PARAM);
        }

        for unit in &group.virtual_furniture {
            if !is_finite(unit.pose) {
                return refused(Retcode::POS_ROT_INVALID);
            }
            let listed = config.units.contains_key(&unit.furniture_id);
            if !listed || !within(config, root.pose.pos, unit.pose.pos) {
                return refused(Retcode::HOME_INVALID_ARRANGE_GROUP_PARAM);
            }
        }
    }

    Ok(())
}

/// Official's cylinder around the group's piece; an absent radius or height is not checked.
fn within(config: &HomeGroupConfig, piece: Vec3, unit: Vec3) -> bool {
    let plane = config
        .radius
        .is_none_or(|radius| unit.xz().distance(piece.xz()) <= radius);
    let height = config
        .height
        .is_none_or(|height| (piece.y - height..=piece.y + height).contains(&unit.y));
    plane && height
}

/// Official `HomeFurnitureData::isValid`: position and rotation finite.
fn is_finite(pose: Pose) -> bool {
    let Pose { pos, rot } = pose;
    [pos.x, pos.y, pos.z, rot.x, rot.y, rot.z]
        .iter()
        .all(|value| value.is_finite())
}

fn other_live_scene(module: &ModuleState, scene_id: SceneId) -> Option<&SceneArrangement> {
    let other = module
        .live_scenes()
        .into_iter()
        .find(|scene| *scene != scene_id)?;
    module.scenes.get(&other)
}

/// `proposed` and the module's other live scene, the two official checks count.
fn live_pair<'a>(
    module: &'a ModuleState,
    proposed: &'a SceneArrangement,
) -> impl Iterator<Item = &'a SceneArrangement> {
    std::iter::once(proposed).chain(other_live_scene(module, proposed.scene_id))
}

/// Persistent and deployed pieces of `scene`'s `granted` blocks.
fn count_granted_pieces(
    scene: &SceneArrangement,
    granted: &BTreeSet<u32>,
    counts: &mut BTreeMap<ItemId, u32>,
) {
    for (id, block) in &scene.blocks {
        if !granted.contains(id) {
            continue;
        }
        for piece in block.persistent.iter().chain(&block.deployed) {
            *counts.entry(piece.furniture_id).or_default() += 1;
        }
    }
}

fn check_counts(
    tables: &HomeTables,
    module: &ModuleState,
    proposed: &SceneArrangement,
    facts: &ArrangementFacts,
) -> Result<(), ArrangementError> {
    let entered = &facts.entered_scenes;
    if let Some(house) = proposed.main_house {
        let mut scene = BTreeMap::new();
        if let Some(granted) = entered.get(&proposed.scene_id) {
            count_granted_pieces(proposed, granted, &mut scene);
        }
        if scene.get(&house.furniture_id) != Some(&1) {
            return Err(ArrangementError::scene(
                Retcode::HOME_INVALID_ARRANGE_MAIN_HOUSE_PARAM,
            ));
        }
    }

    // Official runs `checkArrangeLimit` then `checkFurnitureItemCount` id by id.
    for (id, count) in live_counts(module, proposed, entered) {
        if is_special(tables, id, &NOT_ARRANGED) {
            return Err(ArrangementError::scene(
                Retcode::HOME_FURNITURE_CANNOT_ARRANGE,
            ));
        }

        let limit = tables.furniture.get(id).map_or(0, |row| row.arrange_limit);
        if limit != 0 && count > limit {
            return Err(ArrangementError::scene(
                Retcode::HOME_FURNITURE_ARRANGE_LIMIT,
            ));
        }

        let owned = facts.owned_furniture.get(&id).copied().unwrap_or(0);
        if !is_special(tables, id, &NOT_OWNED) && owned < count {
            return Err(ArrangementError::scene(
                Retcode::HOME_FURNITURE_COUNT_NOT_ENOUGH,
            ));
        }
    }
    Ok(())
}

fn check_suites_unlocked(
    proposed: &SceneArrangement,
    facts: &ArrangementFacts,
) -> Result<(), ArrangementError> {
    for (id, block) in &proposed.blocks {
        if block
            .suites
            .iter()
            .any(|suite| !facts.unlocked_suites.contains(&suite.suite_id))
        {
            return Err(ArrangementError::block(
                Retcode::HOME_FURNITURE_SUITE_NOT_UNLOCKED,
                *id,
            ));
        }
    }
    Ok(())
}

/// Official `checkHomeBgmUsable` on the saved `bgm_id`, last in `checkArrangementData`.
fn check_bgm_usable(
    tables: &HomeTables,
    module: &ModuleState,
    proposed: &SceneArrangement,
    facts: &ArrangementFacts,
) -> Result<(), ArrangementError> {
    let (unlocked, bgm_id) = (&facts.unlocked_bgms, proposed.bgm_id);
    let usable = check_bgm(tables, unlocked, module, proposed, bgm_id);
    usable.map_err(ArrangementError::scene)
}

/// Every index a suite lists names one of the block's deployed pieces.
fn check_suite_indexes<'a>(
    block_id: u32,
    block: &BlockArrangement,
    mut suites: impl Iterator<Item = &'a [i32]>,
) -> Result<(), ArrangementError> {
    let deployed = block.deployed.len();
    let in_range = |index: &i32| usize::try_from(*index).is_ok_and(|index| index < deployed);
    if suites.all(|included| included.iter().all(in_range)) {
        return Ok(());
    }
    Err(ArrangementError::block(
        Retcode::HOME_INVALID_ARRANGE_SUITE_PARAM,
        block_id,
    ))
}

fn check_npcs(
    tables: &HomeTables,
    module: &ModuleState,
    proposed: &SceneArrangement,
    facts: &ArrangementFacts,
) -> Result<(), ArrangementError> {
    let avatars: Vec<AvatarId> = live_pair(module, proposed)
        .flat_map(SceneArrangement::placed_avatars)
        .collect();
    let mut seen = BTreeSet::new();
    let valid = avatars.iter().all(|avatar| {
        facts.owned_avatars.contains(avatar)
            && tables.npcs.get(*avatar).is_some()
            && seen.insert(*avatar)
    });
    if !valid {
        return Err(ArrangementError::scene(
            Retcode::HOME_INVALID_ARRANGE_NPC_PARAM,
        ));
    }
    if !avatars.is_empty() && !facts.home_avatar_open {
        return Err(ArrangementError::scene(Retcode::HOME_AVATAR_STATE_NOT_OPEN));
    }
    let limit = tables
        .levels
        .get(facts.home_level)
        .map_or(0, |level| level.deploy_npc_count);
    if avatars.len() > limit as usize {
        return Err(ArrangementError::scene(Retcode::FAIL));
    }
    Ok(())
}

/// Each animal and companion of the block has a row and a piece of its own.
fn check_placed(
    tables: &HomeTables,
    block_id: u32,
    block: &BlockArrangement,
) -> Result<(), ArrangementError> {
    let mut pieces: BTreeMap<ItemId, usize> = BTreeMap::new();
    for piece in block.persistent.iter().chain(&block.deployed) {
        *pieces.entry(piece.furniture_id).or_default() += 1;
    }
    let pieces_of = |furniture| pieces.get(&furniture).copied().unwrap_or(0);

    let mut animals: BTreeMap<ItemId, usize> = BTreeMap::new();
    for animal in &block.animals {
        *animals.entry(animal.furniture_id).or_default() += 1;
    }
    for (furniture, count) in animals {
        if tables.animals.get(furniture).is_none() || pieces_of(furniture) != count {
            return Err(ArrangementError::block(
                Retcode::HOME_INVALID_ARRANGE_ANIMAL_PARAM,
                block_id,
            ));
        }
    }

    let mut avatars: BTreeMap<AvatarId, usize> = BTreeMap::new();
    for npc in &block.npcs {
        *avatars.entry(npc.avatar_id).or_default() += 1;
    }
    for (avatar, count) in avatars {
        let furniture = tables.npcs.get(avatar).map(|row| row.furniture_id);
        if furniture.is_none_or(|furniture| pieces_of(furniture) != count) {
            return Err(ArrangementError::block(
                Retcode::HOME_INVALID_ARRANGE_NPC_PARAM,
                block_id,
            ));
        }
    }

    Ok(())
}

/// Official `HOME_FURNITURE_COST_LIMIT`: the block's load against its area's `highLoadLimit`.
fn check_load(
    tables: &HomeTables,
    scene_id: SceneId,
    block_id: u32,
    block: &BlockArrangement,
) -> Result<(), ArrangementError> {
    let Some(area) = tables.area_comforts.get((scene_id, block_id)) else {
        return Ok(());
    };
    if block_load_cost(tables, block) <= area.high_load_limit {
        return Ok(());
    }
    Err(ArrangementError::block(
        Retcode::HOME_FURNITURE_COST_LIMIT,
        block_id,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arrangement::{
        Furniture, FurnitureGroup, PlacedAnimal, PlacedField, PlacedNpc, Pose,
    };
    use crate::testing::{
        CAT, CHAIR, COMPANION, COMPANION_FURNITURE, CUSTOM_NODE, DEFAULT_BGM, DOOR, EXTERIOR,
        FIELD, FISH, FLOOR, GROUP_HEIGHT, GROUP_PIECE, GROUP_RADIUS, LOCKED_BGM, MAIN_HOUSE,
        MUSIC_BOX, OTHER_HOUSE, OTHER_ROOM, ROOM, ROOM_ONLY_BGM, SECOND_COMPANION, STAIR, TABLE,
        UNIT, WALL, every_block, piece, scene_tables, tables,
    };

    struct Case {
        tables: HomeTables,
        scenes: SceneTables,
        module: ModuleState,
        facts: ArrangementFacts,
    }

    impl Case {
        fn new() -> Self {
            let tables = tables();
            let mut module = ModuleState::new(&tables, 1, 1).unwrap();
            for scene in module.scenes.values_mut() {
                for block in scene.blocks.values_mut() {
                    block.unlocked = true;
                }
            }
            let facts = ArrangementFacts {
                owned_furniture: BTreeMap::from([
                    (TABLE, 3),
                    (CHAIR, 1),
                    (MAIN_HOUSE, 1),
                    (FLOOR, 1),
                    (WALL, 1),
                    (DOOR, 1),
                    (STAIR, 1),
                    (CAT, 1),
                ]),
                owned_avatars: BTreeSet::from([COMPANION, SECOND_COMPANION]),
                unlocked_suites: BTreeSet::from([1001]),
                unlocked_bgms: BTreeSet::new(),
                home_level: 1,
                home_avatar_open: true,
                entered_scenes: every_block(&module),
            };
            Self {
                tables,
                scenes: scene_tables(),
                module,
                facts,
            }
        }

        fn scene(&self, scene: SceneId) -> SceneArrangement {
            self.module.scenes[&scene].clone()
        }

        fn check(&self, proposed: &SceneArrangement) -> Result<(), ArrangementError> {
            let current = &self.module.scenes[&proposed.scene_id];
            validate(
                &self.tables,
                &self.scenes,
                &self.module,
                current,
                proposed,
                &self.facts,
            )
        }

        fn code(&self, proposed: &SceneArrangement) -> Retcode {
            self.check(proposed).unwrap_err().code
        }
    }

    fn deploy(scene: &mut SceneArrangement, block: u32, pieces: Vec<Furniture>) {
        scene.blocks.get_mut(&block).unwrap().deployed = pieces;
    }

    fn field(guid: u32, sub_fields: usize) -> PlacedField {
        PlacedField {
            guid,
            furniture_id: FIELD,
            pose: Pose::default(),
            sub_fields: vec![Pose::default(); sub_fields],
        }
    }

    fn deploy_beside_the_house(scene: &mut SceneArrangement, mut pieces: Vec<Furniture>) {
        let block = scene.blocks.get_mut(&1).unwrap();
        block.deployed.append(&mut pieces);
    }

    fn npc(avatar_id: AvatarId) -> PlacedNpc {
        PlacedNpc {
            avatar_id,
            ..PlacedNpc::default()
        }
    }

    #[test]
    fn the_current_arrangement_passes() {
        let case = Case::new();

        assert_eq!(case.check(&case.scene(EXTERIOR)), Ok(()));
        assert_eq!(case.check(&case.scene(ROOM)), Ok(()));
    }

    #[test]
    fn an_arrangement_for_another_module_scene_is_refused() {
        let case = Case::new();
        let current = &case.module.scenes[&EXTERIOR];
        let mut proposed = case.scene(EXTERIOR);
        proposed.scene_id = SceneId(2202);

        let result = validate(
            &case.tables,
            &case.scenes,
            &case.module,
            current,
            &proposed,
            &case.facts,
        );

        assert_eq!(result.unwrap_err().code, Retcode::HOME_CLIENT_PARAM_INVALID);
    }

    #[test]
    fn deploying_into_a_locked_block_is_refused() {
        let mut case = Case::new();
        let exterior = case.module.scenes.get_mut(&EXTERIOR).unwrap();
        exterior.blocks.get_mut(&2).unwrap().unlocked = false;
        let mut proposed = case.scene(EXTERIOR);
        deploy(&mut proposed, 2, vec![piece(TABLE, 50)]);

        assert_eq!(case.code(&proposed), Retcode::HOME_BLOCK_FURNITURE_LIMIT);
    }

    #[test]
    fn changing_the_block_set_is_refused() {
        let case = Case::new();
        let mut proposed = case.scene(EXTERIOR);
        proposed.blocks.remove(&2);

        assert_eq!(case.code(&proposed), Retcode::HOME_BLOCK_FURNITURE_LIMIT);
    }

    #[test]
    fn a_save_of_only_the_edited_block_keeps_the_others_and_passes() {
        let case = Case::new();
        let current = case.scene(EXTERIOR);
        let mut proposed = case.scene(EXTERIOR);
        proposed.blocks.retain(|id, _| *id == 1);
        deploy_beside_the_house(&mut proposed, vec![piece(TABLE, 50)]);
        let edited = proposed.blocks[&1].clone();

        proposed.keep_unsent_blocks(&current);

        assert_eq!(proposed.blocks[&1], edited);
        assert_eq!(proposed.blocks[&2], current.blocks[&2]);
        assert!(current.blocks.keys().eq(proposed.blocks.keys()));
        assert_eq!(case.check(&proposed), Ok(()));
    }

    #[test]
    fn a_sent_block_is_still_checked_when_the_others_are_kept() {
        let mut case = Case::new();
        let exterior = case.module.scenes.get_mut(&EXTERIOR).unwrap();
        exterior.blocks.get_mut(&2).unwrap().unlocked = false;
        let current = case.scene(EXTERIOR);
        let mut proposed = case.scene(EXTERIOR);
        proposed.blocks.retain(|id, _| *id == 2);
        deploy(&mut proposed, 2, vec![piece(TABLE, 50)]);

        proposed.keep_unsent_blocks(&current);

        assert_eq!(case.code(&proposed), Retcode::HOME_BLOCK_FURNITURE_LIMIT);
    }

    #[test]
    fn a_save_naming_an_unknown_block_is_refused_when_the_others_are_kept() {
        let case = Case::new();
        let current = case.scene(EXTERIOR);
        let mut proposed = case.scene(EXTERIOR);
        let stray = proposed.blocks[&1].clone();
        proposed.blocks = BTreeMap::from([(99, stray)]);

        proposed.keep_unsent_blocks(&current);

        assert_eq!(case.code(&proposed), Retcode::HOME_BLOCK_FURNITURE_LIMIT);
    }

    #[test]
    fn changing_a_persistent_furnitures_surface_type_is_refused() {
        let case = Case::new();
        let mut proposed = case.scene(ROOM);
        let block = proposed.blocks.get_mut(&1).unwrap();
        block.persistent[0].furniture_id = WALL;

        let error = case.check(&proposed).unwrap_err();

        assert_eq!(error.code, Retcode::HOME_PERSISTENT_CHECK_FAIL);
        assert_eq!((error.block, error.index), (Some(1), Some(0)));
    }

    #[test]
    fn the_persistent_check_compares_with_the_default_save_not_the_current_layout() {
        let mut case = Case::new();
        let proposed = case.scene(ROOM);
        let current = case.module.scenes.get_mut(&ROOM).unwrap();
        current.blocks.get_mut(&1).unwrap().persistent.pop();

        assert_eq!(case.check(&proposed), Ok(()));
    }

    #[test]
    fn a_persistent_piece_unknown_to_the_furniture_table_is_refused() {
        let case = Case::new();
        let mut proposed = case.scene(ROOM);
        proposed.blocks.get_mut(&1).unwrap().persistent[0].furniture_id = ItemId(1);

        let error = case.check(&proposed).unwrap_err();

        assert_eq!(error.code, Retcode::HOME_PERSISTENT_CHECK_FAIL);
        assert_eq!((error.block, error.index), (Some(1), Some(0)));
    }

    #[test]
    fn a_persistent_piece_of_the_same_surface_type_may_replace_another() {
        let mut case = Case::new();
        case.facts.owned_furniture.insert(ItemId(360103), 1);
        let mut proposed = case.scene(ROOM);
        proposed.blocks.get_mut(&1).unwrap().persistent[0].furniture_id = ItemId(360103);

        assert_eq!(case.check(&proposed), Ok(()));
    }

    #[test]
    fn an_exterior_without_a_main_house_is_refused() {
        let case = Case::new();
        let mut proposed = case.scene(EXTERIOR);
        proposed.main_house = None;

        assert_eq!(case.code(&proposed), Retcode::HOME_SAVE_NO_MAIN_HOUSE);
    }

    #[test]
    fn an_exterior_gaining_a_door_is_refused() {
        let case = Case::new();
        let mut proposed = case.scene(EXTERIOR);
        proposed.doors.push(piece(DOOR, 60));

        assert_eq!(case.code(&proposed), Retcode::HOME_PERSISTENT_CHECK_FAIL);
    }

    #[test]
    fn a_room_keeps_its_default_saves_door_count() {
        let case = Case::new();
        let mut proposed = case.scene(ROOM);
        proposed.doors.clear();

        assert_eq!(case.code(&proposed), Retcode::HOME_PERSISTENT_CHECK_FAIL);
    }

    #[test]
    fn a_door_or_stair_swapped_for_other_furniture_is_refused() {
        let case = Case::new();
        let mut door = case.scene(ROOM);
        door.doors[0].furniture_id = TABLE;
        let mut stair = case.scene(ROOM);
        stair.stairs[0].furniture_id = DOOR;

        assert_eq!(case.code(&door), Retcode::HOME_PERSISTENT_CHECK_FAIL);
        assert_eq!(case.code(&stair), Retcode::HOME_PERSISTENT_CHECK_FAIL);
    }

    #[test]
    fn a_room_with_a_main_house_is_refused() {
        let case = Case::new();
        let mut proposed = case.scene(ROOM);
        proposed.main_house = Some(piece(MAIN_HOUSE, 60));

        assert_eq!(case.code(&proposed), Retcode::FAIL);
    }

    #[test]
    fn a_main_house_that_opens_no_home_room_is_refused() {
        let mut case = Case::new();
        let mut proposed = case.scene(EXTERIOR);
        deploy(&mut proposed, 1, vec![piece(TABLE, 50)]);
        proposed.main_house = Some(piece(TABLE, 50));

        assert_eq!(case.code(&proposed), Retcode::FAIL);
        case.scenes = SceneTables::default();
        assert_eq!(case.code(&case.scene(EXTERIOR)), Retcode::FAIL);
    }

    #[test]
    fn another_house_piece_may_become_the_main_house() {
        let mut case = Case::new();
        case.facts.owned_furniture.insert(OTHER_HOUSE, 1);
        let mut proposed = case.scene(EXTERIOR);
        deploy(&mut proposed, 1, vec![piece(OTHER_HOUSE, 50)]);
        proposed.main_house = Some(piece(OTHER_HOUSE, 50));

        assert_eq!(case.check(&proposed), Ok(()));
    }

    #[test]
    fn the_main_house_must_be_deployed_exactly_once() {
        let case = Case::new();
        let mut missing = case.scene(EXTERIOR);
        deploy(&mut missing, 1, Vec::new());
        let mut twice = case.scene(EXTERIOR);
        deploy_beside_the_house(&mut twice, vec![piece(MAIN_HOUSE, 60)]);

        assert_eq!(
            case.code(&missing),
            Retcode::HOME_INVALID_ARRANGE_MAIN_HOUSE_PARAM
        );
        assert_eq!(
            case.code(&twice),
            Retcode::HOME_INVALID_ARRANGE_MAIN_HOUSE_PARAM
        );
    }

    #[test]
    fn an_unknown_furniture_id_is_refused() {
        let case = Case::new();
        let mut proposed = case.scene(EXTERIOR);
        deploy(&mut proposed, 1, vec![piece(ItemId(1), 50)]);

        assert_eq!(case.code(&proposed), Retcode::HOME_CLIENT_PARAM_INVALID);
    }

    #[test]
    fn duplicate_guids_are_refused() {
        let case = Case::new();
        let mut proposed = case.scene(EXTERIOR);
        deploy_beside_the_house(&mut proposed, vec![piece(TABLE, 50), piece(TABLE, 50)]);

        assert_eq!(case.code(&proposed), Retcode::HOME_CLIENT_PARAM_INVALID);
    }

    #[test]
    fn a_guid_of_zero_is_accepted() {
        let case = Case::new();
        let mut proposed = case.scene(EXTERIOR);
        deploy_beside_the_house(&mut proposed, vec![piece(TABLE, 0)]);

        assert_eq!(case.check(&proposed), Ok(()));
    }

    #[test]
    fn a_field_placed_with_its_deployed_piece_passes() {
        let mut case = Case::new();
        case.facts.owned_furniture.insert(FIELD, 1);
        let mut proposed = case.scene(EXTERIOR);
        deploy_beside_the_house(&mut proposed, vec![piece(FIELD, 50)]);
        proposed.blocks.get_mut(&1).unwrap().fields = vec![field(50, 4)];

        assert_eq!(case.check(&proposed), Ok(()));
    }

    #[test]
    fn a_field_without_its_deployed_piece_is_refused() {
        let mut case = Case::new();
        case.facts.owned_furniture.insert(FIELD, 1);
        let mut other_piece = case.scene(EXTERIOR);
        deploy_beside_the_house(&mut other_piece, vec![piece(TABLE, 50)]);
        other_piece.blocks.get_mut(&1).unwrap().fields = vec![field(50, 4)];
        let mut no_piece = case.scene(EXTERIOR);
        no_piece.blocks.get_mut(&1).unwrap().fields = vec![field(50, 4)];

        assert_eq!(case.code(&other_piece), Retcode::HOME_CLIENT_PARAM_INVALID);
        assert_eq!(case.code(&no_piece), Retcode::HOME_CLIENT_PARAM_INVALID);
    }

    #[test]
    fn a_field_with_other_than_its_slot_count_of_sub_fields_is_refused() {
        let mut case = Case::new();
        case.facts.owned_furniture.insert(FIELD, 1);
        let mut proposed = case.scene(EXTERIOR);
        deploy_beside_the_house(&mut proposed, vec![piece(FIELD, 50)]);
        proposed.blocks.get_mut(&1).unwrap().fields = vec![field(50, 9)];

        assert_eq!(case.code(&proposed), Retcode::HOME_CLIENT_PARAM_INVALID);
    }

    const GROUP_SPOT: Vec3 = Vec3::new(800.0, 300.0, 100.0);

    /// `scene`'s block 1 with the group piece at `GROUP_SPOT` and `units` as its group.
    fn place_group(case: &mut Case, scene: SceneId, units: Vec<Furniture>) -> SceneArrangement {
        case.facts.owned_furniture.insert(GROUP_PIECE, 1);
        let root = Furniture {
            pose: Pose {
                pos: GROUP_SPOT,
                rot: Vec3::default(),
            },
            ..piece(GROUP_PIECE, 50)
        };

        let mut proposed = case.scene(scene);
        let block = proposed.blocks.get_mut(&1).unwrap();
        block.groups.push(FurnitureGroup {
            group_furniture_index: block.deployed.len() as u32,
            virtual_furniture: units,
        });
        block.deployed.push(root);

        proposed
    }

    fn unit_at(x: f32, y: f32, z: f32) -> Furniture {
        Furniture {
            pose: Pose {
                pos: GROUP_SPOT + Vec3::new(x, y, z),
                rot: Vec3::default(),
            },
            ..piece(UNIT, 51)
        }
    }

    #[test]
    fn a_unit_on_the_rim_of_the_configs_cylinder_passes() {
        let mut case = Case::new();
        assert_eq!((GROUP_RADIUS, GROUP_HEIGHT), (10.0, 3.0));

        let proposed = place_group(&mut case, EXTERIOR, vec![unit_at(6.0, 3.0, -8.0)]);

        assert_eq!(case.check(&proposed), Ok(()));
    }

    #[test]
    fn a_unit_past_the_radius_or_the_height_is_refused() {
        let mut case = Case::new();

        let wide = unit_at(GROUP_RADIUS + 0.5, 0.0, 0.0);
        let high = unit_at(0.0, -GROUP_HEIGHT - 0.5, 0.0);
        let wide = place_group(&mut case, EXTERIOR, vec![wide]);
        let high = place_group(&mut case, EXTERIOR, vec![high]);

        let error = ArrangementError::block(Retcode::HOME_INVALID_ARRANGE_GROUP_PARAM, 1);
        assert_eq!(case.check(&wide), Err(error));
        assert_eq!(case.check(&high), Err(error));
    }

    #[test]
    fn a_config_without_radius_and_height_skips_the_size_check() {
        let mut case = Case::new();
        let config = case.tables.furniture_groups.get_mut(&GROUP_PIECE).unwrap();
        (config.radius, config.height) = (None, None);

        let proposed = place_group(&mut case, EXTERIOR, vec![unit_at(500.0, 80.0, 0.0)]);

        assert_eq!(case.check(&proposed), Ok(()));
    }

    #[test]
    fn a_group_its_config_has_no_group_for_in_this_scene_is_refused() {
        let mut case = Case::new();

        let proposed = place_group(&mut case, ROOM, vec![unit_at(0.0, 0.0, 0.0)]);

        assert_eq!(
            case.code(&proposed),
            Retcode::HOME_INVALID_ARRANGE_GROUP_PARAM
        );
    }

    #[test]
    fn units_other_than_the_configs_are_refused() {
        let mut case = Case::new();
        let stranger = Furniture {
            furniture_id: TABLE,
            ..unit_at(0.0, 0.0, 0.0)
        };

        let missing = place_group(&mut case, EXTERIOR, Vec::new());
        let doubled = place_group(&mut case, EXTERIOR, vec![unit_at(0.0, 0.0, 0.0); 2]);
        let wrong = place_group(&mut case, EXTERIOR, vec![stranger]);

        for proposed in [missing, doubled, wrong] {
            assert_eq!(
                case.code(&proposed),
                Retcode::HOME_INVALID_ARRANGE_GROUP_PARAM
            );
        }
    }

    #[test]
    fn the_same_group_piece_twice_in_a_block_is_refused() {
        let mut case = Case::new();
        let mut proposed = place_group(&mut case, EXTERIOR, vec![unit_at(0.0, 0.0, 0.0)]);
        let block = proposed.blocks.get_mut(&1).unwrap();
        let mut second = block.groups[0].clone();
        second.group_furniture_index = block.deployed.len() as u32;
        block.groups.push(second);
        block.deployed.push(piece(GROUP_PIECE, 52));
        case.facts.owned_furniture.insert(GROUP_PIECE, 2);

        assert_eq!(
            case.code(&proposed),
            Retcode::HOME_INVALID_ARRANGE_GROUP_PARAM
        );
    }

    #[test]
    fn a_unit_off_the_number_line_is_a_pos_rot_error() {
        let mut case = Case::new();

        let proposed = place_group(&mut case, EXTERIOR, vec![unit_at(f32::NAN, 0.0, 0.0)]);

        assert_eq!(case.code(&proposed), Retcode::POS_ROT_INVALID);
    }

    #[test]
    fn a_group_whose_root_index_is_past_the_deployed_pieces_is_refused() {
        let case = Case::new();
        let mut proposed = case.scene(EXTERIOR);
        let block = proposed.blocks.get_mut(&1).unwrap();
        block.groups.push(FurnitureGroup {
            group_furniture_index: block.deployed.len() as u32,
            virtual_furniture: vec![unit_at(0.0, 0.0, 0.0)],
        });

        assert_eq!(
            case.code(&proposed),
            Retcode::HOME_INVALID_ARRANGE_GROUP_PARAM
        );
    }

    #[test]
    fn a_placed_piece_off_the_number_line_is_refused_before_any_count() {
        let case = Case::new();
        let mut proposed = case.scene(EXTERIOR);
        let mut more_than_owned: Vec<Furniture> = (60..64).map(|guid| piece(TABLE, guid)).collect();
        more_than_owned[0].pose.rot.y = f32::INFINITY;
        deploy_beside_the_house(&mut proposed, more_than_owned);

        assert_eq!(case.code(&proposed), Retcode::POS_ROT_INVALID);
    }

    #[test]
    fn a_group_on_a_piece_that_is_not_group_furniture_is_refused() {
        let mut case = Case::new();
        case.facts.owned_furniture.insert(CHAIR, 1);
        let mut proposed = case.scene(EXTERIOR);
        let block = proposed.blocks.get_mut(&1).unwrap();
        block.groups.push(FurnitureGroup {
            group_furniture_index: block.deployed.len() as u32,
            virtual_furniture: vec![unit_at(0.0, 0.0, 0.0)],
        });
        block.deployed.push(piece(CHAIR, 50));

        assert_eq!(
            case.code(&proposed),
            Retcode::HOME_INVALID_ARRANGE_GROUP_PARAM
        );
    }

    #[test]
    fn a_group_piece_without_a_config_still_has_its_units_posed_and_its_piece_unique() {
        let mut case = Case::new();
        case.tables.furniture_groups.clear();

        let far = place_group(&mut case, EXTERIOR, vec![unit_at(500.0, 0.0, 0.0)]);
        let unposed = place_group(&mut case, EXTERIOR, vec![unit_at(0.0, f32::NAN, 0.0)]);
        let mut doubled = far.clone();
        let block = doubled.blocks.get_mut(&1).unwrap();
        let mut second = block.groups[0].clone();
        second.group_furniture_index = block.deployed.len() as u32;
        block.groups.push(second);
        block.deployed.push(piece(GROUP_PIECE, 52));
        case.facts.owned_furniture.insert(GROUP_PIECE, 2);

        assert_eq!(case.check(&far), Ok(()));
        assert_eq!(case.code(&unposed), Retcode::POS_ROT_INVALID);
        assert_eq!(
            case.code(&doubled),
            Retcode::HOME_INVALID_ARRANGE_GROUP_PARAM
        );
    }

    #[test]
    fn an_earlier_block_s_duplicate_guid_is_found_before_a_later_block_s_bad_pose() {
        let case = Case::new();
        let mut proposed = case.scene(EXTERIOR);
        deploy_beside_the_house(&mut proposed, vec![piece(TABLE, 50), piece(TABLE, 50)]);
        let mut unposed = piece(TABLE, 70);
        unposed.pose.pos.x = f32::NAN;
        deploy(&mut proposed, 2, vec![unposed]);

        assert_eq!(case.code(&proposed), Retcode::HOME_CLIENT_PARAM_INVALID);
    }

    #[test]
    fn an_overloaded_block_is_refused_before_the_furniture_counts() {
        let mut case = Case::new();
        case.facts.owned_furniture.clear();
        let mut proposed = case.scene(ROOM);
        deploy(
            &mut proposed,
            1,
            vec![piece(TABLE, 50), piece(TABLE, 51), piece(CHAIR, 52)],
        );

        assert_eq!(case.code(&proposed), Retcode::HOME_FURNITURE_COST_LIMIT);
    }

    #[test]
    fn a_companions_furniture_needs_no_owned_item() {
        let case = Case::new();
        let mut proposed = case.scene(EXTERIOR);
        deploy_beside_the_house(&mut proposed, vec![piece(COMPANION_FURNITURE, 50)]);

        assert_eq!(case.check(&proposed), Ok(()));
    }

    #[test]
    fn furniture_in_a_room_not_chosen_does_not_count() {
        let mut case = Case::new();
        let mut unused = case.scene(ROOM);
        unused.scene_id = OTHER_ROOM;
        deploy(&mut unused, 1, vec![piece(TABLE, 40), piece(TABLE, 41)]);
        case.module.scenes.insert(OTHER_ROOM, unused);
        let mut proposed = case.scene(EXTERIOR);
        deploy_beside_the_house(&mut proposed, vec![piece(TABLE, 50), piece(TABLE, 51)]);

        assert_eq!(case.check(&proposed), Ok(()));
    }

    #[test]
    fn the_furniture_needed_counts_the_main_house_once() {
        let case = Case::new();
        let exterior = case.scene(EXTERIOR);

        let needed = furniture_needed(
            &case.tables,
            &case.module,
            &exterior,
            &case.facts.entered_scenes,
        );

        assert_eq!(needed[&MAIN_HOUSE], 1);
        assert_eq!(needed.get(&DOOR), None);
    }

    #[test]
    fn using_more_furniture_than_owned_across_the_module_is_refused() {
        let mut case = Case::new();
        let room = case.module.scenes.get_mut(&ROOM).unwrap();
        deploy(room, 1, vec![piece(TABLE, 40), piece(TABLE, 41)]);
        let mut proposed = case.scene(EXTERIOR);
        deploy_beside_the_house(&mut proposed, vec![piece(TABLE, 50), piece(TABLE, 51)]);

        assert_eq!(
            case.code(&proposed),
            Retcode::HOME_FURNITURE_COUNT_NOT_ENOUGH
        );
    }

    #[test]
    fn the_other_scene_counts_only_once_the_owner_entered_it() {
        let mut case = Case::new();
        let room = case.module.scenes.get_mut(&ROOM).unwrap();
        deploy(room, 1, vec![piece(TABLE, 40), piece(TABLE, 41)]);
        case.facts.entered_scenes.remove(&ROOM);
        let mut proposed = case.scene(EXTERIOR);
        deploy_beside_the_house(&mut proposed, vec![piece(TABLE, 50), piece(TABLE, 51)]);

        assert_eq!(case.check(&proposed), Ok(()));
    }

    #[test]
    fn a_block_not_granted_to_the_owner_does_not_count() {
        let mut case = Case::new();
        case.facts.owned_furniture.remove(&FLOOR);
        case.facts.entered_scenes.insert(ROOM, BTreeSet::new());
        let room = case.scene(ROOM);

        assert_eq!(case.check(&room), Ok(()));
        case.facts.entered_scenes.insert(ROOM, BTreeSet::from([1]));
        assert_eq!(case.code(&room), Retcode::HOME_FURNITURE_COUNT_NOT_ENOUGH);
    }

    #[test]
    fn moving_furniture_between_scenes_of_one_module_counts_once() {
        let mut case = Case::new();
        let exterior = case.module.scenes.get_mut(&EXTERIOR).unwrap();
        deploy_beside_the_house(
            exterior,
            vec![piece(TABLE, 50), piece(TABLE, 51), piece(TABLE, 52)],
        );
        let mut proposed = case.scene(EXTERIOR);
        deploy(
            &mut proposed,
            1,
            vec![piece(MAIN_HOUSE, 49), piece(TABLE, 50)],
        );
        let mut room = case.scene(ROOM);
        deploy(&mut room, 1, vec![piece(TABLE, 40), piece(TABLE, 41)]);

        assert_eq!(case.check(&proposed), Ok(()));
        case.module.scenes.insert(EXTERIOR, proposed);
        assert_eq!(case.check(&room), Ok(()));
    }

    #[test]
    fn more_copies_than_the_arrange_limit_across_the_live_scenes_are_refused() {
        let mut case = Case::new();
        case.facts.owned_furniture.insert(CHAIR, 3);
        let room = case.module.scenes.get_mut(&ROOM).unwrap();
        deploy(room, 1, vec![piece(CHAIR, 40)]);
        let mut proposed = case.scene(EXTERIOR);
        deploy_beside_the_house(&mut proposed, vec![piece(CHAIR, 50)]);

        assert_eq!(case.check(&proposed), Ok(()));
        deploy_beside_the_house(&mut proposed, vec![piece(CHAIR, 51)]);
        assert_eq!(case.code(&proposed), Retcode::HOME_FURNITURE_ARRANGE_LIMIT);
    }

    #[test]
    fn the_arrange_limit_is_checked_before_ownership() {
        let case = Case::new();
        let mut proposed = case.scene(EXTERIOR);
        let chairs = (50..53).map(|guid| piece(CHAIR, guid)).collect();
        deploy_beside_the_house(&mut proposed, chairs);

        assert_eq!(case.code(&proposed), Retcode::HOME_FURNITURE_ARRANGE_LIMIT);
    }

    #[test]
    fn fish_and_custom_node_pieces_cannot_be_arranged() {
        let mut case = Case::new();
        case.facts
            .owned_furniture
            .extend([(FISH, 1), (CUSTOM_NODE, 1)]);
        let mut fish = case.scene(EXTERIOR);
        deploy_beside_the_house(&mut fish, vec![piece(FISH, 50)]);
        let mut node = case.scene(EXTERIOR);
        deploy_beside_the_house(&mut node, vec![piece(CUSTOM_NODE, 50)]);

        assert_eq!(case.code(&fish), Retcode::HOME_FURNITURE_CANNOT_ARRANGE);
        assert_eq!(case.code(&node), Retcode::HOME_FURNITURE_CANNOT_ARRANGE);
    }

    #[test]
    fn a_locked_suite_is_refused() {
        let mut case = Case::new();
        case.facts.unlocked_suites.clear();
        let mut proposed = case.scene(EXTERIOR);
        deploy_beside_the_house(&mut proposed, vec![piece(TABLE, 50)]);
        let block = proposed.blocks.get_mut(&1).unwrap();
        block.suites = crate::testing::sample().blocks[&1].suites.clone();

        assert_eq!(
            case.code(&proposed),
            Retcode::HOME_FURNITURE_SUITE_NOT_UNLOCKED
        );
    }

    #[test]
    fn a_saved_tune_in_a_scene_without_a_music_furnishing_is_refused() {
        let case = Case::new();
        let mut proposed = case.scene(EXTERIOR);
        proposed.bgm_id = DEFAULT_BGM;

        assert_eq!(case.code(&proposed), Retcode::HOME_BGM_FURNITURE_NOT_FOUND);
    }

    #[test]
    fn a_saved_tune_must_be_unlocked_and_passes_once_it_is() {
        let mut case = Case::new();
        case.facts.owned_furniture.insert(MUSIC_BOX, 1);
        let mut proposed = case.scene(EXTERIOR);
        deploy_beside_the_house(&mut proposed, vec![piece(MUSIC_BOX, 50)]);
        proposed.bgm_id = LOCKED_BGM;

        let locked = case.code(&proposed);
        case.facts.unlocked_bgms.insert(LOCKED_BGM);
        let unlocked = case.check(&proposed);

        assert_eq!(locked, Retcode::HOME_BGM_NOT_UNLOCKED);
        assert_eq!(unlocked, Ok(()));
    }

    #[test]
    fn a_saved_exterior_tune_its_row_keeps_indoors_is_refused() {
        let mut case = Case::new();
        case.facts.owned_furniture.insert(MUSIC_BOX, 1);
        let mut proposed = case.scene(EXTERIOR);
        deploy_beside_the_house(&mut proposed, vec![piece(MUSIC_BOX, 50)]);
        proposed.bgm_id = ROOM_ONLY_BGM;

        assert_eq!(
            case.code(&proposed),
            Retcode::HOME_BGM_NOT_SUPPORT_BY_CUR_SCENE
        );
    }

    #[test]
    fn a_locked_suite_is_refused_before_a_saved_tune() {
        let mut case = Case::new();
        case.facts.unlocked_suites.clear();
        let mut proposed = case.scene(EXTERIOR);
        deploy_beside_the_house(&mut proposed, vec![piece(TABLE, 50)]);
        let block = proposed.blocks.get_mut(&1).unwrap();
        block.suites = crate::testing::sample().blocks[&1].suites.clone();
        proposed.bgm_id = DEFAULT_BGM;

        assert_eq!(
            case.code(&proposed),
            Retcode::HOME_FURNITURE_SUITE_NOT_UNLOCKED
        );
    }

    #[test]
    fn a_suite_naming_a_missing_piece_is_refused() {
        let case = Case::new();
        let mut proposed = case.scene(EXTERIOR);
        deploy(&mut proposed, 1, vec![piece(MAIN_HOUSE, 50)]);
        let block = proposed.blocks.get_mut(&1).unwrap();
        block.suites = crate::testing::sample().blocks[&1].suites.clone();

        assert_eq!(
            case.code(&proposed),
            Retcode::HOME_INVALID_ARRANGE_SUITE_PARAM
        );
    }

    #[test]
    fn placing_one_companion_twice_is_refused() {
        let mut case = Case::new();
        case.facts.home_level = 2;
        let mut proposed = case.scene(EXTERIOR);
        let block = proposed.blocks.get_mut(&1).unwrap();
        block.npcs = vec![npc(COMPANION), npc(COMPANION)];

        assert_eq!(
            case.code(&proposed),
            Retcode::HOME_INVALID_ARRANGE_NPC_PARAM
        );
    }

    #[test]
    fn a_companion_not_owned_is_refused() {
        let mut case = Case::new();
        case.facts.owned_avatars.clear();
        let mut proposed = case.scene(EXTERIOR);
        proposed.blocks.get_mut(&1).unwrap().npcs = vec![npc(COMPANION)];

        assert_eq!(
            case.code(&proposed),
            Retcode::HOME_INVALID_ARRANGE_NPC_PARAM
        );
    }

    #[test]
    fn more_companions_than_deploy_npc_count_are_refused() {
        let mut case = Case::new();
        let room = case.module.scenes.get_mut(&ROOM).unwrap();
        room.blocks.get_mut(&1).unwrap().npcs = vec![npc(SECOND_COMPANION)];
        let mut proposed = case.scene(EXTERIOR);
        proposed.blocks.get_mut(&1).unwrap().npcs = vec![npc(COMPANION)];
        deploy_beside_the_house(&mut proposed, vec![piece(COMPANION_FURNITURE, 50)]);

        assert_eq!(case.code(&proposed), Retcode::FAIL);
        case.facts.home_level = 2;
        assert_eq!(case.check(&proposed), Ok(()));
    }

    #[test]
    fn a_companion_needs_its_furniture_in_its_own_block() {
        let case = Case::new();
        let mut proposed = case.scene(EXTERIOR);
        proposed.blocks.get_mut(&1).unwrap().npcs = vec![npc(COMPANION)];
        let missing = proposed.clone();
        let mut elsewhere = proposed.clone();
        deploy(&mut elsewhere, 2, vec![piece(COMPANION_FURNITURE, 50)]);
        deploy_beside_the_house(&mut proposed, vec![piece(COMPANION_FURNITURE, 50)]);

        assert_eq!(case.code(&missing), Retcode::HOME_INVALID_ARRANGE_NPC_PARAM);
        assert_eq!(
            case.code(&elsewhere),
            Retcode::HOME_INVALID_ARRANGE_NPC_PARAM
        );
        assert_eq!(case.check(&proposed), Ok(()));
    }

    #[test]
    fn companions_with_the_home_avatar_state_closed_are_refused() {
        let mut case = Case::new();
        case.facts.home_avatar_open = false;
        let mut proposed = case.scene(EXTERIOR);
        proposed.blocks.get_mut(&1).unwrap().npcs = vec![npc(COMPANION)];
        deploy_beside_the_house(&mut proposed, vec![piece(COMPANION_FURNITURE, 50)]);

        assert_eq!(case.code(&proposed), Retcode::HOME_AVATAR_STATE_NOT_OPEN);
    }

    #[test]
    fn an_animal_without_an_animal_row_is_refused() {
        let case = Case::new();
        let mut proposed = case.scene(EXTERIOR);
        deploy_beside_the_house(&mut proposed, vec![piece(TABLE, 50)]);
        proposed.blocks.get_mut(&1).unwrap().animals = vec![PlacedAnimal {
            furniture_id: TABLE,
            ..PlacedAnimal::default()
        }];

        assert_eq!(
            case.code(&proposed),
            Retcode::HOME_INVALID_ARRANGE_ANIMAL_PARAM
        );
    }

    #[test]
    fn animals_must_number_their_deployed_pieces() {
        let case = Case::new();
        let cat = PlacedAnimal {
            furniture_id: CAT,
            ..PlacedAnimal::default()
        };
        let mut placed = case.scene(EXTERIOR);
        deploy_beside_the_house(&mut placed, vec![piece(CAT, 50)]);
        placed.blocks.get_mut(&1).unwrap().animals = vec![cat];
        let mut extra = placed.clone();
        extra.blocks.get_mut(&1).unwrap().animals = vec![cat, cat];

        assert_eq!(case.check(&placed), Ok(()));
        assert_eq!(
            case.code(&extra),
            Retcode::HOME_INVALID_ARRANGE_ANIMAL_PARAM
        );
    }

    #[test]
    fn a_repeated_piece_costs_its_discount_cost() {
        let case = Case::new();
        let mut proposed = case.scene(ROOM);
        deploy(&mut proposed, 1, vec![piece(TABLE, 50), piece(TABLE, 51)]);

        assert_eq!(case.check(&proposed), Ok(()));
        assert_eq!(block_load_cost(&case.tables, &proposed.blocks[&1]), 800);
    }

    #[test]
    fn a_block_over_its_high_load_limit_is_refused() {
        let case = Case::new();
        let mut proposed = case.scene(ROOM);
        deploy(
            &mut proposed,
            1,
            vec![piece(TABLE, 50), piece(TABLE, 51), piece(CHAIR, 52)],
        );

        assert_eq!(case.code(&proposed), Retcode::HOME_FURNITURE_COST_LIMIT);
    }

    #[test]
    fn positions_are_accepted_without_block_config() {
        let case = Case::new();
        let mut proposed = case.scene(EXTERIOR);
        let mut far = piece(TABLE, 50);
        far.pose.pos.x = 1.0e6;
        deploy_beside_the_house(&mut proposed, vec![far]);

        assert_eq!(case.check(&proposed), Ok(()));
    }

    #[test]
    fn the_first_failing_check_decides_the_retcode() {
        let mut case = Case::new();
        case.facts.owned_furniture.clear();
        let mut proposed = case.scene(EXTERIOR);
        proposed.main_house = None;
        deploy(&mut proposed, 1, vec![piece(ItemId(1), 50)]);

        assert_eq!(case.code(&proposed), Retcode::HOME_SAVE_NO_MAIN_HOUSE);
    }
}
