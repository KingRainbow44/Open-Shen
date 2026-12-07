use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use open_shen_transport::catalogue::sdk;
use open_shen_transport::proto::{ListSettingsReq, ListSettingsRsp, Setting, SettingChangedNotify};
use open_shen_transport::{
    Broker, BrokerError, Context, MAINTENANCE_PREFIX, Region, SettingStamp, StopServerWindow,
    SubjectError, Subscription,
};
use open_shen_types::Retcode;
use tokio::time::MissedTickBehavior;
use tokio_util::sync::CancellationToken;
use tracing::{debug, warn};

use crate::config::RegionConfig;
use crate::{DispatchError, Failures, Shared};

const RELOAD_INTERVAL: Duration = Duration::from_secs(60);

/// Runtime windows from sdk's `maintenance/<region>` settings, over the config's.
#[derive(Default)]
pub struct Maintenance {
    windows: HashMap<Region, StopServerWindow>,
    stamps: HashMap<String, SettingStamp>,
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

    /// Applies one setting as sdk stores it.
    ///
    /// An empty value removes the region's runtime window.
    pub fn apply(&mut self, key: &str, value_json: &str) -> Result<(), MaintenanceError> {
        let Some(name) = key.strip_prefix(MAINTENANCE_PREFIX) else {
            return Ok(());
        };
        let region = Region::new(name)
            .map_err(|source| MaintenanceError::Region { key: key.to_owned(), source })?;

        // Removed before parsing, so a bad value leaves the config's window in force.
        self.windows.remove(&region);
        if value_json.is_empty() {
            return Ok(());
        }

        let window: StopServerWindow = serde_json::from_str(value_json)
            .map_err(|source| MaintenanceError::Value { key: key.to_owned(), source })?;
        if window.begin_unix_secs >= window.end_unix_secs {
            return Err(MaintenanceError::Inverted { key: key.to_owned() });
        }

        self.windows.insert(region, window);

        Ok(())
    }

    /// Applies a changed setting unless a newer one for the key was already applied.
    ///
    /// An unstamped (0) notify always applies.
    pub fn change(&mut self, setting: &Setting) -> Result<(), MaintenanceError> {
        if !setting.key.starts_with(MAINTENANCE_PREFIX) {
            return Ok(());
        }

        let held = self.stamps.entry(setting.key.clone()).or_default();
        if !held.advance(setting.updated_at_ms) {
            debug!(
                "{}: a change older than the one applied is dropped",
                setting.key
            );
            return Ok(());
        }

        self.apply(&setting.key, &setting.value_json)
    }

    /// Replaces every entry from a full `G.sdk.setting.list` answer.
    ///
    /// Bad values are skipped and returned.
    pub fn reload<'s>(
        &mut self,
        settings: impl IntoIterator<Item = &'s Setting>,
    ) -> Vec<MaintenanceError> {
        self.windows.clear();

        let mut errors = Vec::new();
        for setting in settings {
            // Applied whatever its stamp: the list heals a lost or misordered notify.
            let held = self.stamps.entry(setting.key.clone()).or_default();
            held.advance(setting.updated_at_ms);
            if let Err(error) = self.apply(&setting.key, &setting.value_json) {
                errors.push(error);
            }
        }

        errors
    }
}

/// Lists sdk's windows at once and every 60 s, applying each change between, until `shutdown`.
pub(crate) async fn follow(
    broker: Broker,
    mut changes: Subscription<SettingChangedNotify>,
    shared: Arc<Shared>,
    shutdown: CancellationToken,
) -> Result<(), DispatchError> {
    let route = broker.route(&sdk::SETTING_LIST);
    let request = ListSettingsReq {
        prefix: MAINTENANCE_PREFIX.to_owned(),
        ..ListSettingsReq::default()
    };

    let context = Context::default();
    let mut reload = tokio::time::interval(RELOAD_INTERVAL);
    reload.set_missed_tick_behavior(MissedTickBehavior::Delay);

    let mut follower = Follower {
        shared,
        sdk: Failures::new("maintenance"),
        values: Failures::new("maintenance"),
    };

    let mut feed = true;
    loop {
        tokio::select! {
            () = shutdown.cancelled() => return Ok(()),
            _ = reload.tick() => {
                let listed = tokio::select! {
                    () = shutdown.cancelled() => return Ok(()),
                    listed = broker.request(&route, &request, &context) => listed,
                };
                follower.listed(listed);
            }
            change = changes.next(), if feed => match change {
                Some(change) => follower.changed(change.message),
                None => {
                    warn!("sdk's setting change feed ended; maintenance follows the 60 s list only");
                    feed = false;
                }
            },
        }
    }
}

