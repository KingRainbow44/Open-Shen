use open_shen_ecs::prelude::*;
use open_shen_proto::game::{ActionReasonType, Retcode};
use open_shen_types::ItemCount;
use tracing::error;

use super::grant::merge;
use super::notify::{queue_stack_change, queue_stack_deleted};
use super::stacks::{CurrencyDebt, ItemStacks, Stack, count};
use super::{Currency, ItemClass, classify};
use crate::basic::props::queue_currency_notify;
use crate::basic::resin;
use crate::event::{PlayerEventKind, emit_player};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cost(pub Vec<ItemCount>);

/// Built only by `check_cost`, so `pay` needs no second validation.
#[derive(Debug)]
pub struct CostToken {
    player: Entity,
    lines: Vec<ItemCount>,
    reason: ActionReasonType,
}

/// Equal ids are summed first; currencies and materials are payable, nothing else.
pub fn check_cost(
    world: &World,
    player: Entity,
    cost: &Cost,
    reason: ActionReasonType,
) -> Result<CostToken, Retcode> {
    // Official `checkSubItemBatch` fails a zero count instead of skipping it.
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
            Some(ItemClass::Currency(currency)) => {
                // Official `checkSubScoin` and its kin refuse any debt, whatever count is held.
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
    Ok(CostToken {
        player,
        lines,
        reason,
    })
}

/// Nothing may run between check and pay, so a shortfall here is a bug: it saturates and logs.
pub fn pay(world: &mut World, token: CostToken) {
    let CostToken {
        player,
        lines,
        reason,
    } = token;
    let data = world.resource::<GameData>().0.clone();
    let mut taken = Vec::new();
    for line in &lines {
        let Some(stack) = world
            .get::<ItemStacks>(player)
            .and_then(|stacks| stacks.stack(line.item))
        else {
            error!(
                "paid {} of item {} the player does not hold",
                line.count, line.item
            );
            continue;
        };
        if stack.count < line.count {
            error!(
                "paid {} of item {} with only {} held",
                line.count, line.item, stack.count
            );
        }
        let count = stack.count.min(line.count);
        let left = Stack {
            count: stack.count - count,
            ..stack
        };
        let mut entity = world.entity_mut(player);
        let mut stacks = entity.entry::<ItemStacks>().or_default().into_mut();
        stacks.set(line.item, left);
        match classify(&data, line.item) {
            Some(ItemClass::Currency(currency)) => {
                queue_currency_notify(world, player, currency.prop(), i64::from(stack.count));
                if currency == Currency::Resin {
                    resin::on_changed(world, player);
                }
            }
            Some(ItemClass::Material) if left.count == 0 => {
                queue_stack_deleted(world, player, stack.guid);
            }
            Some(ItemClass::Material) => queue_stack_change(world, player, line.item),
            _ => {}
        }
        taken.push(ItemCount {
            item: line.item,
            count,
        });
    }
    if taken.is_empty() {
        return;
    }
    emit_player(
        world,
        player,
        PlayerEventKind::ItemsLost {
            items: taken,
            reason,
        },
    );
}

#[cfg(test)]
mod tests {
    use open_shen_types::ItemId;

    use open_shen_proto::MessageKind;
    use open_shen_proto::game::{StoreItemChangeNotify, StoreItemDelNotify, item};

    use super::*;
    use crate::basic::testing::{CHAIR, DULL_BLADE, Harness, ORE};
    use crate::event::PlayerEventKind;
    use crate::item::{Currency, count, grant};

    const MORA: ItemId = ItemId(202);
    const PRIMOGEM: ItemId = ItemId(201);

    fn cost(list: &[(ItemId, u32)]) -> Cost {
        Cost(
            list.iter()
                .map(|(item, count)| ItemCount {
                    item: *item,
                    count: *count,
                })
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
            .get::<crate::item::ItemStacks>(player)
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
            .get::<crate::item::ItemStacks>(player)
            .and_then(|stacks| stacks.stack(MORA))
            .unwrap()
            .guid;
        let token = check(&harness, &[(MORA, 100), (PRIMOGEM, 60)]).unwrap();
        pay(&mut harness.world, token);
        let world = &harness.world;
        assert_eq!(count(world, player, MORA), 0);
        assert_eq!(count(world, player, PRIMOGEM), 100);
        let stacks = world.get::<crate::item::ItemStacks>(player).unwrap();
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
}
