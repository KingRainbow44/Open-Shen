//! The sdk server: accounts, tokens and the client-facing HTTP endpoints.

pub mod accounts;
pub mod api;
pub mod audit;
pub mod broker;
pub mod config;
pub mod http;
#[cfg(feature = "plugins")]
mod plugin;
pub mod settings;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use open_shen_bootstrap::{HttpServeError, HttpService, serve_http};
use open_shen_crypto::PasswordKey;
use open_shen_data::{DataError, Store};
use open_shen_resources::{Area, LoadError, ResourcePack, ResourcesConfig};
use open_shen_transport::kv::Kv;
use open_shen_transport::{Broker, BrokerError, LoadReport, Presence, PresenceEvent, Region};
use serde_json::Value;
use tokio::sync::watch;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use tracing::{error, info, warn};

use crate::accounts::{Accounts, LIMITS_BUCKET, LOGIN_WINDOW, NONCE_TTL, NONCES_BUCKET, run_sweep};
use crate::api::FrontendState;
use crate::api::auth::ApiKeys;
use crate::api::limit::{BUDGETS_BUCKET, BUDGETS_TTL};
use crate::audit::Audit;
use crate::broker::{ListenerEnded, Sdk};
use crate::config::{PasswordTransport, load_password_key};
use crate::http::gacha::details::DetailsPage;
use crate::http::gacha::{self, HistoryPage, page_override};
use crate::http::price_tier::pack_tiers;
use crate::http::register::Register;
use crate::http::register::turnstile::{SITEVERIFY_URL, Turnstile};
use crate::http::{SdkState, StateError};
use crate::settings::Settings;

pub use config::{SdkConfig, load_config};

