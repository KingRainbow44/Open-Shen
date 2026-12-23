//! Pure mappings from refusals and disconnects to what the client and the game are told.

use std::time::Duration;

use open_shen_i18n::Locale;
use open_shen_kcp::CloseCause;
use open_shen_proto::game::StopServerInfo;
use open_shen_transport::BrokerError;
use open_shen_transport::proto::{GetPlayerUidRsp, LoginOutcome, VerifyTokenRsp};
use open_shen_types::{CloseReason, Retcode, UnixMillis};

use crate::routing::no_game;

/// A refused `GetPlayerTokenRsp` or `PlayerLoginRsp`.
///
/// Only a ban fills the end time, a uid ban the uid.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Refusal {
    pub(crate) retcode: Retcode,
    pub(crate) uid: u32,
    pub(crate) black_uid_end_time: u32,
    pub(crate) msg: String,
    pub(crate) stop_server: Option<StopServerInfo>,
}

impl Refusal {
    /// `BLACK_UID` with the uid, end and reason.
    fn ban(uid: u32, banned_until_ms: u64, reason: &str, now: UnixMillis) -> Self {
        Self {
            retcode: Retcode::BLACK_UID,
            uid,
            black_uid_end_time: ban_end_time(banned_until_ms, now),
            msg: reason.into(),
            stop_server: None,
        }
    }
}

impl From<Retcode> for Refusal {
    fn from(retcode: Retcode) -> Self {
        Self {
            retcode,
            uid: 0,
            black_uid_end_time: 0,
            msg: String::new(),
            stop_server: None,
        }
    }
}

/// 50 years of 365.25 days, past `i32::MAX` seconds.
///
/// The client field is a `uint32`.
const PERMANENT_BAN: Duration = Duration::from_secs(50 * 31_557_600);

/// The ban end time in seconds, rounded down.
///
/// A permanent ban (`u64::MAX`) ends `PERMANENT_BAN` after `now`.
fn ban_end_time(banned_until_ms: u64, now: UnixMillis) -> u32 {
    let end = match banned_until_ms {
        u64::MAX => now.saturating_add(PERMANENT_BAN),
        ms => UnixMillis(ms),
    };
    u32::try_from(end.as_secs()).unwrap_or(u32::MAX)
}

/// A ban is `BLACK_UID` with uid 0, anything else 12.
///
/// The client prompts both.
pub(crate) fn sdk_refusal(sdk: &VerifyTokenRsp, now: UnixMillis) -> Refusal {
    match Retcode(sdk.retcode) {
        Retcode::ACCOUNT_FREEZE => Refusal::ban(0, sdk.banned_until_ms, &sdk.ban_reason, now),
        _ => Retcode::ACCOUNT_VEIRFY_ERROR.into(),
    }
}

/// Dbgate's code is copied, but a deleted player gets 12 like a deleted account.
pub(crate) fn uid_refusal(dbgate: &GetPlayerUidRsp, now: UnixMillis) -> Refusal {
    match Retcode(dbgate.retcode) {
        Retcode::ACCOUNT_NOT_EXIST => Retcode::ACCOUNT_VEIRFY_ERROR.into(),
        Retcode::BLACK_UID => {
            Refusal::ban(dbgate.uid, dbgate.banned_until_ms, &dbgate.ban_reason, now)
        }
        refused => refused.into(),
    }
}

/// `None` when sdk was not reached and is asked again.
///
/// An error every retry would repeat refuses.
pub(crate) fn sdk_failure(error: &BrokerError) -> Option<Retcode> {
    match error {
        BrokerError::NoResponders { .. }
        | BrokerError::Timeout { .. }
        | BrokerError::Closed
        | BrokerError::Connect(_)
        | BrokerError::Backend(_) => None,
        BrokerError::Remote { .. } | BrokerError::Decode { .. } | BrokerError::Envelope { .. } => {
            Some(Retcode::ACCOUNT_VEIRFY_ERROR)
        }
        BrokerError::PayloadTooLarge { .. }
        | BrokerError::Subject(_)
        | BrokerError::InProcessNeedsBus => Some(Retcode::FAIL),
    }
}

