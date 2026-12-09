//! Starring foods and artifacts, not built: nothing keeps or sends the starred state.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    Retcode, SetFoodStarStateReq, SetFoodStarStateRsp, SetReliquaryStarStateReq,
    SetReliquaryStarStateRsp,
};

pub(crate) fn on_set_food_star_state(
    _: &mut World,
    _: &HandlerCtx,
    req: SetFoodStarStateReq,
) -> SetFoodStarStateRsp {
    SetFoodStarStateRsp {
        retcode: Retcode::FEATURE_CLOSED.0,
        food_id: req.food_id,
        ..SetFoodStarStateRsp::default()
    }
}

pub(crate) fn on_set_reliquary_star_state(
    _: &mut World,
    _: &HandlerCtx,
    req: SetReliquaryStarStateReq,
) -> SetReliquaryStarStateRsp {
    SetReliquaryStarStateRsp {
        retcode: Retcode::FEATURE_CLOSED.0,
        target_reliquary_guid: req.target_reliquary_guid,
        ..SetReliquaryStarStateRsp::default()
    }
}
