//! The dispatch server: region list, gate choice and the cur region answer.

pub mod config;
pub mod gates;
mod http;
#[cfg(feature = "plugins")]
mod plugin;
mod presence;
pub mod region;
pub mod version;

use std::collections::HashMap;
use std::fmt::Display;
use std::num::NonZeroU32;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use open_shen_bootstrap::{AddressLimiter, HttpServeError, HttpService, serve_http};
use open_shen_crypto::{CryptoError, Ec2b, RsaKeys};
use open_shen_proto::ProtoError;
use open_shen_transport::catalogue::sdk;
use open_shen_transport::{Broker, BrokerError, Delivery, Region};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

pub use config::{DispatchConfig, RegionConfig, load_config};
use gates::GateTable;
use region::cur::Now;
use region::maintenance::Maintenance;

#[derive(Debug, thiserror::Error)]
pub enum DispatchError {
    #[error("keys: {0}")]
    Crypto(#[from] CryptoError),
    #[error("encode: {0}")]
    Proto(#[from] ProtoError),
    #[error("broker: {0}")]
    Broker(#[from] BrokerError),
    #[error("another dispatch registered with this id in region {0}")]
    Superseded(String),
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

/// What the handlers and the background tasks share.
///
/// Neither lock is held across an await.
pub(crate) struct Shared {
    state: DispatchState,
    gates: Mutex<GateTable>,
    maintenance: Mutex<Maintenance>,
    /// `None` with `cur_region_limit_per_minute = 0`.
    cur_region_limiter: Option<AddressLimiter>,
    /// `None` with `cur_region_max_in_flight = 0`.
    sealing: Option<Arc<Semaphore>>,
    started: Instant,
    #[cfg(feature = "plugins")]
    plugins: plugin::Plugins,
}

impl Shared {
    fn new(state: DispatchState) -> Self {
        let per_minute = NonZeroU32::new(state.config.cur_region_limit_per_minute);
        let in_flight = usize::try_from(state.config.cur_region_max_in_flight)
            .map_or(Semaphore::MAX_PERMITS, |cap| {
                cap.min(Semaphore::MAX_PERMITS)
            });

        Self {
            cur_region_limiter: per_minute
                .map(|limit| AddressLimiter::new(limit, Duration::from_secs(60))),
            sealing: (in_flight > 0).then(|| Arc::new(Semaphore::new(in_flight))),
            state,
            gates: Mutex::default(),
            maintenance: Mutex::default(),
            started: Instant::now(),
            #[cfg(feature = "plugins")]
            plugins: None,
        }
    }

    fn now(&self) -> Now {
        let unix_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| {
                i64::try_from(since.as_secs()).unwrap_or(i64::MAX)
            });
        Now { unix_secs }
    }

    /// On tokio's clock, so paused tests can age the limiter.
    fn uptime_ms(&self) -> u64 {
        u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX)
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

/// Builds the HTTP router and starts the background tasks behind it.
///
/// Per configured region: a gate list poll and a node presence. Then sdk's maintenance windows.
pub async fn start(
    config: DispatchConfig,
    broker: Broker,
    shutdown: CancellationToken,
) -> Result<HttpService<DispatchError>, DispatchError> {
    let listen = config.http.listen;
    let heartbeat_interval = config.heartbeat_interval;
    #[cfg(feature = "plugins")]
    let plugins = open_shen_plugin_host::PluginHost::start(&config.plugins, &broker, &[]).await?;
    #[cfg(not(feature = "plugins"))]
    if !config.plugins.enabled.is_empty() {
        warn!("[plugins] enabled lists plugins, but this build has no plugin support");
    }
    let shared = Shared::new(DispatchState::new(config)?);
    #[cfg(feature = "plugins")]
    let shared = Shared { plugins, ..shared };
    let shared = Arc::new(shared);

    let changes = broker.topic(&sdk::SETTING_CHANGED);
    let changes = broker.subscribe(&changes, Delivery::Fanout).await?;

    let stopping = shutdown.child_token();
    let mut tasks = JoinSet::new();
    for region in shared.state.regions.keys() {
        tasks.spawn(gates::list::poll(
            broker.clone(),
            region.clone(),
            shared.clone(),
            stopping.clone(),
        ));
        tasks.spawn(presence::register_with_node(
            broker.clone(),
            region.clone(),
            heartbeat_interval,
            stopping.clone(),
        ));
    }

    tasks.spawn(region::maintenance::follow(
        broker,
        changes,
        shared.clone(),
        stopping.clone(),
    ));

    let mut background = JoinSet::new();
    background.spawn(join_all(tasks, stopping));

    Ok(HttpService { listen, router: http::router(shared), background })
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

/// Ends once every task has, so a superseded region's error waits for the others' unregister.
async fn join_all(
    mut tasks: JoinSet<Result<(), DispatchError>>,
    stopping: CancellationToken,
) -> Result<(), DispatchError> {
    let mut first = Ok(());
    while let Some(joined) = tasks.join_next().await {
        // Nothing aborts these tasks, so a join error is a panic.
        let ended = joined.unwrap_or_else(|error| std::panic::resume_unwind(error.into_panic()));
        if let Err(error) = ended {
            stopping.cancel();
            if first.is_ok() {
                first = Err(error);
            }
        }
    }

    first
}

/// Power-of-two warnings for one kind of failure, until it recovers.
pub(crate) struct Failures {
    label: &'static str,
    count: u32,
}

impl Failures {
    pub(crate) const fn new(label: &'static str) -> Self {
        Self { label, count: 0 }
    }

    pub(crate) fn fail(&mut self, what: impl Display) {
        self.count = self.count.saturating_add(1);
        let (label, count) = (self.label, self.count);
        if count == 1 || count.is_power_of_two() {
            warn!("{label} ({count} so far): {what}");
        }
    }

    pub(crate) fn recover(&mut self, what: impl Display) {
        if std::mem::take(&mut self.count) > 0 {
            info!("{}: {what}", self.label);
        }
    }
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
             [crypto]\nkeys_dir = {:?}\n[broker]\nkind = \"in_process\"\n",
            keys.display().to_string()
        );
        let config = load_config(&ConfigDoc::from_parts(&text, Vec::new()).unwrap()).unwrap();
        DispatchState::new(config).unwrap()
    }
}
