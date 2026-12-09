use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    CheckUgcStateReq, CheckUgcStateRsp, CheckUgcUpdateReq, CheckUgcUpdateRsp, DelUgcReq, DelUgcRsp,
    GetUgcBriefInfoReq, GetUgcBriefInfoRsp, GetUgcReq, GetUgcRsp, PublishUgcReq, PublishUgcRsp,
    SaveUgcReq, SaveUgcRsp, UgcNotify, UgcVoteReq, UgcVoteRsp,
};
use open_shen_types::Retcode;

pub(crate) fn get_ugc(_: &mut World, _: &HandlerCtx, req: GetUgcReq) -> GetUgcRsp {
    GetUgcRsp {
        ugc_guid: req.ugc_guid,
        retcode: Retcode::UGC_DATA_NOT_FOUND.0,
        ugc_type: req.ugc_type,
        ugc_record_usage: req.ugc_record_usage,
        ..GetUgcRsp::default()
    }
}

pub(crate) fn save_ugc(_: &mut World, _: &HandlerCtx, req: SaveUgcReq) -> SaveUgcRsp {
    SaveUgcRsp {
        retcode: Retcode::UGC_NOT_OPEN.0,
        ugc_type: req.ugc_type,
        ..SaveUgcRsp::default()
    }
}

pub(crate) fn check_state(_: &mut World, _: &HandlerCtx, _: CheckUgcStateReq) -> CheckUgcStateRsp {
    CheckUgcStateRsp::default()
}

/// No beatmap is ever saved, so none has an update.
pub(crate) fn check_update(
    _: &mut World,
    _: &HandlerCtx,
    req: CheckUgcUpdateReq,
) -> CheckUgcUpdateRsp {
    CheckUgcUpdateRsp {
        ugc_type: req.ugc_type,
        ..CheckUgcUpdateRsp::default()
    }
}

pub(crate) fn get_brief(
    _: &mut World,
    _: &HandlerCtx,
    req: GetUgcBriefInfoReq,
) -> GetUgcBriefInfoRsp {
    GetUgcBriefInfoRsp {
        retcode: Retcode::UGC_BRIEF_NOT_FOUND.0,
        ugc_type: req.ugc_type,
        ugc_guid: req.ugc_guid,
        ..GetUgcBriefInfoRsp::default()
    }
}

pub(crate) fn publish_ugc(_: &mut World, _: &HandlerCtx, req: PublishUgcReq) -> PublishUgcRsp {
    PublishUgcRsp {
        ugc_guid: req.ugc_guid,
        retcode: Retcode::UGC_NOT_OPEN.0,
        ugc_type: req.ugc_type,
        ..PublishUgcRsp::default()
    }
}

pub(crate) fn del_ugc(_: &mut World, _: &HandlerCtx, req: DelUgcReq) -> DelUgcRsp {
    DelUgcRsp {
        ugc_type: req.ugc_type,
        retcode: Retcode::UGC_NOT_OPEN.0,
        ugc_guid: req.ugc_guid,
        ..DelUgcRsp::default()
    }
}

/// No UGC of any type is ever published here, so there is nothing to vote on.
pub(crate) fn vote(_: &mut World, _: &HandlerCtx, req: UgcVoteReq) -> UgcVoteRsp {
    UgcVoteRsp {
        ugc_guid: req.ugc_guid,
        ugc_type: req.ugc_type,
        retcode: Retcode::UGC_NOT_OPEN.0,
        ..UgcVoteRsp::default()
    }
}

/// Publishing and share links closed, the menus themselves left open.
pub(crate) fn notify_state(world: &mut World, player: Entity) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let notify = UgcNotify {
        is_ugc_publish_feature_closed: true,
        is_ugc_link_button_feature_closed: true,
        ..UgcNotify::default()
    };
    send(world, Recipient::Player(uid), notify);
}
