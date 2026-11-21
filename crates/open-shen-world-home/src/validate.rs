//! Checks a client arrangement update in official order; the first failure decides the retcode.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_resources::HomeTables;
use open_shen_types::{AvatarId, ItemId, Retcode};

use crate::arrangement::{BlockArrangement, SceneArrangement};
use crate::error::ArrangementError;
use crate::module::ModuleState;

/// What the owner's player side knows, passed in by the seam's transaction.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ArrangementFacts {
    /// 075: owned furniture items.
    pub owned_furniture: BTreeMap<ItemId, u32>,
    pub owned_avatars: BTreeSet<AvatarId>,
    /// 075.
    pub unlocked_suites: BTreeSet<u32>,
    pub home_level: u32,
    /// 054: `OPEN_STATE_HOME_AVATAR`.
    pub home_avatar_open: bool,
}

pub fn validate(
    tables: &HomeTables,
    module: &ModuleState,
    current: &SceneArrangement,
    proposed: &SceneArrangement,
    facts: &ArrangementFacts,
) -> Result<(), ArrangementError> {
    check_scene(module, current, proposed)?;
    check_blocks(current, proposed)?;
    check_persistent(tables, current, proposed)?;
    if proposed.scene_id == module.exterior {
        check_main_house(current, proposed)?;
    }
    check_ids(tables, proposed)?;
    check_guids(current, proposed)?;
    check_counts(module, proposed, facts)?;
    check_suites(proposed, facts)?;
    check_npcs(tables, module, proposed, facts)?;
    check_animals(tables, proposed)?;
    check_load(tables, proposed)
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

/// Official persistent check: same count, and each index keeps its surface type.
fn check_persistent(
    tables: &HomeTables,
    current: &SceneArrangement,
    proposed: &SceneArrangement,
) -> Result<(), ArrangementError> {
    let surface = |id: ItemId| {
        tables
            .furniture
            .get(id)
            .map(|row| row.surface_type.as_str())
    };
    for (id, block) in &proposed.blocks {
        let before = &current.blocks[id].persistent;
        if before.len() != block.persistent.len() {
            return Err(ArrangementError::block(
                Retcode::HOME_PERSISTENT_CHECK_FAIL,
                *id,
            ));
        }
        for (index, (old, new)) in before.iter().zip(&block.persistent).enumerate() {
            if surface(old.furniture_id) != surface(new.furniture_id) {
                return Err(ArrangementError::at(
                    Retcode::HOME_PERSISTENT_CHECK_FAIL,
                    *id,
                    index,
                ));
            }
        }
    }
    Ok(())
}

fn check_main_house(
    current: &SceneArrangement,
    proposed: &SceneArrangement,
) -> Result<(), ArrangementError> {
    if proposed.main_house.is_none() {
        return Err(ArrangementError::scene(Retcode::HOME_SAVE_NO_MAIN_HOUSE));
    }
    if proposed.doors.len() != current.doors.len() || proposed.stairs.len() != current.stairs.len()
    {
        return Err(ArrangementError::scene(
            Retcode::HOME_INVALID_ARRANGE_MAIN_HOUSE_PARAM,
        ));
    }
    Ok(())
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

/// Guids are unique and nonzero, and a field's guid keeps its furniture.
fn check_guids(
    current: &SceneArrangement,
    proposed: &SceneArrangement,
) -> Result<(), ArrangementError> {
    let fields = proposed.blocks.values().flat_map(|block| &block.fields);
    let guids = proposed
        .all_furniture()
        .map(|piece| piece.guid)
        .chain(fields.clone().map(|field| field.guid));
    let mut seen = BTreeSet::new();
    let unique = guids.into_iter().all(|guid| guid != 0 && seen.insert(guid));
    let fields_kept = fields.into_iter().all(|field| {
        current
            .field(field.guid)
            .is_none_or(|(_, before)| before.furniture_id == field.furniture_id)
    });
    if unique && fields_kept {
        Ok(())
    } else {
        Err(ArrangementError::scene(Retcode::HOME_FURNITURE_GUID_ERROR))
    }
}

/// Every scene of the module, with `proposed` in place of its stored scene.
fn module_scenes<'a>(
    module: &'a ModuleState,
    proposed: &'a SceneArrangement,
) -> impl Iterator<Item = &'a SceneArrangement> {
    module
        .scenes
        .values()
        .filter(|scene| scene.scene_id != proposed.scene_id)
        .chain(std::iter::once(proposed))
}

