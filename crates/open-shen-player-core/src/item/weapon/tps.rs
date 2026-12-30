//! The shooter's guns: bag items with a guid and no level, lock or refinement of their own.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{ActionReasonType, Retcode, TpsWeapon as TpsWeaponDetail, item};
use open_shen_resources::{ResourcePack, TpsWeaponRow};
use open_shen_types::{Guid, ItemCount, ItemId};

use crate::avatar::shooter::first_gun;
use crate::basic::guid::next_guid;
use crate::event::{PlayerEventKind, emit_player};
use crate::item::equipment::ItemError;
use crate::item::notify::queue_change;
use crate::item::pay::{Cost, check_cost, pay};

/// A gun or grenade in the bag, with what the player did to it.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct TpsWeapon {
    pub item_id: ItemId,
    /// The unlocked `TpsWeaponAccessoryExcelConfigData` ids, all of them always on.
    pub accessories: Vec<u32>,
    /// Its place among those the shooter carries, `None` in the bag.
    pub carried: Option<u32>,
}

// The pack gives a gun no level, so these go out for every one.
const LEVEL: u32 = 1;
const PROMOTE_LEVEL: u32 = 0;
/// The level of an affix's row, 0 for each one of a gun and its accessories.
const REFINEMENT: u32 = 0;

const SLOT_LIMITS: &str = "CONST_VALUE_TPS_SLOT_WEAR_NUM_LIMIT";

/// How many weapons of each slot the shooter carries, by slot.
#[derive(Debug, Default, PartialEq, Eq)]
struct SlotLimits {
    most: BTreeMap<u32, u32>,
    least: BTreeMap<u32, u32>,
}

impl SlotLimits {
    /// `["1:2;2:1", "1:1"]`: two guns and a grenade at most, one gun at least.
    fn read(pack: &ResourcePack) -> Self {
        let values = pack.item().const_values.get(SLOT_LIMITS);
        let counts = |index: usize| {
            let raw = values.and_then(|values| values.get(index));
            raw.map(|raw| slot_counts(raw)).unwrap_or_default()
        };

        Self { most: counts(0), least: counts(1) }
    }

    fn most(&self, slot: u32) -> u32 {
        self.most.get(&slot).copied().unwrap_or(0)
    }

    fn allow(&self, carried: &BTreeMap<u32, u32>) -> bool {
        let within = carried
            .iter()
            .all(|(slot, count)| *count <= self.most(*slot));
        let enough = self
            .least
            .iter()
            .all(|(slot, least)| carried.get(slot).unwrap_or(&0) >= least);

        within && enough
    }
}

/// `"1:2;2:1"` as 2 of slot 1 and 1 of slot 2.
fn slot_counts(raw: &str) -> BTreeMap<u32, u32> {
    raw.split(';')
        .filter_map(|pair| pair.split_once(':'))
        .filter_map(|(slot, count)| Some((slot.parse().ok()?, count.parse().ok()?)))
        .collect()
}

/// `None` for an id the pack lacks.
pub(in crate::item) fn summary(pack: &ResourcePack, weapon: &TpsWeapon) -> Option<EquipSummary> {
    let row = pack.weapon().tps_weapons.get(weapon.item_id)?;
    let accessories = &pack.weapon().tps_accessories;
    let unlocked = weapon.accessories.iter();
    let parts = unlocked.filter_map(|accessory| accessories.get(*accessory));
    let affixes = parts.flat_map(|accessory| &accessory.skill_affix);

    Some(EquipSummary {
        item_id: weapon.item_id,
        level: LEVEL,
        promote_level: PROMOTE_LEVEL,
        refinement: REFINEMENT,
        affixes: row
            .skill_affix
            .iter()
            .chain(affixes)
            .filter(|affix| **affix != 0)
            .map(|affix| (*affix, REFINEMENT))
            .collect(),
    })
}

/// Puts a gun in the player's bag, and in the shooter's hands when it goes there by itself.
pub(crate) fn grant_tps_weapon(
    world: &mut World,
    player: Entity,
    item_id: ItemId,
) -> Result<Entity, ItemError> {
    let weapon = TpsWeapon { item_id, ..TpsWeapon::default() };
    let data = world.resource::<GameData>().0.clone();
    let summary = summary(&data, &weapon).ok_or(ItemError::Unknown(item_id))?;
    let guid = next_guid(world, player).ok_or(ItemError::NoGuid)?;
    let entity = spawn_object(world, player, guid)?;
    world.entity_mut(entity).insert((weapon, summary));
    carry_new(world, player, entity);
    queue_change(world, player, entity);

    Ok(entity)
}

/// The shooter's first gun always, another only where its row and the slot allow it.
fn carry_new(world: &mut World, player: Entity, gained: Entity) {
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = row_of(world, &data, gained) else {
        return;
    };

    let mut carried = carried_weapons(world, player);
    let in_slot = slots_of(world, &data, &carried)
        .get(&row.slot)
        .copied()
        .unwrap_or(0);
    let has_room = in_slot < SlotLimits::read(&data).most(row.slot);
    let is_first = first_gun(&data) == Some(row.id);
    if !is_first && !(row.is_worn_on_gain && has_room) {
        return;
    }

    carried.push(gained);
    // As the client lists them, the grenade behind the guns.
    carried.sort_by_key(|weapon| row_of(world, &data, *weapon).map_or(0, |row| row.slot));
    carry(world, player, &carried);
}

