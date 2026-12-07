//! The last step of a shutdown: wait for dbgate to acknowledge every save still queued.

use std::time::Duration;

use tokio::time::Instant;
use tracing::{error, info};

use super::queue::AggregateKey;
use crate::runtime::RuntimeEnv;

/// Backoffs are cut this often, so a dbgate back mid-drain still gets every save.
const DRAIN_RETRY_EVERY: Duration = Duration::from_secs(1);

/// The worlds' stop, then dbgate's acks and the audit POSTs, in one `save_drain_timeout`.
pub async fn drain(env: &RuntimeEnv) -> Result<(), Vec<AggregateKey>> {
    let timeout = env.login.config.save_drain_timeout();
    let deadline = Instant::now() + timeout;
    if let Err(stuck) = env.directory.wait(timeout).await {
        error!("worlds still running after {timeout:?}, stopping without them: {stuck:?}");
    }

    let audits = crate::drain_audits(&env.audits, deadline);
    let (flushed, ()) = tokio::join!(flush_until(env, deadline), audits);

    flushed
}

/// Every world has already moved its players to save-wait, so what is left after the drain is lost.
pub async fn flush(env: &RuntimeEnv) -> Result<(), Vec<AggregateKey>> {
    flush_until(env, Instant::now() + env.login.config.save_drain_timeout()).await
}

async fn flush_until(env: &RuntimeEnv, deadline: Instant) -> Result<(), Vec<AggregateKey>> {
    let pending = env.saves.pending();
    if pending > 0 {
        info!("waiting for {pending} saves before shutting down");
    }

    let drained = loop {
        env.saves.retry_now();
        let next = deadline.min(Instant::now() + DRAIN_RETRY_EVERY);
        let drained = env.saves.drained(next).await;
        if env.saves.pending() == 0 || Instant::now() >= deadline {
            break drained;
        }
    };

    if let Err(left) = &drained {
        for key in left {
            error!("save of {key:?} still unacknowledged at shutdown, its progress is lost");
        }
    }

    drained
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use open_shen_transport::proto::{PlayerPresence, SavePlayerReq, SavePlayerRsp, SaveResult};
    use open_shen_transport::{FailStatus, Request};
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
        within(harness.env.directory.wait_all()).await;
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

    /// One player, its leave save refused once.
    ///
    /// Backoffs outlast the whole drain.
    async fn backing_off() -> Harness {
        let config = LoginSaveConfig {
            retry_base_ms: 120_000,
            retry_cap_ms: 120_000,
            ..LoginSaveConfig::default()
        };

        let mut harness = Harness::new(login_registry(), config).await;
        harness.log_in_new(7, 10001).await;
        harness.env.shutdown.cancel();
        within(harness.env.directory.wait_all()).await;
        let first = harness.dbgate.next_save().await;
        first
            .fail(FailStatus::Unavailable, "database down")
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;

        harness
    }

    async fn write(request: Request<SavePlayerReq, SavePlayerRsp>) {
        let reply = SavePlayerRsp {
            retcode: Retcode::SUCC.0,
            result: SaveResult::WRITTEN,
            stored_data_version: request.message.data_version,
            ..SavePlayerRsp::default()
        };
        request.reply(&reply).await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn the_drain_resends_a_backing_off_save_at_once() {
        let mut harness = backing_off().await;
        let answer = async { write(harness.dbgate.next_save().await).await };
        let (flushed, ()) = tokio::join!(flush(&harness.env), answer);
        flushed.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn the_drain_keeps_resending_until_dbgate_recovers() {
        let mut harness = backing_off().await;
        let answer = async {
            let second = harness.dbgate.next_save().await;
            second
                .fail(FailStatus::Unavailable, "database down")
                .await
                .unwrap();
            write(harness.dbgate.next_save().await).await;
        };

        let (flushed, ()) = tokio::join!(flush(&harness.env), answer);
        flushed.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn a_wedged_world_and_the_save_flush_share_one_drain_timeout() {
        let harness = two_players(1_000).await;
        harness.env.directory.wedge();
        harness.env.shutdown.cancel();
        let started = Instant::now();

        let left = within(drain(&harness.env)).await.unwrap_err();

        assert_eq!(left.len(), 2);
        assert_eq!(started.elapsed(), Duration::from_secs(1));
    }

    #[tokio::test(start_paused = true)]
    async fn shutdown_reports_aggregates_still_unsaved_at_the_deadline() {
        let harness = two_players(1_000).await;
        harness.env.shutdown.cancel();
        within(harness.env.directory.wait_all()).await;
        let mut left = within(flush(&harness.env)).await.unwrap_err();
        left.sort();
        let expected = [
            AggregateKey::Player(Uid(10001)),
            AggregateKey::Player(Uid(10002)),
        ];
        assert_eq!(left, expected);
    }
}
