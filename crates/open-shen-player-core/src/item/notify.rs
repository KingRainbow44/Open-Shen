use std::collections::{BTreeMap, BTreeSet};

use bevy_ecs::query::QueryState;
use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    ActionReasonType, CheckAddItemExceedLimitNotify, Equip, Furniture,
    GadgetAutoPickDropInfoNotify, Item, ItemAddHintNotify, ItemHint, Material, PlayerStoreNotify,
    Reliquary as ReliquaryInfo, StoreItemChangeNotify, StoreItemDelNotify, StoreType,
    StoreWeightLimitNotify, Weapon as WeaponInfo, equip, item,
};
use open_shen_resources::ResourcePack;
use open_shen_types::{Guid, ItemId, ItemType};

use super::equipment::{EnhancedAt, EquipLock, Reliquary, Weapon, chosen_props};
use super::grant::ObtainedItem;
use super::relic::{dust, offer};
use super::stacks::{ItemStacks, Stack};
use super::weapon::tps::{self, TpsWeapon};
use super::{ActionReason, BagLimits, ItemClass, classify};
use crate::avatar::shooter;

/// Which bag check refused, where `is_drop` is set only for the loose one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BagCheck {
    Strict,
    Loose,
}

/// Runtime only: what one settle round changed, flushed by `flush_store`.
#[derive(Component, Default)]
pub(crate) struct StoreBatch {
    changed: Vec<StoreChange>,
    deleted: Vec<Guid>,
    hints: Vec<ItemAddHintNotify>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StoreChange {
    Equipment(Entity),
    Stack(ItemId),
}

/// Which stores a bag check found full, with both sets going in one notify.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Exceeded {
    pub items: BTreeSet<ItemId>,
    /// `ItemType` codes.
    pub stores: BTreeSet<u32>,
}

impl Exceeded {
    pub(super) fn store(&mut self, store: ItemType) {
        self.stores.insert(store.code());
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty() && self.stores.is_empty()
    }
}

/// `None` for anything that is not equipment the pack knows.
pub fn item_proto(world: &World, entity: Entity) -> Option<Item> {
    let guid = world.get::<ObjectGuid>(entity)?.0;
    if let Some(gun) = world.get::<TpsWeapon>(entity) {
        return Some(Item {
            item_id: gun.item_id.0,
            guid: guid.0,
            detail: Some(tps::detail(world, entity)?),
            ..Default::default()
        });
    }

    let lock = world.get::<EquipLock>(entity).copied().unwrap_or_default();
    let (item_id, detail) = match world.get::<Weapon>(entity) {
        Some(weapon) => (weapon.item_id, weapon_detail(world, entity, weapon)?),
        None => {
            let relic = world.get::<Reliquary>(entity)?;
            (relic.item_id, reliquary_detail(world, entity, relic)?)
        }
    };

    Some(Item {
        item_id: item_id.0,
        guid: guid.0,
        detail: Some(item::Detail::Equip(Equip {
            is_locked: lock == EquipLock::Locked,
            detail: Some(detail),
            ..Default::default()
        })),
        ..Default::default()
    })
}

fn weapon_detail(world: &World, entity: Entity, weapon: &Weapon) -> Option<equip::Detail> {
    let summary = world.get::<EquipSummary>(entity)?;
    Some(equip::Detail::Weapon(WeaponInfo {
        level: weapon.level,
        exp: weapon.exp,
        promote_level: weapon.promote_level,
        affix_map: summary.affixes.iter().copied().collect(),
        enhanced_point_id_list: world
            .get::<EnhancedAt>(entity)
            .map(EnhancedAt::ids)
            .unwrap_or_default(),
        ..Default::default()
    }))
}

/// `None` for an id the pack lacks, which is kept but never sent.
fn reliquary_detail(world: &World, entity: Entity, relic: &Reliquary) -> Option<equip::Detail> {
    let data = world.resource::<GameData>().0.clone();
    data.item().reliquaries.get(relic.item_id)?;

    Some(equip::Detail::Reliquary(ReliquaryInfo {
        level: relic.level,
        exp: relic.exp,
        main_prop_id: relic.main_prop,
        append_prop_id_list: relic.append_props.clone(),
        purchased_append_prop_id_list: dust::codes(&chosen_props(world, entity)),
        ..Default::default()
    }))
}

