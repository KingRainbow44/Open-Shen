//! The dispatch server: region list, gate choice and the cur region answer.

pub mod config;
pub mod cur_region;
pub mod gates;
mod heartbeat;
pub mod hotfix;
mod http;
pub mod maintenance;
pub mod region_list;
pub mod seal;
pub mod version;

use std::collections::HashMap;
use std::num::NonZeroU32;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use open_shen_bootstrap::{AddressLimiter, HttpServeError, HttpService, serve_http};
use open_shen_crypto::{CryptoError, Ec2b, RsaKeys};
use open_shen_proto::ProtoError;
use open_shen_transport::catalogue::dispatch::GATE_HEARTBEAT;
use open_shen_transport::{Broker, BrokerError, Delivery, Region};
use tokio::task::JoinSet;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

pub use config::{DispatchConfig, RegionConfig, load_config};
use cur_region::Now;
use gates::GateTable;
use maintenance::Maintenance;

#[derive(Debug, thiserror::Error)]
pub enum DispatchError {
    #[error("broker: {0}")]
    Broker(#[from] BrokerError),
    #[error("keys: {0}")]
    Crypto(#[from] CryptoError),
    #[error("encode: {0}")]
    Proto(#[from] ProtoError),
    #[error("heartbeat subscription ended")]
    HeartbeatsEnded,
    #[error("http: {0}")]
    Http(Box<HttpServeError<DispatchError>>),
}

/// Validated config: regions keyed by `Region`, keys loaded, custom configs checked.
pub struct DispatchState {
    pub config: DispatchConfig,
    pub regions: HashMap<Region, RegionConfig>,
    /// `Ec2b::for_region`, so every gate of the region derives the same blob.
    pub region_ec2b: HashMap<Region, Ec2b>,
    pub keys: RsaKeys,
    /// This instance's region list secret.
    pub ec2b: Ec2b,
}

impl DispatchState {
    pub fn new(config: DispatchConfig) -> Result<Self, DispatchError> {
        let keys = RsaKeys::load(&config.keys_dir)?;
        let mut regions = HashMap::new();
        let mut region_ec2b = HashMap::new();
        for (name, region) in &config.regions {
            let key = Region::new(name).expect("dispatch config validated at startup");
            region_ec2b.insert(key.clone(), Ec2b::for_region(name));
            regions.insert(key, region.clone());
        }
        Ok(Self {
            config,
            regions,
            region_ec2b,
            keys,
            ec2b: Ec2b::random(),
        })
    }
}

/// What the handlers and the heartbeat tasks share; neither lock is held across an await.
pub(crate) struct Shared {
    state: DispatchState,
    gates: Mutex<GateTable>,
    maintenance: Mutex<Maintenance>,
    /// `None` with `cur_region_limit_per_minute = 0`.
    cur_region_limiter: Option<AddressLimiter>,
    started: Instant,
}

impl Shared {
    fn new(state: DispatchState) -> Self {
        let per_minute = NonZeroU32::new(state.config.cur_region_limit_per_minute);
        Self {
            cur_region_limiter: per_minute
                .map(|limit| AddressLimiter::new(limit, Duration::from_secs(60))),
            state,
            gates: Mutex::default(),
            maintenance: Mutex::default(),
            started: Instant::now(),
        }
    }

    /// Gate times on tokio's clock, so paused tests can expire gates.
    fn now(&self) -> Now {
        let unix_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| {
                i64::try_from(since.as_secs()).unwrap_or(i64::MAX)
            });
        Now {
            gate_ms: u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX),
            unix_secs,
        }
    }

    fn gates(&self) -> MutexGuard<'_, GateTable> {
        self.gates.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn maintenance(&self) -> MutexGuard<'_, Maintenance> {
        self.maintenance
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

/// The router, with the heartbeat loop and the expiry sweep as its background tasks.
pub async fn start(
    config: DispatchConfig,
    broker: Broker,
    shutdown: CancellationToken,
) -> Result<HttpService<DispatchError>, DispatchError> {
    let listen = config.http.listen;
    let shared = Arc::new(Shared::new(DispatchState::new(config)?));
    let route = broker.topic(&GATE_HEARTBEAT);
    let subscription = broker.subscribe(&route, Delivery::Fanout).await?;
    let mut background = JoinSet::new();
    background.spawn(heartbeat::heartbeats(
        subscription,
        shared.clone(),
        shutdown.clone(),
    ));
    background.spawn(heartbeat::sweep(shared.clone(), shutdown));
    Ok(HttpService {
        listen,
        router: http::router(shared),
        background,
    })
}

pub async fn run(
    config: DispatchConfig,
    broker: Broker,
    shutdown: CancellationToken,
) -> Result<(), DispatchError> {
    let service = start(config, broker, shutdown.clone()).await?;
    serve_http(service, shutdown)
        .await
        .map_err(|error| match error {
            HttpServeError::Background(error) => error,
            other => DispatchError::Http(Box::new(other)),
        })
}

#[cfg(test)]
pub(crate) mod testing {
    use std::path::Path;

    use open_shen_bootstrap::ConfigDoc;

    use super::*;

    pub(crate) const DEV: &str = "[dispatch.regions.dev]\ntitle = \"Open Shen\"\n\
                                  accept_versions = [\"7.2\"]\n";

    /// `[dispatch]` with `extra` and `regions`, keys from `tests/fixtures/keys`.
    pub(crate) fn state(extra: &str, regions: &str) -> DispatchState {
        let keys = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/keys");
        let text = format!(
            "[dispatch]\n{extra}\n[dispatch.http]\nlisten = \"127.0.0.1:0\"\n{regions}\n\
             [crypto]\nkeys_dir = {:?}\n",
            keys.display().to_string()
        );
        let config = load_config(&ConfigDoc::from_parts(&text, Vec::new()).unwrap()).unwrap();
        DispatchState::new(config).unwrap()
    }
}
