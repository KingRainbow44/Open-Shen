//! Artifact salvage: unwanted artifacts turn into exp materials, the rest is saved.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    ActionReasonType, ItemParam, ReliquaryTransferReq, ReliquaryTransferRsp, Retcode,
};
use open_shen_resources::ResourcePack;
use open_shen_types::{Guid, ItemCount, ItemId};

use super::upgrade::material_exp;
use crate::basic::props::{PlayerProp, prop, set_prop};
use crate::item::ActionReason;
use crate::item::equipment::Reliquary;
use crate::item::grant::{check_grant, grant};
use crate::item::pay::{check_equipment_cost, owned_equipment, pay};

/// The materials it makes, the biggest first.
const MATERIALS: &str = "CONST_VALUE_RELIQUARY_TRANSFER_MATERIALS";
/// An artifact nobody enhanced.
const NEW_LEVEL: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ExpMaterial {
    item: ItemId,
    exp: u64,
}

pub(crate) fn on_reliquary_transfer(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ReliquaryTransferReq,
) -> ReliquaryTransferRsp {
    let guids: Vec<Guid> = req.guid_list.into_iter().map(Guid).collect();
    let (made, retcode) = match salvage(world, ctx.player, &guids) {
        Ok(made) => (made, Retcode::SUCC),
        Err(retcode) => (Vec::new(), retcode),
    };
    let param = |line: ItemCount| ItemParam {
        item_id: line.item.0,
        count: line.count,
        ..ItemParam::default()
    };

    ReliquaryTransferRsp {
        transfer_item_list: made.into_iter().map(param).collect(),
        retcode: retcode.0,
        ..ReliquaryTransferRsp::default()
    }
}

fn salvage(world: &mut World, player: Entity, guids: &[Guid]) -> Result<Vec<ItemCount>, Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let materials = exp_materials(&data);
    if guids.is_empty() || materials.is_empty() {
        return Err(Retcode::FAIL);
    }

    let paid = check_equipment_cost(world, player, guids, ActionReasonType::RELIQUARY_TRANSFER)?;
    let saved = prop(world, player, PlayerProp::ReliquaryTemporaryExp);
    let gained = salvaged_exp(world, player, guids, &data)?;
    let (made, rest) = into_materials(saved.unsigned_abs() + gained, &materials);
    let reason = ActionReason::new(ActionReasonType::RELIQUARY_TRANSFER);
    check_grant(world, player, &made, reason)?;

    pay(world, paid);
    grant(world, player, &made, reason);
    let rest = i64::try_from(rest).unwrap_or(i64::MAX);
    set_prop(world, player, PlayerProp::ReliquaryTemporaryExp, rest);

    Ok(made)
}

/// Their exp as food, only for artifacts at their first level.
fn salvaged_exp(
    world: &World,
    player: Entity,
    guids: &[Guid],
    data: &ResourcePack,
) -> Result<u64, Retcode> {
    let mut exp = 0;
    for &guid in guids {
        let relic = owned_equipment(world, player, guid)
            .and_then(|entity| world.get::<Reliquary>(entity))
            .filter(|relic| relic.level == NEW_LEVEL && relic.exp == 0)
            .ok_or(Retcode::ITEM_INVALID_TARGET)?;
        let row = data.item().reliquaries.get(relic.item_id);
        exp += u64::from(row.ok_or(Retcode::ITEM_INVALID_TARGET)?.base_conv_exp);
    }

    Ok(exp)
}

fn exp_materials(data: &ResourcePack) -> Vec<ExpMaterial> {
    let items = data.item();

    (0..)
        .map_while(|index| items.const_values.u32_at(MATERIALS, index))
        .filter_map(|id| {
            let item = ItemId(id);
            let exp = items.materials.get(item).and_then(material_exp)?;

            (exp > 0).then_some(ExpMaterial { item, exp: exp.into() })
        })
        .collect()
}

/// As many of each in turn as the exp pays for, and what is left.
fn into_materials(mut exp: u64, materials: &[ExpMaterial]) -> (Vec<ItemCount>, u64) {
    let mut made = Vec::new();
    for material in materials {
        let count = u32::try_from(exp / material.exp).unwrap_or(u32::MAX);
        if count > 0 {
            made.push(ItemCount { item: material.item, count });
            exp -= u64::from(count) * material.exp;
        }
    }

    (made, exp)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::basic::testing::{Harness, RELIC, UNCTION};
    use crate::item::equipment::EquipLock;
    use crate::item::{EquipInit, count, grant_equipment, set_lock};

    /// Two new artifacts of 3,780 exp each, the fixture's material being worth 2,500.
    fn with_two_relics() -> (Harness, [Guid; 2]) {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let guids = [(); 2].map(|()| {
            let init = EquipInit::NEW_RELIQUARY;
            let report = grant_equipment(&mut harness.world, player, RELIC, init);

            report.obtained[0].guid.unwrap()
        });
        harness.settle();

        (harness, guids)
    }

    fn saved(harness: &Harness) -> i64 {
        prop(
            &harness.world,
            harness.player,
            PlayerProp::ReliquaryTemporaryExp,
        )
    }

    fn held(harness: &Harness, guid: Guid) -> bool {
        owned_equipment(&harness.world, harness.player, guid).is_some()
    }

    #[test]
    fn exp_goes_into_the_biggest_material_first_and_the_rest_is_left() {
        let essence = ExpMaterial { item: ItemId(105_003), exp: 10_000 };
        let unction = ExpMaterial { item: ItemId(105_002), exp: 2_500 };
        let line = |material: ExpMaterial, count| ItemCount { item: material.item, count };

        let (made, rest) = into_materials(27_620, &[essence, unction]);

        assert_eq!(made, [line(essence, 2), line(unction, 3)]);
        assert_eq!(rest, 120);
        assert_eq!(
            into_materials(2_499, &[essence, unction]),
            (Vec::new(), 2_499)
        );
    }

    #[test]
    fn salvaged_artifacts_leave_the_bag_and_their_rest_counts_the_next_time() {
        let (mut harness, [first, second]) = with_two_relics();
        let player = harness.player;

        let made = salvage(&mut harness.world, player, &[first]).unwrap();

        assert_eq!(made, [ItemCount { item: UNCTION, count: 1 }]);
        assert_eq!(saved(&harness), 1_280);
        assert!(!held(&harness, first) && held(&harness, second));

        salvage(&mut harness.world, player, &[second]).unwrap();

        // 1,280 saved and 3,780 more make two.
        assert_eq!(count(&harness.world, player, UNCTION), 3);
        assert_eq!(saved(&harness), 60);
    }

    #[test]
    fn an_enhanced_or_locked_artifact_and_an_empty_pick_are_refused_and_cost_nothing() {
        let (mut harness, [first, second]) = with_two_relics();
        let player = harness.player;
        let entity = owned_equipment(&harness.world, player, second).unwrap();
        harness.world.get_mut::<Reliquary>(entity).unwrap().exp = 10;

        let enhanced = salvage(&mut harness.world, player, &[first, second]);
        assert_eq!(enhanced, Err(Retcode::ITEM_INVALID_TARGET));
        assert_eq!(salvage(&mut harness.world, player, &[]), Err(Retcode::FAIL));
        set_lock(&mut harness.world, player, first, EquipLock::Locked).unwrap();
        let locked = salvage(&mut harness.world, player, &[first]);
        assert_eq!(locked, Err(Retcode::EQUIP_IS_LOCKED));

        assert!(held(&harness, first) && held(&harness, second));
        assert_eq!(
            (saved(&harness), count(&harness.world, player, UNCTION)),
            (0, 0)
        );
    }
}
