//! The mp play host's check and invite; official `PlayerMpPlayComp` with no mp play running.

use open_shen_ecs::prelude::{HandlerCtx, Registrar, World};
use open_shen_proto::game::{
    MpPlayOwnerCheckReq, MpPlayOwnerCheckRsp, MpPlayOwnerStartInviteReq, MpPlayOwnerStartInviteRsp,
};
use open_shen_types::{Retcode, Uid};

pub(super) fn register(r: &mut Registrar) {
    r.on_request(on_owner_check);
    r.on_request(on_owner_start_invite);
}

fn on_owner_check(
    _: &mut World,
    ctx: &HandlerCtx,
    req: MpPlayOwnerCheckReq,
) -> MpPlayOwnerCheckRsp {
    owner_check(&req, ctx.uid)
}

fn on_owner_start_invite(
    _: &mut World,
    _: &HandlerCtx,
    req: MpPlayOwnerStartInviteReq,
) -> MpPlayOwnerStartInviteRsp {
    start_invite(&req)
}

/// Official `checkMpPlayOpenForAllPlayer` names the requester when its own play is not open.
fn owner_check(req: &MpPlayOwnerCheckReq, uid: Uid) -> MpPlayOwnerCheckRsp {
    MpPlayOwnerCheckRsp {
        retcode: Retcode::MP_PLAY_NOT_ACTIVE.0,
        wrong_uid: uid.0,
        mp_play_id: req.mp_play_id,
        is_skip_match: req.is_skip_match,
        ..MpPlayOwnerCheckRsp::default()
    }
}

fn start_invite(req: &MpPlayOwnerStartInviteReq) -> MpPlayOwnerStartInviteRsp {
    MpPlayOwnerStartInviteRsp {
        retcode: Retcode::MP_PLAY_NOT_ACTIVE.0,
        mp_play_id: req.mp_play_id,
        is_skip_match: req.is_skip_match,
        ..MpPlayOwnerStartInviteRsp::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_owner_check_names_the_owner_as_the_player_without_the_play() {
        let req = MpPlayOwnerCheckReq {
            mp_play_id: 3,
            is_skip_match: true,
            ..MpPlayOwnerCheckReq::default()
        };

        let rsp = owner_check(&req, Uid(10_001));

        assert_eq!(rsp.retcode, Retcode::MP_PLAY_NOT_ACTIVE.0);
        assert_eq!(rsp.wrong_uid, 10_001);
        assert_eq!((rsp.mp_play_id, rsp.is_skip_match), (3, true));
    }

    #[test]
    fn a_start_invite_is_refused_while_no_play_is_active() {
        let req = MpPlayOwnerStartInviteReq {
            mp_play_id: 3,
            is_skip_match: true,
            ..MpPlayOwnerStartInviteReq::default()
        };

        let rsp = start_invite(&req);

        assert_eq!(rsp.retcode, Retcode::MP_PLAY_NOT_ACTIVE.0);
        assert_eq!((rsp.mp_play_id, rsp.is_skip_match), (3, true));
    }
}
