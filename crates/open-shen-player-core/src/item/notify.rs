use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    Equip, Item, ItemAddHintNotify, ItemHint, PlayerStoreNotify, StoreItemChangeNotify, StoreType,
    StoreWeightLimitNotify, Weapon as WeaponInfo, equip, item,
};

use super::equipment::{EquipLock, Weapon};
use super::grant::ObtainedItem;
use super::{ActionReason, BagLimits};

/// Runtime only: what one settle round changed, flushed by `flush_store`.
#[derive(Component, Default)]
pub(super) struct StoreBatch {
    changed: Vec<Entity>,
    hints: Vec<ItemAddHintNotify>,
}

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
    let limits = weight_limit_notify(world.resource::<BagLimits>());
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

pub(super) fn queue_change(world: &mut World, player: Entity, entity: Entity) {
    let mut player = world.entity_mut(player);
    let mut batch = player.entry::<StoreBatch>().or_default().into_mut();
    if !batch.changed.contains(&entity) {
        batch.changed.push(entity);
    }
}

/// Regen and resin purchases add resin directly in official code, so they show no hint.
pub(super) fn queue_hint(
    world: &mut World,
    player: Entity,
    reason: ActionReason,
    obtained: &[ObtainedItem],
) {
    if reason == ActionReason::AUTO_RECOVER || reason == ActionReason::BUY_RESIN {
        return;
    }
    let item_list = obtained
        .iter()
        .map(|item| ItemHint {
            item_id: item.item_id.0,
            count: item.count,
            is_new: item.new,
            guid: item.guid.map_or(0, |guid| guid.0),
            ..Default::default()
        })
        .collect();
    let hint = ItemAddHintNotify {
        item_list,
        reason: reason.0 as u32,
        ..Default::default()
    };
    let mut player = world.entity_mut(player);
    let mut batch = player.entry::<StoreBatch>().or_default().into_mut();
    batch.hints.push(hint);
}

