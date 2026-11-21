use open_shen_ecs::prelude::*;
use open_shen_proto::game::{GetUgcReq, GetUgcRsp, SaveUgcReq, SaveUgcRsp, UgcNotify};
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
