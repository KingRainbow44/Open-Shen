//! Wood exchange: other woods traded for one by the row's cost and gain, with no 7.2 limit.

use open_shen_ecs::prelude::*;
use open_shen_player_core::item::{self, ActionReason, Cost};
use open_shen_proto::game::{
    ActionReasonType, GetHomeExchangeWoodInfoReq, GetHomeExchangeWoodInfoRsp, HomeExchangeWoodReq,
    HomeExchangeWoodRsp, Retcode, get_home_exchange_wood_info_rsp::HomeExchangeWoodInfo,
};
use open_shen_types::{ItemCount, ItemId};

/// Official `onHomeExchangeWoodReq`: each material line buys `count` lots; returns the wood gained.
pub fn exchange(
    world: &mut World,
    player: Entity,
    wood: ItemId,
    materials: &[(ItemId, u32)],
) -> Result<u32, Retcode> {
    if materials.is_empty() {
        return Err(Retcode::HOME_WORLD_WOOD_MATERIAL_EMPTY);
    }
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.home().woods.get(wood) else {
        return Err(Retcode::NOT_FOUND_CONFIG);
    };
    let mut cost = Vec::new();
    let mut gained: u32 = 0;
    for &(material, lots) in materials {
        if material == wood {
            return Err(Retcode::FAIL);
        }
        let Some(terms) = row
            .material_list
            .iter()
            .find(|terms| terms.item == material)
        else {
            return Err(Retcode::HOME_WORLD_WOOD_MATERIAL_NOT_FOUND);
        };
        let paid = terms.cost.checked_mul(lots);
        let gain = terms.gain.checked_mul(lots);
        let (Some(paid), Some(gain), true) = (paid, gain, lots > 0) else {
            return Err(Retcode::HOME_WORLD_WOOD_MATERIAL_COUNT_INVALID);
        };
        cost.push(ItemCount {
            item: material,
            count: paid,
        });
        gained = gained
            .checked_add(gain)
            .ok_or(Retcode::HOME_WORLD_WOOD_MATERIAL_COUNT_INVALID)?;
    }
    let reason = ActionReasonType::WOOD_EXCHANGE;
    let paid = item::check_cost(world, player, &Cost(cost), reason)?;
    let woods = [ItemCount {
        item: wood,
        count: gained,
    }];
    item::check_grant(world, player, &woods, ActionReason::new(reason))?;
    item::pay(world, paid);
    item::grant(world, player, &woods, ActionReason::new(reason));
    Ok(gained)
}

/// Every wood row, as 7.2 keeps no exchange record to filter by (agent).
pub(crate) fn on_info(
    world: &mut World,
    _: &HandlerCtx,
    _: GetHomeExchangeWoodInfoReq,
) -> GetHomeExchangeWoodInfoRsp {
    let data = world.resource::<GameData>().0.clone();
    let woods = data.home().woods.iter().map(|row| HomeExchangeWoodInfo {
        wood_id: row.wood_id.0,
        ..HomeExchangeWoodInfo::default()
    });
    GetHomeExchangeWoodInfoRsp {
        wood_info_list: woods.collect(),
        ..GetHomeExchangeWoodInfoRsp::default()
    }
}

pub(crate) fn on_exchange(
    world: &mut World,
    ctx: &HandlerCtx,
    req: HomeExchangeWoodReq,
) -> HomeExchangeWoodRsp {
    let materials: Vec<(ItemId, u32)> = req
        .material_count_map
        .iter()
        .map(|(&item, &count)| (ItemId(item), count))
        .collect();
    let mut rsp = HomeExchangeWoodRsp {
        wood_id: req.wood_id,
        ..HomeExchangeWoodRsp::default()
    };
    match exchange(world, ctx.player, ItemId(req.wood_id), &materials) {
        Ok(wood_count) => rsp.wood_count = wood_count,
        Err(retcode) => rsp.retcode = retcode.0,
    }
    rsp
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    #[test]
    fn an_exchange_pays_cost_per_lot_and_grants_gain_per_lot() {
        let mut harness = Harness::new();
        harness.give(PINE, 10);

        let gained = exchange(&mut harness.world, harness.player, WOOD, &[(PINE, 3)]);

        assert_eq!(gained, Ok(3));
        assert_eq!((harness.count(PINE), harness.count(WOOD)), (1, 3));
    }

    #[test]
    fn exchange_refusals_follow_the_official_order() {
        let mut harness = Harness::new();
        harness.give(PINE, 10);
        let mut run = |materials: &[(ItemId, u32)]| {
            exchange(&mut harness.world, harness.player, WOOD, materials)
        };

        assert_eq!(run(&[]), Err(Retcode::HOME_WORLD_WOOD_MATERIAL_EMPTY));
        assert_eq!(run(&[(WOOD, 1)]), Err(Retcode::FAIL));
        assert_eq!(
            run(&[(ORE, 1)]),
            Err(Retcode::HOME_WORLD_WOOD_MATERIAL_NOT_FOUND)
        );
        assert_eq!(
            run(&[(PINE, 0)]),
            Err(Retcode::HOME_WORLD_WOOD_MATERIAL_COUNT_INVALID)
        );
        assert_eq!(run(&[(PINE, 4)]), Err(Retcode::ITEM_COUNT_NOT_ENOUGH));
        assert_eq!(harness.count(PINE), 10);
    }
}