#[derive(Debug, thiserror::Error)]
pub enum SdkError {
    #[error("database: {0}")]
    Data(#[from] DataError),
    #[error("broker: {0}")]
    Broker(#[from] BrokerError),
    #[error("broker: {0}")]
    Listener(#[from] ListenerEnded),
    #[error("password key: {0}")]
    PasswordKey(String),
    #[error("turnstile: {0}")]
    Turnstile(String),
    #[error("sdk.frontend.key_file: {0}")]
    ApiKeys(String),
    #[error("{0}")]
    State(#[from] StateError),
    #[error("sdk.pack_path: {0}")]
    Pack(#[from] LoadError),
    #[error("another sdk registered with this id in region {0}")]
    Superseded(String),
    #[error("http: {0}")]
    Http(Box<HttpServeError<SdkError>>),
}

/// Every client route but `/healthz`, dispatch's in the all-in-one.
///
/// A fatal task stops sdk alone.
pub async fn start(
    config: SdkConfig,
    broker: Broker,
    shutdown: CancellationToken,
) -> Result<HttpService<SdkError>, SdkError> {
    let stopping = shutdown.child_token();
    let key = password_key(&config)?;
    let client = reqwest::Client::new();
    let turnstile = turnstile(&config, client.clone())?;

    let store = Arc::new(Store::connect(&config.database).await?);
    let key_file = config
        .frontend
        .as_ref()
        .and_then(|frontend| frontend.key_file.as_deref());
    let accounts = Accounts::new(store.clone(), &config, key.clone());
    let services = Sdk {
        accounts: share_limits(accounts, &broker, config.limits_max_bytes).await,
        settings: Settings::new(store.clone()),
        audit: Audit::new(store.clone(), config.audit_keep_days),
        keys: ApiKeys::load(store.clone(), key_file).map_err(SdkError::ApiKeys)?,
        store,
    };
    let accounts = services.accounts.clone();
    let api = frontend_state(&config, &services, turnstile.clone());

    #[cfg(feature = "plugins")]
    open_shen_resources::install_plugin_overlays(open_shen_plugin_host::overlays(&config.plugins));
    let pack = load_pack(config.pack_path.clone()).await?;
    let (history, details) = gacha_pages(&config, &accounts, &broker, pack.clone())?;
    let tiers = pack
        .as_deref()
        .map_or_else(|| Value::Array(Vec::new()), pack_tiers);

    let shared = Arc::new(config.clone());
    let state = SdkState::load(shared, accounts, key.as_deref(), client, &tiers)?;
    #[cfg(feature = "plugins")]
    let plugins =
        open_shen_plugin_host::PluginHost::start(&config.plugins, &broker, plugin::RAISED).await?;
    #[cfg(feature = "plugins")]
    let state = state.with_plugins(plugins.clone());
    #[cfg(feature = "plugins")]
    let api = api.map(|api| api.with_plugins(plugins.clone()));
    #[cfg(not(feature = "plugins"))]
    if !config.plugins.enabled.is_empty() {
        warn!("[plugins] enabled lists plugins, but this build has no plugin support");
    }

    let background = spawn_background(&config, &broker, &services, stopping).await?;

    let frontend_url = config
        .frontend
        .as_ref()
        .and_then(|frontend| frontend.frontend_url.clone());
    let register = Register::new(
        services.accounts,
        turnstile,
        config.http.clone(),
        frontend_url,
    );
    #[cfg(feature = "plugins")]
    let plugin_routes = plugins
        .clone()
        .map(|host| plugin::router(host, config.http.clone()));
    #[cfg(feature = "plugins")]
    let register = register.with_plugins(plugins);
    let mut router = register
        .router()
        .merge(http::router(state))
        .merge(history.router())
        .merge(details.router());
    if let Some(api) = api {
        router = router.merge(api::router(api));
    }
    #[cfg(feature = "plugins")]
    if let Some(routes) = plugin_routes {
        router = router.merge(routes);
    }

    Ok(HttpService { listen: config.http.listen, router, background })
}

/// Without the KV, each sdk counts failed logins and web budgets alone and refuses signatures.
async fn share_limits(mut accounts: Accounts, broker: &Broker, max_bytes: u64) -> Accounts {
    match Kv::open_capped(broker, LIMITS_BUCKET, Some(LOGIN_WINDOW), max_bytes).await {
        Ok(limits) => accounts = accounts.with_shared_limits(limits),
        Err(error) => warn!("failed logins are counted by this sdk alone: {error}"),
    }

    match Kv::open_capped(broker, BUDGETS_BUCKET, Some(BUDGETS_TTL), max_bytes).await {
        Ok(budgets) => accounts = accounts.with_shared_budgets(budgets),
        Err(error) => warn!("web budgets are counted by this sdk alone: {error}"),
    }

    match Kv::open_capped(broker, NONCES_BUCKET, Some(NONCE_TTL), max_bytes).await {
        Ok(nonces) => accounts.with_operator_nonces(nonces),
        Err(error) => {
            warn!("operator signatures are refused, no nonce bucket: {error}");
            accounts
        }
    }
}

/// What `/api/v1` serves from, or `None` without `[sdk.frontend]`.
fn frontend_state(
    config: &SdkConfig,
    services: &Sdk,
    turnstile: Option<Turnstile>,
) -> Option<FrontendState> {
    let frontend = config.frontend.clone()?;
    let accounts = services.accounts.clone();
    let keys = services.keys.clone();

    Some(FrontendState::new(
        accounts,
        keys,
        frontend,
        config.http.clone(),
        turnstile,
    ))
}

/// The wish history and details pages, each with a `static_dir` override if one exists.
fn gacha_pages(
    config: &SdkConfig,
    accounts: &Accounts,
    broker: &Broker,
    pack: Option<Arc<ResourcePack>>,
) -> Result<(HistoryPage, DetailsPage), SdkError> {
    let static_dir = config.static_dir.as_deref();
    let page = page_override(static_dir, gacha::PAGE_FILE).map_err(StateError::from)?;
    let days = config.gacha_history_days;
    let history = HistoryPage::new(
        accounts.clone(),
        broker.clone(),
        days,
        pack.clone(),
        page.as_deref(),
    );

    let page = page_override(static_dir, gacha::details::PAGE_FILE).map_err(StateError::from)?;
    let details = DetailsPage::new(pack, page.as_deref());

    Ok((history, details))
}

/// Serves the broker subjects, runs the sweep and registers with node, all under one `join_all`.
async fn spawn_background(
    config: &SdkConfig,
    broker: &Broker,
    services: &Sdk,
    stopping: CancellationToken,
) -> Result<JoinSet<Result<(), SdkError>>, SdkError> {
    let max_in_flight = config.max_requests_in_flight as usize;
    let served = broker::serve(broker, services.clone(), max_in_flight, stopping.clone()).await?;
    let mut tasks = JoinSet::new();
    tasks.spawn(async move { Ok(served.await?) });

    let (accounts, audit) = (services.accounts.clone(), services.audit.clone());
    let sweeping = stopping.clone();
    tasks.spawn(async move {
        run_sweep(accounts, audit, sweeping).await;
        Ok(())
    });

    if config.regions.is_empty() {
        warn!("sdk.regions is empty, so no region's server list shows this sdk");
    }
    for region in &config.regions {
        let region = Region::new(region).expect("sdk.regions checked by load_config");
        let interval = config.heartbeat_interval;
        tasks.spawn(register_with_node(
            broker.clone(),
            region,
            interval,
            stopping.clone(),
        ));
    }

    let mut background = JoinSet::new();
    background.spawn(join_all(tasks, stopping));

    Ok(background)
}

pub async fn run(
    config: SdkConfig,
    broker: Broker,
    shutdown: CancellationToken,
) -> Result<(), SdkError> {
    let mut service = start(config, broker, shutdown.clone()).await?;
    // Only reaches routes already in the router, so it runs after the last merge.
    let router = service.router.merge(http::health());
    service.router = router.method_not_allowed_fallback(http::unknown);

    serve_http(service, shutdown)
        .await
        .map_err(|error| match error {
            HttpServeError::Background(error) => error,
            other => SdkError::Http(Box::new(other)),
        })
}

/// Ends once every task has, so a failure surfaces only after the rest has stopped and drained.
async fn join_all(
    mut tasks: JoinSet<Result<(), SdkError>>,
    stopping: CancellationToken,
) -> Result<(), SdkError> {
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

/// The wish pages' names and rows and the mall's price tiers.
///
/// `None` without `pack_path`.
async fn load_pack(pack_path: Option<PathBuf>) -> Result<Option<Arc<ResourcePack>>, SdkError> {
    let Some(pack_path) = pack_path else {
        return Ok(None);
    };

    let areas = [
        Area::Names,
        Area::Avatar,
        Area::Weapon,
        Area::Item,
        Area::Gacha,
        Area::Shop,
    ];
    let config = ResourcesConfig { path: pack_path };
    let load = tokio::task::spawn_blocking(move || ResourcePack::load(&config, &areas));
    // Nothing aborts the load, so a join error is a panic.
    let pack = load
        .await
        .unwrap_or_else(|error| std::panic::resume_unwind(error.into_panic()))?;
    Ok(Some(Arc::new(pack)))
}

/// Required under the rsa transport.
///
/// Under `rsa_or_plain` a missing key only refuses RSA logins.
fn password_key(config: &SdkConfig) -> Result<Option<Arc<PasswordKey>>, SdkError> {
    match (
        load_password_key(&config.keys_dir),
        config.password_transport,
    ) {
        (Ok(key), _) => Ok(Some(Arc::new(key))),
        (Err(detail), PasswordTransport::Rsa) => Err(SdkError::PasswordKey(detail)),
        (Err(detail), PasswordTransport::RsaOrPlain) => {
            warn!("plain passwords only, no password key: {detail}");
            Ok(None)
        }
    }
}

fn turnstile(config: &SdkConfig, client: reqwest::Client) -> Result<Option<Turnstile>, SdkError> {
    let Some(turnstile) = &config.turnstile else {
        return Ok(None);
    };
    let secret = turnstile.secret().map_err(SdkError::Turnstile)?;
    let site_key = &turnstile.site_key;

    Ok(Some(Turnstile::new(
        client,
        SITEVERIFY_URL,
        site_key,
        secret,
    )))
}

/// Lists this sdk in `region`'s node until `shutdown`.
///
/// Superseded ends it with `Err`.
async fn register_with_node(
    broker: Broker,
    region: Region,
    interval: Duration,
    shutdown: CancellationToken,
) -> Result<(), SdkError> {
    // Sdk reports no load; the receiver keeps the default after the sender drops.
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
                error!("another sdk registered with this id in region {name}, shutting down");
                presence.stop().await;
                return Err(SdkError::Superseded(name.to_owned()));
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
