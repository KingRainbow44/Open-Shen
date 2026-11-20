//! Scene entry answers for the client's two pathfinding services.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    PathfindingEnterSceneReq, PathfindingEnterSceneRsp, Retcode, ToTheMoonEnterSceneReq,
    ToTheMoonEnterSceneRsp,
};

pub(super) fn register(r: &mut Registrar) {
    r.on_request(pathfinding_enter_scene);
    r.on_request(to_the_moon_enter_scene);
}

/// Official loads the scene's nav mesh first; with none here, only its success reply is kept.
fn pathfinding_enter_scene(
    _: &mut World,
    _: &HandlerCtx,
    _: PathfindingEnterSceneReq,
) -> PathfindingEnterSceneRsp {
    PathfindingEnterSceneRsp {
        retcode: Retcode::SUCC.0,
        ..PathfindingEnterSceneRsp::default()
    }
}

/// Official loads the scene's voxel nav data first; as above, only the success reply is kept.
fn to_the_moon_enter_scene(
    _: &mut World,
    _: &HandlerCtx,
    _: ToTheMoonEnterSceneReq,
) -> ToTheMoonEnterSceneRsp {
    ToTheMoonEnterSceneRsp {
        retcode: Retcode::SUCC.0,
        ..ToTheMoonEnterSceneRsp::default()
    }
}
