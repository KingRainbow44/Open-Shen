use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    RoleCombatCoinChangeReason, RoleCombatEventDetailReq, RoleCombatEventDetailRsp,
    RoleCombatRedrawCardReq, RoleCombatRedrawCardRsp, RoleCombatRefreshRewardAvatarReq,
    RoleCombatRefreshRewardAvatarRsp, RoleCombatSelectCardReq, RoleCombatSelectCardRsp,
    RoleCombatSelectEventReq, RoleCombatSelectEventRsp, RoleCombatSelectRewardAvatarReq,
    RoleCombatSelectRewardAvatarRsp, RoleCombatSkipCardReq, RoleCombatSkipCardRsp,
};
use open_shen_resources::RoleCombatTables;
use open_shen_types::Retcode;
use tracing::{debug, warn};

use crate::event::Card;
use crate::event::popup::{CacheResult, notify_effects, notify_rebate, notify_results};
use crate::handlers::{change_coin, notify_data, run};
use crate::run::cast::CastSource;
use crate::run::{RoleCombat, Run, RunState};
use crate::wire::{card_entry, guid_of};

/// What External Audience Support gives back of a companion event's cost.
const SUPPORT_COIN: u32 = 25;

/// The act end page's pick: an offered alternate joins the Principal Cast.
pub(crate) fn on_select_reward_avatar(
    world: &mut World,
    ctx: &HandlerCtx,
    req: RoleCombatSelectRewardAvatarReq,
) -> RoleCombatSelectRewardAvatarRsp {
    let picked = change_run(world, ctx, |run, _, _| run.pick_avatar(req.index));
    let guid = |source: CastSource| guid_of(world, ctx.player, source).map_or(0, |guid| guid.0);

    match picked {
        Ok(source) => RoleCombatSelectRewardAvatarRsp {
            retcode: Retcode::SUCC.0,
            avatar_guid: guid(source),
            ..RoleCombatSelectRewardAvatarRsp::default()
        },
        Err(retcode) => RoleCombatSelectRewardAvatarRsp {
            retcode: retcode.0,
            ..RoleCombatSelectRewardAvatarRsp::default()
        },
    }
}

pub(crate) fn on_refresh_reward_avatar(
    world: &mut World,
    ctx: &HandlerCtx,
    _req: RoleCombatRefreshRewardAvatarReq,
) -> RoleCombatRefreshRewardAvatarRsp {
    RoleCombatRefreshRewardAvatarRsp {
        retcode: retcode(change_run(world, ctx, |run, _, rng| {
            run.reroll_avatars(rng)
        })),
        ..RoleCombatRefreshRewardAvatarRsp::default()
    }
}

/// The event page asks for its queue whenever it finds none, and with the flag for a reroll.
pub(crate) fn on_select_event(
    world: &mut World,
    ctx: &HandlerCtx,
    req: RoleCombatSelectEventReq,
) -> RoleCombatSelectEventRsp {
    let drawn = change_run(world, ctx, |run, tables, rng| {
        if req.flag {
            return run.reroll_events(tables, rng);
        }

        run.settle_avatar_pick();
        if !run.may_pick_event() {
            return Err(Retcode::FAIL);
        }

        if run.events.is_empty() {
            run.draw_events(tables, rng);
        }

        Ok(())
    });

    RoleCombatSelectEventRsp {
        retcode: retcode(drawn),
        ..RoleCombatSelectEventRsp::default()
    }
}

/// Picks an event of the queue, paying its cost.
pub(crate) fn on_event_detail(
    world: &mut World,
    ctx: &HandlerCtx,
    req: RoleCombatEventDetailReq,
) -> RoleCombatEventDetailRsp {
    let opened = step_run(world, ctx, |run, tables, rng| {
        let cost = run.open_event(tables, req.index, rng)?;

        Ok((cost, run.roll_support(rng)))
    });
    if opened.is_ok() {
        show_opened(world, ctx.player);
    }

    let paid = opened.and_then(|(cost, supporter)| {
        let reason = RoleCombatCoinChangeReason::CARD_COST;
        change_coin(world, ctx.player, -i64::from(cost), reason)?;

        supporter.map_or(Ok(()), |supporter| give_support(world, ctx, supporter))
    });

    RoleCombatEventDetailRsp {
        retcode: retcode(paid),
        ..RoleCombatEventDetailRsp::default()
    }
}

fn give_support(world: &mut World, ctx: &HandlerCtx, supporter: CastSource) -> Result<(), Retcode> {
    let reason = RoleCombatCoinChangeReason::BONUS_REBATE;
    change_coin(world, ctx.player, i64::from(SUPPORT_COIN), reason)?;
    notify_rebate(world, ctx.player, supporter, SUPPORT_COIN);

    Ok(())
}

