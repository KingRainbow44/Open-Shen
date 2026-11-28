//! `ReliquaryDecomposeReq`, the artifact strongbox.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{ReliquaryDecomposeReq, ReliquaryDecomposeRsp, Retcode};

use crate::basic::open_state::OpenStateId;
use crate::basic::props::is_open;

/// Official `OPEN_STATE_RELIQUARY_DECOMPOSE`, adventure rank 45 in 7.2.
const OPEN_STATE_STRONGBOX: OpenStateId = OpenStateId(1600);

/// Official checks the open state first; no 7.2 recipe names its drop, so the rest is refused.
pub(crate) fn on_reliquary_decompose(
    world: &mut World,
    ctx: &HandlerCtx,
    _: ReliquaryDecomposeReq,
) -> ReliquaryDecomposeRsp {
    let retcode = if is_open(world, ctx.player, OPEN_STATE_STRONGBOX) {
        Retcode::RELIQUARY_DECOMPOSE_PARAM_ERROR
    } else {
        Retcode::OPEN_STATE_NOT_OPEN
    };

    ReliquaryDecomposeRsp {
        retcode: retcode.0,
        ..ReliquaryDecomposeRsp::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::Retcode;
    use open_shen_types::Guid;

    use super::*;
    use crate::basic::open_state;
    use crate::basic::testing::{Harness, RELIC};
    use crate::item::{EquipInit, grant_equipment};

    fn decompose(harness: &mut Harness) -> (Guid, ReliquaryDecomposeRsp) {
        let player = harness.player;
        let report = grant_equipment(&mut harness.world, player, RELIC, EquipInit::NEW_RELIQUARY);
        let guid = report.obtained[0].guid.unwrap();
        harness.settle();
        harness.sent();
        let req = ReliquaryDecomposeReq {
            guid_list: vec![guid.0],
            config_id: 1,
            target_count: 1,
            ..ReliquaryDecomposeReq::default()
        };
        let ctx = harness.ctx();

        (guid, on_reliquary_decompose(&mut harness.world, &ctx, req))
    }

    #[test]
    fn a_closed_strongbox_answers_open_state_not_open() {
        let mut harness = Harness::spawned();

        let (guid, rsp) = decompose(&mut harness);

        assert_eq!(rsp.retcode, Retcode::OPEN_STATE_NOT_OPEN.0);
        assert!(harness.world.resource::<GuidIndex>().get(guid).is_some());
    }

    #[test]
    fn an_open_strongbox_refuses_every_recipe_and_keeps_the_artifacts() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        open_state::set(&mut harness.world, player, OPEN_STATE_STRONGBOX, 1);

        let (guid, rsp) = decompose(&mut harness);

        assert_eq!(rsp.retcode, Retcode::RELIQUARY_DECOMPOSE_PARAM_ERROR.0);
        assert!(rsp.guid_list.is_empty());
        assert!(harness.world.resource::<GuidIndex>().get(guid).is_some());
        assert!(harness.sent().is_empty());
    }
}
