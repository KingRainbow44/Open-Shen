//! The game server: world tasks, session routing, login and save, offline operations.

pub mod config;
pub mod proto;
pub mod runtime;
pub mod save;

use std::sync::Arc;

use open_shen_ecs::prelude::Registry;
use open_shen_resources::{Area, LoadError, PackDir, PackError, ResourcePack, ResourcesConfig};
use open_shen_transport::tunnel::{TunnelError, TunnelIdentity, TunnelListener};
use open_shen_transport::{Broker, BrokerError};
use tokio::task::{JoinError, JoinSet};
use tokio_util::sync::CancellationToken;
use tracing::{Instrument, error, info, info_span};

pub use config::{GameConfig, GameSections, load_config};

use runtime::{RuntimeClock, RuntimeEnv, SessionTable, WorldDirectory, run_tunnel_reader};

pub struct GameServer {
    registry: Arc<Registry>,
}

#[derive(Debug, thiserror::Error)]
pub enum GameError {
    #[error("resources: {0}")]
    Pack(#[from] PackError),
    #[error("resources: {0}")]
    Resources(#[from] LoadError),
    #[error("resource load task: {0}")]
    LoadTask(#[from] JoinError),
    #[error("tunnel: {0}")]
    Tunnel(#[from] TunnelError),
    #[error("broker: {0}")]
    Broker(#[from] BrokerError),
}

impl GameServer {
    pub fn new(registry: Arc<Registry>) -> Self {
        Self { registry }
    }

    /// Serves until `shutdown`, then stops every world and waits for each to finish.
    pub async fn run(
        self,
        config: GameConfig,
        broker: Broker,
        shutdown: CancellationToken,
    ) -> Result<(), GameError> {
        runtime::describe_metrics();
        let stop = shutdown.child_token();
        let ping = broker.serve_ping(stop.clone()).await?;
        let served = self.serve(config, &broker, stop.clone()).await;
        stop.cancel();
        if let Err(error) = ping.await {
            error!("game ping task failed: {error}");
        }
        served
    }

    async fn serve(
        self,
        config: GameConfig,
        broker: &Broker,
        stop: CancellationToken,
    ) -> Result<(), GameError> {
        let data = load_pack(config.resources).await?;
        // Not children of `stop`: the listener drains first, then the worlds, then the readers.
        let (worlds, readers_stop) = (CancellationToken::new(), CancellationToken::new());
        let _worlds_guard = worlds.clone().drop_guard();
        let env = RuntimeEnv {
            registry: self.registry,
            data,
            config: config.game.runtime,
            clock: RuntimeClock::new(),
            directory: Arc::new(WorldDirectory::new()),
            sessions: Arc::new(SessionTable::new()),
            shutdown: worlds.clone(),
        };
        let identity = TunnelIdentity::generate()?;
        let tunnel = &config.game.tunnel;
        let mut listener = TunnelListener::start(broker, tunnel, identity, stop.clone()).await?;
        info!("game serving tunnels at {}", listener.endpoint());
        let mut readers = JoinSet::new();
        loop {
            tokio::select! {
                () = stop.cancelled() => break,
                tunnel = listener.accept() => match tunnel {
                    Some(tunnel) => {
                        let span = info_span!("tunnel", gate = tunnel.peer.id.get());
                        let reader = run_tunnel_reader(tunnel, env.clone(), readers_stop.clone());
                        readers.spawn(reader.instrument(span));
                    }
                    None => break,
                },
                Some(finished) = readers.join_next() => log_reader_exit(finished),
            }
        }
        listener.drain();
        worlds.cancel();
        env.directory.wait().await;
        readers_stop.cancel();
        while let Some(finished) = readers.join_next().await {
            log_reader_exit(finished);
        }
        Ok(())
    }
}

fn log_reader_exit(finished: Result<(), JoinError>) {
    if let Err(error) = finished {
        error!("tunnel reader failed: {error}");
    }
}

async fn load_pack(resources: ResourcesConfig) -> Result<Arc<ResourcePack>, GameError> {
    let loaded = tokio::task::spawn_blocking(move || -> Result<ResourcePack, GameError> {
        let pack = PackDir::open(&resources)?;
        Ok(ResourcePack::load_from(&pack, &Area::ALL)?)
    })
    .await?;
    Ok(Arc::new(loaded?))
}
