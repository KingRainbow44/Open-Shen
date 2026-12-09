//! The intelligence scan, not built: refused, no scan counted.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{IntelligenceScanReq, IntelligenceScanRsp};
use open_shen_types::Retcode;

pub(crate) fn on_scan(
    _: &mut World,
    _: &HandlerCtx,
    _: IntelligenceScanReq,
) -> IntelligenceScanRsp {
    IntelligenceScanRsp {
        retcode: Retcode::FEATURE_CLOSED.0,
        ..IntelligenceScanRsp::default()
    }
}