/// The page goes back to its list only if the reply still finds the run without a battle.
fn show_opened(world: &mut World, player: Entity) {
    if run(world, player).is_none_or(|run| run.state != RunState::ReadyEnterFight) {
        notify_data(world, player);
        return;
    }

    let after_reply = TimerSpec {
        clock: Clock::Wall,
        delay: Duration::ZERO,
        repeat: Repeat::Once,
        owner: player,
        callback: |world, fired| notify_data(world, fired.owner),
        payload: 0,
    };
    if let Err(error) = schedule(world, after_reply) {
        warn!("the picked Theater battle is shown before its reply: {error}");
        notify_data(world, player);
    }
}

pub(crate) fn on_select_card(
    world: &mut World,
    ctx: &HandlerCtx,
    req: RoleCombatSelectCardReq,
) -> RoleCombatSelectCardRsp {
    let taken = change_run(world, ctx, |run, tables, rng| {
        run.take_card(tables, req.index, rng)
    });
    let card = match taken {
        Ok((card, results)) => {
            if matches!(card, Card::Chance(_)) {
                notify_effects(world, ctx.player);
                pay_card(world, ctx, &results);
                notify_results(world, ctx.player, &results);
            }
            card
        }
        Err(retcode) => {
            return RoleCombatSelectCardRsp {
                retcode: retcode.0,
                ..RoleCombatSelectCardRsp::default()
            };
        }
    };

    RoleCombatSelectCardRsp {
        retcode: Retcode::SUCC.0,
        card: Some(card_entry(world, ctx.player, card)),
        ..RoleCombatSelectCardRsp::default()
    }
}

fn pay_card(world: &mut World, ctx: &HandlerCtx, results: &[CacheResult]) {
    let coin = results.iter().map(|result| result.change.coin()).sum();
    let reason = RoleCombatCoinChangeReason::CHANCE_EFFECT;
    if let Err(retcode) = change_coin(world, ctx.player, coin, reason) {
        debug!("{}'s cache coin {coin} is refused: {retcode:?}", ctx.uid);
    }
}

pub(crate) fn on_redraw_card(
    world: &mut World,
    ctx: &HandlerCtx,
    _req: RoleCombatRedrawCardReq,
) -> RoleCombatRedrawCardRsp {
    let redrawn = change_run(world, ctx, Run::redraw_cards);

    RoleCombatRedrawCardRsp {
        retcode: retcode(redrawn),
        ..RoleCombatRedrawCardRsp::default()
    }
}

pub(crate) fn on_skip_card(
    world: &mut World,
    ctx: &HandlerCtx,
    _req: RoleCombatSkipCardReq,
) -> RoleCombatSkipCardRsp {
    let skipped = change_run(world, ctx, |run, _, _| {
        if run.close_event() {
            Ok(())
        } else {
            Err(Retcode::FAIL)
        }
    });

    RoleCombatSkipCardRsp {
        retcode: retcode(skipped),
        ..RoleCombatSkipCardRsp::default()
    }
}

fn retcode<T>(result: Result<T, Retcode>) -> i32 {
    result.map_or_else(|retcode| retcode.0, |_| Retcode::SUCC.0)
}

/// Runs one step of the run and sends the run ahead of the reply.
fn change_run<T>(
    world: &mut World,
    ctx: &HandlerCtx,
    step: impl FnOnce(&mut Run, &RoleCombatTables, &mut WorldRng) -> Result<T, Retcode>,
) -> Result<T, Retcode> {
    let done = step_run(world, ctx, step);
    if done.is_ok() {
        notify_data(world, ctx.player);
    }

    done
}

/// A refused step changes nothing.
fn step_run<T>(
    world: &mut World,
    ctx: &HandlerCtx,
    step: impl FnOnce(&mut Run, &RoleCombatTables, &mut WorldRng) -> Result<T, Retcode>,
) -> Result<T, Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let done = world.resource_scope(|world, mut rng: Mut<WorldRng>| {
        let mut role_combat = world
            .get_mut::<RoleCombat>(ctx.player)
            .ok_or(Retcode::FAIL)?;
        let run = role_combat.bypass_change_detection().run.as_mut();
        let done = step(run.ok_or(Retcode::FAIL)?, data.role_combat(), &mut rng)?;
        role_combat.set_changed();

        Ok(done)
    });

    if let Err(retcode) = &done {
        debug!("{}'s Theater step is refused: {retcode:?}", ctx.uid);
    }

    done
}