fn stack_item(
    world: &World,
    player: Entity,
    item_id: ItemId,
    stack: Stack,
    class: ItemClass,
) -> Option<Item> {
    let detail = match class {
        ItemClass::Material => item::Detail::Material(Material {
            count: stack.count,
            delete_info: super::expire::delete_info(world, player, item_id),
            ..Default::default()
        }),
        ItemClass::Furniture => {
            item::Detail::Furniture(Furniture { count: stack.count, ..Default::default() })
        }
        _ => return None,
    };
    Some(Item {
        item_id: item_id.0,
        guid: stack.guid.0,
        detail: Some(detail),
        ..Default::default()
    })
}

/// `None` once the stack is gone or for a currency, which the client reads from its prop.
fn stack_proto(world: &World, player: Entity, item_id: ItemId) -> Option<Item> {
    let data = world.resource::<GameData>().0.clone();
    let class = classify(&data, item_id)?;
    let stack = world.get::<ItemStacks>(player)?.stack(item_id)?;

    stack_item(world, player, item_id, stack, class)
}

/// Stored items by guid, the rest per id.
pub fn auto_pick_drop_info(
    world: &World,
    player: Entity,
    obtained: &[ObtainedItem],
) -> GadgetAutoPickDropInfoNotify {
    let data = world.resource::<GameData>().0.clone();
    let stacks = world.get::<ItemStacks>(player);
    let mut item_list = Vec::new();
    let mut unstored = BTreeMap::<ItemId, u32>::new();
    for line in obtained {
        let equipment = line
            .guid
            .and_then(|guid| world.resource::<GuidIndex>().get(guid));
        if let Some(entity) = equipment {
            item_list.extend(item_proto(world, entity));
            continue;
        }

        let stored = stacks.and_then(|stacks| stacks.stack(line.item_id));
        let item = classify(&data, line.item_id)
            .zip(stored)
            .and_then(|(class, stack)| {
                let added = Stack { count: line.count, ..stack };
                stack_item(world, player, line.item_id, added, class)
            });

        match item {
            Some(item) => item_list.push(item),
            None => {
                let sum = unstored.entry(line.item_id).or_default();
                *sum = sum.saturating_add(line.count);
            }
        }
    }

    for (item_id, count) in unstored {
        item_list.push(Item {
            item_id: item_id.0,
            detail: Some(item::Detail::Material(Material {
                count,
                ..Default::default()
            })),
            ..Default::default()
        });
    }

    GadgetAutoPickDropInfoNotify { item_list, ..Default::default() }
}

/// The item part of the login burst: store limits, the store, then the artifact crafting state.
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
    dust::send_pending(world, player);
    offer::send_offers(world, player);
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

/// Sent at once, unless the reason hides it.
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

/// The stack's guid, which `ItemStacks` has already forgotten.
pub(super) fn queue_stack_deleted(world: &mut World, player: Entity, guid: Guid) {
    let mut player = world.entity_mut(player);
    let mut batch = player.entry::<StoreBatch>().or_default().into_mut();
    if !batch.deleted.contains(&guid) {
        batch.deleted.push(guid);
    }
}

/// No hint for regen and resin purchases.
///
/// A transform result also joins its id in `item_list`.
pub(super) fn queue_hint(
    world: &mut World,
    player: Entity,
    reason: ActionReasonType,
    quest_id: u32,
    obtained: &[ObtainedItem],
) {
    if reason == ActionReasonType::AUTO_RECOVER || reason == ActionReasonType::BUY_RESIN {
        return;
    }

    let data = world.resource::<GameData>().0.clone();
    let (transformed, kept): (Vec<_>, Vec<_>) = obtained
        .iter()
        .filter(|item| !silently_used(&data, item.item_id))
        .partition(|item| item.by_overflow_transform);
    let mut item_list: Vec<ItemHint> = kept.into_iter().map(item_hint).collect();
    let mut overflow_transformed_item_list = Vec::new();
    for item in transformed {
        let hint = ItemHint { is_new: false, ..item_hint(item) };
        match item_list
            .iter_mut()
            .find(|kept| kept.item_id == hint.item_id)
        {
            Some(kept) => kept.count = kept.count.saturating_add(hint.count),
            None => item_list.push(hint.clone()),
        }
        overflow_transformed_item_list.push(hint);
    }

    if item_list.is_empty() {
        return;
    }

    let hint = ItemAddHintNotify {
        item_list,
        overflow_transformed_item_list,
        quest_id,
        reason: reason.0 as u32,
        ..Default::default()
    };

    let mut player = world.entity_mut(player);
    let mut batch = player.entry::<StoreBatch>().or_default().into_mut();
    batch.hints.push(hint);
}

