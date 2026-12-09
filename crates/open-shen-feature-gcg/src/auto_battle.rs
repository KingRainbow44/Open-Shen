//! Automatic Artistry's runs, not built: the choose request is refused, no run started.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{GCGAutoBattleCardChooseReq, GCGAutoBattleCardChooseRsp};
use open_shen_types::Retcode;

pub(crate) fn on_choose(
    _: &mut World,
    _: &HandlerCtx,
    _: GCGAutoBattleCardChooseReq,
) -> GCGAutoBattleCardChooseRsp {
    GCGAutoBattleCardChooseRsp {
        retcode: Retcode::FEATURE_CLOSED.0,
        ..GCGAutoBattleCardChooseRsp::default()
    }
}
