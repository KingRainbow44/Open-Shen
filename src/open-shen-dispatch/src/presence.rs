use std::time::Duration;

use open_shen_transport::{Broker, LoadReport, Presence, PresenceEvent, Region};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;
use tracing::{error, info};

use crate::DispatchError;

/// Lists this dispatch in `region`'s node until `shutdown`.
///
/// Superseded ends it with `Err`.
pub(crate) async fn register_with_node(
    broker: Broker,
    region: Region,
    interval: Duration,
    shutdown: CancellationToken,
) -> Result<(), DispatchError> {
    // Dispatch reports no load; the receiver keeps the default after the sender drops.
    let (_, load) = watch::channel(LoadReport::default());
    let (presence, mut events) = Presence::start(
        broker,
        region.clone(),
        Vec::new(),
        Vec::new(),
        load,
        interval,
    );

    let name = region.as_str();
    loop {
        let event = tokio::select! {
            () = shutdown.cancelled() => break,
            event = events.recv() => event,
        };

        match event {
            Some(PresenceEvent::Registered { node }) => {
                info!("listed by node {} in region {name}", node.get());
            }
            Some(PresenceEvent::NodeRestarted { node }) => {
                info!("listed again by node {} in region {name}", node.get());
            }
            Some(PresenceEvent::Superseded) => {
                error!("another dispatch registered with this id in region {name}, shutting down");
                presence.stop().await;
                return Err(DispatchError::Superseded(name.to_owned()));
            }
            None => {
                shutdown.cancelled().await;
                break;
            }
        }
    }

    presence.stop().await;

    Ok(())
}
