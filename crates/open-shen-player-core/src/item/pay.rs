use open_shen_ecs::prelude::*;
use open_shen_proto::game::{ActionReasonType, Retcode};
use open_shen_resources::ResourcePack;
use open_shen_types::{Guid, ItemCount, ItemId};
use tracing::error;

use super::grant::merge;
use super::notify::{queue_stack_change, queue_stack_deleted};
use super::stacks::{ActivityCoins, CurrencyDebt, ItemStacks, Stack, count};
use super::{
    AppliedVirtual, Currency, EquipLock, ItemClass, Reliquary, RoguelikeCoin, Weapon, classify,
};
use crate::basic::props::queue_currency_notify;
use crate::basic::resin;
use crate::event::{PlayerEventKind, emit_player};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cost(pub Vec<ItemCount>);

/// Built only by the check functions, so `pay` needs no second validation.
#[derive(Debug)]
pub struct CostToken {
    player: Entity,
    lines: Vec<ItemCount>,
    equipment: Vec<Entity>,
    reason: ActionReasonType,
}

impl CostToken {
    pub(super) fn player(&self) -> Entity {
        self.player
    }

    /// Both costs in one payment.
    ///
    /// Each was checked on its own, so they must not overlap.
    pub fn and(mut self, other: CostToken) -> CostToken {
        self.lines.extend(other.lines);
        self.equipment.extend(other.equipment);

        self
    }
}

/// Checks and pays item 122, installed by feature-activity.
#[derive(Resource, Clone, Copy)]
pub struct SlabTokenSpend {
    pub check: fn(&World, Entity, u32) -> Result<(), Retcode>,
    pub pay: fn(&mut World, Entity, u32),
}

/// Checks and pays items 109 and 110.
#[derive(Resource, Clone, Copy)]
pub struct AsterCurrencySpend {
    pub check: fn(&World, Entity, ItemId, u32) -> Result<(), Retcode>,
    pub pay: fn(&mut World, Entity, ItemId, u32),
}

/// Checks and pays the roguelike coins, items 132 to 134.
#[derive(Resource, Clone, Copy)]
pub struct RoguelikeCoinSpend {
    pub check: fn(&World, Entity, RoguelikeCoin, u32) -> Result<(), Retcode>,
    pub pay: fn(&mut World, Entity, RoguelikeCoin, u32),
}

/// Weapons or artifacts fed or consumed: each owned, unlocked, not worn and named once.
pub fn check_equipment_cost(
    world: &World,
    player: Entity,
    guids: &[Guid],
    reason: ActionReasonType,
) -> Result<CostToken, Retcode> {
    let mut equipment = Vec::with_capacity(guids.len());
    for &guid in guids {
        let entity = owned_equipment(world, player, guid).ok_or(Retcode::ITEM_NOT_EXIST)?;
        if equipment.contains(&entity) {
            return Err(Retcode::ITEM_INVALID_USE_COUNT);
        }

        if world.get::<EquipLock>(entity) == Some(&EquipLock::Locked) {
            return Err(Retcode::EQUIP_IS_LOCKED);
        }

        // The equip consume check's 653 becomes -1.
        if world.get::<EquippedBy>(entity).is_some() {
            return Err(Retcode::FAIL);
        }

        equipment.push(entity);
    }

    Ok(CostToken { player, lines: Vec::new(), equipment, reason })
}

/// A weapon or artifact of `player` the pack knows, so one it still shows.
pub(crate) fn owned_equipment(world: &World, player: Entity, guid: Guid) -> Option<Entity> {
    let entity = world.get_resource::<GuidIndex>()?.get(guid)?;
    let owned = world
        .get::<ChildOf>(entity)
        .is_some_and(|parent| parent.parent() == player);
    let equipment =
        world.get::<Weapon>(entity).is_some() || world.get::<Reliquary>(entity).is_some();
    let known = world.get::<EquipSummary>(entity).is_some();

    (owned && equipment && known).then_some(entity)
}

