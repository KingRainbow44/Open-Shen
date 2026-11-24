//! The 7.2 character screen's and Training Guide's recommendation requests, answered with none.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    BatchGetGameplayRecommendationReq, BatchGetGameplayRecommendationRsp,
    GetAvatarRecommendationReq, GetAvatarRecommendationRsp, GetGameplayRecommendationReq,
    GetGameplayRecommendationRsp, GetReliquaryRecommendationReq, GetReliquaryRecommendationRsp,
};
use open_shen_types::Retcode;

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

/// The guide opens only on a `SUCC` list; a refused entry falls back to the client's skill order.
pub(crate) fn on_batch_get_gameplay_recommendation(
    _: &mut World,
    _: &HandlerCtx,
    req: BatchGetGameplayRecommendationReq,
) -> BatchGetGameplayRecommendationRsp {
    batch_answer(&req)
}

fn batch_answer(req: &BatchGetGameplayRecommendationReq) -> BatchGetGameplayRecommendationRsp {
    BatchGetGameplayRecommendationRsp {
        rsp_list: req.req_list.iter().map(unrecommended).collect(),
        option_flag: req.option_flag,
        reason: req.reason,
        source_page: req.source_page,
        avatar_id: req.avatar_id,
        ..Default::default()
    }
}

/// Official 3.4 refuses an avatar without the server's recommendation config this way.
fn unrecommended(req: &GetGameplayRecommendationReq) -> GetGameplayRecommendationRsp {
    GetGameplayRecommendationRsp {
        avatar_id: req.avatar_id,
        retcode: Retcode::AVATAR_ID_ERROR.0,
        r#type: req.r#type,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::GameplayRecommendationSkillRequest;
    use open_shen_proto::game::get_gameplay_recommendation_req::Detail;

    use super::*;

    fn skill_req(avatar_id: u32, skill_depot_id: u32) -> GetGameplayRecommendationReq {
        let skill = GameplayRecommendationSkillRequest {
            skill_depot_id,
            ..Default::default()
        };
        GetGameplayRecommendationReq {
            avatar_id,
            r#type: 3,
            detail: Some(Detail::SkillRequest(skill)),
            ..Default::default()
        }
    }

    #[test]
    fn the_batch_answer_echoes_the_request_and_refuses_each_avatar_in_order() {
        let req = BatchGetGameplayRecommendationReq {
            req_list: vec![skill_req(10_000_025, 2501), skill_req(10_000_014, 1401)],
            option_flag: true,
            source_page: 5,
            avatar_id: 10_000_025,
            reason: 1,
            ..Default::default()
        };

        let rsp = batch_answer(&req);

        let refused = |avatar_id| GetGameplayRecommendationRsp {
            avatar_id,
            retcode: Retcode::AVATAR_ID_ERROR.0,
            r#type: 3,
            ..Default::default()
        };
        let expected = BatchGetGameplayRecommendationRsp {
            rsp_list: vec![refused(10_000_025), refused(10_000_014)],
            option_flag: true,
            reason: 1,
            retcode: Retcode::SUCC.0,
            source_page: 5,
            avatar_id: 10_000_025,
            ..Default::default()
        };
        assert_eq!(rsp, expected);
    }
}
