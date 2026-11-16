use std::net::{Ipv4Addr, SocketAddr};

use serde::Deserialize;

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
}
