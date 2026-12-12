//! Host calls that answer with a ticket, as futures of their reply.

use crate::game::{self, AdminOp, OpError, OpOutcome};
use crate::messages::{self, Target};
use crate::replies::Reply;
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

/// Waits for `to_plugin`'s `on-request` answer; a `timeout_ms` of 0 waits the host's default.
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
