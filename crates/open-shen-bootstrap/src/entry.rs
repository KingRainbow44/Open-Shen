use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;

use metrics_exporter_prometheus::ExporterFuture;
use open_shen_transport::hub::{HubError, HubHandle, serve_hub};
use open_shen_transport::{BackendConfig, Broker, Identity, ServiceKind};
use tokio::runtime::Runtime;
use tokio_util::sync::CancellationToken;
use tracing::{Instrument, error, info, info_span, warn};

use crate::{
    CommonConfig, ConfigDoc, ConfigError, ConfigSource, RunMode, ServerArgs, ShutdownSignal,
    health, init_logging, install_metrics, parse_args, shutdown_when_exits,
};

const USAGE: &str = "usage: [--config <path>] [--watch-pid <pid>] [--health] [--help] [--version]";
/// Worker threads still busy past this are left to the process exit, a wedged world's among them.
const RUNTIME_STOP: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Exit {
    Clean = 0,
    Failed = 1,
    BadConfig = 2,
    Forced = 130,
}

/// Changes the config before `load` reads it, once logging is up; given the process's kinds.
pub type Prepare = fn(&mut ConfigDoc, &[ServiceKind]);

/// The whole of a server's `main`: arguments, config, logging, metrics, broker, then `run`.
pub fn main<C, E, Fut>(
    kind: ServiceKind,
    load: fn(&ConfigDoc) -> Result<C, ConfigError>,
    run: impl FnOnce(C, Broker, CancellationToken) -> Fut,
) -> ExitCode
where
    Fut: Future<Output = Result<(), E>>,
    E: std::error::Error,
{
    main_with(kind, None, load, run)
}

/// `main`, with `prepare` run before `load` unless the process only probes health.
pub fn main_with<C, E, Fut>(
    kind: ServiceKind,
    prepare: Option<Prepare>,
    load: fn(&ConfigDoc) -> Result<C, ConfigError>,
    run: impl FnOnce(C, Broker, CancellationToken) -> Fut,
) -> ExitCode
where
    Fut: Future<Output = Result<(), E>>,
    E: std::error::Error,
{
    let exit = match parse_args(std::env::args_os().skip(1)) {
        Err(error) => {
            eprintln!("{error}\n{USAGE}");
            Exit::BadConfig
        }
        Ok(ServerArgs { mode: RunMode::Help, .. }) => {
            println!("open-shen-{} {USAGE}", kind.label());
            Exit::Clean
        }
        Ok(ServerArgs { mode: RunMode::Version, .. }) => {
            println!("open-shen-{} {}", kind.label(), env!("CARGO_PKG_VERSION"));
            Exit::Clean
        }
        Ok(args) => match tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
        {
            Ok(runtime) => block_on_and_stop(runtime, start(kind, args, prepare, load, run)),
            Err(error) => {
                eprintln!("tokio runtime: {error}");
                Exit::Failed
            }
        },
    };

    ExitCode::from(exit as u8)
}

/// `block_on`, then a bounded stop: dropping a runtime joins its workers with no timeout.
pub fn block_on_and_stop<F: Future>(runtime: Runtime, future: F) -> F::Output {
    block_on_within(runtime, future, RUNTIME_STOP)
}

fn block_on_within<F: Future>(runtime: Runtime, future: F, stop: Duration) -> F::Output {
    let output = runtime.block_on(future);
    runtime.shutdown_timeout(stop);

    output
}

