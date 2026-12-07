use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    RoleCombatEventDetailReq, RoleCombatEventDetailRsp, RoleCombatRedrawCardReq,
    RoleCombatRedrawCardRsp, RoleCombatRefreshRewardAvatarReq, RoleCombatRefreshRewardAvatarRsp,
    RoleCombatSelectCardReq, RoleCombatSelectCardRsp, RoleCombatSelectEventReq,
    RoleCombatSelectEventRsp, RoleCombatSelectRewardAvatarReq, RoleCombatSelectRewardAvatarRsp,
    RoleCombatSkipCardReq, RoleCombatSkipCardRsp,
};
use open_shen_types::Retcode;
use tracing::debug;

use crate::handlers::run;
use crate::run::RunState;

/// 666 picks from the run's offered avatars.
///
/// Nothing is offered until the offer rule is known.
pub(crate) fn on_select_reward_avatar(
    _world: &mut World,
    ctx: &HandlerCtx,
    req: RoleCombatSelectRewardAvatarReq,
) -> RoleCombatSelectRewardAvatarRsp {
    RoleCombatSelectRewardAvatarRsp {
        retcode: refuse_pick(ctx, "reward avatar", req.index).0,
        ..RoleCombatSelectRewardAvatarRsp::default()
    }
}

pub(crate) fn on_refresh_reward_avatar(
    world: &mut World,
    ctx: &HandlerCtx,
    _req: RoleCombatRefreshRewardAvatarReq,
) -> RoleCombatRefreshRewardAvatarRsp {
    RoleCombatRefreshRewardAvatarRsp {
        retcode: refresh(world, ctx.player, RunState::ReadySelectAvatar).0,
        ..RoleCombatRefreshRewardAvatarRsp::default()
    }
}

/// 25191 leads on to the card page, which would sit empty while no card is offered.
pub(crate) fn on_select_event(
    _world: &mut World,
    ctx: &HandlerCtx,
    req: RoleCombatSelectEventReq,
) -> RoleCombatSelectEventRsp {
    RoleCombatSelectEventRsp {
        retcode: refuse_pick(ctx, "event", u32::from(req.flag)).0,
        ..RoleCombatSelectEventRsp::default()
    }
}

/// A `SUCC` moves the client to the card page, empty while no card is offered.
pub(crate) fn on_event_detail(
    _world: &mut World,
    ctx: &HandlerCtx,
    req: RoleCombatEventDetailReq,
) -> RoleCombatEventDetailRsp {
    RoleCombatEventDetailRsp {
        retcode: refuse_pick(ctx, "event detail", req.index).0,
        ..RoleCombatEventDetailRsp::default()
    }
}

/// 26711 picks from the run's offered cards.
///
/// Nothing is offered until the card pool is known.
pub(crate) fn on_select_card(
    _world: &mut World,
    ctx: &HandlerCtx,
    req: RoleCombatSelectCardReq,
) -> RoleCombatSelectCardRsp {
    RoleCombatSelectCardRsp {
        retcode: refuse_pick(ctx, "card", req.index).0,
        ..RoleCombatSelectCardRsp::default()
    }
}

pub(crate) fn on_redraw_card(
    world: &mut World,
    ctx: &HandlerCtx,
    _req: RoleCombatRedrawCardReq,
) -> RoleCombatRedrawCardRsp {
    RoleCombatRedrawCardRsp {
        retcode: refresh(world, ctx.player, RunState::ReadySelectCard).0,
        ..RoleCombatRedrawCardRsp::default()
    }
}

pub(crate) fn on_skip_card(
    world: &mut World,
    ctx: &HandlerCtx,
    _req: RoleCombatSkipCardReq,
) -> RoleCombatSkipCardRsp {
    RoleCombatSkipCardRsp {
        retcode: step(world, ctx.player, RunState::ReadySelectCard).0,
        ..RoleCombatSkipCardRsp::default()
    }
}

fn refuse_pick(ctx: &HandlerCtx, what: &str, index: u32) -> Retcode {
    debug!(
        "{} picked Theater {what} {index}, but nothing is offered",
        ctx.uid
    );
    Retcode::FAIL
}

/// Nothing offered is there to draw again, and the refresh count is server data we lack.
fn refresh(world: &World, player: Entity, state: RunState) -> Retcode {
    let retcode = step(world, player, state);
    if retcode != Retcode::SUCC {
        return retcode;
    }

    Retcode::ROLE_COMBAT_REFRESH_COUNT_NOT_ENOUGH
}

