use open_shen_types::{Retcode, Uid, UnixMillis};
use tracing::{info, warn};

use super::{AdminError, AdminRouter, Caller};
use crate::catalogue::sdk;
use crate::envelope::Context;
use crate::identity::Scope;
use crate::proto::{AppendAuditReq, AuditEntry};

impl AdminRouter {
    /// One row in sdk's audit table; a failed append only logs, the op's answer stands.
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
        let request = AppendAuditReq {
            entry: Some(entry),
            ..AppendAuditReq::default()
        };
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

    pub(super) async fn finish<T>(
        &self,
        caller: &Caller,
        op: &str,
        scope: &Scope,
        target: Option<Uid>,
        result: Result<T, AdminError>,
    ) -> Result<T, AdminError> {
        let outcome = match &result {
            Ok(_) => "ok".to_owned(),
            Err(error) => error.to_string(),
        };
        self.record(caller, op, scope, target, outcome).await;

        result
    }

    /// For a call whose outcome is more than ok or its error, like a partial proto op.
    pub(super) async fn record(
        &self,
        caller: &Caller,
        op: &str,
        scope: &Scope,
        target: Option<Uid>,
        outcome: String,
    ) {
        let entry = AuditEntry {
            at_ms: UnixMillis::now().0,
            caller: caller.to_string(),
            op: op.to_owned(),
            region: scope.as_str().to_owned(),
            target_uid: target.map_or(0, |uid| uid.0),
            outcome,
            ..AuditEntry::default()
        };
        self.audit(entry).await;
    }
}
