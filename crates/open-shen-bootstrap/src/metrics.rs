use std::net::{Ipv4Addr, SocketAddr};

use metrics_exporter_prometheus::{BuildError, ExporterFuture, PrometheusBuilder};
use open_shen_transport::ServiceKind;
use serde::Deserialize;

use crate::ServerSection;

const DEFAULT_PORT: u16 = 9464;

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

/// Binds and sets the process recorder, inside a tokio runtime; the future serves `/metrics`.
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
    let (recorder, exporter) = builder.build().map_err(|source| MetricsError::Build {
        addr: config.listen,
        source,
    })?;
    metrics::set_global_recorder(recorder).map_err(|_| MetricsError::AlreadySet)?;
    Ok(Some(exporter))
}

/// `process` is a service kind label or `all-in-one`; sdk and dispatch belong to no region.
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
    fn disabled_metrics_install_no_recorder() {
        let config = MetricsConfig {
            enabled: false,
            ..MetricsConfig::default()
        };
        let installed = install_metrics(&config, "gate", &server("")).unwrap();
        assert!(installed.is_none());
        assert!(metrics::set_global_recorder(metrics::NoopRecorder).is_ok());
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