/// `SUCC` while a run waits in `state`.
///
/// Which state the step moves it to is not recovered.
fn step(world: &World, player: Entity, state: RunState) -> Retcode {
    if run(world, player).is_some_and(|run| run.state == state) {
        Retcode::SUCC
    } else {
        Retcode::FAIL
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::role_combat_avatar_pick::Detail;
    use open_shen_proto::game::{RoleCombatAvatarPick, RoleCombatSelectAvatarReq};

    use super::*;
    use crate::run::{RoleCombat, Run};
    use crate::testing::*;

    /// A run of Furina at `DIFFICULTY` in `state`, the cast pick's packets dropped.
    fn run_in(state: RunState) -> Harness {
        let pick = RoleCombatAvatarPick {
            detail: Some(Detail::AvatarId(FURINA.0)),
            ..RoleCombatAvatarPick::default()
        };

        let req = RoleCombatSelectAvatarReq {
            pick_list: vec![pick],
            difficulty_id: DIFFICULTY,
            ..RoleCombatSelectAvatarReq::default()
        };

        let mut harness = Harness::new();
        harness.select(req);
        let mut role_combat = harness.world.get_mut::<RoleCombat>(harness.player).unwrap();
        role_combat.run.as_mut().unwrap().state = state;
        harness.sent();

        harness
    }

    fn run(harness: &Harness) -> Option<Run> {
        let role_combat = harness.world.get::<RoleCombat>(harness.player)?;
        role_combat.run.clone()
    }

    /// Each between-acts request's retcode, in the order the flow reaches them.
    fn answers(harness: &mut Harness) -> [i32; 7] {
        let pick: RoleCombatSelectRewardAvatarRsp =
            harness.request(RoleCombatSelectRewardAvatarReq::default());
        let refresh: RoleCombatRefreshRewardAvatarRsp =
            harness.request(RoleCombatRefreshRewardAvatarReq::default());
        let event: RoleCombatSelectEventRsp = harness.request(RoleCombatSelectEventReq::default());
        let detail: RoleCombatEventDetailRsp = harness.request(RoleCombatEventDetailReq::default());
        let card: RoleCombatSelectCardRsp = harness.request(RoleCombatSelectCardReq::default());
        let redraw: RoleCombatRedrawCardRsp = harness.request(RoleCombatRedrawCardReq::default());
        let skip: RoleCombatSkipCardRsp = harness.request(RoleCombatSkipCardReq::default());

        [
            pick.retcode,
            refresh.retcode,
            event.retcode,
            detail.retcode,
            card.retcode,
            redraw.retcode,
            skip.retcode,
        ]
    }

    #[test]
    fn every_between_acts_request_is_refused_without_a_run() {
        let mut harness = Harness::new();

        let retcodes = answers(&mut harness);

        assert_eq!(retcodes, [Retcode::FAIL.0; 7]);
    }

    #[test]
    fn the_card_steps_answer_in_ready_select_card_and_leave_the_run_as_it_was() {
        let mut harness = run_in(RunState::ReadySelectCard);
        let before = run(&harness);

        let retcodes = answers(&mut harness);

        let expected = [
            Retcode::FAIL.0,
            Retcode::FAIL.0,
            Retcode::FAIL.0,
            Retcode::FAIL.0,
            Retcode::FAIL.0,
            Retcode::ROLE_COMBAT_REFRESH_COUNT_NOT_ENOUGH.0,
            Retcode::SUCC.0,
        ];
        assert_eq!(retcodes, expected);
        assert_eq!(run(&harness), before);
        assert!(theater_kinds(&harness.sent()).is_empty());
    }

    #[test]
    fn the_reward_avatar_steps_answer_in_ready_select_avatar_with_nothing_offered() {
        let mut harness = run_in(RunState::ReadySelectAvatar);
        let before = run(&harness);

        let retcodes = answers(&mut harness);

        let expected = [
            Retcode::FAIL.0,
            Retcode::ROLE_COMBAT_REFRESH_COUNT_NOT_ENOUGH.0,
            Retcode::FAIL.0,
            Retcode::FAIL.0,
            Retcode::FAIL.0,
            Retcode::FAIL.0,
            Retcode::FAIL.0,
        ];
        assert_eq!(retcodes, expected);
        assert_eq!(run(&harness), before);
        assert!(theater_kinds(&harness.sent()).is_empty());
    }
}