fn check_counts(
    module: &ModuleState,
    proposed: &SceneArrangement,
    facts: &ArrangementFacts,
) -> Result<(), ArrangementError> {
    let mut placed: BTreeMap<ItemId, u32> = BTreeMap::new();
    for scene in module_scenes(module, proposed) {
        for (id, count) in scene.furniture_counts() {
            *placed.entry(id).or_default() += count;
        }
    }
    let enough = placed
        .iter()
        .all(|(id, count)| facts.owned_furniture.get(id).copied().unwrap_or(0) >= *count);
    if enough {
        Ok(())
    } else {
        Err(ArrangementError::scene(
            Retcode::HOME_FURNITURE_COUNT_NOT_ENOUGH,
        ))
    }
}

fn check_suites(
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
        let deployed = block.deployed.len();
        let in_range = |index: &i32| usize::try_from(*index).is_ok_and(|index| index < deployed);
        let suites = block.suites.iter().map(|suite| &suite.included);
        let custom = block.custom_suites.iter().map(|suite| &suite.included);
        if !suites
            .chain(custom)
            .all(|included| included.iter().all(in_range))
        {
            return Err(ArrangementError::block(
                Retcode::HOME_INVALID_ARRANGE_SUITE_PARAM,
                *id,
            ));
        }
    }
    Ok(())
}