/// React system, after the prop flush: one store change per player per round, then the hints.
pub(crate) fn flush_store(world: &mut World) {
    let mut batches = world.query::<(&PlayerUid, &mut StoreBatch)>();
    let mut drained = Vec::new();
    for (uid, mut batch) in batches.iter_mut(world) {
        if !batch.changed.is_empty() || !batch.hints.is_empty() {
            drained.push((uid.0, std::mem::take(&mut *batch)));
        }
    }
    for (uid, StoreBatch { changed, hints }) in drained {
        let item_list: Vec<Item> = changed
            .into_iter()
            .filter_map(|entity| item_proto(world, entity))
            .collect();
        if !item_list.is_empty() {
            let change = StoreItemChangeNotify {
                item_list,
                store_type: StoreType::PACK,
                ..Default::default()
            };
            send(world, Recipient::Player(uid), change);
        }
        for hint in hints {
            send(world, Recipient::Player(uid), hint);
        }
    }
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

/// The soft limits, as official `notifyMaxWeight`.
fn weight_limit_notify(limits: &BagLimits) -> StoreWeightLimitNotify {
    StoreWeightLimitNotify {
        store_type: StoreType::PACK,
        weight_limit: limits.weight,
        material_count_limit: limits.material_kinds.soft,
        weapon_count_limit: limits.weapons.soft,
        reliquary_count_limit: limits.relics.soft,
        furniture_count_limit: limits.furniture_kinds.soft,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::PlayerPropNotify;
    use open_shen_proto::{MessageKind, Packet};
    use open_shen_types::{ItemCount, ItemId};

    use super::*;
    use crate::basic::testing::{AQUILA_FAVONIA, DULL_BLADE, Harness};
    use crate::item::{EquipInit, grant_equipment};

    const MORA: ItemId = ItemId(202);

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
        let notify = weight_limit_notify(harness.world.resource::<BagLimits>());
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

    fn give(harness: &mut Harness, list: &[(ItemId, u32)], reason: ActionReason) {
        let items: Vec<_> = list
            .iter()
            .map(|(item, count)| ItemCount {
                item: *item,
                count: *count,
            })
            .collect();
        let player = harness.player;
        crate::item::grant(&mut harness.world, player, &items, reason);
    }

    fn kinds(packets: &[Packet]) -> Vec<MessageKind> {
        packets.iter().map(Packet::kind).collect()
    }

    #[test]
    fn one_settle_round_sends_one_store_change_with_every_item() {
        let mut harness = Harness::spawned();
        let reason = ActionReason::GADGET_INTERACT;
        give(&mut harness, &[(DULL_BLADE, 1)], reason);
        give(
            &mut harness,
            &[(AQUILA_FAVONIA, 1), (DULL_BLADE, 1)],
            reason,
        );
        assert!(harness.sent().is_empty());
        harness.settle();

        let sent = harness.sent();
        let changes: Vec<_> = sent
            .iter()
            .filter(|packet| packet.kind() == MessageKind::StoreItemChangeNotify)
            .map(|packet| StoreItemChangeNotify::try_from(packet.clone()).unwrap())
            .collect();
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].store_type, StoreType::PACK);
        let ids: Vec<_> = changes[0]
            .item_list
            .iter()
            .map(|item| item.item_id)
            .collect();
        assert_eq!(ids, [DULL_BLADE.0, AQUILA_FAVONIA.0, DULL_BLADE.0]);
    }

    #[test]
    fn currency_props_precede_the_store_change_and_the_hint() {
        let mut harness = Harness::spawned();
        let reason = ActionReason::GADGET_INTERACT;
        give(&mut harness, &[(MORA, 120), (DULL_BLADE, 1)], reason);
        harness.settle();

        let sent = harness.sent();
        let expected = [
            MessageKind::PlayerPropNotify,
            MessageKind::StoreItemChangeNotify,
            MessageKind::ItemAddHintNotify,
        ];
        assert_eq!(kinds(&sent), expected);
        let props = PlayerPropNotify::try_from(sent[0].clone()).unwrap();
        assert_eq!(props.prop_map[&10016].val, 120);
        let hint = ItemAddHintNotify::try_from(sent[2].clone()).unwrap();
        assert_eq!(hint.reason, reason.0 as u32);
        let hints: Vec<_> = hint
            .item_list
            .iter()
            .map(|hint| (hint.item_id, hint.count, hint.is_new, hint.guid != 0))
            .collect();
        assert_eq!(
            hints,
            [(MORA.0, 120, true, false), (DULL_BLADE.0, 1, true, true)]
        );
    }

    #[test]
    fn each_grant_sends_its_own_hint() {
        let mut harness = Harness::spawned();
        give(&mut harness, &[(MORA, 1)], ActionReason::GADGET_INTERACT);
        give(&mut harness, &[(MORA, 2)], ActionReason::QUEST_REWARD);
        harness.settle();

        let hints: Vec<_> = harness
            .sent()
            .into_iter()
            .filter(|packet| packet.kind() == MessageKind::ItemAddHintNotify)
            .map(|packet| ItemAddHintNotify::try_from(packet).unwrap().reason)
            .collect();
        let reasons = [ActionReason::GADGET_INTERACT, ActionReason::QUEST_REWARD];
        assert_eq!(hints, reasons.map(|reason| reason.0 as u32));
    }

    #[test]
    fn auto_recover_grants_send_no_hint() {
        let mut harness = Harness::spawned();
        give(
            &mut harness,
            &[(ItemId(106), 1)],
            ActionReason::AUTO_RECOVER,
        );
        give(&mut harness, &[(ItemId(106), 60)], ActionReason::BUY_RESIN);
        harness.settle();

        assert_eq!(kinds(&harness.sent()), [MessageKind::PlayerPropNotify]);
    }
}