/// Equal ids summed first.
///
/// Currencies, materials, activity coins and kinds' installed spends pay.
pub fn check_cost(
    world: &World,
    player: Entity,
    cost: &Cost,
    reason: ActionReasonType,
) -> Result<CostToken, Retcode> {
    // A zero count fails instead of being skipped.
    if cost.0.iter().any(|line| line.count == 0) {
        return Err(Retcode::FAIL);
    }

    let data = world.resource::<GameData>().0.clone();
    let (lines, past_u32) = merge(&cost.0);
    if !past_u32.is_empty() {
        return Err(Retcode::FAIL);
    }

    for line in &lines {
        let held = count(world, player, line.item);
        match classify(&data, line.item) {
            Some(ItemClass::Applied(AppliedVirtual::SlabToken)) => {
                let spend = world
                    .get_resource::<SlabTokenSpend>()
                    .ok_or(Retcode::FAIL)?;
                (spend.check)(world, player, line.count)?;
            }
            Some(ItemClass::Applied(AppliedVirtual::AsterCredit | AppliedVirtual::AsterToken)) => {
                let spend = world
                    .get_resource::<AsterCurrencySpend>()
                    .ok_or(Retcode::FAIL)?;
                (spend.check)(world, player, line.item, line.count)?;
            }
            Some(ItemClass::Applied(AppliedVirtual::RoguelikeCoin(coin))) => {
                let spend = world
                    .get_resource::<RoguelikeCoinSpend>()
                    .ok_or(Retcode::FAIL)?;
                (spend.check)(world, player, coin, line.count)?;
            }
            Some(ItemClass::Applied(AppliedVirtual::ActivityCoin(_))) if held < line.count => {
                return Err(Retcode::ITEM_COUNT_NOT_ENOUGH);
            }
            Some(ItemClass::Applied(AppliedVirtual::ActivityCoin(_))) => {}
            Some(ItemClass::Currency(currency)) => {
                // Any debt is refused, whatever count is held.
                let debt = world
                    .get::<CurrencyDebt>(player)
                    .map_or(0, |debt| debt.get(currency));
                if debt > 0 || held < line.count {
                    return Err(currency.not_enough());
                }
            }
            Some(ItemClass::Material) if held < line.count => {
                return Err(Retcode::ITEM_COUNT_NOT_ENOUGH);
            }
            Some(ItemClass::Material) => {}
            _ => return Err(Retcode::FAIL),
        }
    }

    Ok(CostToken { player, lines, equipment: Vec::new(), reason })
}

/// Nothing may take the items after the check, so a shortfall is a bug: it saturates and logs.
pub fn pay(world: &mut World, token: CostToken) {
    let CostToken { player, lines, equipment, reason } = token;
    let data = world.resource::<GameData>().0.clone();
    let mut taken: Vec<ItemCount> = lines
        .iter()
        .filter_map(|line| pay_line(world, player, &data, line))
        .collect();
    taken.extend(
        equipment
            .into_iter()
            .filter_map(|entity| pay_equipment(world, player, entity)),
    );

    if taken.is_empty() {
        return;
    }

    emit_player(
        world,
        player,
        PlayerEventKind::ItemsLost { items: taken, reason },
    );
}

/// What was taken for one line, `None` when the player holds none of it.
fn pay_line(
    world: &mut World,
    player: Entity,
    data: &ResourcePack,
    line: &ItemCount,
) -> Option<ItemCount> {
    if pay_applied(world, player, classify(data, line.item), line) {
        return Some(*line);
    }

    if ActivityCoins::holds(line.item) {
        take_activity_coins(world, player, *line);
        return Some(*line);
    }

    take_from_stack(world, player, data, line)
}

/// Pays a line a feature spends through its installed hook, false for any other line.
fn pay_applied(
    world: &mut World,
    player: Entity,
    class: Option<ItemClass>,
    line: &ItemCount,
) -> bool {
    match class {
        Some(ItemClass::Applied(AppliedVirtual::SlabToken)) => {
            let spend = world.get_resource::<SlabTokenSpend>().copied();
            match spend {
                Some(spend) => (spend.pay)(world, player, line.count),
                None => error!("paid {} slab tokens with no spend installed", line.count),
            }
        }
        Some(ItemClass::Applied(AppliedVirtual::AsterCredit | AppliedVirtual::AsterToken)) => {
            let spend = world.get_resource::<AsterCurrencySpend>().copied();
            match spend {
                Some(spend) => (spend.pay)(world, player, line.item, line.count),
                None => error!(
                    "paid {} of item {} with no spend installed",
                    line.count, line.item
                ),
            }
        }
        Some(ItemClass::Applied(AppliedVirtual::RoguelikeCoin(coin))) => {
            let spend = world.get_resource::<RoguelikeCoinSpend>().copied();
            match spend {
                Some(spend) => (spend.pay)(world, player, coin, line.count),
                None => error!(
                    "paid {} of roguelike coin {} with no spend installed",
                    line.count, line.item
                ),
            }
        }
        _ => return false,
    }

    true
}

