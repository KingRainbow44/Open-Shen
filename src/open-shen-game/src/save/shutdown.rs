//! The last step of a shutdown: wait for dbgate to acknowledge every save still queued.

use tokio::time::Instant;
use tracing::{error, info};

use super::queue::AggregateKey;
use crate::runtime::RuntimeEnv;

/// Every world has already moved its players to save-wait; anything left after the drain is lost.
pub async fn flush(env: &RuntimeEnv) -> Result<(), Vec<AggregateKey>> {
    let deadline = Instant::now() + env.login.config.save_drain_timeout();
    let pending = env.saves.pending();
    if pending > 0 {
        info!("waiting for {pending} saves before shutting down");
    }
    let drained = env.saves.drained(deadline).await;
    if let Err(left) = &drained {
        for AggregateKey::Player(uid) in left {
            error!(
                "save of {} still unacknowledged at shutdown, its progress is lost",
                uid.0
            );
        }
    }
    drained
}

#[cfg(test)]
mod tests {
    use open_shen_transport::proto::{PlayerPresence, SavePlayerRsp, SaveResult};
    use open_shen_types::{Retcode, Uid};

    use super::*;
    use crate::config::LoginSaveConfig;
    use crate::runtime::testing::{Harness, login_registry, within};

    async fn two_players(save_drain_timeout_ms: u64) -> Harness {
        let config = LoginSaveConfig {
            save_drain_timeout_ms,
            ..LoginSaveConfig::default()
        };
        let mut harness = Harness::new(login_registry(), config).await;
        harness.log_in_new(7, 10001).await;
        harness.log_in_new(8, 10002).await;
        harness
    }

    #[tokio::test(start_paused = true)]
    async fn shutdown_moves_every_present_player_to_save_wait() {
        let mut harness = two_players(60_000).await;
        harness.env.shutdown.cancel();
        within(harness.env.directory.wait()).await;
        assert_eq!(harness.env.login.waits.len(), 2);
        assert!(harness.env.login.locator.is_empty());
        for _ in 0..2 {
            let status = harness.node.next_status().await;
            assert_eq!(status.presence, PlayerPresence::SAVE_WAIT);
            let request = harness.dbgate.next_save().await;
            let reply = SavePlayerRsp {
                retcode: Retcode::SUCC.0,
                result: SaveResult::WRITTEN,
                stored_data_version: request.message.data_version,
                ..SavePlayerRsp::default()
            };
            request.reply(&reply).await.unwrap();
        }
        within(flush(&harness.env)).await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn shutdown_reports_aggregates_still_unsaved_at_the_deadline() {
        let harness = two_players(1_000).await;
        harness.env.shutdown.cancel();
        within(harness.env.directory.wait()).await;
        let mut left = within(flush(&harness.env)).await.unwrap_err();
        left.sort_by_key(|AggregateKey::Player(uid)| uid.0);
        let expected = [
            AggregateKey::Player(Uid(10001)),
            AggregateKey::Player(Uid(10002)),
        ];
        assert_eq!(left, expected);
    }
}
