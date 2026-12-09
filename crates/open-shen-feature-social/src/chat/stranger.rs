//! Miliastra Wonderland stranger chat, which this server doesn't carry: no lines, no sends.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    PlayerSetStrangerChatSettingReq, PlayerSetStrangerChatSettingRsp, PullStrangerChatReq,
    PullStrangerChatRsp, StrangerChatReq, StrangerChatRsp,
};
use open_shen_types::Retcode;

pub(crate) fn on_set_setting(
    _: &mut World,
    _: &HandlerCtx,
    _: PlayerSetStrangerChatSettingReq,
) -> PlayerSetStrangerChatSettingRsp {
    PlayerSetStrangerChatSettingRsp {
        retcode: Retcode::FEATURE_CLOSED.0,
        ..PlayerSetStrangerChatSettingRsp::default()
    }
}

pub(crate) fn on_pull(
    _: &mut World,
    _: &HandlerCtx,
    req: PullStrangerChatReq,
) -> PullStrangerChatRsp {
    PullStrangerChatRsp {
        target_uid: req.target_uid,
        ..PullStrangerChatRsp::default()
    }
}

pub(crate) fn on_chat(_: &mut World, _: &HandlerCtx, req: StrangerChatReq) -> StrangerChatRsp {
    StrangerChatRsp {
        target_uid: req.target_uid,
        retcode: Retcode::FEATURE_CLOSED.0,
        ..StrangerChatRsp::default()
    }
}