fn take_from_stack(
    world: &mut World,
    player: Entity,
    data: &ResourcePack,
    line: &ItemCount,
) -> Option<ItemCount> {
    let Some(stack) = world
        .get::<ItemStacks>(player)
        .and_then(|stacks| stacks.stack(line.item))
    else {
        error!(
            "paid {} of item {} the player does not hold",
            line.count, line.item
        );
        return None;
    };

    if stack.count < line.count {
        error!(
            "paid {} of item {} with only {} held",
            line.count, line.item, stack.count
        );
    }

    let count = stack.count.min(line.count);
    let left = Stack { count: stack.count - count, ..stack };
    let mut entity = world.entity_mut(player);
    let mut stacks = entity.entry::<ItemStacks>().or_default().into_mut();
    stacks.set(line.item, left);
    match classify(data, line.item) {
        Some(ItemClass::Currency(currency)) => {
            queue_currency_notify(world, player, currency.prop(), i64::from(stack.count));
            if currency == Currency::Resin {
                resin::on_changed(world, player);
            }
        }
        Some(ItemClass::Material) if left.count == 0 => {
            super::expire::take_batches(world, player, line.item, count);
            queue_stack_deleted(world, player, stack.guid);
        }
        Some(ItemClass::Material) => {
            super::expire::take_batches(world, player, line.item, count);
            queue_stack_change(world, player, line.item);
        }
        _ => {}
    }

    Some(ItemCount { item: line.item, count })
}

fn pay_equipment(world: &mut World, player: Entity, entity: Entity) -> Option<ItemCount> {
    let item_id = world
        .get::<Weapon>(entity)
        .map(|weapon| weapon.item_id)
        .or_else(|| world.get::<Reliquary>(entity).map(|relic| relic.item_id));
    let (Some(item), Some(guid)) = (item_id, world.get::<ObjectGuid>(entity).map(|id| id.0)) else {
        error!("paid equipment {entity} that no longer exists");
        return None;
    };

    queue_stack_deleted(world, player, guid);
    world.despawn(entity);

    Some(ItemCount { item, count: 1 })
}

fn take_activity_coins(world: &mut World, player: Entity, line: ItemCount) {
    let mut entity = world.entity_mut(player);
    let mut coins = entity.entry::<ActivityCoins>().or_default().into_mut();
    let held = coins.get(line.item);
    if held < line.count {
        error!("paid {} of item {} with {held} held", line.count, line.item);
    }

    coins.0.insert(line.item, held.saturating_sub(line.count));
}

#[cfg(test)]
mod tests {
    use open_shen_types::ItemId;

    use open_shen_proto::MessageKind;
    use open_shen_proto::game::{StoreItemChangeNotify, StoreItemDelNotify, item};

    use super::*;
    use crate::basic::testing::{CHAIR, DULL_BLADE, Harness, ORE, RELIC};
    use crate::event::PlayerEventKind;
    use crate::item::{Currency, EquipInit, count, grant, grant_equipment};

    const MORA: ItemId = ItemId(202);
    const PRIMOGEM: ItemId = ItemId(201);

    fn cost(list: &[(ItemId, u32)]) -> Cost {
        Cost(
            list.iter()
                .map(|(item, count)| ItemCount { item: *item, count: *count })
                .collect(),
        )
    }

    fn funded(list: &[(ItemId, u32)]) -> Harness {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let reason = ActionReasonType::GADGET_INTERACT;
        grant(&mut harness.world, player, &cost(list).0, reason.into());
        harness.settle();
        harness.sent();

        harness
    }

    fn check(harness: &Harness, list: &[(ItemId, u32)]) -> Result<CostToken, Retcode> {
        let reason = ActionReasonType::NONE;
        check_cost(&harness.world, harness.player, &cost(list), reason)
    }

    #[derive(Resource)]
    struct HeldTokens(u32);

