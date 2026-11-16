use std::collections::HashMap;

use open_shen_transport::{MAINTENANCE_PREFIX, Region, StopServerWindow, SubjectError};

use crate::config::RegionConfig;

/// Runtime windows from sdk's `maintenance/<region>` settings, over the config's.
#[derive(Default)]
pub struct Maintenance {
    windows: HashMap<Region, StopServerWindow>,
}

#[derive(Debug, thiserror::Error)]
pub enum MaintenanceError {
    #[error("setting {key:?} names no region: {source}")]
    Region { key: String, source: SubjectError },
    #[error("setting {key:?} is not a stop-server window: {source}")]
    Value {
        key: String,
        source: serde_json::Error,
    },
    #[error("setting {key:?} begins at or after its end")]
    Inverted { key: String },
}

impl Maintenance {
    /// The runtime window when sdk holds one for the region, else the config's.
    pub fn window<'a>(
        &'a self,
        region: &Region,
        config: &'a RegionConfig,
    ) -> Option<&'a StopServerWindow> {
        self.windows.get(region).or(config.stop_server.as_ref())
    }

    /// One setting as sdk stores it; an empty value removes the region's runtime window.
    pub fn apply(&mut self, key: &str, value_json: &str) -> Result<(), MaintenanceError> {
        let Some(name) = key.strip_prefix(MAINTENANCE_PREFIX) else {
            return Ok(());
        };
        let region = Region::new(name).map_err(|source| MaintenanceError::Region {
            key: key.to_owned(),
            source,
        })?;
        // Removed before parsing, so a bad value leaves the config's window in force.
        self.windows.remove(&region);
        if value_json.is_empty() {
            return Ok(());
        }
        let window: StopServerWindow =
            serde_json::from_str(value_json).map_err(|source| MaintenanceError::Value {
                key: key.to_owned(),
                source,
            })?;
        if window.begin_unix_secs >= window.end_unix_secs {
            return Err(MaintenanceError::Inverted {
                key: key.to_owned(),
            });
        }
        self.windows.insert(region, window);
        Ok(())
    }

    /// Replaces every entry from a full `G.sdk.setting.list` answer; bad values are skipped.
    pub fn reload<'s>(
        &mut self,
        settings: impl IntoIterator<Item = (&'s str, &'s str)>,
    ) -> Vec<MaintenanceError> {
        self.windows.clear();
        settings
            .into_iter()
            .filter_map(|(key, value_json)| self.apply(key, value_json).err())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dev() -> Region {
        Region::new("dev").unwrap()
    }

    fn region(stop_server: Option<StopServerWindow>) -> RegionConfig {
        RegionConfig {
            title: "Open Shen".into(),
            kind: "DEV_PUBLIC".into(),
            dispatch_url: None,
            accept_versions: vec!["7.2".into()],
            force_update_url: String::new(),
            region_custom_config: "{}".into(),
            stop_server,
        }
    }

    fn window(begin: i64, end: i64, message: &str) -> StopServerWindow {
        StopServerWindow {
            begin_unix_secs: begin,
            end_unix_secs: end,
            url: String::new(),
            message: message.into(),
            allow_ips: Vec::new(),
        }
    }

    const RUNTIME: &str = r#"{"begin": 100, "end": 200, "message": "runtime"}"#;

    #[test]
    fn a_runtime_window_replaces_the_config_window() {
        let config = region(Some(window(1, 2, "config")));
        let mut maintenance = Maintenance::default();
        assert_eq!(
            maintenance.window(&dev(), &config).unwrap().message,
            "config"
        );
        maintenance.apply("maintenance/dev", RUNTIME).unwrap();
        assert_eq!(
            maintenance.window(&dev(), &config),
            Some(&window(100, 200, "runtime"))
        );
        assert_eq!(
            maintenance.window(&dev(), &region(None)).unwrap().message,
            "runtime"
        );
    }

    #[test]
    fn an_empty_setting_falls_back_to_the_config_window() {
        let config = region(Some(window(1, 2, "config")));
        let mut maintenance = Maintenance::default();
        maintenance.apply("maintenance/dev", RUNTIME).unwrap();
        maintenance.apply("maintenance/dev", "").unwrap();
        assert_eq!(
            maintenance.window(&dev(), &config).unwrap().message,
            "config"
        );
        assert_eq!(maintenance.window(&dev(), &region(None)), None);
    }

    #[test]
    fn an_unparsable_or_inverted_setting_is_skipped() {
        let config = region(Some(window(1, 2, "config")));
        let mut maintenance = Maintenance::default();
        maintenance.apply("maintenance/dev", RUNTIME).unwrap();
        let bad = maintenance.apply("maintenance/dev", r#"{"begin": "soon"}"#);
        assert!(matches!(bad, Err(MaintenanceError::Value { .. })));
        assert_eq!(
            maintenance.window(&dev(), &config).unwrap().message,
            "config"
        );
        let inverted = maintenance.apply("maintenance/dev", r#"{"begin": 5, "end": 5}"#);
        assert!(matches!(inverted, Err(MaintenanceError::Inverted { .. })));
        let unknown = maintenance.apply("maintenance/dev", r#"{"begin": 1, "end": 5, "x": 1}"#);
        assert!(matches!(unknown, Err(MaintenanceError::Value { .. })));
        let global = maintenance.apply("maintenance/global", RUNTIME);
        assert!(matches!(global, Err(MaintenanceError::Region { .. })));
        assert_eq!(
            maintenance.window(&dev(), &config).unwrap().message,
            "config"
        );
    }

    #[test]
    fn reload_replaces_every_entry() {
        let eu = Region::new("eu").unwrap();
        let mut maintenance = Maintenance::default();
        maintenance.apply("maintenance/dev", RUNTIME).unwrap();
        let errors =
            maintenance.reload([("maintenance/eu", RUNTIME), ("maintenance/xy", "not json")]);
        assert_eq!(errors.len(), 1);
        assert_eq!(maintenance.window(&dev(), &region(None)), None);
        assert_eq!(
            maintenance.window(&eu, &region(None)).unwrap().message,
            "runtime"
        );
    }

    #[test]
    fn settings_outside_the_maintenance_prefix_are_ignored() {
        let mut maintenance = Maintenance::default();
        maintenance.apply("feature/dev", RUNTIME).unwrap();
        maintenance.apply("maintenance", RUNTIME).unwrap();
        maintenance.apply("maintenancex/dev", RUNTIME).unwrap();
        assert_eq!(maintenance.window(&dev(), &region(None)), None);
        assert!(MAINTENANCE_PREFIX.ends_with('/'));
    }
}
