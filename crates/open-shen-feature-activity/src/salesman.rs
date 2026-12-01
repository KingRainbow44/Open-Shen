//! Official `SalesmanActivity`'s reward request.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{SalesmanTakeRewardReq, SalesmanTakeRewardRsp};

/// Official `onSalesmanTakeRewardReq` returns 0 at once: no check, no grant, nothing echoed.
pub(crate) fn on_take_reward(
    _: &mut World,
    _: &HandlerCtx,
    _: SalesmanTakeRewardReq,
) -> SalesmanTakeRewardRsp {
    SalesmanTakeRewardRsp::default()
}

#[cfg(test)]
mod tests {
    use open_shen_types::Retcode;

    use super::*;
    use crate::testing::*;

    #[test]
    fn the_reward_request_answers_success_with_nothing_granted_or_echoed() {
        let mut harness = Harness::new();
        let req = SalesmanTakeRewardReq {
            schedule_id: 5_003_001,
            position: 2,
            ..SalesmanTakeRewardReq::default()
        };

        let rsp: SalesmanTakeRewardRsp = harness.request(req.into());

        assert_eq!(rsp, SalesmanTakeRewardRsp::default());
        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!(harness.count(GEM), 0);
    }
}
