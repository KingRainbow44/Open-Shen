use std::sync::Arc;
use std::time::Duration;

use open_shen_data::Store;
use open_shen_types::UnixMillis;
use tokio::time::{MissedTickBehavior, interval};
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

const PURGE_INTERVAL: Duration = Duration::from_secs(60 * 60);

/// Purges players past their delete grace at start, then hourly.
///
/// Every instance runs it, since a purge is idempotent.
pub(crate) async fn run_purge(store: Arc<Store>, shutdown: CancellationToken) {
    let mut ticks = interval(PURGE_INTERVAL);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            () = shutdown.cancelled() => return,
            _ = ticks.tick() => {}
        }

        match store.purge_due_players(UnixMillis::now()).await {
            Ok(purged) if purged.is_empty() => {}
            Ok(purged) => info!("purged {} players past their delete grace", purged.len()),
            Err(error) => warn!("player purge failed, retried in an hour: {error}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use open_shen_data::SealedBlob;
    use open_shen_data::{BlobKind, DataVersion, DatabaseConfig, PlayerSummary, PlayerWrite};
    use open_shen_types::{AccountId, Uid};

    use super::*;

    #[tokio::test]
    async fn the_purge_runs_at_start_and_removes_players_past_their_grace() {
        let config = DatabaseConfig {
            url: "sqlite::memory:".into(),
            ..DatabaseConfig::default()
        };
        let store = Arc::new(Store::connect(&config).await.unwrap());
        let uid = store
            .allocate_uid(AccountId(1), Uid(100_000_000), UnixMillis(1))
            .await
            .unwrap();
        let write = PlayerWrite {
            uid,
            data_version: DataVersion(1),
            summary: PlayerSummary { nickname: "gone".into(), level: 1 },
            blob: SealedBlob::seal(BlobKind::Player, b"gone").unwrap(),
            finished_res_collections: Vec::new(),
        };
        store.save_player(&write, UnixMillis(1)).await.unwrap();
        store
            .mark_player_deleted(uid, UnixMillis(1), UnixMillis(2))
            .await
            .unwrap();

        let shutdown = CancellationToken::new();
        let task = tokio::spawn(run_purge(Arc::clone(&store), shutdown.clone()));
        let purged = async {
            while store.load_player(uid).await.unwrap().is_some() {
                tokio::task::yield_now().await;
            }
        };
        tokio::time::timeout(Duration::from_secs(10), purged)
            .await
            .expect("the first purge runs at start");
        shutdown.cancel();
        task.await.unwrap();
        let row = store.uid_row(uid).await.unwrap().unwrap();
        assert_eq!(
            (row.deleted_at, row.purge_after),
            (Some(UnixMillis(1)), None)
        );
    }
}
