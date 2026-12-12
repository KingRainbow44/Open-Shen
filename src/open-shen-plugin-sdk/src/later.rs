//! Host calls that answer with a ticket, as futures of their reply.

use crate::game::{self, AdminOp, OpError, OpOutcome};
use crate::replies::Reply;
use crate::task::Ticket;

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
