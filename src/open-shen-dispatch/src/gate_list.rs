use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use open_shen_transport::catalogue::node;
use open_shen_transport::proto::ListServersReq;
use open_shen_transport::{Broker, Context, Region, Scope, ServiceKind};
use open_shen_types::Retcode;
use tokio::time::{Instant, MissedTickBehavior};
use tokio_util::sync::CancellationToken;
use tracing::warn;

use crate::{DispatchError, Shared};

const POLL_INTERVAL: Duration = Duration::from_secs(5);

/// Node's default `server_ttl_ms`: a gate node still lists may have died this long ago.
const NODE_SERVER_TTL: Duration = Duration::from_secs(15);

/// Takes the region's gates from its node every few seconds until `shutdown`.
pub(crate) async fn poll(
    broker: Broker,
    region: Region,
    shared: Arc<Shared>,
    shutdown: CancellationToken,
) -> Result<(), DispatchError> {
    let route = node::SERVER_LIST
        .to(&Scope::Region(region.clone()))
        .expect("node rpcs take a region");
    let request = ListServersReq {
        kind: u32::from(ServiceKind::Gate as u8),
        ..ListServersReq::default()
    };
    let context = Context::default();
    let mut interval = tokio::time::interval(POLL_INTERVAL);
    interval.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut listed_at = None;
    loop {
        tokio::select! {
            () = shutdown.cancelled() => return Ok(()),
            _ = interval.tick() => {}
        }
        let listed = tokio::select! {
            () = shutdown.cancelled() => return Ok(()),
            listed = broker.request(&route, &request, &context) => listed,
        };
        let name = region.as_str();
        match listed {
            Ok(reply) if Retcode(reply.retcode) == Retcode::SUCC => {
                listed_at = Some(Instant::now());
                let skipped = shared.gates().replace(&region, &reply.servers);
                for (id, reason) in skipped {
                    failed(format_args!("gate {id} in {name} skipped: {reason}"));
                }
            }
            Ok(reply) => {
                let retcode = reply.retcode;
                failed(format_args!("node in {name} answered retcode {retcode}"));
            }
            Err(error) => {
                failed(format_args!(
                    "node in {name} did not list its gates: {error}"
                ));
            }
        }
        if listed_at.is_none_or(|at| at.elapsed() >= NODE_SERVER_TTL) {
            shared.gates().clear(&region);
        }
    }
}

fn failed(what: std::fmt::Arguments<'_>) {
    static FAILURES: AtomicU32 = AtomicU32::new(0);
    let count = FAILURES.fetch_add(1, Ordering::Relaxed) + 1;
    if count == 1 || count.is_power_of_two() {
        warn!("gate list ({count} so far): {what}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn node_server_ttl_matches_the_default_in_node_config() {
        let node = include_str!("../../open-shen-node/src/config.rs");
        let millis = NODE_SERVER_TTL.as_millis();
        assert_eq!(millis, 15_000);
        assert!(node.contains("server_ttl_ms: 15_000,"));
    }
}
