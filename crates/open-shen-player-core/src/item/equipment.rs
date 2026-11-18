use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_resources::WeaponRow;
use open_shen_types::ItemId;
use tracing::warn;

use crate::basic::guid::next_guid;
use crate::basic::props::{PlayerProp, prop};

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Weapon {
    pub item_id: ItemId,
    pub level: u32,
    pub exp: u32,
    pub promote_level: u32,
    /// 0 to 4, shown as rank 1 to 5.
    pub refinement: u32,
}

#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EquipLock {
    #[default]
    Unlocked,
    Locked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EquipInit {
    Weapon {
        level: u32,
        promote_level: u32,
        refinement: u32,
    },
}

impl EquipInit {
    /// Official `createItem` for a weapon.
    pub const NEW_WEAPON: Self = Self::Weapon {
        level: 1,
        promote_level: 0,
        refinement: 0,
    };
}

#[derive(Debug, thiserror::Error)]
pub enum ItemError {
    #[error("item {0} has no weapon row")]
    Unknown(ItemId),
    #[error("no guid left")]
    NoGuid,
    #[error(transparent)]
    Id(#[from] IdError),
}

// `initialLockState` values of official `Equip::init`.
const LOCKED_AT_CREATE: u32 = 1;
const LOCKED_UNLESS_AUTO_UNLOCK: u32 = 2;

pub(super) fn spawn_equipment(
    world: &mut World,
    player: Entity,
    item_id: ItemId,
    init: EquipInit,
) -> Result<Entity, ItemError> {
    let data = world.resource::<GameData>().0.clone();
    let row = data
        .weapon()
        .weapons
        .get(item_id)
        .ok_or(ItemError::Unknown(item_id))?;
    let EquipInit::Weapon {
        level,
        promote_level,
        refinement,
    } = init;
    let guid = next_guid(world, player).ok_or(ItemError::NoGuid)?;
    let entity = spawn_object(world, player, guid)?;
    let weapon = Weapon {
        item_id,
        level,
        exp: 0,
        promote_level,
        refinement,
    };
    let locked = match row.initial_lock_state {
        LOCKED_AT_CREATE => true,
        LOCKED_UNLESS_AUTO_UNLOCK => {
            prop(world, player, PlayerProp::IsAutoUnlockSpecificEquip) == 0
        }
        _ => false,
    };
    let lock = if locked {
        EquipLock::Locked
    } else {
        EquipLock::Unlocked
    };
    world
        .entity_mut(entity)
        .insert((weapon, lock, summary(row, &weapon)));
    Ok(entity)
}

/// `affixes` maps each non-zero `skillAffix` to the refinement, as official `Weapon::toClient`.
pub(super) fn summary(row: &WeaponRow, weapon: &Weapon) -> EquipSummary {
    EquipSummary {
        item_id: weapon.item_id,
        level: weapon.level,
        promote_level: weapon.promote_level,
        refinement: weapon.refinement,
        affixes: row
            .skill_affix
            .iter()
            .filter(|affix| **affix != 0)
            .map(|affix| (*affix, weapon.refinement))
            .collect(),
    }
}

/// On `Spawned`: `EquipSummary` is not saved, and ids the pack lacks get none, so are never sent.
pub(super) fn write_summaries(world: &mut World, player: Entity) {
    let data = world.resource::<GameData>().0.clone();
    let Some(children) = world.get::<Children>(player) else {
        return;
    };
    let weapons: Vec<(Entity, Weapon)> = children
        .iter()
        .copied()
        .filter_map(|child| Some((child, *world.get::<Weapon>(child)?)))
        .collect();
    let mut missing = BTreeSet::new();
    for (entity, weapon) in weapons {
        match data.weapon().weapons.get(weapon.item_id) {
            Some(row) => {
                world.entity_mut(entity).insert(summary(row, &weapon));
            }
            None => {
                missing.insert(weapon.item_id);
            }
        }
    }
    for item_id in missing {
        warn!("weapon id {item_id} is not in the pack; kept and not shown");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::basic::props::set_prop;
    use crate::basic::testing::{AQUILA_FAVONIA, DULL_BLADE, FAVONIUS_SWORD, Harness, UID};
    use open_shen_types::Guid;

    #[test]
    fn a_new_weapon_has_level_one_and_the_next_guid() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let entity = spawn_equipment(
            &mut harness.world,
            player,
            DULL_BLADE,
            EquipInit::NEW_WEAPON,
        )
        .unwrap();
        let world = &harness.world;
        let weapon = Weapon {
            item_id: DULL_BLADE,
            level: 1,
            exp: 0,
            promote_level: 0,
            refinement: 0,
        };
        assert_eq!(world.get::<Weapon>(entity), Some(&weapon));
        assert_eq!(world.get::<EquipLock>(entity), Some(&EquipLock::Unlocked));
        let guid = world.get::<ObjectGuid>(entity).unwrap().0;
        assert_eq!(guid, Guid::new(UID, 1));
        assert_eq!(world.get::<ChildOf>(entity).unwrap().parent(), player);
        let summary = world.get::<EquipSummary>(entity).unwrap();
        assert_eq!((summary.item_id, summary.level), (DULL_BLADE, 1));
        assert!(summary.affixes.is_empty());
    }

    #[test]
    fn a_weapon_whose_row_says_so_starts_locked() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let init = EquipInit::NEW_WEAPON;
        let entity = spawn_equipment(&mut harness.world, player, AQUILA_FAVONIA, init).unwrap();
        let lock = harness.world.get::<EquipLock>(entity);
        assert_eq!(lock, Some(&EquipLock::Locked));
    }

    #[test]
    fn a_lock_state_two_weapon_starts_locked_unless_the_player_auto_unlocks() {
        for (auto_unlock, lock) in [(0, EquipLock::Locked), (1, EquipLock::Unlocked)] {
            let mut harness = Harness::spawned();
            let player = harness.player;
            let prop = PlayerProp::IsAutoUnlockSpecificEquip;
            set_prop(&mut harness.world, player, prop, auto_unlock);
            let init = EquipInit::NEW_WEAPON;
            let entity = spawn_equipment(&mut harness.world, player, FAVONIUS_SWORD, init).unwrap();
            assert_eq!(harness.world.get::<EquipLock>(entity), Some(&lock));
        }
    }

    #[test]
    fn summary_maps_each_skill_affix_to_the_refinement() {
        let row = WeaponRow {
            id: AQUILA_FAVONIA,
            skill_affix: vec![111_501, 0],
            ..WeaponRow::default()
        };
        let weapon = Weapon {
            item_id: AQUILA_FAVONIA,
            level: 20,
            exp: 5,
            promote_level: 1,
            refinement: 2,
        };
        let summary = summary(&row, &weapon);
        assert_eq!(summary.affixes, [(111_501, 2)]);
        assert_eq!(
            (summary.level, summary.promote_level, summary.refinement),
            (20, 1, 2)
        );
    }

    #[test]
    fn an_id_with_no_weapon_row_spawns_nothing() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let init = EquipInit::NEW_WEAPON;
        let error = spawn_equipment(&mut harness.world, player, ItemId(42), init).unwrap_err();
        assert!(matches!(error, ItemError::Unknown(ItemId(42))));
        let weapons = harness
            .world
            .query::<&Weapon>()
            .iter(&harness.world)
            .count();
        assert_eq!(weapons, 0);
    }
}
