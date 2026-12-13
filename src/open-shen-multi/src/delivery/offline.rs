use std::num::{NonZeroU16, NonZeroU64};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use open_shen_data::OfflineOpRequestId;
use open_shen_protobuf::Message;
use open_shen_transport::catalogue::{dbgate, game, multi};
use open_shen_transport::multi::{Partition, PartitionMap};
use open_shen_transport::proto::{
    AddOfflineOpReq, AddOfflineOpRsp, AppendOfflineOpReq, AppendOfflineOpRsp, AppendResult,
    OfflineOp, OfflineOpNotify, offline_op,
};
use open_shen_transport::{Broker, BrokerError, Context, FailStatus};
use open_shen_types::{Retcode, Uid};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use tracing::debug;

use crate::config::MultiConfig;
use crate::delivery::push::Pusher;
use crate::lease::{PartitionHooks, Serving, Tasks};
use crate::metrics;
use crate::service::{Fail, MultiService, serve_rpc};

const RETRY_PAUSE: Duration = Duration::from_secs(1);

/// Under the callers' 5 s request timeout, so an unsettled answer still reaches them.
const ADD_APPEND_TIMEOUT: Duration = Duration::from_secs(2);

/// What dbgate's queue holds after an append.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Appended {
    /// Queued at this seq, now or by an earlier try under the same request id.
    Queued(u64),
    /// Definitely not queued.
    Refused(String),
    /// Maybe queued. Only a resend under the same request id can tell.
    Unsettled(String),
}

/// `offline_op.add`: queues an op for a uid of a served partition and tells its game.
pub(crate) struct OfflineService {
    broker: Broker,
    pusher: Pusher,
    partitions: PartitionMap,
    pushes: Mutex<JoinSet<()>>,
}

impl OfflineService {
    pub(crate) fn new(broker: Broker, config: &MultiConfig) -> Self {
        Self {
            pusher: Pusher::new(broker.clone(), MultiService::Offline),
            broker,
            partitions: PartitionMap::new(
                NonZeroU16::new(config.partitions).expect("multi config validated at startup"),
            ),
            pushes: Mutex::new(JoinSet::new()),
        }
    }

    /// A `request_id` of 0 draws a fresh one, so only a caller passing its own id is deduplicated.
    pub(crate) async fn add(
        &self,
        partition: Partition,
        request: AddOfflineOpReq,
    ) -> Result<AddOfflineOpRsp, Fail> {
        let uid = Uid(request.uid);
        let owner = self.partitions.of_uid(uid);
        if owner != partition {
            let reason = format!(
                "uid {} is partition {}'s, not {}'s",
                uid.0, owner.0, partition.0
            );
            return Err(Fail::bad_request(reason));
        }

        let Some(op) = request.op.filter(|op| op.op.is_some()) else {
            return Err(Fail::bad_request("no op to queue"));
        };

        let request_id =
            NonZeroU64::new(request.request_id).map_or_else(random_request, OfflineOpRequestId);

        // One short try, so the answer lands inside the caller's own request timeout.
        let reply = send(
            &self.broker,
            (MultiService::Offline, partition),
            uid,
            request_id,
            &op,
            1,
            Some(ADD_APPEND_TIMEOUT),
        )
        .await;

        let answer = answer(reply)?;
        if Retcode(answer.retcode) == Retcode::SUCC {
            self.push(uid, answer.seq);
        }

        Ok(answer)
    }

    /// Off the reply path, so a slow node locate never holds it.
    ///
    /// Dropping the service aborts it.
    fn push(&self, uid: Uid, seq: u64) {
        let pusher = self.pusher.clone();
        let notify = OfflineOpNotify { uid: uid.0, seq, ..OfflineOpNotify::default() };

        let mut pushes = self.pushes.lock().expect("push set lock poisoned");
        while pushes.try_join_next().is_some() {}
        pushes.spawn(async move {
            if let Err(error) = pusher.push(&game::PUSH_OFFLINE_OP, uid, &notify).await {
                debug!("offline op push to uid {} failed: {error}", uid.0);
            }
        });
    }
}

