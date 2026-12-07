use std::sync::Arc;
use std::time::Duration;

use open_shen_data::{AuditFilter, AuditRow, DataError, Store};
use open_shen_types::UnixMillis;

const DEFAULT_LIST_LIMIT: u32 = 100;
const MAX_LIST_LIMIT: u32 = 1000;
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// The admin audit rows.
///
/// The admin router writes them, sdk only stores and lists them.
#[derive(Clone)]
pub struct Audit {
    store: Arc<Store>,
    keep: Option<Duration>,
}

impl Audit {
    /// `keep_days` 0 keeps rows forever.
    pub fn new(store: Arc<Store>, keep_days: u32) -> Self {
        let keep = (keep_days > 0).then(|| DAY * keep_days);
        Self { store, keep }
    }

    /// The row's `id` is ignored.
    ///
    /// Returns the stored one.
    pub async fn append(&self, row: &AuditRow) -> Result<u64, DataError> {
        self.store.append_audit(row).await
    }

    /// Newest first.
    ///
    /// A `limit` of 0 lists 100, and at most 1000 are listed.
    pub async fn list(&self, mut filter: AuditFilter) -> Result<Vec<AuditRow>, DataError> {
        filter.limit = clamp_limit(filter.limit);
        self.store.list_audit(&filter).await
    }

    /// Deletes rows older than the retention.
    ///
    /// Returns how many went.
    pub async fn sweep(&self, now: UnixMillis) -> Result<u64, DataError> {
        let Some(keep) = self.keep else {
            return Ok(0);
        };

        let keep_ms = u64::try_from(keep.as_millis()).unwrap_or(u64::MAX);
        let cutoff = UnixMillis(now.0.saturating_sub(keep_ms));

        self.store.delete_audit_before(cutoff).await
    }
}

fn clamp_limit(limit: u32) -> u32 {
    match limit {
        0 => DEFAULT_LIST_LIMIT,
        limit => limit.min(MAX_LIST_LIMIT),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_limit_defaults_to_100_and_caps_at_1000() {
        assert_eq!(clamp_limit(0), 100);
        assert_eq!(clamp_limit(1), 1);
        assert_eq!(clamp_limit(1000), 1000);
        assert_eq!(clamp_limit(1001), 1000);
        assert_eq!(clamp_limit(u32::MAX), 1000);
    }
}
