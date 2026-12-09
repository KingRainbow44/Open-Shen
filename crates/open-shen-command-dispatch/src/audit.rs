//! Rows for the calls the router never sees: refusals and local runs.

use open_shen_transport::admin::{Caller, CommandLine};
use open_shen_transport::proto::AuditEntry;
use open_shen_types::{Uid, UnixMillis};

pub(crate) struct Row {
    pub command: String,
    pub target: Option<Uid>,
    pub line: CommandLine,
}

impl Row {
    pub(crate) fn entry(self, region: &str, caller: &Caller, outcome: String) -> AuditEntry {
        AuditEntry {
            at_ms: UnixMillis::now().0,
            caller: caller.to_string(),
            op: self.command,
            region: region.to_owned(),
            target_uid: self.target.map_or(0, |uid| uid.0),
            outcome,
            line: self.line.typed,
            canonical_line: self.line.canonical,
            ..AuditEntry::default()
        }
    }
}
