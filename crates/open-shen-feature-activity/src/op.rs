//! Sign-in and bonus activity answers: their schedules were server-only, so nothing ever opens.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    BonusActivityInfoReq, BonusActivityInfoRsp, GetBonusActivityRewardReq,
    GetBonusActivityRewardRsp, GetSignInRewardReq, GetSignInRewardRsp, SignInInfoReq,
    SignInInfoRsp,
};
use open_shen_types::Retcode;

pub(crate) fn register(r: &mut Registrar) {
    r.on_request(on_sign_in_info);
    r.on_request(on_get_sign_in_reward);
    r.on_request(on_bonus_activity_info);
    r.on_request(on_get_bonus_activity_reward);
}

fn on_sign_in_info(_: &mut World, _: &HandlerCtx, _: SignInInfoReq) -> SignInInfoRsp {
    SignInInfoRsp::default()
}

fn on_get_sign_in_reward(
    _: &mut World,
    _: &HandlerCtx,
    _: GetSignInRewardReq,
) -> GetSignInRewardRsp {
    GetSignInRewardRsp {
        retcode: Retcode::OP_ACTIVITY_NOT_OPEN.0,
        ..GetSignInRewardRsp::default()
    }
}

fn on_bonus_activity_info(
    _: &mut World,
    _: &HandlerCtx,
    _: BonusActivityInfoReq,
) -> BonusActivityInfoRsp {
    BonusActivityInfoRsp::default()
}

fn on_get_bonus_activity_reward(
    _: &mut World,
    _: &HandlerCtx,
    _: GetBonusActivityRewardReq,
) -> GetBonusActivityRewardRsp {
    GetBonusActivityRewardRsp {
        retcode: Retcode::OP_ACTIVITY_NOT_OPEN.0,
        ..GetBonusActivityRewardRsp::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    #[test]
    fn sign_in_info_answers_an_empty_list() {
        let mut harness = Harness::new();

        let ctx = harness.ctx();
        let rsp = on_sign_in_info(&mut harness.world, &ctx, SignInInfoReq::default());

        assert!(rsp.sign_in_info_list.is_empty());
        assert_eq!(rsp.retcode, Retcode::SUCC.0);
    }

    #[test]
    fn bonus_activity_info_answers_an_empty_list() {
        let mut harness = Harness::new();

        let ctx = harness.ctx();
        let rsp = on_bonus_activity_info(&mut harness.world, &ctx, BonusActivityInfoReq::default());

        assert!(rsp.bonus_activity_info_list.is_empty());
        assert_eq!(rsp.retcode, Retcode::SUCC.0);
    }

    #[test]
    fn sign_in_and_bonus_rewards_answer_not_open() {
        let mut harness = Harness::new();
        let ctx = harness.ctx();

        let sign_in =
            on_get_sign_in_reward(&mut harness.world, &ctx, GetSignInRewardReq::default());
        let bonus = on_get_bonus_activity_reward(
            &mut harness.world,
            &ctx,
            GetBonusActivityRewardReq::default(),
        );

        assert_eq!(sign_in.retcode, Retcode::OP_ACTIVITY_NOT_OPEN.0);
        assert_eq!(bonus.retcode, Retcode::OP_ACTIVITY_NOT_OPEN.0);
    }
}
