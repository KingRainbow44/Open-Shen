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
use open_shen_transport::{Broker, BrokerError, LoadReport, Presence, PresenceEvent, Scope};
use tokio::sync::{mpsc, watch};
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
    #[error("another dbgate registered with this id")]
    Superseded,
}

/// Serves until `shutdown` or a newer dbgate takes this id, then drains and closes the database.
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
    let shared = Shared::new(Arc::clone(&store), broker.clone(), &config);
    let served = serve(&broker, shared, &config, &stop).await;
    stop.cancel();

    for (task, finished) in [("purge", purge.await), ("ping", ping.await)] {
        if let Err(error) = finished {
            error!("dbgate {task} task failed: {error}");
        }
    }

    store.close().await;

    served
}

/// Registers with node only once every subject is served, and unregisters before unsubscribing.
async fn serve(
    broker: &Broker,
    shared: Shared,
    config: &DbgateConfig,
    stop: &CancellationToken,
) -> Result<(), DbgateError> {
    let unsubscribe = CancellationToken::new();
    let serving = service::subscribe(broker, shared, unsubscribe.clone()).await?;

    let Scope::Region(region) = broker.scope().clone() else {
        unreachable!("the bootstrap gives dbgate its region's scope");
    };

    // Dbgate reports no load; the receiver keeps the default after the sender drops.
    let (_, load) = watch::channel(LoadReport::default());
    let (presence, events) = Presence::start(
        broker.clone(),
        region,
        Vec::new(),
        Vec::new(),
        load,
        config.heartbeat_interval,
    );

    let followed = follow_presence(events, stop).await;
    presence.stop().await;
    unsubscribe.cancel();
    serving.drain().await;

    followed
}

async fn follow_presence(
    mut events: mpsc::Receiver<PresenceEvent>,
    stop: &CancellationToken,
) -> Result<(), DbgateError> {
    loop {
        let event = tokio::select! {
            () = stop.cancelled() => return Ok(()),
            event = events.recv() => event,
        };

        match event {
            Some(PresenceEvent::Registered { node }) => {
                info!("registered with node {}", node.get());
            }
            Some(PresenceEvent::NodeRestarted { node }) => {
                info!("node {} took us back", node.get());
            }
            Some(PresenceEvent::Superseded) => {
                error!("another dbgate registered with this id, shutting down");
                return Err(DbgateError::Superseded);
            }
            None => {
                stop.cancelled().await;
                return Ok(());
            }
        }
    }
}
