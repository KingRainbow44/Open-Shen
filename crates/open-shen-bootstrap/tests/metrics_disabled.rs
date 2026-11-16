//! Its own test binary: the global recorder it sets would leak into every other test.

use open_shen_bootstrap::{ConfigDoc, MetricsConfig, ServerSection, install_metrics};

#[test]
fn disabled_metrics_install_no_recorder() {
    let config = MetricsConfig {
        enabled: false,
        ..MetricsConfig::default()
    };
    let doc = ConfigDoc::from_parts("", Vec::new()).unwrap();
    let server: ServerSection = doc.section_or_default("server").unwrap();
    let installed = install_metrics(&config, "gate", &server).unwrap();
    assert!(installed.is_none());
    assert!(metrics::set_global_recorder(metrics::NoopRecorder).is_ok());
}
