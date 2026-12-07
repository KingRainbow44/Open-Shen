use std::time::Duration;

use open_shen_common::proto::PingReq;
use open_shen_transport::catalogue::server;
use open_shen_transport::{Broker, BrokerError, Context, Identity};

use crate::{CommonConfig, Exit};

const PROBE_TIMEOUT: Duration = Duration::from_secs(2);

/// One request to `target`'s own `server.ping`.
///
/// A global kind has none, so it always fails.
pub async fn ping(
    broker: &Broker,
    target: &Identity,
    timeout: Duration,
) -> Result<(), BrokerError> {
    let route = server::PING.to(&target.scope, target.kind, target.id)?;
    let request = PingReq::default();

    broker
        .request_with_timeout(&route, &request, &Context::default(), timeout)
        .await
        .map(drop)
}

/// `--health`: a second client asks this server for its ping.
///
/// The 2 s bound covers the connect.
pub(crate) async fn probe(common: &CommonConfig, identity: Identity) -> Exit {
    let (label, id) = (identity.kind.label(), identity.id.get());
    let target = identity.clone();
    let probed = tokio::time::timeout(PROBE_TIMEOUT, async {
        let broker = Broker::connect(&common.broker, identity).await?;
        let pinged = ping(&broker, &target, PROBE_TIMEOUT).await;

        Ok::<_, BrokerError>((broker, pinged))
    })
    .await;
    let pinged = match probed {
        Ok(Ok((broker, pinged))) => {
            // Outside the 2 s bound: a slow close must not fail a server that answered.
            _ = tokio::time::timeout(PROBE_TIMEOUT, broker.close()).await;
            pinged
        }
        Ok(Err(error)) => Err(error),
        Err(_) => {
            eprintln!("{label} {id} did not answer its ping within 2 s");
            return Exit::Failed;
        }
    };

    match pinged {
        Ok(()) => {
            eprintln!("{label} {id} answered its ping");
            Exit::Clean
        }
        Err(error) => {
            eprintln!("{label} {id} did not answer its ping: {error}");
            Exit::Failed
        }
    }
}

#[cfg(test)]
mod tests {
    use open_shen_transport::{BrokerConfig, InProcessBus, Region, Scope, ServerId, ServiceKind};
    use tokio_util::sync::CancellationToken;

    use super::*;

    fn identity(kind: ServiceKind) -> Identity {
        let scope = match kind.is_global() {
            true => Scope::Global,
            false => Scope::Region(Region::new("dev").unwrap()),
        };
        Identity::new(scope, kind, ServerId::new(1).unwrap()).unwrap()
    }

    fn broker(bus: &InProcessBus, identity: Identity) -> Broker {
        let config: BrokerConfig = toml::from_str("kind = \"in_process\"").unwrap();
        Broker::in_process(bus, identity, &config)
    }

    #[tokio::test(start_paused = true)]
    async fn a_ping_succeeds_only_while_the_server_answers_it() {
        let bus = InProcessBus::new();
        let game = broker(&bus, identity(ServiceKind::Game));
        let prober = broker(&bus, identity(ServiceKind::Game));
        let target = game.identity().clone();
        let timeout = Duration::from_secs(2);
        assert!(ping(&prober, &target, timeout).await.is_err());

        let shutdown = CancellationToken::new();
        let answering = game.serve_ping(shutdown.clone()).await.unwrap();

        assert!(ping(&prober, &target, timeout).await.is_ok());

        shutdown.cancel();

        answering.await.unwrap();

        assert!(ping(&prober, &target, timeout).await.is_err());
    }

    #[tokio::test(start_paused = true)]
    async fn a_global_kind_has_no_ping_to_answer() {
        let bus = InProcessBus::new();
        let prober = broker(&bus, identity(ServiceKind::Sdk));
        let sdk = identity(ServiceKind::Sdk);
        let pinged = ping(&prober, &sdk, Duration::from_secs(2)).await;
        assert!(matches!(pinged, Err(BrokerError::Subject(_))), "{pinged:?}");
    }
}
