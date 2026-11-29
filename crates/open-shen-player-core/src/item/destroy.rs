//! `DestroyMaterialReq` (official `destroyItemAndReturnMaterial`) and the `DropItemReq` no-op.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    ActionReasonType, DestroyMaterialReq, DestroyMaterialRsp, DropItemReq, DropItemRsp, Retcode,
};
use open_shen_resources::{DestroyRule, ResourcePack};
use open_shen_types::{Guid, ItemCount, ItemId, ItemLimitType};

use super::pay::{Cost, CostToken, check_cost, check_equipment_cost, owned_equipment, pay};
use super::stacks::ItemStacks;
use super::{
    ActionReason, ItemClass, Reliquary, Weapon, check_grant, classify, grant,
    grant_with_stack_limit,
};

const REASON: ActionReasonType = ActionReasonType::DESTROY_MATERIAL;

/// What one request pays, and its returns summed per item id.
#[derive(Debug)]
pub struct DestroyPlan {
    token: CostToken,
    returns: BTreeMap<ItemId, u32>,
}

/// An entry's item as held: a material stack, or one weapon or artifact.
struct Held {
    item: ItemId,
    count: u32,
    equipment: bool,
}

/// Official `validDestroyMaterial`: each `(guid, count)` in order, then the materials, then gear.
pub fn check_destroy(
    world: &World,
    player: Entity,
    entries: &[(Guid, u32)],
) -> Result<DestroyPlan, Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let mut materials = Vec::new();
    let mut equipment = Vec::new();
    let mut returns = BTreeMap::new();
    for &(guid, count) in entries {
        if count == 0 {
            return Err(Retcode::ITEM_COUNT_IS_ZERO);
        }
        let held = held(world, player, guid).ok_or(Retcode::FAIL)?;
        if held.count < count {
            return Err(Retcode::FAIL);
        }

        let (ids, counts) = return_lists(&data, &held).ok_or(Retcode::FAIL)?;
        add_returns(&mut returns, ids, counts, count)?;

        if held.equipment {
            equipment.push(guid);
        } else {
            let item = held.item;
            materials.push(ItemCount { item, count });
        }
    }

    let token = check_cost(world, player, &Cost(materials), REASON)?;
    let token = token.and(check_equipment_cost(world, player, &equipment, REASON)?);

    Ok(DestroyPlan { token, returns })
}

/// Pays, then grants each return whole when it fits, else cut to its stack room; unknown ids drop.
pub fn destroy(world: &mut World, plan: DestroyPlan) -> Vec<ItemCount> {
    let DestroyPlan { token, returns } = plan;
    let player = token.player();
    pay(world, token);

    let reason = ActionReason {
        is_show_check_add_item_exceed_limit_notify: false,
        ..ActionReason::limited(REASON, ItemLimitType::DESTROY_RETURN_MATERIAL)
    };
    let mut returned = Vec::with_capacity(returns.len());
    for (item, count) in returns {
        let line = ItemCount { item, count };
        if check_grant(world, player, &[line], reason).is_ok() {
            grant(world, player, &[line], reason);
            returned.push(line);
            continue;
        }

        let report = grant_with_stack_limit(world, player, &[line], reason);
        if report.unknown.contains(&item) {
            continue;
        }

        let lost: u32 = report.lost.iter().map(|lost| lost.count).sum();
        returned.push(ItemCount {
            item,
            count: count.saturating_sub(lost),
        });
    }

    returned
}

/// The response lists only returns with a count, as official.
pub fn on_destroy_material(
    world: &mut World,
    ctx: &HandlerCtx,
    req: DestroyMaterialReq,
) -> DestroyMaterialRsp {
    let entries: Vec<_> = req
        .material_list
        .iter()
        .map(|material| (Guid(material.guid), material.count))
        .collect();
    let mut rsp = DestroyMaterialRsp::default();
    let plan = match check_destroy(world, ctx.player, &entries) {
        Ok(plan) => plan,
        Err(retcode) => {
            rsp.retcode = retcode.0;
            return rsp;
        }
    };

    for line in destroy(world, plan) {
        if line.count > 0 {
            rsp.item_id_list.push(line.item.0);
            rsp.item_count_list.push(line.count);
        }
    }

    rsp
}

/// Official `onDropItemReq` returns 0 and drops nothing, whatever the request names.
pub(crate) fn on_drop_item(_: &mut World, _: &HandlerCtx, _: DropItemReq) -> DropItemRsp {
    DropItemRsp::default()
}

