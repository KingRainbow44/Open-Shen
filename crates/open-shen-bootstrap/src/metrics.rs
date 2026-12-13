use std::net::{Ipv4Addr, SocketAddr};

use metrics::{Unit, counter, describe_counter, describe_gauge, gauge};
use metrics_exporter_prometheus::{BuildError, ExporterFuture, PrometheusBuilder};
use open_shen_transport::ServiceKind;
use serde::Deserialize;
use tokio::time::{Duration, MissedTickBehavior, interval};

use crate::ServerSection;

const DEFAULT_PORT: u16 = 9464;
const PROCESS_REFRESH: Duration = Duration::from_secs(5);
/// Milliseconds, as the exporter's counters hold whole numbers.
const CPU_MILLIS: &str = "open_shen_process_cpu_milliseconds_total";
const RESIDENT_BYTES: &str = "open_shen_process_resident_bytes";

#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MetricsConfig {
    pub enabled: bool,
    pub listen: SocketAddr,
}

impl Default for MetricsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            listen: SocketAddr::from((Ipv4Addr::UNSPECIFIED, DEFAULT_PORT)),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum MetricsError {
    #[error("metrics on {addr}: {source}")]
    Build {
        addr: SocketAddr,
        #[source]
        source: BuildError,
    },
    #[error("a global metrics recorder is already set")]
    AlreadySet,
}

/// Binds and sets the process recorder, inside a tokio runtime.
///
/// The future serves `/metrics`.
pub fn install_metrics(
    config: &MetricsConfig,
    process: &str,
    server: &ServerSection,
) -> Result<Option<ExporterFuture>, MetricsError> {
    if !config.enabled {
        return Ok(None);
    }

    let mut builder = PrometheusBuilder::new().with_http_listener(config.listen);
    for (key, value) in global_labels(process, server) {
        builder = builder.add_global_label(key, value);
    }

    let (recorder, exporter) = builder
        .build()
        .map_err(|source| MetricsError::Build { addr: config.listen, source })?;
    metrics::set_global_recorder(recorder).map_err(|_| MetricsError::AlreadySet)?;

    Ok(Some(Box::pin(with_process_metrics(exporter))))
}

/// Serves the exporter and refreshes the process gauges until it stops.
///
/// Generic since the exporter crate doesn't export its error type.
async fn with_process_metrics<Exporter: Future + Unpin>(
    mut exporter: Exporter,
) -> Exporter::Output {
    describe_counter!(
        CPU_MILLIS,
        Unit::Milliseconds,
        "CPU time used by the process, user and system."
    );
    describe_gauge!(
        RESIDENT_BYTES,
        Unit::Bytes,
        "Resident memory of the process, Linux only."
    );

    let mut tick = interval(PROCESS_REFRESH);
    tick.set_missed_tick_behavior(MissedTickBehavior::Skip);

    loop {
        tokio::select! {
            served = &mut exporter => return served,
            _ = tick.tick() => record_process(),
        }
    }
}

#[cfg(unix)]
fn record_process() {
    let mut usage = std::mem::MaybeUninit::<libc::rusage>::zeroed();
    // SAFETY: `usage` is a valid out pointer, and `RUSAGE_SELF` asks for this process.
    if unsafe { libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()) } == 0 {
        // SAFETY: a zero return means `getrusage` filled `usage`.
        let usage = unsafe { usage.assume_init() };
        let millis = |time: libc::timeval| time.tv_sec as u64 * 1000 + time.tv_usec as u64 / 1000;
        counter!(CPU_MILLIS).absolute(millis(usage.ru_utime) + millis(usage.ru_stime));
    }

    if let Some(bytes) = resident_bytes() {
        gauge!(RESIDENT_BYTES).set(bytes as f64);
    }
}

#[cfg(not(unix))]
fn record_process() {}

/// The second field of `/proc/self/statm`, in pages. None off Linux.
#[cfg(unix)]
fn resident_bytes() -> Option<u64> {
    let statm = std::fs::read_to_string("/proc/self/statm").ok()?;
    let pages: u64 = statm.split_whitespace().nth(1)?.parse().ok()?;
    // SAFETY: `sysconf` reads a constant and touches no memory of ours.
    let page_size = u64::try_from(unsafe { libc::sysconf(libc::_SC_PAGESIZE) }).ok()?;

    Some(pages * page_size)
}

/// `process` is a service kind label or `all-in-one`.
///
/// `sdk` and `dispatch` belong to no region.
fn global_labels(process: &str, server: &ServerSection) -> Vec<(&'static str, String)> {
    let mut labels = vec![("process", process.to_owned())];
    let global = ServiceKind::from_label(process).is_some_and(ServiceKind::is_global);
    if let Some(region) = server.region.as_ref().filter(|_| !global) {
        labels.push(("region", region.as_str().to_owned()));
    }

    labels.push(("server_id", server.id.to_string()));

    labels
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ConfigDoc;

    #[cfg(target_os = "linux")]
    #[test]
    fn the_resident_size_is_read_from_proc() {
        let bytes = resident_bytes().unwrap();
        assert!(bytes > 1024 * 1024, "{bytes}");
    }

    #[test]
    fn an_absent_metrics_section_is_enabled_on_the_default_port() {
        let doc = ConfigDoc::from_parts("[server]\n", Vec::new()).unwrap();
        let config: MetricsConfig = doc.section_or_default("metrics").unwrap();
        assert!(config.enabled);
        assert_eq!(config.listen, "0.0.0.0:9464".parse().unwrap());
    }

    fn server(text: &str) -> ServerSection {
        let doc = ConfigDoc::from_parts(text, Vec::new()).unwrap();
        doc.section_or_default("server").unwrap()
    }

    #[test]
    fn metric_labels_name_the_process_region_and_server_id() {
        let dev = server("[server]\nregion = \"dev\"\nid = 2\n");
        let labels = |process| global_labels(process, &dev);
        let regional = |process: &str| {
            vec![
                ("process", process.to_string()),
                ("region", "dev".to_string()),
                ("server_id", "2".to_string()),
            ]
        };

        assert_eq!(labels("gate"), regional("gate"));
        assert_eq!(labels("all-in-one"), regional("all-in-one"));
        for global in ["sdk", "dispatch"] {
            let expected = vec![
                ("process", global.to_string()),
                ("server_id", "2".to_string()),
            ];
            assert_eq!(labels(global), expected);
        }
    }
}
