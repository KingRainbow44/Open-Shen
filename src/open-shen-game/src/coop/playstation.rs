//! The PlayStation co-op requests, refused for every player as official refuses a non-PSN one.

use open_shen_ecs::prelude::{HandlerCtx, Registrar, World};
use open_shen_proto::game::{
    PSPlayerApplyEnterMpReq, PSPlayerApplyEnterMpRsp, PlayerSetOnlyMPWithPSPlayerReq,
    PlayerSetOnlyMPWithPSPlayerRsp,
};
use open_shen_types::Retcode;

pub(super) fn register(r: &mut Registrar) {
    r.on_request(on_apply);
    r.on_request(on_set_only);
}

fn on_apply(
    _: &mut World,
    _: &HandlerCtx,
    req: PSPlayerApplyEnterMpReq,
) -> PSPlayerApplyEnterMpRsp {
    apply_answer(req)
}

fn on_set_only(
    _: &mut World,
    _: &HandlerCtx,
    req: PlayerSetOnlyMPWithPSPlayerReq,
) -> PlayerSetOnlyMPWithPSPlayerRsp {
    set_only_answer(req)
}

/// Official `onPSPlayerApplyEnterMpReq`: the id is echoed before the platform check refuses.
fn apply_answer(req: PSPlayerApplyEnterMpReq) -> PSPlayerApplyEnterMpRsp {
    PSPlayerApplyEnterMpRsp {
        target_psn_id: req.target_psn_id,
        retcode: Retcode::MP_NOT_PS_PLAYER.0,
        ..Default::default()
    }
}

/// Official `onPlayerSetOnlyMPWithPSPlayerReq`: the flag is echoed before the platform check.
fn set_only_answer(req: PlayerSetOnlyMPWithPSPlayerReq) -> PlayerSetOnlyMPWithPSPlayerRsp {
    PlayerSetOnlyMPWithPSPlayerRsp {
        is_only: req.is_only,
        retcode: Retcode::MP_NOT_PS_PLAYER.0,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_playstation_apply_is_refused_with_its_id_echoed() {
        let req = PSPlayerApplyEnterMpReq {
            target_psn_id: "psn-7".into(),
            ..Default::default()
        };

        let rsp = apply_answer(req);

        assert_eq!(rsp.target_psn_id, "psn-7");
        assert_eq!(rsp.retcode, 1218);
        assert_eq!(rsp.param, 0);
    }

    #[test]
    fn the_playstation_only_switch_is_refused_with_its_flag_echoed() {
        let req = PlayerSetOnlyMPWithPSPlayerReq {
            is_only: true,
            ..Default::default()
        };

        let rsp = set_only_answer(req);

        assert!(rsp.is_only);
        assert_eq!(rsp.retcode, 1218);
    }
}