fn held(world: &World, player: Entity, guid: Guid) -> Option<Held> {
    if let Some(entity) = owned_equipment(world, player, guid) {
        let item = world
            .get::<Weapon>(entity)
            .map(|weapon| weapon.item_id)
            .or_else(|| world.get::<Reliquary>(entity).map(|relic| relic.item_id))?;
        return Some(Held {
            item,
            count: 1,
            equipment: true,
        });
    }

    let stacks = world.get::<ItemStacks>(player)?;
    let item = stacks.item_by_guid(guid)?;
    Some(Held {
        item,
        count: stacks.count(item),
        equipment: false,
    })
}

/// Official `getDestroyReturnMaterial`: only a row with `DESTROY_RETURN_MATERIAL` has lists.
fn return_lists<'a>(data: &'a ResourcePack, held: &Held) -> Option<(&'a [ItemId], &'a [u32])> {
    let (rule, ids, counts) = if held.equipment {
        match data.weapon().weapons.get(held.item) {
            Some(row) => (
                row.destroy_rule,
                &row.destroy_return_material,
                &row.destroy_return_material_count,
            ),
            None => {
                let row = data.item().reliquaries.get(held.item)?;
                (
                    row.destroy_rule,
                    &row.destroy_return_material,
                    &row.destroy_return_material_count,
                )
            }
        }
    } else {
        if classify(data, held.item) != Some(ItemClass::Material) {
            return None;
        }
        let row = data.item().materials.get(held.item)?;
        (
            row.destroy_rule,
            &row.destroy_return_material,
            &row.destroy_return_material_count,
        )
    };

    (rule == DestroyRule::ReturnMaterial).then_some((ids.as_slice(), counts.as_slice()))
}

