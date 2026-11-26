use std::time::Duration;

use open_shen_ecs::prelude::{SettleLimits, WorldKind};
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RuntimeConfig {
    pub tick_hz: u32,
    pub inbox_capacity: usize,
    /// Above official's 800 `EventCenter` cap, which counts one root event's cascade, not a wake.
    pub max_signals: u32,
    pub max_rounds: u32,
    pub idle_unload_ms: u64,
    /// The official `home_no_player_destroy_time`: a home outlives its last player this long.
    pub home_idle_unload_ms: u64,
    pub slow_input_ms: u64,
    pub panic_limit: u32,
    pub panic_window_ms: u64,
}

impl Default for RuntimeConfig {
    fn default() -> Self {
        Self {
            tick_hz: 10,
            inbox_capacity: 1024,
            max_signals: 4096,
            max_rounds: 16,
            idle_unload_ms: 30_000,
            home_idle_unload_ms: 600_000,
            slow_input_ms: 50,
            panic_limit: 3,
            panic_window_ms: 60_000,
        }
    }
}

impl RuntimeConfig {
    /// `home_idle_unload` for a `Home` world, `idle_unload` for every other kind.
    pub fn idle_unload(&self, kind: WorldKind) -> Duration {
        match kind {
            WorldKind::Home => Duration::from_millis(self.home_idle_unload_ms),
            WorldKind::Big => Duration::from_millis(self.idle_unload_ms),
        }
    }

    pub fn slow_input(&self) -> Duration {
        Duration::from_millis(self.slow_input_ms)
    }

    pub fn panic_window(&self) -> Duration {
        Duration::from_millis(self.panic_window_ms)
    }

    /// Panics on a `tick_hz` of 0, which `load_config` refuses.
    pub fn tick_period(&self) -> Duration {
        Duration::from_secs(1) / self.tick_hz
    }

    pub fn settle_limits(&self) -> SettleLimits {
        SettleLimits {
            max_signals: self.max_signals,
            max_rounds: self.max_rounds,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Result<RuntimeConfig, toml::de::Error> {
        toml::from_str(text)
    }

    #[test]
    fn an_empty_runtime_section_loads_the_defaults() {
        let config = parse("").unwrap();
        assert_eq!(config.tick_hz, 10);
        assert_eq!(config.inbox_capacity, 1024);
        assert_eq!(config.tick_period(), Duration::from_millis(100));
        assert_eq!(config.idle_unload(WorldKind::Big), Duration::from_secs(30));
        assert_eq!(
            config.idle_unload(WorldKind::Home),
            Duration::from_secs(600)
        );
        assert_eq!(config.slow_input(), Duration::from_millis(50));
        assert_eq!(config.panic_limit, 3);
        assert_eq!(config.panic_window(), Duration::from_secs(60));
        let limits = config.settle_limits();
        assert_eq!((limits.max_signals, limits.max_rounds), (4096, 16));
    }

    #[test]
    fn an_unknown_runtime_key_is_rejected() {
        let error = parse("tick_rate = 20").unwrap_err();
        assert!(error.to_string().contains("tick_rate"), "{error}");
    }

    #[test]
    fn no_profile_sets_panic_abort() {
        let root: toml::Table = include_str!("../../../../Cargo.toml").parse().unwrap();
        assert!(root.contains_key("workspace"), "not the workspace manifest");
        let profiles = root.get("profile").and_then(toml::Value::as_table);
        let aborting: Vec<&String> = profiles
            .into_iter()
            .flatten()
            .filter(|(_, profile)| {
                profile.get("panic").and_then(toml::Value::as_str) == Some("abort")
            })
            .map(|(name, _)| name)
            .collect();
        assert!(aborting.is_empty(), "profiles abort on panic: {aborting:?}");
    }
}