async fn start<C, E, Fut>(
    kind: ServiceKind,
    args: ServerArgs,
    prepare: Option<Prepare>,
    load: fn(&ConfigDoc) -> Result<C, ConfigError>,
    run: impl FnOnce(C, Broker, CancellationToken) -> Fut,
) -> Exit
where
    Fut: Future<Output = Result<(), E>>,
    E: std::error::Error,
{
    let (mut doc, common, identity) = match configure(kind, args.config.as_deref()) {
        Ok(parts) => parts,
        Err(error) => {
            eprintln!("config: {error}");
            return Exit::BadConfig;
        }
    };

    let _logging = match init_logging(&common.logging) {
        Ok(guard) => guard,
        Err(error) => {
            eprintln!("logging: {error}");
            return Exit::BadConfig;
        }
    };

    log_config(&doc);
    if let Some(prepare) = prepare
        && args.mode != RunMode::Health
    {
        prepare(&mut doc, &[kind]);
    }

    let config = match load(&doc) {
        Ok(config) => config,
        Err(error) => {
            error!("config: {error}");
            return Exit::BadConfig;
        }
    };

    if args.mode == RunMode::Health {
        return health::probe(&common, identity).await;
    }

    // Before the hub, or a peer's `hub_connections` increment is lost but its decrement is not.
    let exporter = match install_metrics(&common.metrics, kind.label(), &common.server) {
        Ok(exporter) => exporter,
        Err(error) => {
            error!("{error}");
            return Exit::Failed;
        }
    };

    let signal = match ShutdownSignal::install() {
        Ok(signal) => signal,
        Err(error) => {
            error!("signal handlers: {error}");
            return Exit::Failed;
        }
    };

    if let Some(pid) = args.watch_pid
        && let Err(error) = shutdown_when_exits(pid)
    {
        error!("--watch-pid {pid}: {error}");
        return Exit::Failed;
    }

    let shutdown = signal.token();
    let hub = match serve_own_hub(kind, &common, shutdown.child_token()).await {
        Ok(hub) => hub,
        Err(error) => {
            error!("hub: {error}");
            return Exit::Failed;
        }
    };

    let exit = serve(kind, &common, identity, config, exporter, shutdown, run).await;

    if let Some(hub) = hub {
        hub.stop().await;
    }

    exit
}

/// Identity and broker kind included, so neither exits as a connect failure.
fn configure(
    kind: ServiceKind,
    explicit: Option<&Path>,
) -> Result<(ConfigDoc, CommonConfig, Identity), ConfigError> {
    let doc = ConfigDoc::load(explicit)?;
    let common = CommonConfig::from_doc(&doc)?;
    let identity = common.identity(kind)?;
    standalone_broker(&common)?;

    Ok((doc, common, identity))
}

/// Only the all-in-one owns an `InProcessBus`, so a lone server can never connect to one.
fn standalone_broker(common: &CommonConfig) -> Result<(), ConfigError> {
    match common.broker.backend {
        BackendConfig::InProcess => Err(ConfigError::Invalid {
            path: "broker".into(),
            key: "kind",
            detail: "`in_process` runs only inside the all-in-one".into(),
        }),
        _ => Ok(()),
    }
}

/// The config source and the keys the environment set, never their values.
pub fn log_config(doc: &ConfigDoc) {
    match doc.source() {
        ConfigSource::File(path) => info!("config from {}", path.display()),
        ConfigSource::DefaultFileMissing => info!("no config file, environment only"),
        ConfigSource::Inline => info!("config from memory"),
    }
    if !doc.overridden().is_empty() {
        info!("set from the environment: {}", doc.overridden().join(", "));
    }
}

/// The node with `broker.hub.serve` hosts its host's hub, so it must be up before connecting.
async fn serve_own_hub(
    kind: ServiceKind,
    common: &CommonConfig,
    shutdown: CancellationToken,
) -> Result<Option<HubHandle>, HubError> {
    match &common.broker.backend {
        BackendConfig::Hub { hub } if kind == ServiceKind::Node && hub.serve => {
            serve_hub(hub, shutdown).await.map(Some)
        }
        _ => Ok(None),
    }
}

