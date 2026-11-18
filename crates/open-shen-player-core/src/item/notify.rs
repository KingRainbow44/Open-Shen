use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    Equip, Item, PlayerStoreNotify, StoreItemChangeNotify, StoreType, StoreWeightLimitNotify,
    Weapon as WeaponInfo, equip, item,
};
use open_shen_resources::ConstValues;

use super::equipment::{EquipLock, Weapon};

/// Value 0 of each is the soft limit the bag screen shows.
const MATERIAL_LIMIT: &str = "CONST_VALUE_MATERIAL_ITEM_LIMIT";
const WEAPON_LIMIT: &str = "CONST_VALUE_WEAPON_ITEM_LIMIT";
const RELIQUARY_LIMIT: &str = "CONST_VALUE_RELIQUARY_ITEM_LIMIT";
const FURNITURE_LIMIT: &str = "CONST_VALUE_FURNITURE_ITEM_LIMIT";
const PACK_MAX_WEIGHT: &str = "CONST_VALUE_PACK_MAX_WEIGHT";

/// `None` for anything that is not a weapon the pack knows.
pub fn item_proto(world: &World, entity: Entity) -> Option<Item> {
    let weapon = world.get::<Weapon>(entity)?;
    let summary = world.get::<EquipSummary>(entity)?;
    let guid = world.get::<ObjectGuid>(entity)?.0;
    let lock = world.get::<EquipLock>(entity).copied().unwrap_or_default();
    let info = WeaponInfo {
        level: weapon.level,
        exp: weapon.exp,
        promote_level: weapon.promote_level,
        affix_map: summary.affixes.iter().copied().collect(),
        ..Default::default()
    };
    Some(Item {
        item_id: weapon.item_id.0,
        guid: guid.0,
        detail: Some(item::Detail::Equip(Equip {
            is_locked: lock == EquipLock::Locked,
            detail: Some(equip::Detail::Weapon(info)),
            ..Default::default()
        })),
        ..Default::default()
    })
}

/// The item part of the login burst: `StoreWeightLimitNotify`, then `PlayerStoreNotify`.
pub fn notify_all(world: &mut World, player: Entity) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let limits = weight_limit_notify(&data.item().const_values);
    let store = PlayerStoreNotify {
        item_list: store_items(world, player),
        store_type: StoreType::PACK,
        weight_limit: limits.weight_limit,
        ..Default::default()
    };
    send(world, Recipient::Player(uid), limits);
    send(world, Recipient::Player(uid), store);
}

pub(super) fn send_store_change(world: &mut World, player: Entity, entity: Entity) {
    let (Some(uid), Some(item)) = (
        world.get::<PlayerUid>(player).map(|uid| uid.0),
        item_proto(world, entity),
    ) else {
        return;
    };
    let change = StoreItemChangeNotify {
        item_list: vec![item],
        store_type: StoreType::PACK,
        ..Default::default()
    };
    send(world, Recipient::Player(uid), change);
}

/// Official `notifyAllItem` walks the store by guid.
fn store_items(world: &World, player: Entity) -> Vec<Item> {
    let mut items: Vec<Item> = world
        .get::<Children>(player)
        .into_iter()
        .flat_map(|children| children.iter())
        .filter_map(|child| item_proto(world, *child))
        .collect();
    items.sort_unstable_by_key(|item| item.guid);
    items
}

fn weight_limit_notify(consts: &ConstValues) -> StoreWeightLimitNotify {
    let soft = |name| consts.u32(name).unwrap_or_default();
    StoreWeightLimitNotify {
        store_type: StoreType::PACK,
        weight_limit: soft(PACK_MAX_WEIGHT),
        material_count_limit: soft(MATERIAL_LIMIT),
        weapon_count_limit: soft(WEAPON_LIMIT),
        reliquary_count_limit: soft(RELIQUARY_LIMIT),
        furniture_count_limit: soft(FURNITURE_LIMIT),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::MessageKind;

    use super::*;
    use crate::basic::testing::{AQUILA_FAVONIA, DULL_BLADE, Harness};
    use crate::item::{EquipInit, grant_equipment};

    fn grant(harness: &mut Harness, item_id: open_shen_types::ItemId) -> Entity {
        let player = harness.player;
        let report = grant_equipment(&mut harness.world, player, item_id, EquipInit::NEW_WEAPON);
        let guid = report.obtained[0].guid.unwrap();
        harness.sent();
        harness.world.resource::<GuidIndex>().get(guid).unwrap()
    }

    #[test]
    fn item_proto_affix_map_maps_each_skill_affix_to_the_refinement() {
        let mut harness = Harness::spawned();
        let entity = grant(&mut harness, AQUILA_FAVONIA);
        let item = item_proto(&harness.world, entity).unwrap();
        assert_eq!(item.item_id, AQUILA_FAVONIA.0);
        let Some(item::Detail::Equip(equip)) = item.detail else {
            panic!("not equipment: {item:?}");
        };
        assert!(equip.is_locked);
        let Some(equip::Detail::Weapon(weapon)) = equip.detail else {
            panic!("not a weapon: {equip:?}");
        };
        assert_eq!((weapon.level, weapon.exp, weapon.promote_level), (1, 0, 0));
        let affixes: Vec<_> = weapon.affix_map.into_iter().collect();
        assert_eq!(affixes, [(111_501, 0)]);
        assert_eq!(item_proto(&harness.world, harness.player), None);
    }

    #[test]
    fn the_burst_sends_the_store_limits_then_every_weapon_in_guid_order() {
        let mut harness = Harness::spawned();
        let first = grant(&mut harness, DULL_BLADE);
        let second = grant(&mut harness, AQUILA_FAVONIA);
        let player = harness.player;
        notify_all(&mut harness.world, player);

        let sent = harness.sent();
        let kinds: Vec<_> = sent.iter().map(|packet| packet.kind()).collect();
        let expected = [
            MessageKind::StoreWeightLimitNotify,
            MessageKind::PlayerStoreNotify,
        ];
        assert_eq!(kinds, expected);
        let store = PlayerStoreNotify::try_from(sent[1].clone()).unwrap();
        assert_eq!(store.store_type, StoreType::PACK);
        assert_eq!(store.weight_limit, 30_000);
        let guids: Vec<_> = store.item_list.iter().map(|item| item.guid).collect();
        let world = &harness.world;
        let guid = |entity| world.get::<ObjectGuid>(entity).unwrap().0.0;
        assert_eq!(guids, [guid(first), guid(second)]);
    }

    #[test]
    fn store_limits_are_the_soft_limits_and_the_pack_weight() {
        let harness = Harness::spawned();
        let data = harness.world.resource::<GameData>().0.clone();
        let notify = weight_limit_notify(&data.item().const_values);
        let limits = (
            notify.material_count_limit,
            notify.weapon_count_limit,
            notify.reliquary_count_limit,
            notify.furniture_count_limit,
            notify.weight_limit,
        );
        assert_eq!(limits, (2600, 2000, 2700, 2600, 30_000));
        assert_eq!(notify.store_type, StoreType::PACK);
    }
}