/// A used-on-gain item is hinted only when its row sets `isForceGetHint`.
fn silently_used(data: &ResourcePack, item_id: ItemId) -> bool {
    let forced = data
        .item()
        .materials
        .get(item_id)
        .is_some_and(|row| row.is_force_get_hint);
    classify(data, item_id) == Some(ItemClass::UsedOnGain) && !forced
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

/// React system, after the prop flush: per player and round a store change, a delete, the hints.
pub(crate) fn flush_store(world: &mut World, batches: &mut QueryState<(Entity, &StoreBatch)>) {
    let players: Vec<Entity> = batches
        .iter(world)
        .filter(|(_, batch)| {
            !batch.changed.is_empty() || !batch.deleted.is_empty() || !batch.hints.is_empty()
        })
        .map(|(player, _)| player)
        .collect();
    for player in players {
        flush_store_for(world, player);
    }
}

/// Sends one player's queued props, store change and hints now.
pub fn flush_item_notifies(world: &mut World, player: Entity) {
    crate::basic::props::flush_prop_notifies(world, player);
    flush_store_for(world, player);
}

fn flush_store_for(world: &mut World, player: Entity) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let Some(mut batch) = world.get_mut::<StoreBatch>(player) else {
        return;
    };

    let StoreBatch { changed, deleted, hints } = std::mem::take(&mut *batch);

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

    if !deleted.is_empty() {
        let deleted = StoreItemDelNotify {
            guid_list: deleted.into_iter().map(|guid| guid.0).collect(),
            store_type: StoreType::PACK,
            ..Default::default()
        };
        send(world, Recipient::Player(uid), deleted);
    }

    for hint in hints {
        send(world, Recipient::Player(uid), hint);
    }
}

/// Walks the store by guid.
fn store_items(world: &World, player: Entity) -> Vec<Item> {
    let mut items: Vec<Item> = world
        .get::<Children>(player)
        .into_iter()
        .flat_map(|children| children.iter())
        .filter(|child| !shooter::hides(world, player, **child))
        .filter_map(|child| item_proto(world, *child))
        .collect();
    let data = world.resource::<GameData>().0.clone();
    if let Some(stacks) = world.get::<ItemStacks>(player) {
        let shown = stacks.iter().filter_map(|(item_id, stack)| {
            stack_item(world, player, item_id, stack, classify(&data, item_id)?)
        });
        items.extend(shown);
    }

    items.sort_unstable_by_key(|item| item.guid);

    items
}