async fn serve<C, E, Fut>(
    kind: ServiceKind,
    common: &CommonConfig,
    identity: Identity,
    config: C,
    exporter: Option<ExporterFuture>,
    shutdown: CancellationToken,
    run: impl FnOnce(C, Broker, CancellationToken) -> Fut,
) -> Exit
where
    Fut: Future<Output = Result<(), E>>,
    E: std::error::Error,
{
    // The handler is already installed, so a signal here would otherwise wait out the connect.
    let connected = tokio::select! {
        biased;
        () = shutdown.cancelled() => return Exit::Clean,
        connected = Broker::connect(&common.broker, identity) => connected,
    };

    let broker = match connected {
        Ok(broker) => broker,
        Err(error) => {
            error!("broker: {error}");
            return Exit::Failed;
        }
    };

    let exporter = exporter.map(|exporter| tokio::spawn(serve_metrics(exporter, shutdown.clone())));
    let (label, id) = (kind.label(), common.server.id);
    info!("{label} {id} starting");

    let span = info_span!("server", kind = label, id = id.get());
    let result = run(config, broker.clone(), shutdown.clone())
        .instrument(span)
        .await;
    let requested = shutdown.is_cancelled();
    match &result {
        Err(error) => error!("{label} {id} failed: {error}"),
        Ok(()) if !requested => error!("{label} {id} stopped before shutdown was requested"),
        Ok(()) => info!("{label} {id} stopped"),
    }

    let exit = classify(result, requested);
    if exit == Exit::Failed {
        shutdown.cancel();
    }

    close(broker).await;

    if let Some(exporter) = exporter {
        exporter.abort();
    }

    exit
}

async fn serve_metrics(exporter: ExporterFuture, shutdown: CancellationToken) {
    tokio::select! {
        () = shutdown.cancelled() => {}
        served = exporter => {
            if let Err(error) = served {
                error!("metrics exporter stopped: {error:?}");
            }
        }
    }
}

async fn close(broker: Broker) {
    if let Err(error) = broker.close().await {
        warn!("broker close: {error}");
    }
}

/// A server returning `Ok` before shutdown was asked for has stopped serving, so it failed.
pub(crate) fn classify<E>(result: Result<(), E>, shutdown_requested: bool) -> Exit {
    match result {
        Ok(()) if shutdown_requested => Exit::Clean,
        _ => Exit::Failed,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    fn common(broker: &str) -> CommonConfig {
        let doc = ConfigDoc::from_parts(broker, Vec::new()).unwrap();
        CommonConfig::from_doc(&doc).unwrap()
    }

    #[test]
    fn a_standalone_server_rejects_the_in_process_broker_as_bad_config() {
        let in_process = common("[broker]\nkind = \"in_process\"\n");
        let rejected = standalone_broker(&in_process);
        assert!(matches!(
            rejected,
            Err(ConfigError::Invalid { key: "kind", .. })
        ));

        let hub =
            common("[broker]\nkind = \"hub\"\n[broker.hub]\naddress = \"tcp:127.0.0.1:4222\"\n");
        assert!(standalone_broker(&hub).is_ok());
    }

    #[tokio::test]
    async fn a_shutdown_while_the_broker_connects_exits_clean_without_running() {
        let common = common(
            "[broker]\nkind = \"hub\"\nconnect_timeout_ms = 2000\n\
             [broker.hub]\naddress = \"tcp:127.0.0.1:1\"\n",
        );
        let identity = common.identity(ServiceKind::Sdk).unwrap();
        let shutdown = CancellationToken::new();
        shutdown.cancel();

        let run = |(), _, _| async { Err(std::io::Error::other("run was called")) };
        let exit = serve(ServiceKind::Sdk, &common, identity, (), None, shutdown, run).await;
        assert_eq!(exit, Exit::Clean);
    }

    #[test]
    fn a_worker_stuck_in_a_poll_does_not_hold_the_runtime_s_stop() {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .build()
            .unwrap();
        let started = Instant::now();

        block_on_within(
            runtime,
            async {
                let (running, wedged) = tokio::sync::oneshot::channel();
                tokio::spawn(async move {
                    running.send(()).unwrap();
                    loop {
                        std::thread::park();
                    }
                });

                wedged.await.unwrap();
            },
            Duration::from_millis(100),
        );

        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn ok_before_shutdown_is_classified_as_failed() {
        assert_eq!(classify::<String>(Ok(()), false), Exit::Failed);
    }

    #[test]
    fn ok_after_shutdown_is_classified_as_clean() {
        assert_eq!(classify::<String>(Ok(()), true), Exit::Clean);
    }

    #[test]
    fn an_error_is_classified_as_failed() {
        assert_eq!(classify(Err("broker closed"), true), Exit::Failed);
        assert_eq!(classify(Err("broker closed"), false), Exit::Failed);
    }
}
