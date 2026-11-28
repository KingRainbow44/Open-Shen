//! Stygian Onslaught's team confirm into its dungeon, and its won fights back to 062.

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::ActivityDungeon;
use open_shen_feature_activity::ley_line::{fight_won, start_ley_line};
use open_shen_proto::game::{LeyLineChallengeConfirmTeamReq, LeyLineChallengeConfirmTeamRsp};
use open_shen_types::{PointId, Retcode};
use open_shen_world_dungeon::{DungeonOutcome, DungeonSettled};
use tracing::debug;

use super::dungeon::enter_activity_dungeon;

pub(super) fn register(r: &mut Registrar) {
    r.on_request(confirm_team);
    r.on_event(on_dungeon_settled);
}

/// Point 0, so leaving returns where the player stood.
fn confirm_team(
    world: &mut World,
    ctx: &HandlerCtx,
    req: LeyLineChallengeConfirmTeamReq,
) -> LeyLineChallengeConfirmTeamRsp {
    let start = start_ley_line(world, ctx.player, &req);
    let entered =
        start.and_then(|start| enter_activity_dungeon(world, ctx.player, start, PointId(0)));
    let retcode = match entered {
        Ok(_) => Retcode::SUCC,
        Err(retcode) => {
            debug!(
                "{} cannot start the ley line challenge: {retcode:?}",
                ctx.uid
            );
            retcode
        }
    };

    LeyLineChallengeConfirmTeamRsp {
        retcode: retcode.0,
        ..LeyLineChallengeConfirmTeamRsp::default()
    }
}

/// The dungeon's own clock stands in for the clear time, which only the official server held.
fn on_dungeon_settled(world: &mut World, event: &DungeonSettled) {
    let context = world.get::<ActivityDungeon>(event.scene);
    let Some(ActivityDungeon::LeyLine(fight)) = context.cloned() else {
        return;
    };
    if event.result.outcome != DungeonOutcome::Success {
        return;
    }

    let cost_time_s = u32::try_from(event.result.use_time.as_secs()).unwrap_or(u32::MAX);
    for settle in &event.players {
        let Some(player) = world.resource::<PlayerIndex>().get(settle.uid) else {
            continue;
        };
        fight_won(world, player, &fight, cost_time_s);
    }
}