#[cfg(test)]
mod tests {
    use open_shen_proto::Command;
    use open_shen_proto::game::role_combat_chance_result::Detail;
    use open_shen_proto::game::{
        RoleCombatChanceEffectNotify, RoleCombatChanceResultNotify, RoleCombatCoinChangeNotify,
        RoleCombatDataNotify, RoleCombatState,
    };

    use super::*;
    use crate::event::CardKind;
    use crate::fight::settle::{ActOutcome, ActReport, on_act_settled};
    use crate::testing::*;

    fn ask_events(harness: &mut Harness, flag: bool) -> i32 {
        let req = RoleCombatSelectEventReq { flag, ..RoleCombatSelectEventReq::default() };
        let rsp: RoleCombatSelectEventRsp = harness.request(req);

        rsp.retcode
    }

    fn run_of(harness: &Harness) -> Run {
        run(&harness.world, harness.player).cloned().unwrap()
    }

    #[test]
    fn the_event_page_gets_its_queue_once_and_a_reroll_spends_a_refresh() {
        let mut harness = picked();

        let first = ask_events(&mut harness, false);
        let queue = run_of(&harness).events;
        let sent = theater_kinds(&harness.sent());
        ask_events(&mut harness, false);

        assert_eq!(
            (first, sent),
            (Retcode::SUCC.0, vec![RoleCombatDataNotify::KIND])
        );
        assert_eq!(run_of(&harness).events, queue);
        assert_eq!(ask_events(&mut harness, true), Retcode::SUCC.0);
        assert_eq!(run_of(&harness).event_refreshes, EVENT_REFRESHES - 1);
    }

    /// The coin External Audience Support gave back of a companion's 80, by the world's own dice.
    fn supported(harness: &Harness) -> u32 {
        let back = run_of(harness).coin - (OPENING_COIN - 80);
        assert!([0, SUPPORT_COIN].contains(&back), "{back} coin back");

        back
    }

    #[test]
    fn a_companion_is_paid_then_picked() {
        let mut harness = picked();
        ask_events(&mut harness, false);
        let event = crate::event::Event::companion();
        let mut role_combat = harness.world.get_mut::<RoleCombat>(harness.player).unwrap();
        role_combat.run.as_mut().unwrap().events[1] = event;

        let req = RoleCombatEventDetailReq { index: 1, ..RoleCombatEventDetailReq::default() };
        let opened: RoleCombatEventDetailRsp = harness.request(req);
        supported(&harness);
        let card: RoleCombatSelectCardRsp = harness.request(RoleCombatSelectCardReq::default());

        assert_eq!(opened.retcode, Retcode::SUCC.0);
        assert_eq!(
            card.card.map(|card| card.avatar_guid),
            Some(harness.guid(ALTERNATE).0)
        );
        assert!(run_of(&harness).alternates.is_empty());
    }

    /// The harness with a cache event open on `chance`.
    fn offering(chance: u32) -> Harness {
        let mut harness = picked();
        ask_events(&mut harness, false);
        let mut role_combat = harness.world.get_mut::<RoleCombat>(harness.player).unwrap();
        let run = role_combat.run.as_mut().unwrap();
        run.events[1] = crate::event::Event {
            kind: CardKind::Chance,
            cards: vec![Card::Chance(chance)],
            ..crate::event::Event::companion()
        };
        run.picked = Some(1);
        harness.sent();

        harness
    }

    #[test]
    fn a_cache_names_its_effects_before_the_popup_of_the_coin_it_paid() {
        let mut harness = offering(COIN_CHANCE);

        let _: RoleCombatSelectCardRsp = harness.request(RoleCombatSelectCardReq::default());
        let sent = harness.sent();

        let kinds: Vec<_> = sent.iter().map(|packet| packet.kind()).collect();
        let place = |kind| kinds.iter().position(|other| *other == kind).unwrap();
        assert!(
            place(RoleCombatChanceEffectNotify::KIND) < place(RoleCombatChanceResultNotify::KIND)
        );
        let results = sent
            .into_iter()
            .find_map(|packet| RoleCombatChanceResultNotify::try_from(packet).ok())
            .unwrap()
            .result_list;
        let gained = run_of(&harness).coin - OPENING_COIN;
        assert_eq!(results.len(), 1);
        assert_eq!(
            (results[0].chance_id, results[0].is_add),
            (COIN_CHANCE, true)
        );
        assert!(
            matches!(&results[0].detail, Some(Detail::CoinResult(coin)) if coin.coin == gained)
        );
    }

