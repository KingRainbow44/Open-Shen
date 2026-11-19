use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    ActionReasonType, CheckAddItemExceedLimitNotify, Equip, Item, ItemAddHintNotify, ItemHint,
    Material, PlayerStoreNotify, StoreItemChangeNotify, StoreType, StoreWeightLimitNotify,
    Weapon as WeaponInfo, equip, item,
};
use open_shen_types::{ItemId, ItemType};

use super::equipment::{EquipLock, Weapon};
use super::grant::ObtainedItem;
use super::stacks::{ItemStacks, Stack};
use super::{ActionReason, BagLimits, ItemClass, classify};

/// Which bag check refused; official sets `is_drop` only for the loose one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BagCheck {
    Strict,
    Loose,
}

/// Runtime only: what one settle round changed, flushed by `flush_store`.
#[derive(Component, Default)]
pub(super) struct StoreBatch {
    changed: Vec<StoreChange>,
    hints: Vec<ItemAddHintNotify>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StoreChange {
    Equipment(Entity),
    Stack(ItemId),
}

/// Which stores a bag check found full; official sends both sets in one notify.
#[derive(Debug, Default)]
pub(super) struct Exceeded {
    pub(super) items: BTreeSet<ItemId>,
    pub(super) stores: BTreeSet<u32>,
}

impl Exceeded {
    pub(super) fn store(&mut self, store: ItemType) {
        self.stores.insert(store.code());
    }