fn row_of<'a>(world: &World, data: &'a ResourcePack, weapon: Entity) -> Option<&'a TpsWeaponRow> {
    let item_id = world.get::<TpsWeapon>(weapon)?.item_id;
    data.weapon().tps_weapons.get(item_id)
}

/// How many of `weapons` go in each slot.
fn slots_of(world: &World, data: &ResourcePack, weapons: &[Entity]) -> BTreeMap<u32, u32> {
    let mut slots = BTreeMap::new();
    for row in weapons
        .iter()
        .filter_map(|weapon| row_of(world, data, *weapon))
    {
        *slots.entry(row.slot).or_default() += 1;
    }

    slots
}

/// The weapons of a wear request, which names the whole new list.
pub(crate) fn check_carry(
    world: &World,
    player: Entity,
    guids: &[Guid],
) -> Result<Vec<Entity>, Retcode> {
    if guids.is_empty() {
        return Err(Retcode::TPS_WEAPON_WEAR_EMPTY);
    }

    let distinct: BTreeSet<&Guid> = guids.iter().collect();
    if distinct.len() != guids.len() {
        return Err(Retcode::TPS_WEAPON_REPEATED);
    }

    let weapons = guids
        .iter()
        .map(|guid| owned_tps_weapon(world, player, *guid).ok_or(Retcode::ITEM_NOT_EXIST))
        .collect::<Result<Vec<_>, _>>()?;
    let data = world.resource::<GameData>().0.clone();
    if !SlotLimits::read(&data).allow(&slots_of(world, &data, &weapons)) {
        return Err(Retcode::TPS_WEAPON_SLOT_LIMIT_INVALID);
    }

    Ok(weapons)
}

/// Puts `weapons` in the shooter's hands, in this order, and the player's others in the bag.
pub(crate) fn carry(world: &mut World, player: Entity, weapons: &[Entity]) {
    for owned in tps_weapons(world, player) {
        let place = (0..)
            .zip(weapons)
            .find(|(_, weapon)| **weapon == owned)
            .map(|(place, _)| place);
        if let Some(mut weapon) = world.get_mut::<TpsWeapon>(owned)
            && weapon.carried != place
        {
            weapon.carried = place;
        }
    }
}

/// Pays the accessory's material and adds it to the gun.
pub(crate) fn unlock_accessory(
    world: &mut World,
    player: Entity,
    guid: Guid,
    accessory_id: u32,
) -> Result<Entity, Retcode> {
    let entity = owned_tps_weapon(world, player, guid).ok_or(Retcode::ITEM_NOT_EXIST)?;
    let mut weapon = world
        .get::<TpsWeapon>(entity)
        .cloned()
        .ok_or(Retcode::ITEM_NOT_EXIST)?;
    let data = world.resource::<GameData>().0.clone();
    let accessories = &data.weapon().tps_accessories;
    let row = accessories
        .get(accessory_id)
        .filter(|row| row.weapon_id == weapon.item_id)
        .ok_or(Retcode::FAIL)?;
    if weapon.accessories.contains(&accessory_id) {
        return Err(Retcode::FAIL);
    }

    let cost = Cost(vec![ItemCount { item: row.unlock_material, count: 1 }]);
    let reason = ActionReasonType::UNLOCK_TPS_WEAPON_ACCESSORY;
    let token = check_cost(world, player, &cost, reason)?;
    pay(world, token);

    weapon.accessories.push(accessory_id);
    if let Some(summary) = summary(&data, &weapon) {
        world.entity_mut(entity).insert(summary);
    }

    world.entity_mut(entity).insert(weapon);
    queue_change(world, player, entity);
    emit_player(world, player, PlayerEventKind::GunAccessoryUnlocked);

    Ok(entity)
}

/// A gun of `player` the pack knows, by its guid.
fn owned_tps_weapon(world: &World, player: Entity, guid: Guid) -> Option<Entity> {
    let entity = world.get_resource::<GuidIndex>()?.get(guid)?;
    tps_weapons(world, player)
        .contains(&entity)
        .then_some(entity)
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

/// The player's guns and how many accessories each has unlocked.
pub fn gun_accessory_counts(world: &World, player: Entity) -> Vec<(ItemId, usize)> {
    let children = world.get::<Children>(player).into_iter().flatten();
    children
        .filter_map(|child| world.get::<TpsWeapon>(*child))
        .map(|gun| (gun.item_id, gun.accessories.len()))
        .collect()
}

/// Those of `tps_weapons` the shooter carries, in its order.
pub(crate) fn carried_weapons(world: &World, player: Entity) -> Vec<Entity> {
    let place = |weapon: &Entity| world.get::<TpsWeapon>(*weapon)?.carried;
    let mut carried = tps_weapons(world, player);
    carried.retain(|weapon| place(weapon).is_some());
    carried.sort_by_key(place);

    carried
}

pub(in crate::item) fn detail(world: &World, gun: Entity) -> Option<item::Detail> {
    let summary = world.get::<EquipSummary>(gun)?;
    let weapon = world.get::<TpsWeapon>(gun)?;
    Some(item::Detail::TpsWeapon(TpsWeaponDetail {
        accessory_id_list: weapon.accessories.clone(),
        affix_map: summary.affixes.iter().copied().collect(),
        ..Default::default()
    }))
}