/// Official `calcItemReturnMaterial`: lists of unequal length fail, sums saturate.
fn add_returns(
    returns: &mut BTreeMap<ItemId, u32>,
    ids: &[ItemId],
    counts: &[u32],
    times: u32,
) -> Result<(), Retcode> {
    if ids.len() != counts.len() {
        return Err(Retcode::FAIL);
    }

    for (&id, &count) in ids.iter().zip(counts) {
        let sum = returns.entry(id).or_default();
        *sum = sum.saturating_add(count.saturating_mul(times));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::MaterialInfo;

    use super::*;
    use crate::basic::testing::{
        AQUILA_FAVONIA, DULL_BLADE, HUNTERS_BOW, Harness, ORE, PROMOTE_ORE, RELIC, SINGLE,
    };
    use crate::item::{Currency, EquipInit, EquipLock, count, grant_equipment};

    fn weapon(harness: &mut Harness, item: ItemId, lock: EquipLock) -> Guid {
        let init = EquipInit::Weapon {
            level: 1,
            promote_level: 0,
            refinement: 0,
        };
        equipment(harness, item, init, lock)
    }

    fn equipment(harness: &mut Harness, item: ItemId, init: EquipInit, lock: EquipLock) -> Guid {
        let player = harness.player;
        let report = grant_equipment(&mut harness.world, player, item, init);
        let guid = report.obtained[0].guid.unwrap();
        let entity = harness.world.resource::<GuidIndex>().get(guid).unwrap();
        harness.world.entity_mut(entity).insert(lock);
        harness.settle();
        harness.sent();
        guid
    }

    fn material(harness: &mut Harness, item: ItemId, count: u32) -> Guid {
        let player = harness.player;
        let line = ItemCount { item, count };
        grant(&mut harness.world, player, &[line], REASON.into());
        harness.settle();
        harness.sent();
        let stacks = harness.world.get::<ItemStacks>(player).unwrap();
        stacks.stack(item).unwrap().guid
    }

    fn request(harness: &mut Harness, entries: &[(Guid, u32)]) -> DestroyMaterialRsp {
        let material_list = entries
            .iter()
            .map(|&(guid, count)| MaterialInfo {
                guid: guid.0,
                count,
                ..MaterialInfo::default()
            })
            .collect();
        let req = DestroyMaterialReq {
            material_list,
            ..DestroyMaterialReq::default()
        };
        let ctx = harness.ctx();
        on_destroy_material(&mut harness.world, &ctx, req)
    }

    fn exists(harness: &Harness, guid: Guid) -> bool {
        harness.world.resource::<GuidIndex>().get(guid).is_some()
    }

    #[test]
    fn dropping_an_item_answers_success_and_keeps_it() {
        let mut harness = Harness::spawned();
        let guid = material(&mut harness, ORE, 3);
        let req = DropItemReq {
            guid: guid.0,
            count: 2,
            ..DropItemReq::default()
        };
        let ctx = harness.ctx();

        let rsp = on_drop_item(&mut harness.world, &ctx, req);

        assert_eq!(rsp, DropItemRsp::default());
        assert_eq!(count(&harness.world, harness.player, ORE), 3);
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn destroying_a_weapon_removes_it_and_returns_its_ores() {
        let mut harness = Harness::spawned();
        let blade = weapon(&mut harness, DULL_BLADE, EquipLock::Unlocked);

        let rsp = request(&mut harness, &[(blade, 1)]);

        assert_eq!(rsp.retcode, 0);
        assert_eq!(
            (rsp.item_id_list, rsp.item_count_list),
            (vec![ORE.0], vec![1])
        );
        assert!(!exists(&harness, blade));
        assert_eq!(count(&harness.world, harness.player, ORE), 1);
    }

    #[test]
    fn destroying_an_artifact_removes_it_and_returns_its_mora() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let mora = Currency::Mora.item_id();
        let relic = equipment(
            &mut harness,
            RELIC,
            EquipInit::NEW_RELIQUARY,
            EquipLock::Unlocked,
        );
        let before = count(&harness.world, player, mora);

        let rsp = request(&mut harness, &[(relic, 1)]);

        assert_eq!(rsp.retcode, 0);
        assert_eq!(
            (rsp.item_id_list, rsp.item_count_list),
            (vec![mora.0], vec![420])
        );
        assert!(!exists(&harness, relic));
        assert_eq!(count(&harness.world, player, mora), before + 420);
    }

    #[test]
    fn a_destroyable_material_is_paid_and_returns_nothing() {
        let mut harness = Harness::spawned();
        let ore = material(&mut harness, PROMOTE_ORE, 5);

        let rsp = request(&mut harness, &[(ore, 3)]);

        assert_eq!(rsp.retcode, 0);
        assert!(rsp.item_id_list.is_empty() && rsp.item_count_list.is_empty());
        assert_eq!(count(&harness.world, harness.player, PROMOTE_ORE), 2);
    }

    #[test]
    fn a_refused_entry_destroys_nothing() {
        let mut harness = Harness::spawned();
        let blade = weapon(&mut harness, DULL_BLADE, EquipLock::Unlocked);
        let locked = weapon(&mut harness, DULL_BLADE, EquipLock::Locked);
        let aquila = weapon(&mut harness, AQUILA_FAVONIA, EquipLock::Unlocked);
        let ore = material(&mut harness, PROMOTE_ORE, 5);

        let cases = [
            (vec![(blade, 1), (ore, 0)], Retcode::ITEM_COUNT_IS_ZERO),
            (vec![(blade, 1), (ore, 6)], Retcode::FAIL),
            (vec![(blade, 2)], Retcode::FAIL),
            (vec![(Guid(blade.0 + 999), 1)], Retcode::FAIL),
            (vec![(aquila, 1)], Retcode::FAIL),
            (vec![(blade, 1), (locked, 1)], Retcode::EQUIP_IS_LOCKED),
        ];
        for (entries, retcode) in cases {
            let rsp = request(&mut harness, &entries);
            assert_eq!(rsp.retcode, retcode.0, "{entries:?}");
        }

        assert!(exists(&harness, blade) && exists(&harness, locked) && exists(&harness, aquila));
        assert_eq!(count(&harness.world, harness.player, PROMOTE_ORE), 5);
        assert_eq!(count(&harness.world, harness.player, ORE), 0);
    }

    #[test]
    fn a_return_past_its_stack_limit_is_cut_and_an_unknown_one_left_out() {
        let mut harness = Harness::spawned();
        let bow = weapon(&mut harness, HUNTERS_BOW, EquipLock::Unlocked);

        let rsp = request(&mut harness, &[(bow, 1)]);

        assert_eq!(rsp.retcode, 0);
        assert_eq!(
            (rsp.item_id_list, rsp.item_count_list),
            (vec![SINGLE.0], vec![1])
        );
        assert_eq!(count(&harness.world, harness.player, SINGLE), 1);
    }
}
