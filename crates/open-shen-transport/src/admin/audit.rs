use open_shen_commands::{Reply, Status};
use open_shen_types::{Retcode, Uid, UnixMillis};
use tracing::{info, warn};

use super::{AdminError, AdminOutcome, AdminRouter, Caller, CommandLine};
use crate::address::identity::Scope;
use crate::catalogue::sdk;
use crate::proto::{AppendAuditReq, AuditEntry};
use crate::wire::envelope::Context;

impl AdminRouter {
    /// One row in sdk's audit table.
    ///
    /// A failed append only logs, the op's answer stands.
    pub async fn audit(&self, entry: AuditEntry) {
        info!(
            target: "audit",
            "{} ran {} in {} on {}: {}",
            entry.caller,
            entry.op,
            entry.region,
            entry.target_uid,
            entry.outcome
        );
        let route = self.broker.route(&sdk::AUDIT_APPEND);
        let request = AppendAuditReq { entry: Some(entry), ..AppendAuditReq::default() };
        match self
            .broker
            .request(&route, &request, &Context::new_trace())
            .await
        {
            Ok(rsp) if Retcode(rsp.retcode).is_success() => {}
            Ok(rsp) => warn!("audit row refused with {}: {request:?}", rsp.retcode),
            Err(error) => warn!("audit row not written, {error}: {request:?}"),
        }
    }

    /// The row of an op a caller on this process ran without the router, in its own region.
    pub async fn audit_local(&self, caller: &Caller, op: &str, target: Uid, outcome: String) {
        let scope = self.broker.scope().clone();
        self.write_line(caller, op, &scope, Some(target), None, outcome)
            .await;
    }

    pub(super) async fn finish<T>(
        &self,
        caller: &Caller,
        op: &str,
        scope: &Scope,
        target: Option<Uid>,
        result: Result<T, AdminError>,
    ) -> Result<T, AdminError> {
        self.finish_line(caller, op, scope, target, None, result)
            .await
    }

    /// `finish` for a call typed as a command line, whose row carries both its lines.
    pub(super) async fn finish_line<T>(
        &self,
        caller: &Caller,
        op: &str,
        scope: &Scope,
        target: Option<Uid>,
        line: Option<CommandLine>,
        result: Result<T, AdminError>,
    ) -> Result<T, AdminError> {
        self.write_line(caller, op, scope, target, line, outcome(&result))
            .await;

        result
    }

    /// `finish_line` for an op's reply, whose row reads its status: an error reply is no "ok".
    pub(super) async fn finish_outcome(
        &self,
        caller: &Caller,
        op: &str,
        scope: &Scope,
        target: Option<Uid>,
        line: Option<CommandLine>,
        result: Result<AdminOutcome, AdminError>,
    ) -> Result<AdminOutcome, AdminError> {
        let outcome = match &result {
            Ok(ran) => audit_outcome(&ran.reply()),
            Err(error) => error.to_string(),
        };
        self.write_line(caller, op, scope, target, line, outcome)
            .await;

        result
    }

    /// Also for a call whose outcome is more than ok or its error, like a partial proto op.
    pub(super) async fn write_line(
        &self,
        caller: &Caller,
        op: &str,
        scope: &Scope,
        target: Option<Uid>,
        line: Option<CommandLine>,
        outcome: String,
    ) {
        let mut entry = audit_entry(caller, op, scope, target, outcome);
        if let Some(line) = line {
            entry.line = line.typed;
            entry.canonical_line = line.canonical;
        }

        self.audit(entry).await;
    }
}

fn audit_entry(
    caller: &Caller,
    op: &str,
    scope: &Scope,
    target: Option<Uid>,
    outcome: String,
) -> AuditEntry {
    AuditEntry {
        at_ms: UnixMillis::now().0,
        caller: caller.to_string(),
        op: op.to_owned(),
        region: scope.as_str().to_owned(),
        target_uid: target.map_or(0, |uid| uid.0),
        outcome,
        ..AuditEntry::default()
    }
}

/// "ok" for a reply that went through, else its first line, which says what went wrong.
pub fn audit_outcome(reply: &Reply) -> String {
    match (reply.status, reply.lines.first()) {
        (Status::Warning | Status::Error, Some(line)) => line.to_plain(),
        (Status::Error, None) => "The command failed.".to_owned(),
        _ => "ok".to_owned(),
    }
}

/// "ok", or the error.
fn outcome<T>(result: &Result<T, AdminError>) -> String {
    match result {
        Ok(_) => "ok".to_owned(),
        Err(error) => error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reply_is_audited_as_ok_only_when_it_went_through() {
        let failed = Reply { lines: Vec::new(), ..Reply::error("") };

        assert_eq!(audit_outcome(&Reply::success("Gave 1 Mora.")), "ok");
        assert_eq!(audit_outcome(&Reply::info("Pack 7.2.0.")), "ok");
        assert_eq!(
            audit_outcome(&Reply::warning("It is already raining.").line("Nothing changed.")),
            "It is already raining."
        );
        assert_eq!(audit_outcome(&Reply::error("No snow.")), "No snow.");
        assert_eq!(audit_outcome(&failed), "The command failed.");
    }
}
