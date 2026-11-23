//! The world-only dungeon requests: quit, restart and the all-dead prompt's option.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    DungeonDieOptionReq, DungeonDieOptionRsp, DungeonRestartReq, DungeonRestartRsp,
    PlayerQuitDungeonReq, PlayerQuitDungeonRsp,
};
use open_shen_types::Retcode;

use crate::enter::{Departure, RestartReason, quit_request, restart};
use crate::instance::{DungeonScene, dungeon_of};
use crate::revive::{DieOption, die_option, revives_used};

fn retcode<T>(result: Result<T, crate::DungeonError>) -> Retcode {
    result.map_or_else(|error| error.retcode(), |_| Retcode::SUCC)
}

pub(crate) fn on_quit(
    world: &mut World,
    ctx: &HandlerCtx,
    req: PlayerQuitDungeonReq,
) -> PlayerQuitDungeonRsp {
    let departure = if req.is_quit_immediately {
        Departure::Immediate
    } else {
        Departure::AfterSettle
    };
    let retcode = retcode(quit_request(world, ctx.player, departure));
    PlayerQuitDungeonRsp {
        point_id: req.point_id,
        retcode: retcode.0,
        ..PlayerQuitDungeonRsp::default()
    }
}

/// The reward screen's challenge again button.
pub(crate) fn on_restart(
    world: &mut World,
    ctx: &HandlerCtx,
    _: DungeonRestartReq,
) -> DungeonRestartRsp {
    let dungeon_id = dungeon_of(world, ctx.player)
        .and_then(|scene| world.get::<DungeonScene>(scene))
        .map_or(0, |instance| instance.def.id.0);
    let retcode = retcode(restart(world, ctx.player, RestartReason::DailyRestart));
    DungeonRestartRsp {
        retcode: retcode.0,
        dungeon_id,
        ..DungeonRestartRsp::default()
    }
}

pub(crate) fn on_die_option(
    world: &mut World,
    ctx: &HandlerCtx,
    req: DungeonDieOptionReq,
) -> DungeonDieOptionRsp {
    let retcode = match DieOption::from_code(req.die_option.0) {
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