    #[test]
    fn aster_credit_is_checked_and_paid_through_the_installed_spend() {
        let mut harness = Harness::spawned();
        let credit = AppliedVirtual::AsterCredit.item_id();
        let uninstalled = check(&harness, &[(credit, 1)]).map(|_| ());
        harness.world.insert_resource(HeldTokens(5));
        harness.world.insert_resource(AsterCurrencySpend {
            check: |world, _, _, count| {
                let held = world.resource::<HeldTokens>().0;
                (held >= count)
                    .then_some(())
                    .ok_or(Retcode::ASTER_CREDIT_NOT_ENOUGH)
            },
            pay: |world, _, _, count| world.resource_mut::<HeldTokens>().0 -= count,
        });

        let short = check(&harness, &[(credit, 6)]).map(|_| ());
        let paid = check(&harness, &[(credit, 2)]).unwrap();
        pay(&mut harness.world, paid);

        assert_eq!(uninstalled, Err(Retcode::FAIL));
        assert_eq!(short, Err(Retcode::ASTER_CREDIT_NOT_ENOUGH));
        assert_eq!(harness.world.resource::<HeldTokens>().0, 3);
    }

    #[test]
    fn activity_coins_are_granted_counted_checked_and_paid() {
        let coin = ItemId(190);
        let mut harness = funded(&[(coin, 5)]);

        let short = check(&harness, &[(coin, 6)]).map(|_| ());
        let paid = check(&harness, &[(coin, 2)]).unwrap();
        pay(&mut harness.world, paid);

        assert_eq!(short, Err(Retcode::ITEM_COUNT_NOT_ENOUGH));
        assert_eq!(count(&harness.world, harness.player, coin), 3);
    }

    #[test]
    fn an_activity_coin_change_sends_no_bag_or_prop_notify_and_reports_the_coin() {
        let coin = ItemId(190);
        let bag_or_prop = [
            MessageKind::PlayerPropNotify,
            MessageKind::StoreItemChangeNotify,
            MessageKind::StoreItemDelNotify,
        ];
        let mut harness = Harness::spawned();
        let player = harness.player;
        harness.sent();

        let reason = ActionReasonType::GADGET_INTERACT;
        grant(
            &mut harness.world,
            player,
            &cost(&[(coin, 5)]).0,
            reason.into(),
        );
        harness.settle();
        let granted = harness.sent();
        let paid = check(&harness, &[(coin, 2)]).unwrap();
        pay(&mut harness.world, paid);
        harness.settle();
        let spent = harness.sent();

        let events = harness.events();
        let obtained = events.iter().any(|event| match event {
            PlayerEventKind::ItemsObtained { items, .. } => items
                .iter()
                .any(|item| (item.item_id, item.count) == (coin, 5)),
            _ => false,
        });

        let lost = PlayerEventKind::ItemsLost {
            items: cost(&[(coin, 2)]).0,
            reason: ActionReasonType::NONE,
        };

        let mut sent = granted.iter().chain(&spent);
        assert!(sent.all(|packet| !bag_or_prop.contains(&packet.kind())));
        assert!(obtained);
        assert!(events.contains(&lost));
    }

    #[test]
    fn the_treasure_hunt_coin_is_kept_on_the_activity_coins() {
        let coin = ItemId(168);
        let mut harness = funded(&[(coin, 5)]);

        let paid = check(&harness, &[(coin, 2)]).unwrap();
        pay(&mut harness.world, paid);

        let coins = harness.world.get::<ActivityCoins>(harness.player);
        assert_eq!(coins.map(|coins| coins.get(coin)), Some(3));
    }

    #[test]
    fn the_lantern_rite_coins_are_kept_on_the_activity_coins() {
        let coins = [ItemId(137), ItemId(138), ItemId(139)];
        let harness = funded(&coins.map(|coin| (coin, 4)));

        let held = harness.world.get::<ActivityCoins>(harness.player).unwrap();
        assert_eq!(coins.map(|coin| held.get(coin)), [4, 4, 4]);
    }

    /// Coins A, B and C in that order.
    #[derive(Resource)]
    struct HeldCoins([u32; 3]);