/// Serves `offline_op.add` on each partition won, from one shared service.
pub(crate) fn start(broker: &Broker, config: &MultiConfig) -> PartitionHooks {
    let service = Arc::new(OfflineService::new(broker.clone(), config));
    let limit = Arc::new(Semaphore::new(config.max_inflight));
    let broker = broker.clone();
    let serve = move |partition| -> Serving {
        let (broker, service, limit) = (broker.clone(), Arc::clone(&service), Arc::clone(&limit));
        Box::pin(async move {
            let add = move |request, _| {
                let offline = Arc::clone(&service);
                async move { offline.add(partition, request).await }
            };
            let mut tasks = Tasks::new();
            let tag = (MultiService::Offline, partition);
            serve_rpc(
                &broker,
                &multi::OFFLINE_OP_ADD,
                tag,
                &limit,
                &mut tasks,
                add,
            )
            .await?;
            Ok(tasks)
        })
    };

    PartitionHooks::new(serve, |_| {})
}

fn random_request() -> OfflineOpRequestId {
    let drawn = NonZeroU64::new(rand::random::<u64>().max(1));
    OfflineOpRequestId(drawn.expect("drawn ids are at least 1"))
}

/// dbgate's reply as the add's answer: a full queue or a missing player is a retcode.
fn answer(reply: Result<AppendOfflineOpRsp, BrokerError>) -> Result<AddOfflineOpRsp, Fail> {
    let appended = match reply {
        Ok(appended) if Retcode(appended.retcode) == Retcode::SUCC => appended,
        Ok(refused) => {
            return Err(unsettled(format!(
                "dbgate answered retcode {}",
                refused.retcode
            )));
        }
        Err(error) => {
            return Err(match judge_failure(&error) {
                Appended::Refused(reason) => Fail::bad_request(reason),
                _ => unsettled(error.to_string()),
            });
        }
    };

    let (retcode, duplicate) = match appended.result {
        AppendResult::APPENDED => (Retcode::SUCC, false),
        AppendResult::DUPLICATE => (Retcode::SUCC, true),
        AppendResult::QUEUE_FULL => (Retcode::OFFLINE_OP_FULL_LENGTH, false),
        AppendResult::NO_SUCH_PLAYER => (Retcode::PLAYER_NOT_EXIST, false),
        AppendResult(other) => {
            return Err(unsettled(format!("dbgate answered append result {other}")));
        }
    };

    Ok(AddOfflineOpRsp {
        retcode: retcode.0,
        seq: appended.seq,
        duplicate,
        ..AddOfflineOpRsp::default()
    })
}

/// The caller may resend under its own request id.
///
/// A drawn one would queue the op twice.
fn unsettled(reason: String) -> Fail {
    Fail {
        status: FailStatus::Unavailable,
        reason: format!("op maybe queued: {reason}"),
    }
}

