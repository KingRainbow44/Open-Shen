//! The furniture an owner's home scene starts with, granted to the owner as items.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_types::ItemId;

use crate::arrangement::{Furniture, SceneArrangement};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DefaultGrant {
    /// One item per piece.
    pub items: BTreeMap<ItemId, u32>,
    pub blocks: BTreeSet<u32>,
}

/// Official `addHomeBlockDefaultFurniture`; `granted` is `None` for a scene never entered.
pub fn default_grant(scene: &SceneArrangement, granted: Option<&BTreeSet<u32>>) -> DefaultGrant {
    let mut grant = DefaultGrant::default();
    for (&id, block) in &scene.blocks {
        if !block.unlocked || granted.is_some_and(|granted| granted.contains(&id)) {
            continue;
        }
        grant.blocks.insert(id);
        grant.add(block.persistent.iter().chain(&block.deployed));
    }
    if granted.is_none() {
        grant.add(scene.doors.iter().chain(&scene.stairs));
    }

    grant
}

impl DefaultGrant {
    fn add<'a>(&mut self, pieces: impl Iterator<Item = &'a Furniture>) {
        for piece in pieces {
            *self.items.entry(piece.furniture_id).or_default() += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{DOOR, FLOOR, MAIN_HOUSE, STAIR, TABLE, WALL, piece};

    fn scene() -> SceneArrangement {
        let mut scene = SceneArrangement::default();
        for block_id in [1, 2] {
            let block = scene.blocks.entry(block_id).or_default();
            block.block_id = block_id;
            block.unlocked = block_id == 1;
        }
        let first = scene.blocks.get_mut(&1).unwrap();
        first.persistent = vec![piece(FLOOR, 1), piece(WALL, 2)];
        first.deployed = vec![piece(MAIN_HOUSE, 3), piece(TABLE, 4), piece(TABLE, 5)];
        scene.blocks.get_mut(&2).unwrap().deployed = vec![piece(TABLE, 6)];
        scene.doors = vec![piece(DOOR, 7), piece(DOOR, 8)];
        scene.stairs = vec![piece(STAIR, 9)];
        scene
    }

    #[test]
    fn a_first_entry_grants_the_unlocked_blocks_pieces_doors_and_stairs() {
        let grant = default_grant(&scene(), None);

        let items = BTreeMap::from([
            (FLOOR, 1),
            (WALL, 1),
            (MAIN_HOUSE, 1),
            (TABLE, 2),
            (DOOR, 2),
            (STAIR, 1),
        ]);
        assert_eq!(grant.items, items);
        assert_eq!(grant.blocks, BTreeSet::from([1]));
    }

    #[test]
    fn a_scene_entered_before_grants_no_doors_stairs_or_granted_blocks() {
        let grant = default_grant(&scene(), Some(&BTreeSet::from([1])));

        assert_eq!(grant, DefaultGrant::default());
    }

    #[test]
    fn a_block_unlocked_after_the_entry_grants_its_pieces_once() {
        let mut scene = scene();
        scene.blocks.get_mut(&2).unwrap().unlocked = true;

        let grant = default_grant(&scene, Some(&BTreeSet::from([1])));

        assert_eq!(grant.items, BTreeMap::from([(TABLE, 1)]));
        assert_eq!(grant.blocks, BTreeSet::from([2]));
    }
}