    #[test]
    fn each_roguelike_coin_is_checked_and_paid_through_the_installed_spend() {
        const START: [u32; 3] = [5, 7, 9];
        let short_codes = [
            Retcode::ROGUELIKE_COIN_A_NOT_ENOUGH,
            Retcode::ROGUELIKE_COIN_B_NOT_ENOUGH,
            Retcode::ROGUELIKE_COIN_C_NOT_ENOUGH,
        ];
        for (index, coin) in [ItemId(132), ItemId(133), ItemId(134)]
            .into_iter()
            .enumerate()
        {
            let mut harness = Harness::spawned();
            let uninstalled = check(&harness, &[(coin, 1)]).map(|_| ());
            harness.world.insert_resource(HeldCoins(START));
            harness.world.insert_resource(RoguelikeCoinSpend {
                check: |world, _, coin, count| {
                    let held = world.resource::<HeldCoins>().0[coin as usize];
                    let short = match coin {
                        RoguelikeCoin::A => Retcode::ROGUELIKE_COIN_A_NOT_ENOUGH,
                        RoguelikeCoin::B => Retcode::ROGUELIKE_COIN_B_NOT_ENOUGH,
                        RoguelikeCoin::C => Retcode::ROGUELIKE_COIN_C_NOT_ENOUGH,
                    };

                    (held >= count).then_some(()).ok_or(short)
                },
                pay: |world, _, coin, count| {
                    world.resource_mut::<HeldCoins>().0[coin as usize] -= count;
                },
            });

            let short = check(&harness, &[(coin, START[index] + 1)]).map(|_| ());
            let paid = check(&harness, &[(coin, 2)]).unwrap();
            pay(&mut harness.world, paid);

            let mut expected = START;
            expected[index] -= 2;
            assert_eq!(uninstalled, Err(Retcode::FAIL));
            assert_eq!(short, Err(short_codes[index]));
            assert_eq!(harness.world.resource::<HeldCoins>().0, expected);
        }
    }

    #[test]
    fn slab_tokens_are_checked_and_paid_through_the_installed_spend() {
        let mut harness = Harness::spawned();
        let token = AppliedVirtual::SlabToken.item_id();
        let uninstalled = check(&harness, &[(token, 1)]).map(|_| ());
        harness.world.insert_resource(HeldTokens(5));
        harness.world.insert_resource(SlabTokenSpend {
            check: |world, _, count| {
                let held = world.resource::<HeldTokens>().0;
                (held >= count)
                    .then_some(())
                    .ok_or(Retcode::CHANNELLER_SLAB_TOKEN_NOT_ENOUGH)
            },
            pay: |world, _, count| world.resource_mut::<HeldTokens>().0 -= count,
        });

        let short = check(&harness, &[(token, 6)]).map(|_| ());
        let paid = check(&harness, &[(token, 2)]).unwrap();
        pay(&mut harness.world, paid);

        assert_eq!(uninstalled, Err(Retcode::FAIL));
        assert_eq!(short, Err(Retcode::CHANNELLER_SLAB_TOKEN_NOT_ENOUGH));
        assert_eq!(harness.world.resource::<HeldTokens>().0, 3);
    }

    #[test]
    fn check_cost_sums_equal_ids_before_comparing() {
        let harness = funded(&[(MORA, 150)]);
        let short = check(&harness, &[(MORA, 100), (MORA, 100)]);
        assert_eq!(short.unwrap_err(), Retcode::SCOIN_NOT_ENOUGH);
        let token = check(&harness, &[(MORA, 100), (MORA, 50)]).unwrap();
        assert_eq!(token.lines, cost(&[(MORA, 150)]).0);
    }

    #[test]
    fn a_short_currency_reports_its_own_retcode() {
        let harness = funded(&[(MORA, 10)]);
        for currency in Currency::ALL {
            let result = check(&harness, &[(currency.item_id(), 11)]);
            assert_eq!(result.unwrap_err(), currency.not_enough());
        }
    }

    #[test]
    fn a_zero_count_or_an_unpayable_id_fails() {
        let harness = funded(&[(MORA, 10)]);
        let unpayable = [
            (MORA, 0),
            (ItemId(102), 1),
            (DULL_BLADE, 1),
            (ItemId(42), 1),
        ];
        for line in unpayable {
            assert_eq!(check(&harness, &[line]).unwrap_err(), Retcode::FAIL);
        }

        assert!(check(&harness, &[]).is_ok());
    }

