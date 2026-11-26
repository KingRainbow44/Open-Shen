//! Quest bargains after official `Bargain` and `PlayerTalkComp`; runtime only, as official.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_player_core::item::{Cost, check_cost, count, pay};
use open_shen_proto::game::{self as wire, ActionReasonType, BargainResultType};
use open_shen_resources::{BargainRow, QuestContent, QuestExec};
use open_shen_types::{ItemCount, Retcode};
use tracing::debug;

use crate::content::{ContentCx, ContentEvent, ItemChange, Step, first_is};
use crate::event::BargainFinished;
use crate::exec::{ExecCx, ExecError, ExecParams};
use crate::notify::{audience, uid};
use crate::tables;
use crate::trigger::update;

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct Bargains(pub(crate) BTreeMap<u32, Bargain>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Bargain {
    pub state: BargainState,
    pub mood: i32,
    pub expected: u32,
    pub low_limit: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BargainState {
    Unstarted,
    Started,
    Succeeded,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Offer {
    pub result: BargainResultType,
    /// Official leaves it unset on a `COMPLETE_FAIL`.
    pub param: Option<u32>,
    pub bargain: Bargain,
}

/// Official `startBargain`: a started bargain is left alone, any other draws its price again.
pub fn start(world: &mut World, player: Entity, id: u32) -> Result<(), Retcode> {
    let data = tables(world);
    let row = data.quest().bargains.get(id).ok_or(Retcode::FAIL)?;
    let bargains = world.get::<Bargains>(player).ok_or(Retcode::FAIL)?;
    if bargains
        .0
        .get(&id)
        .is_some_and(|bargain| bargain.state == BargainState::Started)
    {
        return Ok(());
    }
    let bargain = draw(&mut world.resource_mut(), row)?;

    if let Some(mut bargains) = world.get_mut::<Bargains>(player) {
        bargains.0.insert(id, bargain);
    }
    if let Some(uid) = audience(world, player) {
        let notify = wire::BargainStartNotify {
            bargain_id: id,
            snapshot: Some(snapshot(id, &bargain)),
            ..Default::default()
        };
        send(world, Recipient::Player(uid), notify);
    }
    Ok(())
}

/// Official `Bargain::activate`: both ends included, reversed ends swapped.
fn draw(rng: &mut WorldRng, row: &BargainRow) -> Result<Bargain, Retcode> {
    let (&[price_a, price_b], &[mood_a, mood_b]) = (&row.expected_value[..], &row.random_mood[..])
    else {
        return Err(Retcode::FAIL);
    };
    let expected = rng.range(price_a.min(price_b)..=price_a.max(price_b));
    let mood = rng.range(mood_a.min(mood_b)..=mood_a.max(mood_b));

    Ok(Bargain {
        state: BargainState::Started,
        mood: mood as i32,
        expected,
        low_limit: expected.wrapping_sub(row.space),
    })
}

fn snapshot(id: u32, bargain: &Bargain) -> wire::BargainSnapshot {
    wire::BargainSnapshot {
        price_low_limit: bargain.low_limit,
        expected_price: bargain.expected,
        bargain_id: id,
        cur_mood: bargain.mood,
        ..Default::default()
    }
}

/// Official `stopBargain`: back to unstarted, told only when it was running.
pub fn stop(world: &mut World, player: Entity, id: u32) -> Result<(), Retcode> {
    let mut bargains = world.get_mut::<Bargains>(player);
    let bargain = bargains
        .as_mut()
        .and_then(|bargains| bargains.0.get_mut(&id));
    let bargain = bargain.ok_or(Retcode::FAIL)?;
    let was_running = bargain.state == BargainState::Started;
    bargain.state = BargainState::Unstarted;

    if let Some(uid) = audience(world, player).filter(|_| was_running) {
        let notify = wire::BargainTerminateNotify {
            bargain_id: id,
            ..Default::default()
        };
        send(world, Recipient::Player(uid), notify);
    }
    Ok(())
}

/// Official `Bargain::offerPrice`, without the item payment of a success.
pub(crate) fn offer(row: &BargainRow, bargain: &Bargain, price: u32) -> Result<Offer, Retcode> {
    if bargain.state != BargainState::Started || row.space == 0 {
        return Err(Retcode::FAIL);
    }
    let mut bargain = *bargain;
    let ratio = price.wrapping_sub(bargain.low_limit) as i32 as f32 / row.space as i32 as f32;

    if price < bargain.low_limit {
        let deduction = row.single_fail_mood_deduction as i32;
        bargain.mood = bargain.mood.wrapping_sub(deduction);
        if bargain.mood < row.mood_low_limit {
            bargain.state = BargainState::Failed;
            let result = BargainResultType::COMPLETE_FAIL;
            return Ok(Offer {
                result,
                param: None,
                bargain,
            });
        }
        let param = u32::from(ratio >= -0.3);
        let result = BargainResultType::SINGLE_FAIL;
        return Ok(Offer {
            result,
            param: Some(param),
            bargain,
        });
    }

    bargain.state = BargainState::Succeeded;
    let param = if price > bargain.expected {
        0
    } else if ratio <= 0.3 {
        2
    } else {
        1
    };
    let result = BargainResultType::COMPLETE_SUCC;
    Ok(Offer {
        result,
        param: Some(param),
        bargain,
    })
}

/// Official `clientOfferPrice`.
pub(crate) fn on_offer_price(
    world: &mut World,
    ctx: &HandlerCtx,
    req: wire::BargainOfferPriceReq,
) -> wire::BargainOfferPriceRsp {
    match haggle(world, ctx.player, req.bargain_id, req.price) {
        Ok(offer) => wire::BargainOfferPriceRsp {
            result_param: offer.param.unwrap_or(0),
            bargain_result: offer.result,
            cur_mood: offer.bargain.mood,
            ..Default::default()
        },
        Err(code) => wire::BargainOfferPriceRsp {
            retcode: code.0,
            ..Default::default()
        },
    }
}

fn haggle(world: &mut World, player: Entity, id: u32, price: u32) -> Result<Offer, Retcode> {
    let bargain = unfinished(world, player, id)?;
    let data = tables(world);
    let row = data.quest().bargains.get(id).ok_or(Retcode::FAIL)?;
    let offer = offer(row, &bargain, price)?;
    if let Some(mut bargains) = world.get_mut::<Bargains>(player) {
        bargains.0.insert(id, offer.bargain);
    }

    let succeeded = offer.result == BargainResultType::COMPLETE_SUCC;
    if succeeded && row.delete_item {
        let cost = Cost(vec![ItemCount {
            item: row.item_id,
            count: price,
        }]);
        if let Ok(token) = check_cost(world, player, &cost, ActionReasonType::BARGAIN_DEDUCT) {
            pay(world, token);
        }
    }
    if offer.result != BargainResultType::SINGLE_FAIL {
        let bargain = id;
        update(world, player, ContentEvent::Bargain { bargain, succeeded });
        if let Some(uid) = uid(world, player) {
            let finished = BargainFinished {
                uid,
                bargain_id: id,
                succeeded,
            };
            emit(world, finished);
        }
    }
    Ok(offer)
}

/// Official `getBargainData`'s checks: never started 404, ended 405.
fn unfinished(world: &World, player: Entity, id: u32) -> Result<Bargain, Retcode> {
    let bargains = world.get::<Bargains>(player);
    let bargain = bargains.and_then(|bargains| bargains.0.get(&id).copied());
    let bargain = bargain.ok_or(Retcode::BARGAIN_NOT_ACTIVATED)?;
    match bargain.state {
        BargainState::Succeeded | BargainState::Failed => Err(Retcode::BARGAIN_FINISHED),
        BargainState::Unstarted | BargainState::Started => Ok(bargain),
    }
}

pub(crate) fn on_get_data(
    world: &mut World,
    ctx: &HandlerCtx,
    req: wire::GetBargainDataReq,
) -> wire::GetBargainDataRsp {
    let id = req.bargain_id;
    match unfinished(world, ctx.player, id) {
        Ok(bargain) => wire::GetBargainDataRsp {
            snapshot: Some(snapshot(id, &bargain)),
            bargain_id: id,
            ..Default::default()
        },
        Err(code) => wire::GetBargainDataRsp {
            retcode: code.0,
            bargain_id: id,
            ..Default::default()
        },
    }
}

pub(crate) fn on_get_all_activated(
    world: &mut World,
    ctx: &HandlerCtx,
    _: wire::GetAllActivatedBargainDataReq,
) -> wire::GetAllActivatedBargainDataRsp {
    let bargains = world.get::<Bargains>(ctx.player);
    let started = bargains.into_iter().flat_map(|bargains| bargains.0.iter());
    let started = started.filter(|(_, bargain)| bargain.state == BargainState::Started);

    wire::GetAllActivatedBargainDataRsp {
        snapshot_list: started
            .map(|(&id, bargain)| snapshot(id, bargain))
            .collect(),
        ..Default::default()
    }
}

pub(crate) fn bargain_succ(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    ended(content, event, true)
}

pub(crate) fn bargain_fail(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    ended(content, event, false)
}

fn ended(content: &QuestContent, event: &ContentEvent, won: bool) -> Option<Step> {
    let ContentEvent::Bargain { bargain, succeeded } = *event else {
        return None;
    };
    (succeeded == won && first_is(content, bargain)).then_some(Step::Set(1))
}

/// Official `isPlayerItemLessThanBargainLimit`: an unfinished bargain's top price is unaffordable.
pub(crate) fn below_limit(world: &World, player: Entity, id: u32) -> bool {
    let data = tables(world);
    let Some(row) = data.quest().bargains.get(id) else {
        return false;
    };
    let &[_, top] = &row.expected_value[..] else {
        return false;
    };
    let bargains = world.get::<Bargains>(player);
    let unfinished = bargains
        .and_then(|bargains| bargains.0.get(&id))
        .is_some_and(|bargain| {
            !matches!(
                bargain.state,
                BargainState::Succeeded | BargainState::Failed
            )
        });

    unfinished && count(world, player, row.item_id) < top
}

/// Official matches any lost item, then reads the bargain; nothing sets it back to 0.
pub(crate) fn item_less_than_bargain(
    cx: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::Item {
        change: ItemChange::Lost(_),
        ..
    } = event
    else {
        return None;
    };
    let id = u32::try_from(*content.params.first()?).ok()?;
    below_limit(cx.world, cx.player, id).then_some(Step::Set(1))
}

pub(crate) fn item_less_than_bargain_now(cx: &ContentCx, content: &QuestContent) -> Option<u32> {
    let id = u32::try_from(*content.params.first()?).ok()?;
    below_limit(cx.world, cx.player, id).then_some(1)
}

/// Official ignores what `startBargain` answers; only a bad param fails the exec.
pub(crate) fn start_bargain(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let id = ExecParams::of(exec).u32(0)?;

    if let Err(code) = start(cx.world, cx.player, id) {
        debug!("quest {}: bargain {id} not started: {code:?}", cx.quest);
    }
    Ok(())
}

pub(crate) fn stop_bargain(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let id = ExecParams::of(exec).u32(0)?;

    if let Err(code) = stop(cx.world, cx.player, id) {
        debug!("quest {}: bargain {id} not stopped: {code:?}", cx.quest);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::item::{ActionReason, grant};
    use open_shen_resources::QuestContentType;
    use open_shen_types::MainQuestId;

    use super::*;
    use crate::api::state;
    use crate::gate::Gate;
    use crate::ops::{AcceptSource, QuestOp};
    use crate::state::QuestState;
    use crate::testing::{BARGAIN, BARGAIN_QUEST, Harness, MATERIAL, content};

    fn row() -> BargainRow {
        BargainRow {
            id: 1,
            space: 50,
            mood_low_limit: 30,
            single_fail_mood_deduction: 30,
            ..BargainRow::default()
        }
    }

    fn running(mood: i32) -> Bargain {
        Bargain {
            state: BargainState::Started,
            mood,
            expected: 150,
            low_limit: 100,
        }
    }

    fn result(offer: &Offer) -> (BargainResultType, Option<u32>, BargainState, i32) {
        (
            offer.result,
            offer.param,
            offer.bargain.state,
            offer.bargain.mood,
        )
    }

    #[test]
    fn an_offer_below_the_limit_costs_mood() {
        let near = offer(&row(), &running(90), 85).unwrap();
        let far = offer(&row(), &running(90), 84).unwrap();

        let single = BargainResultType::SINGLE_FAIL;
        assert_eq!(result(&near), (single, Some(1), BargainState::Started, 60));
        assert_eq!(result(&far), (single, Some(0), BargainState::Started, 60));
    }

    #[test]
    fn an_offer_that_drops_the_mood_under_its_limit_fails_the_bargain() {
        let last = offer(&row(), &running(59), 99).unwrap();

        let fail = BargainResultType::COMPLETE_FAIL;
        assert_eq!(result(&last), (fail, None, BargainState::Failed, 29));
    }

    #[test]
    fn a_mood_landing_on_its_limit_still_haggles() {
        let edge = offer(&row(), &running(60), 99).unwrap();

        assert_eq!(edge.result, BargainResultType::SINGLE_FAIL);
        assert_eq!(edge.bargain.mood, 30);
    }

    #[test]
    fn an_offer_at_or_above_the_limit_succeeds_graded_by_how_close() {
        let succ = BargainResultType::COMPLETE_SUCC;
        let graded = |price| {
            let offer = offer(&row(), &running(90), price).unwrap();
            assert_eq!(
                (offer.result, offer.bargain.state),
                (succ, BargainState::Succeeded)
            );
            offer.param
        };

        assert_eq!(graded(100), Some(2));
        assert_eq!(graded(115), Some(2));
        assert_eq!(graded(116), Some(1));
        assert_eq!(graded(150), Some(1));
        assert_eq!(graded(151), Some(0));
    }

    #[test]
    fn an_unstarted_finished_or_spaceless_bargain_refuses_an_offer() {
        let at = |state| Bargain {
            state,
            ..running(90)
        };
        let spaceless = BargainRow { space: 0, ..row() };

        for state in [
            BargainState::Unstarted,
            BargainState::Succeeded,
            BargainState::Failed,
        ] {
            assert_eq!(offer(&row(), &at(state), 120), Err(Retcode::FAIL));
        }
        assert_eq!(offer(&spaceless, &running(90), 120), Err(Retcode::FAIL));
    }

    #[test]
    fn start_draws_from_the_row_and_leaves_a_running_bargain_alone() {
        let mut harness = Harness::new();

        assert_eq!(
            start(&mut harness.world, harness.player, 4242),
            Err(Retcode::FAIL)
        );
        start(&mut harness.world, harness.player, BARGAIN).unwrap();
        let notify: wire::BargainStartNotify = harness.only_sent();
        let bargain = harness.world.get::<Bargains>(harness.player).unwrap().0[&BARGAIN];
        assert!((100..=200).contains(&bargain.expected));
        assert!((80..=90).contains(&bargain.mood));
        assert_eq!(bargain.low_limit, bargain.expected - 50);
        let snapshot = notify.snapshot.unwrap();
        assert_eq!(
            (notify.bargain_id, snapshot.expected_price),
            (BARGAIN, bargain.expected)
        );

        start(&mut harness.world, harness.player, BARGAIN).unwrap();

        assert!(harness.sent().is_empty());
    }

    #[test]
    fn stop_tells_the_client_only_about_a_running_bargain() {
        let mut harness = Harness::new();
        assert_eq!(
            stop(&mut harness.world, harness.player, BARGAIN),
            Err(Retcode::FAIL)
        );
        start(&mut harness.world, harness.player, BARGAIN).unwrap();
        harness.sent();

        stop(&mut harness.world, harness.player, BARGAIN).unwrap();
        let notify: wire::BargainTerminateNotify = harness.only_sent();
        stop(&mut harness.world, harness.player, BARGAIN).unwrap();

        assert_eq!(notify.bargain_id, BARGAIN);
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn a_won_bargain_pays_and_finishes_the_quest_waiting_on_it() {
        let mut harness = Harness::new();
        let items = [ItemCount {
            item: MATERIAL,
            count: 500,
        }];
        let reason = ActionReason::new(ActionReasonType::GM);
        grant(&mut harness.world, harness.player, &items, reason);
        harness.push(QuestOp::Accept {
            quest: BARGAIN_QUEST,
            source: AcceptSource::Gm,
            gate: Gate::Skip,
        });
        start(&mut harness.world, harness.player, BARGAIN).unwrap();
        harness.settle();
        harness.sent();
        let req = |price| wire::BargainOfferPriceReq {
            bargain_id: BARGAIN,
            price,
            ..Default::default()
        };

        let ctx = harness.ctx();
        let rsp = on_offer_price(&mut harness.world, &ctx, req(200));
        harness.settle();
        let ctx = harness.ctx();
        let again = on_offer_price(&mut harness.world, &ctx, req(200));

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        let succ = BargainResultType::COMPLETE_SUCC;
        assert_eq!(rsp.bargain_result, succ);
        let count = open_shen_player_core::item::count(&harness.world, harness.player, MATERIAL);
        assert_eq!(count, 300);
        assert_eq!(
            state(&harness.world, harness.player, BARGAIN_QUEST),
            QuestState::Finished
        );
        assert_eq!(again.retcode, Retcode::BARGAIN_FINISHED.0);
    }

    fn give(harness: &mut Harness, count: u32) {
        let items = [ItemCount {
            item: MATERIAL,
            count,
        }];
        let reason = ActionReason::new(ActionReasonType::GM);
        grant(&mut harness.world, harness.player, &items, reason);
    }

    fn take(harness: &mut Harness, count: u32) {
        let cost = Cost(vec![ItemCount {
            item: MATERIAL,
            count,
        }]);
        let reason = ActionReasonType::QUEST_ITEM;
        let token = check_cost(&harness.world, harness.player, &cost, reason).unwrap();
        pay(&mut harness.world, token);
        harness.settle();
    }

    fn accept_haggle(harness: &mut Harness) {
        harness.push(QuestOp::Accept {
            quest: BARGAIN_QUEST,
            source: AcceptSource::Gm,
            gate: Gate::Skip,
        });
    }

    fn set_state(harness: &mut Harness, state: BargainState) {
        let mut bargains = harness.world.get_mut::<Bargains>(harness.player).unwrap();
        bargains.0.get_mut(&BARGAIN).unwrap().state = state;
    }

    #[test]
    fn the_bargain_limit_holds_only_under_an_unfinished_bargain_s_top_price() {
        let mut harness = Harness::new();
        give(&mut harness, 199);
        let below = |harness: &Harness, id| below_limit(&harness.world, harness.player, id);
        assert!(!below(&harness, BARGAIN));

        start(&mut harness.world, harness.player, BARGAIN).unwrap();
        assert!(below(&harness, BARGAIN));
        assert!(!below(&harness, 4242));
        set_state(&mut harness, BargainState::Unstarted);
        assert!(below(&harness, BARGAIN));
        set_state(&mut harness, BargainState::Succeeded);
        assert!(!below(&harness, BARGAIN));
        set_state(&mut harness, BargainState::Failed);
        assert!(!below(&harness, BARGAIN));

        set_state(&mut harness, BargainState::Started);
        give(&mut harness, 1);
        assert!(!below(&harness, BARGAIN));
    }

    #[test]
    fn losing_items_under_a_running_bargain_s_top_price_fails_its_quest() {
        let mut harness = Harness::new();
        give(&mut harness, 500);
        accept_haggle(&mut harness);
        start(&mut harness.world, harness.player, BARGAIN).unwrap();
        harness.settle();

        take(&mut harness, 300);
        assert_eq!(
            state(&harness.world, harness.player, BARGAIN_QUEST),
            QuestState::Unfinished
        );
        take(&mut harness, 1);

        assert_eq!(
            state(&harness.world, harness.player, BARGAIN_QUEST),
            QuestState::Failed
        );
    }

    #[test]
    fn a_quest_started_too_poor_for_its_running_bargain_fails_at_once() {
        let mut harness = Harness::new();
        give(&mut harness, 50);
        start(&mut harness.world, harness.player, BARGAIN).unwrap();

        accept_haggle(&mut harness);

        assert_eq!(
            state(&harness.world, harness.player, BARGAIN_QUEST),
            QuestState::Failed
        );
    }

    fn cx(harness: &Harness) -> ContentCx<'_> {
        ContentCx {
            world: &harness.world,
            player: harness.player,
            quest: BARGAIN_QUEST,
            main: MainQuestId(934),
            start_game_minutes: 0,
        }
    }

    #[test]
    fn the_bargain_limit_moves_on_a_lost_item_only_while_unaffordable() {
        let mut harness = Harness::new();
        give(&mut harness, 100);
        start(&mut harness.world, harness.player, BARGAIN).unwrap();
        let limit = content(QuestContentType::ItemLessThanBargain, &[i64::from(BARGAIN)]);
        let changed = |change| ContentEvent::Item {
            item: MATERIAL,
            held: 100,
            change,
        };
        let (lost, obtained) = (
            changed(ItemChange::Lost(1)),
            changed(ItemChange::Obtained(1)),
        );

        let poor = cx(&harness);
        assert_eq!(
            item_less_than_bargain(&poor, &limit, &lost),
            Some(Step::Set(1))
        );
        assert_eq!(item_less_than_bargain(&poor, &limit, &obtained), None);
        assert_eq!(item_less_than_bargain_now(&poor, &limit), Some(1));

        give(&mut harness, 100);
        let rich = cx(&harness);
        assert_eq!(item_less_than_bargain(&rich, &limit, &lost), None);
        assert_eq!(item_less_than_bargain_now(&rich, &limit), None);
    }

    #[test]
    fn the_requests_answer_404_for_a_bargain_never_started() {
        let mut harness = Harness::new();
        let get = wire::GetBargainDataReq {
            bargain_id: BARGAIN,
            ..Default::default()
        };
        let offer = wire::BargainOfferPriceReq {
            bargain_id: BARGAIN,
            price: 1,
            ..Default::default()
        };

        let ctx = harness.ctx();
        let data = on_get_data(&mut harness.world, &ctx, get.clone());
        let ctx = harness.ctx();
        let offered = on_offer_price(&mut harness.world, &ctx, offer);

        assert_eq!(data.retcode, Retcode::BARGAIN_NOT_ACTIVATED.0);
        assert_eq!(offered.retcode, Retcode::BARGAIN_NOT_ACTIVATED.0);
        start(&mut harness.world, harness.player, BARGAIN).unwrap();
        let ctx = harness.ctx();
        let data = on_get_data(&mut harness.world, &ctx, get);
        assert_eq!(data.snapshot.unwrap().bargain_id, BARGAIN);
        let ctx = harness.ctx();
        let all = on_get_all_activated(&mut harness.world, &ctx, Default::default());
        assert_eq!(all.snapshot_list.len(), 1);
    }
}
