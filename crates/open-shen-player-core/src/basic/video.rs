//! Streaming video links, which point at the official CDN: none to hand out.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{GetStreamingVideoUrlReq, GetStreamingVideoUrlRsp};
use open_shen_types::Retcode;

pub(crate) fn on_get_streaming_url(
    _: &mut World,
    _: &HandlerCtx,
    req: GetStreamingVideoUrlReq,
) -> GetStreamingVideoUrlRsp {
    GetStreamingVideoUrlRsp {
        streaming_video_id: req.streaming_video_id,
        retcode: Retcode::FEATURE_CLOSED.0,
        ..GetStreamingVideoUrlRsp::default()
    }
}
