//! The activity dungeon starts: effigy, effigy challenge V2 and the channeller slab loop.

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::DungeonStart;
use open_shen_feature_activity::dungeon_context::{start_effigy, start_effigy_v2, start_slab_loop};
use open_shen_proto::game::{
    ChannellerSlabEnterLoopDungeonReq, ChannellerSlabEnterLoopDungeonRsp,
    EffigyChallengeV2EnterDungeonReq, EffigyChallengeV2EnterDungeonRsp, StartEffigyChallengeReq,
    StartEffigyChallengeRsp,
};
use open_shen_types::{PointId, Retcode};
use tracing::debug;

use super::dungeon::enter_activity_dungeon;

pub(super) fn register(r: &mut Registrar) {
    r.on_request(start_effigy_challenge);
    r.on_request(effigy_challenge_v2_enter_dungeon);
    r.on_request(channeller_slab_enter_loop_dungeon);
}

fn enter(
    world: &mut World,
    ctx: &HandlerCtx,
    start: Result<DungeonStart, Retcode>,
    point_id: u32,
) -> i32 {
    let entered =
        start.and_then(|start| enter_activity_dungeon(world, ctx.player, start, PointId(point_id)));
    match entered {
        Ok(()) => Retcode::SUCC.0,
        Err(retcode) => {
            debug!("{} cannot start the activity dungeon: {retcode:?}", ctx.uid);
            retcode.0
        }
    }
}

fn start_effigy_challenge(
    world: &mut World,
    ctx: &HandlerCtx,
    req: StartEffigyChallengeReq,
) -> StartEffigyChallengeRsp {
    let conditions = req.condition_id_list.clone();
    let start = start_effigy(
        world,
        ctx.player,
        req.challenge_id,
        req.difficulty_id,
        conditions,
    );
    StartEffigyChallengeRsp {
        retcode: enter(world, ctx, start, req.point_id),
        condition_id_list: req.condition_id_list,
        difficulty_id: req.difficulty_id,
        challenge_id: req.challenge_id,
        point_id: req.point_id,
        ..StartEffigyChallengeRsp::default()
    }
}

/// Official passes point 0, so the return is where the player stood.
fn effigy_challenge_v2_enter_dungeon(
    world: &mut World,
    ctx: &HandlerCtx,
    req: EffigyChallengeV2EnterDungeonReq,
) -> EffigyChallengeV2EnterDungeonRsp {
    let difficulty = req.challenge_mode_difficulty;
    let skill_no = req.challenge_mode_skill_no;
    let start = start_effigy_v2(world, ctx.player, req.level_id, difficulty, skill_no);
    EffigyChallengeV2EnterDungeonRsp {
        retcode: enter(world, ctx, start, 0),
        challenge_mode_skill_no: skill_no,
        level_id: req.level_id,
        challenge_mode_difficulty: difficulty,
        ..EffigyChallengeV2EnterDungeonRsp::default()
    }
}

fn channeller_slab_enter_loop_dungeon(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ChannellerSlabEnterLoopDungeonReq,
) -> ChannellerSlabEnterLoopDungeonRsp {
    let conditions = req.condition_id_list.clone();
    let index = req.dungeon_index;
    let start = start_slab_loop(world, ctx.player, index, req.difficulty_id, conditions);
    ChannellerSlabEnterLoopDungeonRsp {
        retcode: enter(world, ctx, start, req.point_id),
        condition_id_list: req.condition_id_list,
        point_id: req.point_id,
        dungeon_index: index,
        difficulty_id: req.difficulty_id,
        ..ChannellerSlabEnterLoopDungeonRsp::default()
    }
}