struct Follower {
    shared: Arc<Shared>,
    sdk: Failures,
    values: Failures,
}

impl Follower {
    /// A failed list keeps the windows sdk listed last.
    fn listed(&mut self, listed: Result<ListSettingsRsp, BrokerError>) {
        let reply = match listed {
            Ok(reply) if Retcode(reply.retcode) == Retcode::SUCC => reply,
            Ok(reply) => {
                let retcode = reply.retcode;
                return self
                    .sdk
                    .fail(format_args!("sdk answered the list with {retcode}"));
            }
            Err(error) => return self.sdk.fail(format_args!("sdk did not list: {error}")),
        };
        self.sdk.recover("sdk lists the windows again");

        let errors = self.shared.maintenance().reload(&reply.settings);
        if errors.is_empty() {
            self.values
                .recover("every window sdk lists is usable again");
            return;
        }

        // One count per list, so each warning printed names every bad key.
        let errors: Vec<String> = errors.iter().map(ToString::to_string).collect();
        self.values.fail(errors.join("; "));
    }

    fn changed(&self, change: SettingChangedNotify) {
        let Some(setting) = change.setting else {
            return;
        };
        let applied = self.shared.maintenance().change(&setting);
        // Unthrottled: a change is one operator put, and the list's count must not hide it.
        if let Err(error) = applied {
            warn!("maintenance: {error}");
        }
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

    fn setting(key: &str, value_json: &str, updated_at_ms: u64) -> Setting {
        Setting {
            key: key.into(),
            value_json: value_json.into(),
            updated_at_ms,
            ..Setting::default()
        }
    }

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
        let errors = maintenance.reload(&[
            setting("maintenance/eu", RUNTIME, 0),
            setting("maintenance/xy", "not json", 0),
        ]);
        assert_eq!(errors.len(), 1);
        assert_eq!(maintenance.window(&dev(), &region(None)), None);
        assert_eq!(
            maintenance.window(&eu, &region(None)).unwrap().message,
            "runtime"
        );
    }

    #[test]
    fn a_change_older_than_the_region_s_last_is_dropped_and_an_unstamped_one_applies() {
        let mut maintenance = Maintenance::default();
        let stale = r#"{"begin": 1, "end": 2, "message": "stale"}"#;

        maintenance.reload(&[setting("maintenance/dev", RUNTIME, 20)]);
        maintenance
            .change(&setting("maintenance/dev", stale, 10))
            .unwrap();
        let kept = maintenance.window(&dev(), &region(None)).cloned();
        maintenance
            .change(&setting("maintenance/dev", "", 0))
            .unwrap();

        assert_eq!(kept, Some(window(100, 200, "runtime")));
        assert_eq!(maintenance.window(&dev(), &region(None)), None);
    }

    #[test]
    fn a_listed_window_older_than_the_region_s_last_still_applies() {
        let mut maintenance = Maintenance::default();
        let listed = r#"{"begin": 1, "end": 2, "message": "listed"}"#;
        let stale = r#"{"begin": 3, "end": 4, "message": "stale"}"#;

        maintenance
            .change(&setting("maintenance/dev", RUNTIME, 20))
            .unwrap();
        let errors = maintenance.reload(&[setting("maintenance/dev", listed, 10)]);
        maintenance
            .change(&setting("maintenance/dev", stale, 15))
            .unwrap();

        assert!(errors.is_empty());
        assert_eq!(
            maintenance.window(&dev(), &region(None)),
            Some(&window(1, 2, "listed"))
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
