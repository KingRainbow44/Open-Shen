//! Dbgate: the region's only door to player, block and home rows.

mod config;
mod convert;
mod lanes;
pub mod ops;
mod paging;
mod purge;
mod service;

use std::sync::Arc;

use open_shen_data::{DataError, Store};
use open_shen_transport::{Broker, BrokerError};
use tokio_util::sync::CancellationToken;
use tracing::{error, info};

pub use crate::config::{DbgateConfig, load_config};
use crate::service::Shared;

#[derive(Debug, thiserror::Error)]
pub enum DbgateError {
    #[error("database: {0}")]
    Data(#[from] DataError),
    #[error("broker: {0}")]
    Broker(#[from] BrokerError),
}

/// Serves until `shutdown`, then unsubscribes, drains the lanes and closes the database.
pub async fn run(
    config: DbgateConfig,
    broker: Broker,
    shutdown: CancellationToken,
) -> Result<(), DbgateError> {
    let stop = shutdown.child_token();
    let store = Arc::new(Store::connect(&config.database).await?);
    // After the store opens: the all-in-one starts game once dbgate answers.
    let ping = match broker.serve_ping(stop.clone()).await {
        Ok(ping) => ping,
        Err(error) => {
            store.close().await;
            return Err(error.into());
        }
    };
    info!(
        "dbgate on {:?} with {} lanes",
        store.backend(),
        config.lanes
    );
    let purge = tokio::spawn(purge::run_purge(Arc::clone(&store), stop.clone()));
    let shared = Shared::new(Arc::clone(&store), &config);
    let served = match service::subscribe(&broker, shared, stop.clone()).await {
        Ok(serving) => {
            serving.drain().await;
            Ok(())
        }
        Err(error) => Err(error),
    };
    stop.cancel();
    for (task, finished) in [("purge", purge.await), ("ping", ping.await)] {
        if let Err(error) = finished {
            error!("dbgate {task} task failed: {error}");
        }
    }
    store.close().await;
    Ok(served?)
}
