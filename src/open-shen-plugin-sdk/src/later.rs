//! Host calls that answer with a ticket, as futures of their reply; service and world instances.

use crate::game::{self, AdminOp, OpError, OpOutcome};
use crate::messages::{self, Target};
use crate::replies::Reply;
use crate::storage::{self, KvEntry};
use crate::task::Ticket;
use crate::types::HostError;

/// Runs `op` on `uid`, waiting on the router when the player is in another world.
pub async fn run_op(uid: u32, op: &AdminOp) -> Result<Vec<String>, OpError> {
    let ticket = match game::run_op(uid, op)? {
        OpOutcome::Done(lines) => return Ok(lines),
        OpOutcome::Pending(ticket) => ticket,
    };

    match Ticket::new(ticket).await {
        Reply::Op(outcome) => outcome,
        other => Err(OpError::Unavailable(format!(
            "run-op was answered with {other:?}"
        ))),
    }
}

/// Waits for `to_plugin`'s `on-request` answer; `timeout_ms` 0 waits 5 s, and 30 s at most.
pub async fn request(
    to_plugin: &str,
    target: Target,
    channel: &str,
    payload: &[u8],
    timeout_ms: u32,
) -> Result<Vec<u8>, HostError> {
    let ticket = messages::request(to_plugin, target, channel, payload, timeout_ms)?;

    match Ticket::new(ticket).await {
        Reply::Message(answer) => answer,
        other => Err(HostError::Unavailable(format!(
            "a request was answered with {other:?}"
        ))),
    }
}

/// The row under `key`, from the region's table, or the global one on sdk and dispatch.
pub async fn kv_get(key: &str) -> Result<Option<KvEntry>, HostError> {
    match Ticket::new(storage::kv_get(key)?).await {
        Reply::Value(row) => row,
        other => Err(unexpected("kv-get", &other)),
    }
}

/// Fails when racing writers kept beating the put to the row.
pub async fn kv_put(key: &str, value: &[u8]) -> Result<(), HostError> {
    if written("kv-put", storage::kv_put(key, value)?).await? {
        Ok(())
    } else {
        Err(HostError::Failed("kv-put lost to racing writers".into()))
    }
}

pub async fn kv_delete(key: &str) -> Result<(), HostError> {
    written("kv-delete", storage::kv_delete(key)?)
        .await
        .map(drop)
}

/// Every row whose key starts with `prefix`, in key order.
pub async fn kv_list(prefix: &str) -> Result<Vec<KvEntry>, HostError> {
    match Ticket::new(storage::kv_list(prefix)?).await {
        Reply::Entries(rows) => rows,
        other => Err(unexpected("kv-list", &other)),
    }
}

/// Writes only while the row is at `expected` (`None`: absent); false when another write won.
pub async fn kv_cas(
    key: &str,
    expected: Option<u64>,
    value: Option<&[u8]>,
) -> Result<bool, HostError> {
    written("kv-cas", storage::kv_cas(key, expected, value)?).await
}

async fn written(call: &str, ticket: u64) -> Result<bool, HostError> {
    match Ticket::new(ticket).await {
        Reply::Written(written) => written,
        other => Err(unexpected(call, &other)),
    }
}

fn unexpected(call: &str, reply: &Reply) -> HostError {
    HostError::Unavailable(format!("{call} was answered with {reply:?}"))
}