fn check_npcs(
    tables: &HomeTables,
    module: &ModuleState,
    proposed: &SceneArrangement,
    facts: &ArrangementFacts,
) -> Result<(), ArrangementError> {
    let avatars: Vec<AvatarId> = module_scenes(module, proposed)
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

fn check_animals(tables: &HomeTables, proposed: &SceneArrangement) -> Result<(), ArrangementError> {
    for (id, block) in &proposed.blocks {
        if block
            .animals
            .iter()
            .any(|animal| tables.animals.get(animal.furniture_id).is_none())
        {
            return Err(ArrangementError::block(
                Retcode::HOME_INVALID_ARRANGE_ANIMAL_PARAM,
                *id,
            ));
        }
    }
    Ok(())
}

/// Official `HOME_FURNITURE_COST_LIMIT`: each block's load against its area's `highLoadLimit`.
fn check_load(tables: &HomeTables, proposed: &SceneArrangement) -> Result<(), ArrangementError> {
    for (id, block) in &proposed.blocks {
        let Some(area) = tables.area_comforts.get((proposed.scene_id, *id)) else {
            continue;
        };
        if block_load_cost(tables, block) > area.high_load_limit {
            return Err(ArrangementError::block(
                Retcode::HOME_FURNITURE_COST_LIMIT,
                *id,
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use open_shen_types::SceneId;

    use super::*;
    use crate::arrangement::{Furniture, PlacedAnimal, PlacedNpc};
    use crate::testing::{
        CAT, CHAIR, COMPANION, DOOR, EXTERIOR, FLOOR, MAIN_HOUSE, ROOM, SECOND_COMPANION, STAIR,
        TABLE, WALL, piece, tables,
    };

    struct Case {
        tables: HomeTables,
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
                home_level: 1,
                home_avatar_open: true,
            };
            Self {
                tables,
                module,
                facts,
            }
        }

        fn scene(&self, scene: SceneId) -> SceneArrangement {
            self.module.scenes[&scene].clone()
        }

        fn check(&self, proposed: &SceneArrangement) -> Result<(), ArrangementError> {
            let current = &self.module.scenes[&proposed.scene_id];
            validate(&self.tables, &self.module, current, proposed, &self.facts)
        }

        fn code(&self, proposed: &SceneArrangement) -> Retcode {
            self.check(proposed).unwrap_err().code
        }
    }

    fn deploy(scene: &mut SceneArrangement, block: u32, pieces: Vec<Furniture>) {
        scene.blocks.get_mut(&block).unwrap().deployed = pieces;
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

        let result = validate(&case.tables, &case.module, current, &proposed, &case.facts);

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

        assert_eq!(
            case.code(&proposed),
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
        deploy(&mut proposed, 1, vec![piece(TABLE, 50), piece(TABLE, 50)]);

        assert_eq!(case.code(&proposed), Retcode::HOME_FURNITURE_GUID_ERROR);
    }

    #[test]
    fn using_more_furniture_than_owned_across_the_module_is_refused() {
        let mut case = Case::new();
        let room = case.module.scenes.get_mut(&ROOM).unwrap();
        deploy(room, 1, vec![piece(TABLE, 40), piece(TABLE, 41)]);
        let mut proposed = case.scene(EXTERIOR);
        deploy(&mut proposed, 1, vec![piece(TABLE, 50), piece(TABLE, 51)]);

        assert_eq!(
            case.code(&proposed),
            Retcode::HOME_FURNITURE_COUNT_NOT_ENOUGH
        );
    }

    #[test]
    fn moving_furniture_between_scenes_of_one_module_counts_once() {
        let mut case = Case::new();
        let exterior = case.module.scenes.get_mut(&EXTERIOR).unwrap();
        deploy(
            exterior,
            1,
            vec![piece(TABLE, 50), piece(TABLE, 51), piece(TABLE, 52)],
        );
        let mut proposed = case.scene(EXTERIOR);
        deploy(&mut proposed, 1, vec![piece(TABLE, 50)]);
        let mut room = case.scene(ROOM);
        deploy(&mut room, 1, vec![piece(TABLE, 40), piece(TABLE, 41)]);

        assert_eq!(case.check(&proposed), Ok(()));
        case.module.scenes.insert(EXTERIOR, proposed);
        assert_eq!(case.check(&room), Ok(()));
    }

    #[test]
    fn a_locked_suite_is_refused() {
        let mut case = Case::new();
        case.facts.unlocked_suites.clear();
        let mut proposed = case.scene(EXTERIOR);
        deploy(&mut proposed, 1, vec![piece(TABLE, 50), piece(TABLE, 51)]);
        let block = proposed.blocks.get_mut(&1).unwrap();
        block.suites = crate::testing::sample().blocks[&1].suites.clone();

        assert_eq!(
            case.code(&proposed),
            Retcode::HOME_FURNITURE_SUITE_NOT_UNLOCKED
        );
    }

    #[test]
    fn a_suite_naming_a_missing_piece_is_refused() {
        let case = Case::new();
        let mut proposed = case.scene(EXTERIOR);
        deploy(&mut proposed, 1, vec![piece(TABLE, 50)]);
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

        assert_eq!(case.code(&proposed), Retcode::FAIL);
        case.facts.home_level = 2;
        assert_eq!(case.check(&proposed), Ok(()));
    }

    #[test]
    fn companions_with_the_home_avatar_state_closed_are_refused() {
        let mut case = Case::new();
        case.facts.home_avatar_open = false;
        let mut proposed = case.scene(EXTERIOR);
        proposed.blocks.get_mut(&1).unwrap().npcs = vec![npc(COMPANION)];

        assert_eq!(case.code(&proposed), Retcode::HOME_AVATAR_STATE_NOT_OPEN);
    }

    #[test]
    fn an_animal_without_an_animal_row_is_refused() {
        let case = Case::new();
        let mut proposed = case.scene(EXTERIOR);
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
        deploy(&mut proposed, 1, vec![far]);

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
