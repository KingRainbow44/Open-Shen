use std::time::Duration;

use open_shen_data::DataError;
use open_shen_types::UnixMillis;
use tokio_util::sync::CancellationToken;
use tracing::{debug, info, warn};

use crate::accounts::Accounts;
use crate::audit::Audit;

pub const SWEEP_EVERY: Duration = Duration::from_secs(60 * 60);

impl Accounts {
    /// Deletes expired tokens, accounts past their grace and idle limiter keys, idempotently.
    pub async fn sweep(&self, now: UnixMillis) -> Result<(), DataError> {
        let tokens = self.store.delete_expired_tokens(now).await?;
        debug!("swept {tokens} expired tokens");
        for account in self.store.purge_due(now).await? {
            info!("purged account {account}");
        }
        self.limiter.prune(now);
        self.budgets.prune(now);

        Ok(())
    }
}

/// Sweeps accounts and the audit retention at start, then `SWEEP_EVERY` after each sweep.
pub async fn run_sweep(accounts: Accounts, audit: Audit, shutdown: CancellationToken) {
    loop {
        let now = UnixMillis::now();
        if let Err(error) = accounts.sweep(now).await {
            warn!("account sweep failed, retrying in {SWEEP_EVERY:?}: {error}");
        }
        match audit.sweep(now).await {
            Ok(rows) => debug!("swept {rows} audit rows past the retention"),
            Err(error) => warn!("audit sweep failed, retrying in {SWEEP_EVERY:?}: {error}"),
        }
        tokio::select! {
            () = shutdown.cancelled() => return,
            () = tokio::time::sleep(SWEEP_EVERY) => {}
        }
    }
}
