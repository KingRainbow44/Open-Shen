//! The wisp cage's item delivery, not built: refused, nothing taken.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{WispCageDeliverItemReq, WispCageDeliverItemRsp};
use open_shen_types::Retcode;

pub(crate) fn on_deliver_item(
    _: &mut World,
    _: &HandlerCtx,
    _: WispCageDeliverItemReq,
) -> WispCageDeliverItemRsp {
    WispCageDeliverItemRsp {
        retcode: Retcode::FEATURE_CLOSED.0,
        ..WispCageDeliverItemRsp::default()
    }
}