/// Appends `op` to `uid`'s offline queue, retrying a timeout up to `tries` times, 1 s apart.
pub(crate) async fn append(
    broker: &Broker,
    tag: metrics::Tag,
    uid: Uid,
    request: OfflineOpRequestId,
    op: &OfflineOp,
    tries: u32,
) -> Appended {
    match send(broker, tag, uid, request, op, tries, None).await {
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
    tag: metrics::Tag,
    uid: Uid,
    request: OfflineOpRequestId,
    op: &OfflineOp,
    tries: u32,
    timeout: Option<Duration>,
) -> Result<AppendOfflineOpRsp, BrokerError> {
    let message = AppendOfflineOpReq {
        uid: uid.0,
        kind: kind(op),
        payload: op.encode_to_vec(),
        request_id: request.0.get(),
        ..AppendOfflineOpReq::default()
    };
    let route = broker.route(&dbgate::OFFLINE_OP_APPEND);
    let tries = tries.max(1);
    let mut left = tries;

    loop {
        let context = Context::default();
        let reply = match timeout {
            Some(timeout) => {
                broker
                    .request_with_timeout(&route, &message, &context, timeout)
                    .await
            }
            None => broker.request(&route, &message, &context).await,
        };
        left -= 1;
        match reply {
            Err(BrokerError::Timeout { .. }) if left > 0 => tokio::time::sleep(RETRY_PAUSE).await,
            reply => {
                metrics::offline_append(tag, tries - left - 1);
                return reply;
            }
        }
    }
}

/// The oneof field numbers are the game's `OfflineOpKind` numbers.
fn kind(op: &OfflineOp) -> u32 {
    match op.op {
        Some(offline_op::Op::GrantItems(_)) => 1,
        Some(offline_op::Op::GcgSettle(_)) => 2,
        Some(offline_op::Op::FurnitureMakeHelp(_)) => 3,
        Some(offline_op::Op::SendMail(_)) => 4,
        Some(offline_op::Op::AuditResult(_)) => 5,
        Some(offline_op::Op::ChargeBack(_)) => 6,
        Some(offline_op::Op::AvatarRenameAuditResult(_)) => 7,
        Some(offline_op::Op::ResetAvatarRename(_)) => 8,
        Some(offline_op::Op::ExpeditionAssist(_)) => 9,
        Some(offline_op::Op::VintageDividend(_)) => 10,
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

/// Only a request dbgate never accepted is refused.
///
/// A lost one may still have been queued.
fn judge_failure(error: &BrokerError) -> Appended {
    match error {
        BrokerError::PayloadTooLarge { .. }
        | BrokerError::Remote { status: FailStatus::BadRequest, .. } => {
            Appended::Refused(error.to_string())
        }
        _ => Appended::Unsettled(error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use open_shen_transport::catalogue::node;
    use open_shen_transport::proto::{LocatePlayersRsp, PlayerLocation, PlayerPresence};
    use open_shen_transport::{Delivery, QueueGroup, ServerId, ServiceKind};

    use super::*;
    use crate::mail::fake::{Fixture, broker};

    #[test]
    fn op_kinds_are_the_oneof_field_numbers() {
        let proto = include_str!("../../../../crates/open-shen-transport/proto/offline_op.proto");
        assert!(proto.contains("GrantItems grant_items = 1;"));
        assert!(proto.contains("AuditResult audit_result = 5;"));
        assert!(proto.contains("ChargeBack charge_back = 6;"));
        assert!(proto.contains("AvatarRenameAuditResult avatar_rename_audit_result = 7;"));
        assert!(proto.contains("ResetAvatarRename reset_avatar_rename = 8;"));
        assert!(proto.contains("ExpeditionAssist expedition_assist = 9;"));
        assert!(proto.contains("VintageDividend vintage_dividend = 10;"));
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

    fn grant_op() -> OfflineOp {
        OfflineOp {
            op: Some(offline_op::Op::GrantItems(Default::default())),
            ..OfflineOp::default()
        }
    }

    fn add_request(uid: u32, request_id: u64) -> AddOfflineOpReq {
        AddOfflineOpReq {
            uid,
            op: Some(grant_op()),
            request_id,
            ..AddOfflineOpReq::default()
        }
    }

    fn offline(fixture: &Fixture, partitions: u16) -> OfflineService {
        let config = MultiConfig { partitions, ..MultiConfig::default() };
        OfflineService::new(broker(&fixture.bus, ServiceKind::Multi, 2), &config)
    }

    /// Node reports every uid online on game 4.
    async fn online_on_game_four(fixture: &Fixture) {
        let node = broker(&fixture.bus, ServiceKind::Node, 1);
        let group = Delivery::Queue(QueueGroup::service(ServiceKind::Node));
        let mut locate = node
            .serve(&node.route(&node::PLAYER_LOCATE), group)
            .await
            .unwrap();
        tokio::spawn(async move {
            while let Some(request) = locate.next().await {
                let players = request
                    .message
                    .uids
                    .iter()
                    .map(|&uid| PlayerLocation {
                        uid,
                        presence: PlayerPresence::ONLINE,
                        game_id: 4,
                        ..PlayerLocation::default()
                    })
                    .collect();
                let reply = LocatePlayersRsp { players, ..LocatePlayersRsp::default() };
                request.reply(&reply).await.unwrap();
            }
        });
    }

    #[tokio::test(start_paused = true)]
    async fn offline_add_pushes_to_the_game_that_node_reports() {
        let fixture = Fixture::new().await;
        online_on_game_four(&fixture).await;
        let game = broker(&fixture.bus, ServiceKind::Game, 4);
        let route = game.topic_to(&game::PUSH_OFFLINE_OP, ServerId::new(4).unwrap());
        let mut ops = game.subscribe(&route, Delivery::Fanout).await.unwrap();

        let service = offline(&fixture, 1);
        let added = service.add(Partition(0), add_request(7, 0)).await.unwrap();
        assert_eq!((added.retcode, added.seq, added.duplicate), (0, 1, false));
        assert_ne!(
            fixture.db().appends,
            [(7, 0)],
            "a request id of 0 draws one"
        );
        let pushed = ops.next().await.unwrap().message;
        assert_eq!((pushed.uid, pushed.seq), (7, 1));
    }

    #[tokio::test(start_paused = true)]
    async fn an_offline_add_replayed_with_the_same_request_id_appends_once() {
        let fixture = Fixture::new().await;
        let service = offline(&fixture, 1);

        let first = service.add(Partition(0), add_request(7, 42)).await.unwrap();
        let replay = service.add(Partition(0), add_request(7, 42)).await.unwrap();
        assert!(!first.duplicate);
        assert!(replay.duplicate);
        assert_eq!(replay.seq, first.seq);
        assert_eq!(fixture.db().queued.len(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_full_queue_or_a_missing_player_is_answered_with_a_retcode() {
        let fixture = Fixture::new().await;
        let service = offline(&fixture, 1);

        fixture.db().refuse_appends = Some(AppendResult::QUEUE_FULL);
        let full = service.add(Partition(0), add_request(7, 1)).await.unwrap();
        assert_eq!(Retcode(full.retcode), Retcode::OFFLINE_OP_FULL_LENGTH);
        fixture.db().refuse_appends = Some(AppendResult::NO_SUCH_PLAYER);
        let missing = service.add(Partition(0), add_request(8, 2)).await.unwrap();
        assert_eq!(Retcode(missing.retcode), Retcode::PLAYER_NOT_EXIST);
    }

    #[tokio::test(start_paused = true)]
    async fn an_offline_add_answers_without_waiting_for_the_push() {
        let fixture = Fixture::new().await;
        let node = broker(&fixture.bus, ServiceKind::Node, 1);
        let group = Delivery::Queue(QueueGroup::service(ServiceKind::Node));
        let mut locate = node
            .serve(&node.route(&node::PLAYER_LOCATE), group)
            .await
            .unwrap();
        tokio::spawn(async move {
            let mut unanswered = Vec::new();
            while let Some(request) = locate.next().await {
                unanswered.push(request);
            }
        });

        let started = tokio::time::Instant::now();
        let service = offline(&fixture, 1);
        let added = service.add(Partition(0), add_request(7, 3)).await.unwrap();
        assert_eq!(added.retcode, 0);
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[tokio::test(start_paused = true)]
    async fn an_unanswered_append_is_unavailable_and_not_retried() {
        let fixture = Fixture::new().await;
        fixture.db().drop_appends = 1;

        let service = offline(&fixture, 1);
        let started = tokio::time::Instant::now();
        let unsettled = service
            .add(Partition(0), add_request(7, 5))
            .await
            .unwrap_err();
        assert_eq!(unsettled.status, FailStatus::Unavailable);
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(fixture.db().append_requests(), [5]);
    }

    #[tokio::test(start_paused = true)]
    async fn an_add_for_another_partition_or_without_an_op_is_a_bad_request() {
        let fixture = Fixture::new().await;
        let service = offline(&fixture, 2);

        let elsewhere = service
            .add(Partition(0), add_request(7, 1))
            .await
            .unwrap_err();
        assert_eq!(elsewhere.status, FailStatus::BadRequest);
        let empty = AddOfflineOpReq { op: None, ..add_request(7, 1) };
        let refused = service.add(Partition(1), empty).await.unwrap_err();
        assert_eq!(refused.status, FailStatus::BadRequest);
        assert!(fixture.db().appends.is_empty());
    }
}
