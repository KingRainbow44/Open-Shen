//! World-only dungeon requests: quit, restart, void-out, die option, quick open, lower difficulty.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    DungeonDieOptionReq, DungeonDieOptionRsp, DungeonLowerDifficultyReq, DungeonLowerDifficultyRsp,
    DungeonPlayerDieReq, DungeonPlayerDieRsp, DungeonQuickOpenReq, DungeonQuickOpenRsp,
    DungeonRestartInviteReplyReq, DungeonRestartInviteReplyRsp, DungeonRestartReq,
    DungeonRestartRsp, PlayerDieType, PlayerQuitDungeonReq, PlayerQuitDungeonRsp,
};
use open_shen_types::Retcode;
use open_shen_world_combat::{HpReason, all_avatar_die};
use open_shen_world_scene::enter::is_entering;
use tracing::debug;

use crate::{
    DungeonError,
    enter::{Departure, QuitReason, quit_request, restart_invite},
    instance::{DungeonScene, dungeon_of},
    revive::{DieOption, die_option, revives_used},
};

fn retcode<T>(result: Result<T, DungeonError>) -> Retcode {
    result.map_or_else(|error| error.retcode(), |_| Retcode::SUCC)
}

pub(crate) fn on_quit(
    world: &mut World,
    ctx: &HandlerCtx,
    req: PlayerQuitDungeonReq,
) -> PlayerQuitDungeonRsp {
    let departure = Departure::from_flag(req.is_quit_immediately);
    let retcode = retcode(quit_request(
        world,
        ctx.player,
        departure,
        QuitReason::Client,
    ));

    PlayerQuitDungeonRsp {
        point_id: req.point_id,
        retcode: retcode.0,
        ..PlayerQuitDungeonRsp::default()
    }
}

/// Handles the Continue Challenge restart request.
///
/// The 7.2 client reads only the retcode.
pub(crate) fn on_restart(
    world: &mut World,
    ctx: &HandlerCtx,
    _: DungeonRestartReq,
) -> DungeonRestartRsp {
    let retcode = retcode(restart_invite::request(world, ctx.player));
    DungeonRestartRsp { retcode: retcode.0, ..DungeonRestartRsp::default() }
}

pub(crate) fn on_restart_invite_reply(
    world: &mut World,
    ctx: &HandlerCtx,
    req: DungeonRestartInviteReplyReq,
) -> DungeonRestartInviteReplyRsp {
    let retcode = retcode(restart_invite::reply(world, ctx.player, req.is_accept));
    DungeonRestartInviteReplyRsp {
        retcode: retcode.0,
        ..DungeonRestartInviteReplyRsp::default()
    }
}

pub(crate) fn on_die_option(
    world: &mut World,
    ctx: &HandlerCtx,
    req: DungeonDieOptionReq,
) -> DungeonDieOptionRsp {
    let retcode = match DieOption::from_req(&req) {
        Some(option) => retcode(die_option(world, ctx.player, option)),
        None => Retcode::FAIL,
    };
    let revive_count = dungeon_of(world, ctx.player)
        .and_then(|scene| world.get::<DungeonScene>(scene))
        .map_or(0, revives_used);

    DungeonDieOptionRsp {
        revive_count,
        retcode: retcode.0,
        die_option: req.die_option,
        ..DungeonDieOptionRsp::default()
    }
}

/// The 7.2 client reports its own fall into the void.
pub(crate) fn on_player_die(
    world: &mut World,
    ctx: &HandlerCtx,
    req: DungeonPlayerDieReq,
) -> DungeonPlayerDieRsp {
    let retcode = if is_entering(world, ctx.player) {
        Retcode::PLAYER_IS_ENTER_SCENE
    } else if req.die_type != PlayerDieType::ABYSS {
        debug!(
            "{} reported die type {:?}, only abyss is taken",
            ctx.uid, req.die_type
        );
        Retcode::FAIL
    } else {
        match all_avatar_die(world, ctx.player, HpReason::SubAbyss) {
            Ok(()) => Retcode::SUCC,
            Err(retcode) => retcode,
        }
    };

    DungeonPlayerDieRsp {
        retcode: retcode.0,
        ..DungeonPlayerDieRsp::default()
    }
}

/// Refuses opening a domain from afar, which isn't built.
pub(crate) fn on_quick_open(
    _: &mut World,
    _: &HandlerCtx,
    req: DungeonQuickOpenReq,
) -> DungeonQuickOpenRsp {
    DungeonQuickOpenRsp {
        retcode: Retcode::FEATURE_CLOSED.0,
        dungeon_entry_config_id: req.dungeon_entry_config_id,
        ..DungeonQuickOpenRsp::default()
    }
}

/// Refuses the offer: no dungeon keeps a lowered difficulty.
pub(crate) fn on_lower_difficulty(
    _: &mut World,
    _: &HandlerCtx,
    req: DungeonLowerDifficultyReq,
) -> DungeonLowerDifficultyRsp {
    DungeonLowerDifficultyRsp {
        retcode: Retcode::FEATURE_CLOSED.0,
        dungeon_id: req.dungeon_id,
        dungeon_difficulty_type: req.dungeon_difficulty_type,
        ..DungeonLowerDifficultyRsp::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_types::{LifeState, PlayerDieType as DieType};
    use open_shen_world_combat::Life;
    use open_shen_world_scene::team::on_field;

    use super::*;
    use crate::testing::*;

    fn report(harness: &mut Harness, die_type: PlayerDieType) -> Retcode {
        let req = DungeonPlayerDieReq {
            dungeon_id: FIGHT.0,
            die_type,
            ..DungeonPlayerDieReq::default()
        };
        let rsp: DungeonPlayerDieRsp = harness.request(OWNER, req);

        Retcode(rsp.retcode)
    }

    fn lives(harness: &Harness) -> Vec<(LifeState, DieType)> {
        let player = harness.player(OWNER);
        on_field(&harness.world, player)
            .into_iter()
            .map(|avatar| {
                let life = harness.world.get::<Life>(avatar).unwrap();
                (life.state, life.die_type)
            })
            .collect()
    }

    #[test]
    fn an_abyss_report_kills_the_field_team_with_the_abyss_die_type() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);

        let retcode = report(&mut harness, PlayerDieType::ABYSS);

        assert_eq!(retcode, Retcode::SUCC);
        assert_eq!(lives(&harness), [(LifeState::Dead, DieType::Abyss); 2]);
    }

    #[test]
    fn any_other_die_type_fails_and_kills_nobody() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);

        let retcode = report(&mut harness, PlayerDieType::DRAWN);

        assert_eq!(retcode, Retcode::FAIL);
        assert!(
            lives(&harness)
                .iter()
                .all(|(state, _)| *state == LifeState::Alive)
        );
    }

    #[test]
    fn a_report_during_a_transfer_is_refused_and_kills_nobody() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        let req = PlayerQuitDungeonReq {
            is_quit_immediately: true,
            ..PlayerQuitDungeonReq::default()
        };

        let quit: PlayerQuitDungeonRsp = harness.request(OWNER, req);
        assert_eq!(quit.retcode, 0);
        assert!(harness.entering(OWNER).is_some());

        let retcode = report(&mut harness, PlayerDieType::ABYSS);

        assert_eq!(retcode, Retcode::PLAYER_IS_ENTER_SCENE);
        assert!(
            lives(&harness)
                .iter()
                .all(|(state, _)| *state == LifeState::Alive)
        );
    }
}