/// The `PlayerLoginRsp` refusal for a node outcome other than `GRANTED`.
pub(crate) fn login_refusal(outcome: LoginOutcome, locale: Locale, now: UnixMillis) -> Refusal {
    match outcome {
        LoginOutcome::NODE_RECOVERING | LoginOutcome::NO_GAME_SERVER => {
            no_game::refusal(locale, now)
        }
        LoginOutcome::HELD => Retcode::WAIT_OTHER_LOGIN.into(),
        _ => Retcode::FAIL.into(),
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
    use std::time::Duration;

    use open_shen_transport::{BackendError, EnvelopeError, FailStatus, Subject};

    use super::*;

    #[test]
    fn node_refusals_map_to_the_expected_retcodes() {
        let refusals = [
            (LoginOutcome::NODE_RECOVERING, Retcode::STOP_SERVER),
            (LoginOutcome::NO_GAME_SERVER, Retcode::STOP_SERVER),
            (LoginOutcome::TARGET_OFFLINE, Retcode::FAIL),
            (LoginOutcome::STILL_ONLINE_ELSEWHERE, Retcode::FAIL),
            (LoginOutcome::HELD, Retcode::WAIT_OTHER_LOGIN),
            (LoginOutcome::NONE, Retcode::FAIL),
            (LoginOutcome(99), Retcode::FAIL),
        ];
        for (outcome, retcode) in refusals {
            let refused = login_refusal(outcome, Locale::EnUs, NOW);
            assert_eq!(refused.retcode, retcode, "{outcome:?}");
        }
    }

    const BAN_END_MS: u64 = 1_763_300_000_999;
    /// 2026-11-18 00:00:00 UTC.
    const NOW: UnixMillis = UnixMillis(1_794_960_000_000);

    fn sdk_answer(retcode: Retcode) -> VerifyTokenRsp {
        VerifyTokenRsp {
            retcode: retcode.0,
            banned_until_ms: BAN_END_MS,
            ban_reason: "cheating".into(),
            ..VerifyTokenRsp::default()
        }
    }

    fn dbgate_answer(retcode: Retcode) -> GetPlayerUidRsp {
        GetPlayerUidRsp {
            retcode: retcode.0,
            uid: 7,
            banned_until_ms: BAN_END_MS,
            ban_reason: "spam".into(),
            ..GetPlayerUidRsp::default()
        }
    }

    fn sdk_refusal_now(sdk: &VerifyTokenRsp) -> Refusal {
        sdk_refusal(sdk, NOW)
    }

    fn uid_refusal_now(dbgate: &GetPlayerUidRsp) -> Refusal {
        uid_refusal(dbgate, NOW)
    }

    #[test]
    fn a_banned_account_is_black_uid_and_other_sdk_refusals_account_verify_error() {
        let refusals = [
            (Retcode::ACCOUNT_FREEZE, Retcode::BLACK_UID),
            (Retcode::ACCOUNT_NOT_EXIST, Retcode::ACCOUNT_VEIRFY_ERROR),
            (Retcode::TOKEN_ERROR, Retcode::ACCOUNT_VEIRFY_ERROR),
            (Retcode::FAIL, Retcode::ACCOUNT_VEIRFY_ERROR),
            (Retcode::SUCC, Retcode::ACCOUNT_VEIRFY_ERROR),
        ];
        for (refusal, answered) in refusals {
            let refused = sdk_refusal_now(&sdk_answer(refusal));
            assert_eq!(refused.retcode, answered, "{refusal:?}");
        }
    }

    #[test]
    fn a_deleted_player_is_account_verify_error_and_other_uid_refusals_are_copied() {
        let refusals = [
            (Retcode::ACCOUNT_NOT_EXIST, Retcode::ACCOUNT_VEIRFY_ERROR),
            (Retcode::BLACK_UID, Retcode::BLACK_UID),
            (Retcode::FAIL, Retcode::FAIL),
        ];
        for (refusal, answered) in refusals {
            let refused = uid_refusal_now(&dbgate_answer(refusal));
            assert_eq!(refused.retcode, answered, "{refusal:?}");
        }
    }

    #[test]
    fn a_ban_refusal_carries_its_end_time_and_reason_and_no_other_refusal_does() {
        let account = sdk_refusal_now(&sdk_answer(Retcode::ACCOUNT_FREEZE));
        assert_eq!(
            (
                account.uid,
                account.black_uid_end_time,
                account.msg.as_str()
            ),
            (0, 1_763_300_000, "cheating")
        );

        let uid = uid_refusal_now(&dbgate_answer(Retcode::BLACK_UID));
        assert_eq!(
            (uid.uid, uid.black_uid_end_time, uid.msg.as_str()),
            (7, 1_763_300_000, "spam")
        );

        let others = [
            sdk_refusal_now(&sdk_answer(Retcode::TOKEN_ERROR)),
            sdk_refusal_now(&sdk_answer(Retcode::ACCOUNT_NOT_EXIST)),
            uid_refusal_now(&dbgate_answer(Retcode::ACCOUNT_NOT_EXIST)),
            uid_refusal_now(&dbgate_answer(Retcode::FAIL)),
        ];
        for refused in others {
            assert_eq!(refused, Refusal::from(refused.retcode));
        }
    }

    #[test]
    fn a_ban_end_time_is_whole_seconds_and_a_permanent_ban_ends_50_years_out() {
        assert_eq!(ban_end_time(0, NOW), 0);
        assert_eq!(ban_end_time(1_999, NOW), 1);
        let past_signed = i32::MAX.unsigned_abs() + 1;
        assert_eq!(
            ban_end_time(u64::from(past_signed) * 1000, NOW),
            past_signed
        );
        assert_eq!(ban_end_time(u64::from(u32::MAX) * 1000, NOW), u32::MAX);
        assert_eq!(
            ban_end_time(u64::from(u32::MAX) * 1000 + 1000, NOW),
            u32::MAX
        );
        // 2076-11-17 12:00:00 UTC, half a day short of the calendar's 50 years.
        assert_eq!(ban_end_time(u64::MAX, NOW), 3_372_840_000);
        assert_eq!(ban_end_time(u64::MAX, UnixMillis(u64::MAX - 1)), u32::MAX);
    }

    #[test]
    fn only_an_unreached_sdk_is_asked_again() {
        let subject = || Subject::parse("global.sdk.token.verify").unwrap();
        let answered = [
            BrokerError::Remote {
                subject: subject(),
                status: FailStatus::Internal,
                error: "internal error".into(),
            },
            BrokerError::Envelope {
                subject: subject(),
                source: EnvelopeError::Truncated,
            },
        ];
        for error in answered {
            let refused = sdk_failure(&error);
            assert_eq!(refused, Some(Retcode::ACCOUNT_VEIRFY_ERROR), "{error}");
        }

        let local = [
            BrokerError::PayloadTooLarge { subject: subject(), size: 2, limit: 1 },
            BrokerError::InProcessNeedsBus,
        ];
        for error in local {
            assert_eq!(sdk_failure(&error), Some(Retcode::FAIL), "{error}");
        }

        let unreached = [
            BrokerError::NoResponders { subject: subject() },
            BrokerError::Timeout {
                subject: subject(),
                timeout: Duration::from_secs(5),
            },
            BrokerError::Closed,
            BrokerError::Connect("refused".into()),
            BrokerError::Backend(BackendError::Closed),
        ];
        for error in unreached {
            assert_eq!(sdk_failure(&error), None, "{error}");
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
