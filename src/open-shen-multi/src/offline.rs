use std::time::Duration;

use open_shen_data::OfflineOpRequestId;
use open_shen_protobuf::Message;
use open_shen_transport::catalogue::dbgate;
use open_shen_transport::proto::{
    AppendOfflineOpReq, AppendOfflineOpRsp, AppendResult, OfflineOp, offline_op,
};
use open_shen_transport::{Broker, BrokerError, Context, FailStatus};
use open_shen_types::{Retcode, Uid};

const RETRY_PAUSE: Duration = Duration::from_secs(1);

/// What dbgate's queue holds after an append.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Appended {
    /// Queued at this seq, now or by an earlier try under the same request id.
    Queued(u64),
    /// Definitely not queued.
    Refused(String),
    /// Maybe queued; only a resend under the same request id can tell.
    Unsettled(String),
}

/// Appends `op` to `uid`'s offline queue, retrying a timeout up to `tries` times, 1 s apart.
pub(crate) async fn append(
    broker: &Broker,
    uid: Uid,
    request: OfflineOpRequestId,
    op: &OfflineOp,
    tries: u32,
) -> Appended {
    match send(broker, uid, request, op, tries).await {
        Err(error) => judge_failure(&error),
        Ok(reply) if Retcode(reply.retcode) != Retcode::SUCC => {
            Appended::Unsettled(format!("dbgate answered retcode {}", reply.retcode))
        }
        Ok(reply) => judge_result(reply.result, reply.seq),
    }
}

/// dbgate's answer to the append, every timeout but the last resent under the same request id.
async fn send(
    broker: &Broker,
    uid: Uid,
    request: OfflineOpRequestId,
    op: &OfflineOp,
    tries: u32,
) -> Result<AppendOfflineOpRsp, BrokerError> {
    let message = AppendOfflineOpReq {
        uid: uid.0,
        kind: kind(op),
        payload: op.encode_to_vec(),
        request_id: request.0.get(),
        ..AppendOfflineOpReq::default()
    };
    let route = broker.route(&dbgate::OFFLINE_OP_APPEND);
    let mut left = tries.max(1);
    loop {
        let reply = broker.request(&route, &message, &Context::default()).await;
        left -= 1;
        match reply {
            Err(BrokerError::Timeout { .. }) if left > 0 => tokio::time::sleep(RETRY_PAUSE).await,
            reply => return reply,
        }
    }
}

/// The oneof field numbers are the game's `OfflineOpKind` numbers.
fn kind(op: &OfflineOp) -> u32 {
    match op.op {
        Some(offline_op::Op::GrantItems(_)) => 1,
        Some(offline_op::Op::AuditResult(_)) => 5,
        Some(offline_op::Op::ChargeBack(_)) => 6,
        None => 0,
    }
}

fn judge_result(result: AppendResult, seq: u64) -> Appended {
    match result {
        AppendResult::APPENDED | AppendResult::DUPLICATE => Appended::Queued(seq),
        AppendResult::QUEUE_FULL => Appended::Refused("the offline queue is full".into()),
        AppendResult::NO_SUCH_PLAYER => Appended::Refused("no such player".into()),
        AppendResult(other) => {
            Appended::Unsettled(format!("dbgate answered append result {other}"))
        }
    }
}

/// Only a request dbgate never accepted is refused; a lost one may still have been queued.
fn judge_failure(error: &BrokerError) -> Appended {
    match error {
        BrokerError::PayloadTooLarge { .. }
        | BrokerError::Remote {
            status: FailStatus::BadRequest,
            ..
        } => Appended::Refused(error.to_string()),
        _ => Appended::Unsettled(error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn op_kinds_are_the_oneof_field_numbers() {
        let proto = include_str!("../../../crates/open-shen-transport/proto/offline_op.proto");
        assert!(proto.contains("GrantItems grant_items = 1;"));
        assert!(proto.contains("AuditResult audit_result = 5;"));
        assert!(proto.contains("ChargeBack charge_back = 6;"));
        let grant = OfflineOp {
            op: Some(offline_op::Op::GrantItems(Default::default())),
            ..OfflineOp::default()
        };
        assert_eq!(kind(&grant), 1);
    }

    #[test]
    fn only_a_full_queue_or_a_missing_player_is_a_refusal() {
        assert_eq!(
            judge_result(AppendResult::DUPLICATE, 7),
            Appended::Queued(7)
        );
        assert!(matches!(
            judge_result(AppendResult::QUEUE_FULL, 0),
            Appended::Refused(_)
        ));
        assert!(matches!(
            judge_result(AppendResult::NO_SUCH_PLAYER, 0),
            Appended::Refused(_)
        ));
        assert!(matches!(
            judge_result(AppendResult::NONE, 0),
            Appended::Unsettled(_)
        ));
    }
}