    pub(super) fn is_empty(&self) -> bool {
        self.items.is_empty() && self.stores.is_empty()
    }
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

fn material_proto(item_id: ItemId, stack: Stack) -> Item {
    Item {
        item_id: item_id.0,
        guid: stack.guid.0,
        detail: Some(item::Detail::Material(Material {
            count: stack.count,
            ..Default::default()
        })),
        ..Default::default()
    }
}

/// `None` once the stack is gone or for a currency, which the client reads from its prop.
fn stack_proto(world: &World, player: Entity, item_id: ItemId) -> Option<Item> {
    let data = world.resource::<GameData>().0.clone();
    if classify(&data, item_id) != Some(ItemClass::Material) {
        return None;
    }
    let stack = world.get::<ItemStacks>(player)?.stack(item_id)?;
    Some(material_proto(item_id, stack))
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

/// Official `tryNotifyCheckAddItemExceedLimitNotify`: sent at once, unless the reason hides it.
pub(super) fn send_exceed_limit(
    world: &mut World,
    player: Entity,
    reason: ActionReason,
    check: BagCheck,
    exceeded: &Exceeded,
) {
    if !reason.is_show_check_add_item_exceed_limit_notify || exceeded.is_empty() {
        return;
    }
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    let notify = CheckAddItemExceedLimitNotify {
        exceeded_item_list: exceeded.items.iter().map(|item| item.0).collect(),
        exceeded_item_type_list: exceeded.stores.iter().copied().collect(),
        is_drop: check == BagCheck::Loose,
        msg_type: reason.item_exceed_msg_type,
        reason: reason.reason_type.0 as u32,
        ..Default::default()
    };
    send(world, Recipient::Player(uid), notify);
}

pub(super) fn queue_change(world: &mut World, player: Entity, entity: Entity) {
    let mut player = world.entity_mut(player);
    let mut batch = player.entry::<StoreBatch>().or_default().into_mut();
    let change = StoreChange::Equipment(entity);
    if !batch.changed.contains(&change) {
        batch.changed.push(change);
    }
}

pub(super) fn queue_stack_change(world: &mut World, player: Entity, item_id: ItemId) {
    let mut player = world.entity_mut(player);
    let mut batch = player.entry::<StoreBatch>().or_default().into_mut();
    let change = StoreChange::Stack(item_id);
    if !batch.changed.contains(&change) {
        batch.changed.push(change);
    }
}

/// No hint for regen and resin purchases; a transform result also joins its id in `item_list`.
pub(super) fn queue_hint(
    world: &mut World,
    player: Entity,
    reason: ActionReasonType,
    obtained: &[ObtainedItem],
) {
    if reason == ActionReasonType::AUTO_RECOVER || reason == ActionReasonType::BUY_RESIN {
        return;
    }
    let (transformed, kept): (Vec<_>, Vec<_>) =
        obtained.iter().partition(|item| item.by_overflow_transform);
    let mut item_list: Vec<ItemHint> = kept.into_iter().map(item_hint).collect();
    let mut overflow_transformed_item_list = Vec::new();
    for item in transformed {
        let hint = ItemHint {
            is_new: false,
            ..item_hint(item)
        };
        match item_list
            .iter_mut()
            .find(|kept| kept.item_id == hint.item_id)
        {
            Some(kept) => kept.count = kept.count.saturating_add(hint.count),
            None => item_list.push(hint.clone()),
        }
        overflow_transformed_item_list.push(hint);
    }
    let hint = ItemAddHintNotify {
        item_list,
        overflow_transformed_item_list,
        reason: reason.0 as u32,
        ..Default::default()
    };
    let mut player = world.entity_mut(player);
    let mut batch = player.entry::<StoreBatch>().or_default().into_mut();
    batch.hints.push(hint);
}

fn item_hint(item: &ObtainedItem) -> ItemHint {
    ItemHint {
        item_id: item.item_id.0,
        count: item.count,
        is_new: item.new,
        guid: item.guid.map_or(0, |guid| guid.0),
        ..Default::default()
    }
}

/// React system, after the prop flush: one store change per player per round, then the hints.
pub(crate) fn flush_store(world: &mut World) {
    let mut batches = world.query::<(Entity, &PlayerUid, &mut StoreBatch)>();
    let mut drained = Vec::new();
    for (player, uid, mut batch) in batches.iter_mut(world) {
        if !batch.changed.is_empty() || !batch.hints.is_empty() {
            drained.push((player, uid.0, std::mem::take(&mut *batch)));
        }
    }
    for (player, uid, StoreBatch { changed, hints }) in drained {
        let item_list: Vec<Item> = changed
            .into_iter()
            .filter_map(|change| match change {
                StoreChange::Equipment(entity) => item_proto(world, entity),
                StoreChange::Stack(item_id) => stack_proto(world, player, item_id),
            })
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
    let data = world.resource::<GameData>().0.clone();
    if let Some(stacks) = world.get::<ItemStacks>(player) {
        let materials = stacks
            .iter()
            .filter(|(item_id, _)| classify(&data, *item_id) == Some(ItemClass::Material));
        items.extend(materials.map(|(item_id, stack)| material_proto(item_id, stack)));
    }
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
    use crate::basic::props::{PlayerProp, set_prop};
    use crate::basic::testing::{AQUILA_FAVONIA, DULL_BLADE, Harness, ORE};
    use crate::item::{EquipInit, grant_equipment};

    const MORA: ItemId = ItemId(202);
    const ADVENTURE_EXP: ItemId = ItemId(102);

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
    fn the_burst_lists_material_stacks_with_the_weapons_and_no_currency() {
        let mut harness = Harness::spawned();
        let weapon = grant(&mut harness, DULL_BLADE);
        give(
            &mut harness,
            &[(ORE, 7), (MORA, 100)],
            ActionReasonType::GADGET_INTERACT,
        );
        harness.sent();
        let player = harness.player;
        notify_all(&mut harness.world, player);

        let sent = harness.sent();
        let store = PlayerStoreNotify::try_from(sent[1].clone()).unwrap();
        let world = &harness.world;
        let ore_guid = world
            .get::<super::super::ItemStacks>(player)
            .unwrap()
            .stack(ORE)
            .unwrap()
            .guid;
        let listed: Vec<_> = store
            .item_list
            .iter()
            .map(|item| (item.item_id, item.guid))
            .collect();
        let weapon_guid = world.get::<ObjectGuid>(weapon).unwrap().0.0;
        assert_eq!(listed, [(DULL_BLADE.0, weapon_guid), (ORE.0, ore_guid.0)]);
        let Some(item::Detail::Material(material)) = &store.item_list[1].detail else {
            panic!("not a material: {:?}", store.item_list[1]);
        };
        assert_eq!(material.count, 7);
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

    fn give(harness: &mut Harness, list: &[(ItemId, u32)], reason: ActionReasonType) {
        let items: Vec<_> = list
            .iter()
            .map(|(item, count)| ItemCount {
                item: *item,
                count: *count,
            })
            .collect();
        let player = harness.player;
        crate::item::grant(&mut harness.world, player, &items, reason.into());
    }

    fn kinds(packets: &[Packet]) -> Vec<MessageKind> {
        packets.iter().map(Packet::kind).collect()
    }

    #[test]
    fn one_settle_round_sends_one_store_change_with_every_item() {
        let mut harness = Harness::spawned();
        let reason = ActionReasonType::GADGET_INTERACT;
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
        let reason = ActionReasonType::GADGET_INTERACT;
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
        give(
            &mut harness,
            &[(MORA, 1)],
            ActionReasonType::GADGET_INTERACT,
        );
        give(&mut harness, &[(MORA, 2)], ActionReasonType::QUEST_REWARD);
        harness.settle();

        let hints: Vec<_> = harness
            .sent()
            .into_iter()
            .filter(|packet| packet.kind() == MessageKind::ItemAddHintNotify)
            .map(|packet| ItemAddHintNotify::try_from(packet).unwrap().reason)
            .collect();
        let reasons = [
            ActionReasonType::GADGET_INTERACT,
            ActionReasonType::QUEST_REWARD,
        ];
        assert_eq!(hints, reasons.map(|reason| reason.0 as u32));
    }

    fn hint_after(harness: &mut Harness, list: &[(ItemId, u32)]) -> ItemAddHintNotify {
        let player = harness.player;
        set_prop(&mut harness.world, player, PlayerProp::PlayerLevel, 60);
        harness.settle();
        harness.sent();
        give(harness, list, ActionReasonType::GADGET_INTERACT);
        harness.settle();
        let hint = harness
            .sent()
            .into_iter()
            .find(|packet| packet.kind() == MessageKind::ItemAddHintNotify)
            .unwrap();
        ItemAddHintNotify::try_from(hint).unwrap()
    }

    fn hinted(hints: &[ItemHint]) -> Vec<(u32, u32, bool)> {
        hints
            .iter()
            .map(|hint| (hint.item_id, hint.count, hint.is_new))
            .collect()
    }

    #[test]
    fn an_overflow_transform_is_hinted_apart_and_merged_into_the_item_list() {
        let mut harness = Harness::spawned();
        let batch = [(MORA, 5), (ADVENTURE_EXP, 100), (DULL_BLADE, 1)];
        let hint = hint_after(&mut harness, &batch);
        let items = [(MORA.0, 1_005, true), (DULL_BLADE.0, 1, true)];
        assert_eq!(hinted(&hint.item_list), items);
        let transformed = [(MORA.0, 1_000, false)];
        assert_eq!(hinted(&hint.overflow_transformed_item_list), transformed);
    }

    #[test]
    fn a_transformed_item_alone_is_appended_to_the_item_list_as_not_new() {
        let mut harness = Harness::spawned();
        let hint = hint_after(&mut harness, &[(ADVENTURE_EXP, 100)]);
        let transformed = [(MORA.0, 1_000, false)];
        assert_eq!(hinted(&hint.item_list), transformed);
        assert_eq!(hinted(&hint.overflow_transformed_item_list), transformed);
    }

    #[test]
    fn auto_recover_grants_send_no_hint() {
        let mut harness = Harness::spawned();
        give(
            &mut harness,
            &[(ItemId(106), 1)],
            ActionReasonType::AUTO_RECOVER,
        );
        give(
            &mut harness,
            &[(ItemId(106), 60)],
            ActionReasonType::BUY_RESIN,
        );
        harness.settle();

        let each_grant = [
            MessageKind::PlayerPropNotify,
            MessageKind::ResinChangeNotify,
        ];
        assert_eq!(kinds(&harness.sent()), each_grant.repeat(2));
    }
}
