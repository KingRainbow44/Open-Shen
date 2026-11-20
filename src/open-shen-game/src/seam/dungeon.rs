//! The dungeon crossings: `PlayerEnterDungeonReq`, `EnterDungeon` and the settle notify.

use open_shen_ecs::prelude::*;
use open_shen_player_core::intent::EnterDungeon;
use open_shen_proto::game::{DungeonSettleNotify, PlayerEnterDungeonReq, PlayerEnterDungeonRsp};
use open_shen_types::{DungeonId, PointId, Retcode, Uid};
use open_shen_world_dungeon::{DungeonOutcome, DungeonSettled, EnterPlan, enter};
use open_shen_world_scene::enter::ScenePresence;
use tracing::debug;

pub(super) fn register(r: &mut Registrar) {
    r.on_request(player_enter_dungeon);
    r.on_intent(enter_dungeon);
    r.on_event(dungeon_settled);
}

/// A lone entry from where the player stands; point 0 means no entrance to return to.
fn plan_from(world: &World, player: Entity, dungeon_id: DungeonId, point_id: PointId) -> EnterPlan {
    let entry_point = world
        .get::<ScenePresence>(player)
        .filter(|_| point_id != PointId(0))
        .map(|presence| (presence.scene_id, point_id));
    EnterPlan {
        dungeon_id,
        entry_point,
        players: vec![player],
    }
}

/// The world checks only; enter counts, tickets and level limits wait on the player side (057).
fn player_enter_dungeon(
    world: &mut World,
    ctx: &HandlerCtx,
    req: PlayerEnterDungeonReq,
) -> PlayerEnterDungeonRsp {
    let plan = plan_from(
        world,
        ctx.player,
        DungeonId(req.dungeon_id),
        PointId(req.point_id),
    );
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

fn enter_dungeon(world: &mut World, intent: EnterDungeon) {
    let Some(player) = world.resource::<PlayerIndex>().get(intent.uid) else {
        debug!(
            "{} left the world before entering dungeon {}",
            intent.uid, intent.dungeon_id
        );
        return;
    };
    let plan = plan_from(world, player, intent.dungeon_id, intent.point_id);
    if let Err(error) = enter(world, plan) {
        debug!(
            "{} cannot enter dungeon {}: {error}",
            intent.uid, intent.dungeon_id
        );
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
