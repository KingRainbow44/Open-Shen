use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use open_shen_transport::proto::GateHeartbeatNotify;
use open_shen_transport::{Incoming, Scope, ServiceKind, Subscription};
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

use crate::gates::Observe;
use crate::{DispatchError, Shared};

const SWEEP_INTERVAL: Duration = Duration::from_secs(5);

/// Feeds every gate heartbeat into the table until `shutdown`.
pub(crate) async fn heartbeats(
    mut subscription: Subscription<GateHeartbeatNotify>,
    shared: Arc<Shared>,
    shutdown: CancellationToken,
) -> Result<(), DispatchError> {
    loop {
        let incoming = tokio::select! {
            () = shutdown.cancelled() => return Ok(()),
            incoming = subscription.next() => incoming,
        };
        let Some(incoming) = incoming else {
            return Err(DispatchError::HeartbeatsEnded);
        };
        observe(&shared, &incoming);
    }
}

/// Drops gates that stopped beating even while nobody asks for one.
pub(crate) async fn sweep(
    shared: Arc<Shared>,
    shutdown: CancellationToken,
) -> Result<(), DispatchError> {
    let mut interval = tokio::time::interval(SWEEP_INTERVAL);
    loop {
        tokio::select! {
            () = shutdown.cancelled() => return Ok(()),
            _ = interval.tick() => {}
        }
        let now = shared.now();
        for (region, id) in shared.gates().expire(now.gate_ms) {
            info!("gate {} in {} expired", id.get(), region.as_str());
        }
    }
}

fn observe(shared: &Shared, incoming: &Incoming<GateHeartbeatNotify>) {
    let sender = &incoming.sender;
    let Scope::Region(region) = &sender.scope else {
        return ignored(format_args!("a global {:?}", sender.kind));
    };
    if sender.kind != ServiceKind::Gate {
        return ignored(format_args!(
            "{:?} {} in {}",
            sender.kind,
            sender.id.get(),
            region.as_str()
        ));
    }
    if !shared.state.regions.contains_key(region) {
        return ignored(format_args!(
            "gate {} in unconfigured {}",
            sender.id.get(),
            region.as_str()
        ));
    }
    let now = shared.now();
    let seen = shared.gates().observe(
        region,
        sender.id,
        sender.incarnation,
        &incoming.message,
        now.gate_ms,
    );
    let (id, region) = (sender.id.get(), region.as_str());
    match seen {
        Observe::Joined => info!("gate {id} in {region} joined"),
        Observe::Returned => info!("gate {id} in {region} returned"),
        Observe::Restarted => info!("gate {id} in {region} restarted"),
        Observe::Updated => {}
        Observe::Rejected(reason) => ignored(format_args!("gate {id} in {region}: {reason}")),
    }
}

fn ignored(what: std::fmt::Arguments<'_>) {
    static IGNORED: AtomicU32 = AtomicU32::new(0);
    let count = IGNORED.fetch_add(1, Ordering::Relaxed) + 1;
    if count == 1 || count.is_power_of_two() {
        warn!("gate heartbeat ignored ({count} so far): {what}");
    }
}
