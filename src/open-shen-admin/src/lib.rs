//! Admin: the region's operator gRPC API over the admin router.

mod auth;
mod config;
mod service;
mod tls;

use std::net::SocketAddr;
use std::time::Duration;

use open_shen_admin_api::v1::admin_service_server::AdminServiceServer;
use open_shen_transport::admin::AdminRouter;
use open_shen_transport::{
    Broker, BrokerError, LoadReport, Presence, PresenceEvent, Region, Scope,
};
use tokio::net::TcpListener;
use tokio::sync::{mpsc, watch};
use tokio_util::sync::CancellationToken;
use tonic::service::interceptor::InterceptedService;
use tonic::transport::server::TcpIncoming;
use tonic::transport::{Server, ServerTlsConfig};
use tracing::{error, info};

pub use crate::auth::{TokenAuth, TokenCaller};
pub use crate::config::{AdminConfig, AdminTlsConfig, TokenConfig, load_config};
use crate::service::Admin;

#[derive(Debug, thiserror::Error)]
pub enum AdminServerError {
    #[error("config: {0}")]
    Config(String),
    #[error("bind {addr}: {source}")]
    Bind {
        addr: SocketAddr,
        source: std::io::Error,
    },
    #[error("listen on {addr}: {source}")]
    Listen {
        addr: SocketAddr,
        source: tonic::transport::Error,
    },
    #[error("broker: {0}")]
    Broker(#[from] BrokerError),
    #[error("another admin registered with this id")]
    Superseded,
}

/// Binds `config.listen`, then serves as `run_on` does.
pub async fn run(
    config: AdminConfig,
    broker: Broker,
    shutdown: CancellationToken,
) -> Result<(), AdminServerError> {
    tls::check_listen(config.listen, config.tls.as_ref())?;
    let listener = TcpListener::bind(config.listen)
        .await
        .map_err(|source| AdminServerError::Bind { addr: config.listen, source })?;

    run_on(listener, config, broker, shutdown).await
}

/// Serves the gRPC API on `listener` until `shutdown` or a newer admin takes this id.
pub async fn run_on(
    listener: TcpListener,
    config: AdminConfig,
    broker: Broker,
    shutdown: CancellationToken,
) -> Result<(), AdminServerError> {
    let listen = listener
        .local_addr()
        .map_err(|source| AdminServerError::Bind { addr: config.listen, source })?;
    let auth = TokenAuth::from_config(&config.tokens, |name| std::env::var(name).ok())?
        .in_locale(config.locale());
    tls::check_listen(listen, config.tls.as_ref())?;
    let tls = config.tls.as_ref().map(tls::server_tls).transpose()?;

    // Other crates link rustls with aws-lc too, and tonic's server takes the process default.
    let _ = rustls::crypto::ring::default_provider().install_default();

    let Scope::Region(region) = broker.scope().clone() else {
        unreachable!("the bootstrap gives admin its region's scope");
    };

    let stop = shutdown.child_token();
    let ping = broker.serve_ping(stop.clone()).await?;

    let (presence, events) = start_presence(&broker, region, config.heartbeat_interval);

    let service = admin_service(&config, &broker);
    let mut server = server_builder(tls, listen)?;

    info!(
        "admin listening on {} ({})",
        listen,
        if config.tls.is_some() {
            "tls"
        } else {
            "plaintext"
        }
    );

    // Unlike `serve_with_shutdown`, an incoming stream skips the builder's default nodelay.
    let incoming = TcpIncoming::from(listener).with_nodelay(Some(true));
    let serving = server
        .add_service(InterceptedService::new(service, auth))
        .serve_with_incoming_shutdown(incoming, stop.clone().cancelled_owned());

    let served = tokio::select! {
        served = serving => served.map_err(|source| AdminServerError::Listen {
            addr: listen,
            source,
        }),
        followed = follow_presence(events, &stop) => followed,
    };
    stop.cancel();
    presence.stop().await;

    if let Err(error) = ping.await {
        error!("admin ping task failed: {error}");
    }

    served
}

fn start_presence(
    broker: &Broker,
    region: Region,
    heartbeat_interval: Duration,
) -> (Presence, mpsc::Receiver<PresenceEvent>) {
    // Admin reports no load; the receiver keeps the default after the sender drops.
    let (_, load) = watch::channel(LoadReport::default());
    Presence::start(
        broker.clone(),
        region,
        Vec::new(),
        Vec::new(),
        load,
        heartbeat_interval,
    )
}

fn admin_service(config: &AdminConfig, broker: &Broker) -> AdminServiceServer<Admin> {
    let admin = Admin::new(
        AdminRouter::new(broker.clone()),
        broker.scope().clone(),
        config.locale(),
    );
    AdminServiceServer::new(admin)
        .max_decoding_message_size(config.max_message_bytes)
        .max_encoding_message_size(config.max_message_bytes)
}

fn server_builder(
    tls: Option<ServerTlsConfig>,
    listen: SocketAddr,
) -> Result<Server, AdminServerError> {
    let mut server = Server::builder();
    if let Some(tls) = tls {
        server = server
            .tls_config(tls)
            .map_err(|source| AdminServerError::Listen { addr: listen, source })?;
    }

    Ok(server)
}

async fn follow_presence(
    mut events: mpsc::Receiver<PresenceEvent>,
    stop: &CancellationToken,
) -> Result<(), AdminServerError> {
    loop {
        match events.recv().await {
            Some(PresenceEvent::Registered { node }) => {
                info!("registered with node {}", node.get());
            }
            Some(PresenceEvent::NodeRestarted { node }) => {
                info!("node {} took us back", node.get());
            }
            Some(PresenceEvent::Superseded) => {
                error!("another admin registered with this id, shutting down");
                return Err(AdminServerError::Superseded);
            }
            None => {
                stop.cancelled().await;
                return Ok(());
            }
        }
    }
}