    #[test]
    fn a_short_material_is_item_count_not_enough_and_furniture_is_not_payable() {
        let harness = funded(&[(ORE, 5), (CHAIR, 1)]);
        let short = check(&harness, &[(ORE, 6)]);
        assert_eq!(short.unwrap_err(), Retcode::ITEM_COUNT_NOT_ENOUGH);
        let token = check(&harness, &[(ORE, 2), (ORE, 3)]).unwrap();
        assert_eq!(token.lines, cost(&[(ORE, 5)]).0);
        assert_eq!(check(&harness, &[(CHAIR, 1)]).unwrap_err(), Retcode::FAIL);
    }

    #[test]
    fn paying_a_material_sends_its_count_then_deletes_an_emptied_stack() {
        let mut harness = funded(&[(ORE, 5), (MORA, 10)]);
        let player = harness.player;
        let ore_guid = harness
            .world
            .get::<ItemStacks>(player)
            .and_then(|stacks| stacks.stack(ORE))
            .unwrap()
            .guid;
        let token = check(&harness, &[(ORE, 2), (MORA, 1)]).unwrap();
        pay(&mut harness.world, token);
        harness.settle();
        let sent = harness.sent();
        let change = sent
            .iter()
            .find(|packet| packet.kind() == MessageKind::StoreItemChangeNotify)
            .unwrap();
        let change = StoreItemChangeNotify::try_from(change.clone()).unwrap();
        let shown: Vec<_> = change
            .item_list
            .iter()
            .map(|shown| match &shown.detail {
                Some(item::Detail::Material(material)) => (shown.guid, material.count),
                other => panic!("not a material: {other:?}"),
            })
            .collect();
        assert_eq!(shown, [(ore_guid.0, 3)]);
        assert!(
            sent.iter()
                .all(|p| p.kind() != MessageKind::StoreItemDelNotify)
        );

        let token = check(&harness, &[(ORE, 3)]).unwrap();
        pay(&mut harness.world, token);
        harness.settle();
        let sent = harness.sent();
        let kinds: Vec<_> = sent.iter().map(|packet| packet.kind()).collect();
        assert_eq!(kinds, [MessageKind::StoreItemDelNotify]);
        let deleted = StoreItemDelNotify::try_from(sent[0].clone()).unwrap();
        assert_eq!(deleted.guid_list, [ore_guid.0]);
        assert_eq!(count(&harness.world, player, ORE), 0);
    }

    #[test]
    fn a_cost_summing_past_u32_fails() {
        let harness = funded(&[(MORA, u32::MAX)]);
        let past_u32 = check(&harness, &[(MORA, u32::MAX), (MORA, 5)]);
        assert_eq!(past_u32.unwrap_err(), Retcode::FAIL);
    }

    #[test]
    fn paying_removes_a_stack_that_reaches_zero() {
        let mut harness = funded(&[(MORA, 100), (PRIMOGEM, 160)]);
        let player = harness.player;
        let mora_guid = harness
            .world
            .get::<ItemStacks>(player)
            .and_then(|stacks| stacks.stack(MORA))
            .unwrap()
            .guid;
        let token = check(&harness, &[(MORA, 100), (PRIMOGEM, 60)]).unwrap();
        pay(&mut harness.world, token);
        let world = &harness.world;
        assert_eq!(count(world, player, MORA), 0);
        assert_eq!(count(world, player, PRIMOGEM), 100);
        let stacks = world.get::<ItemStacks>(player).unwrap();
        assert_eq!(stacks.item_by_guid(mora_guid), None);

        harness.settle();
        let lost: Vec<_> = harness
            .events()
            .into_iter()
            .filter(|event| matches!(event, PlayerEventKind::ItemsLost { .. }))
            .collect();
        let expected = PlayerEventKind::ItemsLost {
            items: cost(&[(MORA, 100), (PRIMOGEM, 60)]).0,
            reason: ActionReasonType::NONE,
        };

        assert_eq!(lost, [expected]);
    }

    #[test]
    fn a_token_paid_after_the_stack_shrank_saturates_at_zero() {
        let mut harness = funded(&[(MORA, 100)]);
        let player = harness.player;
        let tokens: Vec<_> = (0..3)
            .map(|_| check(&harness, &[(MORA, 80)]).unwrap())
            .collect();
        for token in tokens {
            pay(&mut harness.world, token);
        }

        assert_eq!(count(&harness.world, player, MORA), 0);

        harness.settle();
        let lost: Vec<_> = harness
            .events()
            .into_iter()
            .filter(|event| matches!(event, PlayerEventKind::ItemsLost { .. }))
            .collect();
        let taken = |count| PlayerEventKind::ItemsLost {
            items: cost(&[(MORA, count)]).0,
            reason: ActionReasonType::NONE,
        };

        assert_eq!(lost, [taken(80), taken(20)]);
    }

