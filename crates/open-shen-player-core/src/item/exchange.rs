//! `McoinExchangeHcoinReq`, official `mcoinExchangeHcoin`: Genesis Crystals into Primogems.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    ActionReasonType, McoinExchangeHcoinReq, McoinExchangeHcoinRsp, Retcode,
};
use open_shen_types::ItemCount;
use tracing::warn;

use super::grant::add_hcoin;
use super::pay::{Cost, check_cost, pay};
use super::stacks::{Currency, count};

/// Official `mcoin_exchange_hcoin_ratio_` is slot 2 of this constant.
const PRODUCT_PARAM: &str = "CONST_VALUE_PRODUCT_PARAM";
const RATIO_SLOT: usize = 2;
const REASON: ActionReasonType = ActionReasonType::MCOIN_EXCHANGE_HCOIN;

/// Official checks in order; Primogems go in as official `addHcoin`, debt first and no hint.
pub fn exchange_mcoin(
    world: &mut World,
    player: Entity,
    mcoin_cost: u32,
    hcoin: u32,
) -> Result<(), Retcode> {
    if mcoin_cost == 0 || hcoin == 0 {
        return Err(Retcode::FAIL);
    }

    let data = world.resource::<GameData>().0.clone();
    let Some(ratio) = data.item().const_values.u32_at(PRODUCT_PARAM, RATIO_SLOT) else {
        warn!("no Genesis Crystal exchange ratio in slot {RATIO_SLOT} of {PRODUCT_PARAM}");
        return Err(Retcode::FAIL);
    };
    if mcoin_cost.checked_mul(ratio) != Some(hcoin) {
        return Err(Retcode::FAIL);
    }

    let crystals = ItemCount {
        item: Currency::Genesis.item_id(),
        count: mcoin_cost,
    };
    let token = check_cost(world, player, &Cost(vec![crystals]), REASON)?;
    let held = count(world, player, Currency::Primogem.item_id());
    if held.checked_add(hcoin).is_none() {
        return Err(Retcode::HCOIN_EXCEED_LIMIT);
    }

    pay(world, token);
    add_hcoin(world, player, hcoin);

    Ok(())
}

/// The response echoes both counts whatever the outcome, as official.
pub fn on_mcoin_exchange_hcoin(
    world: &mut World,
    ctx: &HandlerCtx,
    req: McoinExchangeHcoinReq,
) -> McoinExchangeHcoinRsp {
    let result = exchange_mcoin(world, ctx.player, req.mcoin_cost, req.hcoin);
    McoinExchangeHcoinRsp {
        mcoin_cost: req.mcoin_cost,
        hcoin: req.hcoin,
        retcode: result.err().map_or(0, |retcode| retcode.0),
        ..McoinExchangeHcoinRsp::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::{MessageKind, game::ActionReasonType};
    use open_shen_types::ItemCount;

    use super::*;
    use crate::basic::testing::Harness;
    use crate::item::{Currency, add_mcoin, count, grant, set_debt};

    fn with_crystals(genesis: u32) -> Harness {
        let mut harness = Harness::spawned();
        add_mcoin(&mut harness.world, harness.player, genesis);
        harness.settle();
        harness.sent();
        harness
    }

    fn request(harness: &mut Harness, mcoin_cost: u32, hcoin: u32) -> McoinExchangeHcoinRsp {
        let req = McoinExchangeHcoinReq {
            mcoin_cost,
            hcoin,
            ..McoinExchangeHcoinReq::default()
        };
        let ctx = harness.ctx();
        on_mcoin_exchange_hcoin(&mut harness.world, &ctx, req)
    }

    fn held(harness: &Harness, currency: Currency) -> u32 {
        count(&harness.world, harness.player, currency.item_id())
    }

    #[test]
    fn exchanging_pays_the_crystals_and_adds_the_primogems_without_a_hint() {
        let mut harness = with_crystals(100);
        let primogems = held(&harness, Currency::Primogem);

        let rsp = request(&mut harness, 60, 60);

        let expected = McoinExchangeHcoinRsp {
            mcoin_cost: 60,
            hcoin: 60,
            ..McoinExchangeHcoinRsp::default()
        };
        assert_eq!(rsp, expected);
        assert_eq!(held(&harness, Currency::Genesis), 40);
        assert_eq!(held(&harness, Currency::Primogem), primogems + 60);
        harness.settle();
        let kinds: Vec<_> = harness.sent().iter().map(|packet| packet.kind()).collect();
        assert!(kinds.contains(&MessageKind::PlayerPropNotify));
        assert!(!kinds.contains(&MessageKind::ItemAddHintNotify));
    }

    #[test]
    fn a_zero_count_or_a_count_off_the_ratio_fails_and_still_echoes() {
        let mut harness = with_crystals(100);

        for (mcoin_cost, hcoin) in [(0, 0), (10, 0), (0, 10), (10, 11)] {
            let rsp = request(&mut harness, mcoin_cost, hcoin);
            let expected = McoinExchangeHcoinRsp {
                mcoin_cost,
                hcoin,
                retcode: Retcode::FAIL.0,
                ..McoinExchangeHcoinRsp::default()
            };
            assert_eq!(rsp, expected);
        }

        assert_eq!(held(&harness, Currency::Genesis), 100);
    }

    #[test]
    fn short_crystals_or_crystal_debt_is_not_enough() {
        let mut harness = with_crystals(10);
        let short = request(&mut harness, 11, 11);
        assert_eq!(short.retcode, Retcode::MCOIN_NOT_ENOUGH.0);

        set_debt(&mut harness.world, harness.player, Currency::Genesis, 1);
        let owing = request(&mut harness, 5, 5);
        assert_eq!(owing.retcode, Retcode::MCOIN_NOT_ENOUGH.0);

        assert_eq!(held(&harness, Currency::Genesis), 10);
    }

    #[test]
    fn primogems_that_would_wrap_past_u32_are_refused_before_paying() {
        let mut harness = with_crystals(10);
        let player = harness.player;
        let fill = ItemCount {
            item: Currency::Primogem.item_id(),
            count: u32::MAX - held(&harness, Currency::Primogem) - 5,
        };
        let reason = ActionReasonType::MCOIN_EXCHANGE_HCOIN;
        grant(&mut harness.world, player, &[fill], reason.into());

        let rsp = request(&mut harness, 10, 10);

        assert_eq!(rsp.retcode, Retcode::HCOIN_EXCEED_LIMIT.0);
        assert_eq!(held(&harness, Currency::Genesis), 10);
    }
}
