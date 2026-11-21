//! The 7.2 character screen's recommendation requests, answered with no recommendation.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    GetAvatarRecommendationReq, GetAvatarRecommendationRsp, GetReliquaryRecommendationReq,
    GetReliquaryRecommendationRsp,
};

pub(crate) fn on_get_avatar_recommendation(
    _: &mut World,
    _: &HandlerCtx,
    _: GetAvatarRecommendationReq,
) -> GetAvatarRecommendationRsp {
    GetAvatarRecommendationRsp::default()
}

/// The client caches the answer under the avatar and element it echoes.
pub(crate) fn on_get_reliquary_recommendation(
    _: &mut World,
    _: &HandlerCtx,
    req: GetReliquaryRecommendationReq,
) -> GetReliquaryRecommendationRsp {
    GetReliquaryRecommendationRsp {
        avatar_id: req.avatar_id,
        element_type: req.element_type,
        ..Default::default()
    }
}
