//! Envisaged Echoes' dungeons: entering a stage with its team, its phases and its settle.

mod stage;

use open_shen_ecs::prelude::*;
use open_shen_feature_role_combat::{
    EchoLevelId, EchoTeam, arrive_in_echo, begin_echo, check_echo, echo_team, leave_echo,
    next_echo_phase, on_echo_won, restart_echo,
};
use open_shen_player_core::avatar;
use open_shen_player_core::avatar::trial::{self, DelNotify, TrialGrant};
use open_shen_player_core::team::specified::{set_entry_team, set_scene_team};
use open_shen_proto::game::dungeon_settle_notify::Detail;
use open_shen_proto::game::{
    CharMasterNextStageReq, CharMasterNextStageRsp, CharMasterRestartReq, CharMasterRestartRsp,
    CharMasterStartLevelReq, CharMasterStartLevelRsp,
};
use open_shen_types::{Guid, Retcode};
use open_shen_world_dungeon::{DungeonOutcome, DungeonSettled, RestartReason, dungeon_of, restart};
use open_shen_world_scene::events::LeftScene;
use tracing::{debug, warn};

use super::{enter_act, lend, stands_in};
use stage::stage_phase;

pub(super) const ECHO_DUNGEON: &str = "DUNGEON_CHAR_MASTER";
const GRANT: TrialGrant = TrialGrant::CharMaster;

pub(super) fn register(r: &mut Registrar) {
    r.on_request(start_level);
    r.on_request(restart_level);
    r.on_request(next_stage);
    r.on_event(on_left_scene);
    // As the act's: a logout's `LeftScene` is queued behind the save.
    r.on_player(PlayerPhase::Leaving, on_leaving);
    stage::register(r);
}

fn start_level(
    world: &mut World,
    ctx: &HandlerCtx,
    req: CharMasterStartLevelReq,
) -> CharMasterStartLevelRsp {
    let level = EchoLevelId(req.level_id);
    let entered = check_echo(world, ctx.player, level, req.is_continue).and_then(|entry| {
        enter_act(world, ctx.player, entry.dungeon_id)?;
        begin_echo(world, ctx.player, entry);
        Ok(())
    });
    if let Err(retcode) = entered {
        debug!("{} cannot start echo {}: {retcode}", ctx.uid, req.level_id);
    }

    CharMasterStartLevelRsp {
        retcode: entered.err().unwrap_or(Retcode::SUCC).0,
        ..CharMasterStartLevelRsp::default()
    }
}

/// The end page's Again and the pause menu's restart, in place.
fn restart_level(
    world: &mut World,
    ctx: &HandlerCtx,
    req: CharMasterRestartReq,
) -> CharMasterRestartRsp {
    let restarted = if stands_in(world, ctx.player, ECHO_DUNGEON) {
        restart(world, ctx.player, RestartReason::Reenter).map_err(|error| error.retcode())
    } else {
        Err(Retcode::FAIL)
    };

    match restarted {
        Ok(_) => {
            restart_echo(world, ctx.player, req.is_continue);
        }
        Err(retcode) => debug!("{} cannot restart its echo: {retcode}", ctx.uid),
    }

    CharMasterRestartRsp {
        retcode: restarted.err().unwrap_or(Retcode::SUCC).0,
        ..CharMasterRestartRsp::default()
    }
}

/// The banner between two phases closed.
fn next_stage(
    world: &mut World,
    ctx: &HandlerCtx,
    _req: CharMasterNextStageReq,
) -> CharMasterNextStageRsp {
    let scene = dungeon_of(world, ctx.player);
    let retcode = match scene {
        Some(scene) if next_echo_phase(world, ctx.player) => {
            stage_phase(world, ctx.player, scene);
            Retcode::SUCC
        }
        _ => {
            debug!("{} has no echo phase to go on to", ctx.uid);
            Retcode::FAIL
        }
    };

    CharMasterNextStageRsp {
        retcode: retcode.0,
        ..CharMasterNextStageRsp::default()
    }
}

/// From the game's joining hook, a rejoin too.
pub(super) fn arrive(world: &mut World, player: Entity, scene: Entity) {
    if let Some(team) = echo_team(world, player) {
        field_team(world, player, &team);
    }

    arrive_in_echo(world, player);
    stage_phase(world, player, scene);
}

/// The stage's own character with the companions it lends.
///
/// One that cannot be fielded keeps the player's team.
fn field_team(world: &mut World, player: Entity, team: &EchoTeam) {
    let own = avatar::by_id(world, player, team.avatar)
        .and_then(|avatar| world.get::<ObjectGuid>(avatar))
        .map(|guid| guid.0);
    let Some(own) = own else {
        warn!(
            "the echo keeps the player's team: it has no avatar {}",
            team.avatar
        );
        return;
    };

    let mut guids: Vec<Guid> = vec![own];
    for companion in &team.companions {
        let Some(guid) = lend(world, player, *companion, GRANT) else {
            warn!("the echo keeps the player's team: {companion:?} could not be lent");
            recall(world, player);
            return;
        };

        guids.push(guid);
    }

    set_entry_team(world, player, &guids);
}

fn on_left_scene(world: &mut World, event: &LeftScene) {
    if let Some(player) = world.resource::<PlayerIndex>().get(event.uid)
        && leave_echo(world, player)
    {
        recall(world, player);
    }
}

fn on_leaving(world: &mut World, player: Entity) {
    if echo_team(world, player).is_some() {
        recall(world, player);
    }
}

/// The companions go, and the player's own team comes back.
fn recall(world: &mut World, player: Entity) {
    trial::remove_by_grant(world, player, GRANT, DelNotify::Send);
    set_scene_team(world, player, &[]);
}

/// Only a won stage carries a detail, the end page shows a loss without one.
pub(super) fn settle_detail(world: &mut World, settled: &DungeonSettled) -> Option<Detail> {
    if settled.result.outcome != DungeonOutcome::Success {
        return None;
    }

    let player = world
        .resource::<PlayerIndex>()
        .get(settled.result.creator)?;

    on_echo_won(world, player).map(Detail::CharMasterSettleInfo)
}