    fn equipment(harness: &mut Harness, item_id: ItemId) -> (Entity, Guid) {
        let player = harness.player;
        let init = if item_id == RELIC {
            EquipInit::NEW_RELIQUARY
        } else {
            EquipInit::NEW_WEAPON
        };

        let report = grant_equipment(&mut harness.world, player, item_id, init);
        let guid = report.obtained[0].guid.unwrap();
        let entity = harness.world.resource::<GuidIndex>().get(guid).unwrap();
        harness.settle();
        harness.sent();

        (entity, guid)
    }

    fn check_equipment(harness: &Harness, guids: &[Guid]) -> Result<CostToken, Retcode> {
        let reason = ActionReasonType::WEAPON_UPGRADE;
        check_equipment_cost(&harness.world, harness.player, guids, reason)
    }

    #[test]
    fn a_locked_food_weapon_is_rejected() {
        let mut harness = funded(&[]);
        let (entity, guid) = equipment(&mut harness, DULL_BLADE);
        harness.world.entity_mut(entity).insert(EquipLock::Locked);
        let result = check_equipment(&harness, &[guid]);
        assert_eq!(result.unwrap_err(), Retcode::EQUIP_IS_LOCKED);
    }

    #[test]
    fn a_worn_food_weapon_is_rejected() {
        let mut harness = funded(&[]);
        let (entity, guid) = equipment(&mut harness, DULL_BLADE);
        let wearer = harness.world.spawn_empty().id();
        harness.world.entity_mut(entity).insert(EquippedBy(wearer));
        let result = check_equipment(&harness, &[guid]);
        assert_eq!(result.unwrap_err(), Retcode::FAIL);
    }

    #[test]
    fn equipment_not_owned_or_named_twice_is_rejected() {
        let mut harness = funded(&[(ORE, 1)]);
        let (_, guid) = equipment(&mut harness, DULL_BLADE);
        let ore_guid = harness
            .world
            .get::<ItemStacks>(harness.player)
            .and_then(|stacks| stacks.stack(ORE))
            .unwrap()
            .guid;
        let missing = check_equipment(&harness, &[Guid(guid.0 + 100)]);
        assert_eq!(missing.unwrap_err(), Retcode::ITEM_NOT_EXIST);
        let stack = check_equipment(&harness, &[ore_guid]);
        assert_eq!(stack.unwrap_err(), Retcode::ITEM_NOT_EXIST);
        let twice = check_equipment(&harness, &[guid, guid]);
        assert_eq!(twice.unwrap_err(), Retcode::ITEM_INVALID_USE_COUNT);
    }

    #[test]
    fn paying_removes_stacks_and_despawns_equipment() {
        let mut harness = funded(&[(MORA, 100)]);
        let player = harness.player;
        let (weapon, weapon_guid) = equipment(&mut harness, DULL_BLADE);
        let (relic, relic_guid) = equipment(&mut harness, RELIC);
        let token = check_equipment(&harness, &[weapon_guid, relic_guid])
            .unwrap()
            .and(check(&harness, &[(MORA, 100)]).unwrap());
        pay(&mut harness.world, token);
        harness.settle();

        assert!(harness.world.get_entity(weapon).is_err());
        assert!(harness.world.get_entity(relic).is_err());
        assert_eq!(count(&harness.world, player, MORA), 0);
        let sent = harness.sent();
        let deleted = sent
            .iter()
            .find(|packet| packet.kind() == MessageKind::StoreItemDelNotify)
            .unwrap();
        let deleted = StoreItemDelNotify::try_from(deleted.clone()).unwrap();
        assert!(deleted.guid_list.contains(&weapon_guid.0));
        assert!(deleted.guid_list.contains(&relic_guid.0));
        let lost = harness
            .events()
            .into_iter()
            .rfind(|event| matches!(event, PlayerEventKind::ItemsLost { .. }))
            .unwrap();
        let expected = PlayerEventKind::ItemsLost {
            items: cost(&[(MORA, 100), (DULL_BLADE, 1), (RELIC, 1)]).0,
            reason: ActionReasonType::WEAPON_UPGRADE,
        };

        assert_eq!(lost, expected);
    }
}
