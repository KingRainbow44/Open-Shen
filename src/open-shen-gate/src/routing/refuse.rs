//! Pure mappings from refusals and disconnects to what the client and the game are told.

use open_shen_kcp::CloseCause;
use open_shen_transport::BrokerError;
use open_shen_transport::proto::LoginOutcome;
use open_shen_types::{CloseReason, Retcode};

/// The `GetPlayerTokenRsp` retcode for sdk's refusal, as the official `converToProtoRetcode`.
pub(crate) fn sdk_refusal(_sdk: Retcode) -> Retcode {
    Retcode::ACCOUNT_VEIRFY_ERROR
}

/// sdk's own failure reply is a refusal; an unreached sdk keeps open question 4's placeholder.
pub(crate) fn sdk_failure(error: &BrokerError) -> Retcode {
    match error {
        BrokerError::Remote { .. } => Retcode::ACCOUNT_VEIRFY_ERROR,
        _ => Retcode::TOKEN_PARAM_ERROR,
    }
}

/// The `PlayerLoginRsp` retcode for a node outcome other than `GRANTED`.
pub(crate) fn login_refusal(outcome: LoginOutcome) -> Retcode {
    match outcome {
        LoginOutcome::HELD => Retcode::WAIT_OTHER_LOGIN,
        _ => Retcode::FAIL,
    }
}

pub(crate) fn outcome_label(outcome: LoginOutcome) -> &'static str {
    match outcome {
        LoginOutcome::GRANTED => "granted",
        LoginOutcome::NODE_RECOVERING => "node_recovering",
        LoginOutcome::NO_GAME_SERVER => "no_game_server",
        LoginOutcome::TARGET_OFFLINE => "target_offline",
        LoginOutcome::STILL_ONLINE_ELSEWHERE => "still_online_elsewhere",
        LoginOutcome::HELD => "held",
        _ => "other",
    }
}

/// What the game is told when KCP closed the client side.
pub(crate) fn client_close_reason(cause: CloseCause) -> CloseReason {
    match cause {
        CloseCause::Peer { code } => {
            CloseReason::from_code(code).unwrap_or(CloseReason::ClientClose)
        }
        CloseCause::Idle | CloseCause::DeadLink | CloseCause::Evicted => CloseReason::Timeout,
        CloseCause::WaitSndMax => CloseReason::WaitSndMax,
        CloseCause::Local(reason) => reason,
    }
}

/// The `retcode` label: the proto name, or `other` for a number this build does not know.
pub(crate) fn retcode_label(retcode: Retcode) -> &'static str {
    let known = Retcode::KNOWN.iter().find(|(_, code)| *code == retcode);
    known.map_or("other", |(name, _)| name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn node_refusals_map_to_the_official_retcodes() {
        let refusals = [
            (LoginOutcome::NODE_RECOVERING, Retcode::FAIL),
            (LoginOutcome::NO_GAME_SERVER, Retcode::FAIL),
            (LoginOutcome::TARGET_OFFLINE, Retcode::FAIL),
            (LoginOutcome::STILL_ONLINE_ELSEWHERE, Retcode::FAIL),
            (LoginOutcome::HELD, Retcode::WAIT_OTHER_LOGIN),
            (LoginOutcome::NONE, Retcode::FAIL),
            (LoginOutcome(99), Retcode::FAIL),
        ];
        for (outcome, retcode) in refusals {
            assert_eq!(login_refusal(outcome), retcode, "{outcome:?}");
        }
    }

    #[test]
    fn sdk_refusals_map_to_account_verify_error() {
        let refusals = [
            Retcode::TOKEN_ERROR,
            Retcode::ACCOUNT_NOT_EXIST,
            Retcode::ACCOUNT_FREEZE,
            Retcode::FAIL,
            Retcode::SUCC,
        ];
        for refusal in refusals {
            assert_eq!(
                sdk_refusal(refusal),
                Retcode::ACCOUNT_VEIRFY_ERROR,
                "{refusal:?}"
            );
        }
    }

    #[test]
    fn node_outcomes_have_bounded_labels() {
        assert_eq!(outcome_label(LoginOutcome::GRANTED), "granted");
        assert_eq!(outcome_label(LoginOutcome::HELD), "held");
        assert_eq!(outcome_label(LoginOutcome(99)), "other");
    }

    #[test]
    fn client_disconnect_codes_map_to_close_reasons() {
        let causes = [
            (CloseCause::Peer { code: 3 }, CloseReason::ClientShutdown),
            (CloseCause::Idle, CloseReason::Timeout),
            (CloseCause::DeadLink, CloseReason::Timeout),
            (CloseCause::Evicted, CloseReason::Timeout),
            (CloseCause::WaitSndMax, CloseReason::WaitSndMax),
            (
                CloseCause::Local(CloseReason::PacketFreqTooHigh),
                CloseReason::PacketFreqTooHigh,
            ),
        ];
        for (cause, reason) in causes {
            assert_eq!(client_close_reason(cause), reason, "{cause:?}");
        }
    }

    #[test]
    fn unknown_client_code_maps_to_client_close() {
        let reason = client_close_reason(CloseCause::Peer { code: 1000 });
        assert_eq!(reason, CloseReason::ClientClose);
    }

    #[test]
    fn retcodes_are_labelled_by_name() {
        assert_eq!(retcode_label(Retcode::BLACK_UID), "BLACK_UID");
        assert_eq!(retcode_label(Retcode(123_456)), "other");
    }
}