    #[test]
    fn a_reserve_follows_the_cost_that_leaves_no_coin_as_its_own_change() {
        let mut harness = picked();
        let player = harness.player;
        let mut role_combat = harness.world.get_mut::<RoleCombat>(player).unwrap();
        role_combat.run.as_mut().unwrap().effects.coin_reserve = 80;
        harness.sent();

        let cost = RoleCombatCoinChangeReason::CARD_COST;
        change_coin(&mut harness.world, player, -i64::from(OPENING_COIN), cost).unwrap();
        harness.settle();

        let changes: Vec<_> = harness
            .sent_of::<RoleCombatCoinChangeNotify>()
            .iter()
            .map(|notify| (notify.reason, notify.coin))
            .collect();
        let effect = RoleCombatCoinChangeReason::CHANCE_EFFECT;
        assert_eq!(changes, [(cost, 0), (effect, 80)]);
    }

    #[test]
    fn support_gives_a_part_of_the_cost_back() {
        let mut harness = picked();
        let ctx = harness.ctx();
        harness.sent();

        give_support(&mut harness.world, &ctx, CastSource::Own(ALTERNATE)).unwrap();
        harness.settle();

        let sent = harness.sent_of::<open_shen_proto::game::RoleCombatBonusRebateNotify>();
        let shown = sent.iter().map(|notify| (notify.avatar_guid, notify.coin));
        assert!(shown.eq([(harness.guid(ALTERNATE).0, SUPPORT_COIN)]));
        assert_eq!(run_of(&harness).coin, OPENING_COIN + SUPPORT_COIN);
    }

    #[test]
    fn a_picked_battle_is_shown_after_the_reply_and_an_opened_companion_before_it() {
        let mut harness = picked();
        ask_events(&mut harness, false);
        let mut role_combat = harness.world.get_mut::<RoleCombat>(harness.player).unwrap();
        role_combat.run.as_mut().unwrap().events[1] = crate::event::Event::companion();
        harness.sent();

        let mut open = |index| {
            let req = RoleCombatEventDetailReq { index, ..RoleCombatEventDetailReq::default() };
            let _: RoleCombatEventDetailRsp = harness.request(req);
            let before = harness.sent_of::<RoleCombatDataNotify>().len();
            harness.fire_timers();

            (before, harness.sent_of::<RoleCombatDataNotify>())
        };
        let battle = open(0);
        let companion = open(1);

        assert_eq!((battle.0, battle.1.len()), (0, 1));
        let state = battle.1[0].data.as_ref().map(|data| data.state);
        assert_eq!(state, Some(RoleCombatState::READY_ENTER_FIGHT));
        // The data, once more with the coin paid, and once more if some of it came back.
        let coin_back = usize::from(supported(&harness) > 0);
        assert_eq!((companion.0, companion.1.len()), (2 + coin_back, 0));
    }

    #[test]
    fn a_won_act_s_alternate_joins_and_opens_the_events() {
        let mut harness = in_act();
        let player = harness.player;
        let report = ActReport {
            outcome: ActOutcome::Success,
            use_time: 1,
            guard_hp: 0,
        };
        on_act_settled(&mut harness.world, player, report);

        let picked: RoleCombatSelectRewardAvatarRsp =
            harness.request(RoleCombatSelectRewardAvatarReq::default());

        assert_eq!(picked.retcode, Retcode::SUCC.0);
        assert_eq!(picked.avatar_guid, harness.guid(ALTERNATE).0);
        assert_eq!(run_of(&harness).state, RunState::ReadySelectCard);
    }

    #[test]
    fn every_step_is_refused_without_a_run() {
        let mut harness = Harness::new();

        let pick: RoleCombatSelectRewardAvatarRsp =
            harness.request(RoleCombatSelectRewardAvatarReq::default());
        let refresh: RoleCombatRefreshRewardAvatarRsp =
            harness.request(RoleCombatRefreshRewardAvatarReq::default());
        let detail: RoleCombatEventDetailRsp = harness.request(RoleCombatEventDetailReq::default());
        let card: RoleCombatSelectCardRsp = harness.request(RoleCombatSelectCardReq::default());
        let redraw: RoleCombatRedrawCardRsp = harness.request(RoleCombatRedrawCardReq::default());
        let skip: RoleCombatSkipCardRsp = harness.request(RoleCombatSkipCardReq::default());

        let retcodes = [
            pick.retcode,
            refresh.retcode,
            ask_events(&mut harness, false),
            detail.retcode,
            card.retcode,
            redraw.retcode,
            skip.retcode,
        ];
        assert_eq!(retcodes, [Retcode::FAIL.0; 7]);
    }
}
