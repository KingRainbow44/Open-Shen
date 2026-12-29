//! The shooter's guns: bag items with a guid and no level, lock or refinement of their own.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{TpsWeapon as TpsWeaponDetail, item};
use open_shen_resources::ResourcePack;
use open_shen_types::ItemId;

use crate::basic::guid::next_guid;
use crate::item::equipment::ItemError;
use crate::item::notify::queue_change;

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct TpsWeapon {
    pub item_id: ItemId,
}

// The pack gives a gun no level, so these go out for every one.
const LEVEL: u32 = 1;
const PROMOTE_LEVEL: u32 = 0;
const REFINEMENT: u32 = 0;

/// `None` for an id the pack lacks.
pub(in crate::item) fn summary(pack: &ResourcePack, weapon: TpsWeapon) -> Option<EquipSummary> {
    let row = pack.weapon().tps_weapons.get(weapon.item_id)?;
    let affixes = row.skill_affix.iter().filter(|affix| **affix != 0);

    Some(EquipSummary {
        item_id: weapon.item_id,
        level: LEVEL,
        promote_level: PROMOTE_LEVEL,
        refinement: REFINEMENT,
        affixes: affixes.map(|affix| (*affix, REFINEMENT)).collect(),
    })
}

/// Puts a gun in the player's bag.
pub(crate) fn grant_tps_weapon(
    world: &mut World,
    player: Entity,
    item_id: ItemId,
) -> Result<Entity, ItemError> {
    let weapon = TpsWeapon { item_id };
    let data = world.resource::<GameData>().0.clone();
    let summary = summary(&data, weapon).ok_or(ItemError::Unknown(item_id))?;
    let guid = next_guid(world, player).ok_or(ItemError::NoGuid)?;
    let entity = spawn_object(world, player, guid)?;
    world.entity_mut(entity).insert((weapon, summary));
    queue_change(world, player, entity);

    Ok(entity)
}

/// The player's guns the pack knows, by guid.
pub(crate) fn tps_weapons(world: &World, player: Entity) -> Vec<Entity> {
    let children = world.get::<Children>(player).into_iter().flatten();
    let mut guns: Vec<Entity> = children
        .copied()
        .filter(|child| world.get::<TpsWeapon>(*child).is_some())
        .filter(|child| world.get::<EquipSummary>(*child).is_some())
        .collect();
    guns.sort_unstable_by_key(|gun| world.get::<ObjectGuid>(*gun).map(|guid| guid.0));

    guns
}

pub(in crate::item) fn detail(world: &World, gun: Entity) -> Option<item::Detail> {
    let summary = world.get::<EquipSummary>(gun)?;
    Some(item::Detail::TpsWeapon(TpsWeaponDetail {
        affix_map: summary.affixes.iter().copied().collect(),
        ..Default::default()
    }))
}
