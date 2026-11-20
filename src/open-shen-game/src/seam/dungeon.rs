//! The dungeon crossings: `PlayerEnterDungeonReq` and the settle notify from `DungeonSettled`.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{DungeonSettleNotify, PlayerEnterDungeonReq, PlayerEnterDungeonRsp};
use open_shen_types::{DungeonId, PointId, Retcode, Uid};
use open_shen_world_dungeon::{DungeonOutcome, DungeonSettled, EnterPlan, enter};
use open_shen_world_scene::enter::ScenePresence;
use tracing::debug;

pub(super) fn register(r: &mut Registrar) {
    r.on_request(player_enter_dungeon);
    r.on_event(dungeon_settled);
}

/// The world checks only; enter counts, tickets and level limits wait on the player side (057).
fn player_enter_dungeon(
    world: &mut World,
    ctx: &HandlerCtx,
    req: PlayerEnterDungeonReq,
) -> PlayerEnterDungeonRsp {
    let entry_point = world
        .get::<ScenePresence>(ctx.player)
        .filter(|_| req.point_id != 0)
        .map(|presence| (presence.scene_id, PointId(req.point_id)));
    let plan = EnterPlan {
        dungeon_id: DungeonId(req.dungeon_id),
        entry_point,
        players: vec![ctx.player],
    };
    let retcode = match enter(world, plan) {
        Ok(_) => Retcode::SUCC,
        Err(error) => {
            debug!(
                "{} cannot enter dungeon {}: {error}",
                ctx.uid, req.dungeon_id
            );
            error.retcode()
        }
    };
    PlayerEnterDungeonRsp {
        dungeon_id: req.dungeon_id,
        retcode: retcode.0,
        point_id: req.point_id,
        ..PlayerEnterDungeonRsp::default()
    }
}

/// Official `DungeonResult`: 1 succeeded, 2 failed, 3 cancelled.
const fn result_code(outcome: DungeonOutcome) -> u32 {
    match outcome {
        DungeonOutcome::Success => 1,
        DungeonOutcome::Fail(_) => 2,
        DungeonOutcome::Cancel => 3,
    }
}

/// Official `playerSettle`'s notify without rewards, settle shows or play details, which 057 adds.
fn dungeon_settled(world: &mut World, settled: &DungeonSettled) {
    let result = &settled.result;
    let notify = DungeonSettleNotify {
        dungeon_id: settled.dungeon_id.0,
        is_success: result.outcome == DungeonOutcome::Success,
        result: result_code(result.outcome),
        close_time: u32::try_from(result.close_at.0 / 1000).unwrap_or(u32::MAX),
        use_time: u32::try_from(result.use_time.as_secs()).unwrap_or(u32::MAX),
        create_player_uid: result.creator.0,
        fail_cond_list: result.fail_conds.clone(),
        ..DungeonSettleNotify::default()
    };
    let uids: Vec<Uid> = settled.players.iter().map(|player| player.uid).collect();
    if !uids.is_empty() {
        send(world, Recipient::Players(uids), notify);
    }
}