/// The soft limits.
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
    use crate::basic::testing::{
        AQUILA_FAVONIA, BOOK, CHAIR, COSTUME_ITEM, DULL_BLADE, Harness, NAME_CARD_ITEM, ORE, RELIC,
    };
    use crate::item::{EquipInit, grant_equipment};

    const MORA: ItemId = ItemId(202);
    const ADVENTURE_EXP: ItemId = ItemId(102);

    fn grant(harness: &mut Harness, item_id: ItemId) -> Entity {
        let player = harness.player;
        let report = grant_equipment(&mut harness.world, player, item_id, EquipInit::NEW_WEAPON);
        let guid = report.obtained[0].guid.unwrap();
        harness.sent();

        harness.world.resource::<GuidIndex>().get(guid).unwrap()
    }

    #[test]
    fn an_auto_pick_list_carries_equipment_and_stacks_by_guid_and_sums_the_rest_per_id() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let weapon = grant(&mut harness, DULL_BLADE);
        let lines = [
            ItemCount { item: ORE, count: 3 },
            ItemCount { item: MORA, count: 100 },
            ItemCount { item: MORA, count: 50 },
        ];
        let reason = ActionReasonType::DUNGEON_STATUE_DROP.into();
        let mut obtained = super::super::grant(&mut harness.world, player, &lines, reason).obtained;
        let guid = harness.world.get::<ObjectGuid>(weapon).unwrap().0;
        obtained.push(ObtainedItem {
            item_id: DULL_BLADE,
            count: 1,
            guid: Some(guid),
            new: false,
            by_overflow_transform: false,
        });

        let notify = auto_pick_drop_info(&harness.world, player, &obtained);

        let stack_guid = harness
            .world
            .get::<ItemStacks>(player)
            .and_then(|stacks| stacks.stack(ORE))
            .unwrap()
            .guid;
        let counted = |item_id: ItemId, guid: Guid, count| Item {
            item_id: item_id.0,
            guid: guid.0,
            detail: Some(item::Detail::Material(Material {
                count,
                ..Default::default()
            })),
            ..Default::default()
        };

        let blade = item_proto(&harness.world, weapon).unwrap();
        let expected = vec![
            counted(ORE, stack_guid, 3),
            blade,
            counted(MORA, Guid(0), 150),
        ];
        assert_eq!(notify.item_list, expected);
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
            MessageKind::ReliquaryPendingDataNotify,
            MessageKind::ReliquaryOfferPurchaseNotify,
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
    fn the_burst_lists_artifacts_and_furniture_with_their_details() {
        let mut harness = Harness::spawned();
        give(
            &mut harness,
            &[(RELIC, 1), (CHAIR, 2)],
            ActionReasonType::GADGET_INTERACT,
        );
        harness.settle();
        harness.sent();
        let player = harness.player;
        notify_all(&mut harness.world, player);

        let sent = harness.sent();
        let store = PlayerStoreNotify::try_from(sent[1].clone()).unwrap();
        let ids: Vec<_> = store.item_list.iter().map(|item| item.item_id).collect();
        assert_eq!(ids, [RELIC.0, CHAIR.0]);
        let mut relics = harness.world.query::<&super::super::Reliquary>();
        let relic = relics.single(&harness.world).unwrap().clone();
        let Some(item::Detail::Equip(equip)) = &store.item_list[0].detail else {
            panic!("not equipment: {:?}", store.item_list[0]);
        };

        let expected = ReliquaryInfo {
            level: 1,
            main_prop_id: relic.main_prop,
            append_prop_id_list: relic.append_props,
            ..Default::default()
        };

        assert_eq!(equip.detail, Some(equip::Detail::Reliquary(expected)));
        assert!(!equip.is_locked);
        let Some(item::Detail::Furniture(furniture)) = &store.item_list[1].detail else {
            panic!("not furniture: {:?}", store.item_list[1]);
        };

        assert_eq!(furniture.count, 2);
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
            .map(|(item, count)| ItemCount { item: *item, count: *count })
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
    fn a_flushed_grant_sends_its_notifies_at_once_and_leaves_none_for_the_settle() {
        let mut harness = Harness::spawned();
        let reason = ActionReasonType::GATHER;
        give(&mut harness, &[(MORA, 5), (ORE, 1)], reason);
        let player = harness.player;
        flush_item_notifies(&mut harness.world, player);

        let expected = [
            MessageKind::PlayerPropNotify,
            MessageKind::StoreItemChangeNotify,
            MessageKind::ItemAddHintNotify,
        ];
        assert_eq!(kinds(&harness.sent()), expected);
        harness.settle();
        assert_eq!(kinds(&harness.sent()), []);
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

    #[test]
    fn a_used_on_gain_item_is_left_out_of_the_hint_unless_its_row_forces_it() {
        let mut harness = Harness::spawned();
        let list = [(MORA, 5), (COSTUME_ITEM, 1), (BOOK, 1), (NAME_CARD_ITEM, 1)];
        let hint = hint_after(&mut harness, &list);

        let items = [(MORA.0, 5, true), (NAME_CARD_ITEM.0, 1, true)];
        assert_eq!(hinted(&hint.item_list), items);
    }

    #[test]
    fn a_grant_of_only_unhinted_used_on_gain_items_sends_no_hint() {
        let mut harness = Harness::spawned();
        give(
            &mut harness,
            &[(COSTUME_ITEM, 1), (BOOK, 1)],
            ActionReasonType::GADGET_INTERACT,
        );
        harness.settle();

        assert!(!kinds(&harness.sent()).contains(&MessageKind::ItemAddHintNotify));
    }
}
