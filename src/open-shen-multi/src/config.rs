use std::collections::BTreeSet;
use std::time::Duration;

use open_shen_bootstrap::{ConfigDoc, ConfigError};
use open_shen_transport::BrokerConfig;
use open_shen_transport::multi::Partition;
use serde::Deserialize;

use crate::service::MultiService;

#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MultiConfig {
    pub services: Vec<MultiService>,
    /// The region's count; every multi of the region sets the same one.
    pub partitions: u16,
    /// Empty serves every partition.
    pub serve: Vec<Partition>,
    pub cache_idle_ms: u64,
    pub max_inflight: usize,
    pub mail: MailConfig,
    pub social: SocialConfig,
    pub r#match: MatchConfig,
    /// `[broker] heartbeat_interval_ms`, the node presence period, set by `load_config`.
    #[serde(skip)]
    pub heartbeat_interval: Duration,
}

impl Default for MultiConfig {
    fn default() -> Self {
        Self {
            services: Vec::new(),
            partitions: 1,
            serve: Vec::new(),
            cache_idle_ms: 10 * 60 * 1000,
            max_inflight: 256,
            mail: MailConfig::default(),
            social: SocialConfig::default(),
            r#match: MatchConfig::default(),
            heartbeat_interval: Duration::from_secs(5),
        }
    }
}

/// `[multi.mail]`.
#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MailConfig {
    /// For a mail whose body names no `expire_days`.
    pub default_expire_days: u32,
    /// How often the retry task resends the appends of claims still `Claiming`.
    pub claim_retry_ms: u64,
}

impl Default for MailConfig {
    fn default() -> Self {
        Self {
            default_expire_days: 30,
            claim_retry_ms: 30_000,
        }
    }
}

/// `[multi.social]`; the caps stay config until `CONST_VALUE_SOCIAL_CONFIG`'s params are mapped.
#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SocialConfig {
    pub max_friends: usize,
    pub max_asks: usize,
    pub max_blacklist: usize,
    /// Messages kept per conversation, the official `appendPrivateChat` trim.
    pub chat_history: usize,
    pub chat_text_max_bytes: usize,
    /// Also refuse an ask on either side's friend cap; official 3.4 checks it only at accept.
    pub friend_caps_at_ask: bool,
}

impl Default for SocialConfig {
    fn default() -> Self {
        Self {
            max_friends: 45,
            max_asks: 50,
            max_blacklist: 50,
            chat_history: 100,
            chat_text_max_bytes: 500,
            friend_caps_at_ask: false,
        }
    }
}

/// `[multi.match]`: the official timings, which operators may tune.
#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MatchConfig {
    pub guest_confirm_ms: u64,
    /// Rematches a guest may take; a confirm timeout after more than this many fails it.
    pub rematch_limit: u32,
    pub slot_ms: u64,
    pub host_timeout_ms: u64,
    pub sync_timeout_ms: u64,
    pub gcg_team_confirm_ms: u64,
}

impl Default for MatchConfig {
    fn default() -> Self {
        Self {
            guest_confirm_ms: 30_000,
            rematch_limit: 4,
            slot_ms: 360_000,
            host_timeout_ms: 3_600_000,
            sync_timeout_ms: 20_000,
            gcg_team_confirm_ms: 60_000,
        }
    }
}

/// Reads `[multi]` and `[broker]`.
pub fn load_config(doc: &ConfigDoc) -> Result<MultiConfig, ConfigError> {
    let mut config: MultiConfig = doc.section_or_default("multi")?;
    validate(&config).map_err(|(key, detail)| ConfigError::Invalid {
        path: "multi".into(),
        key,
        detail,
    })?;
    let broker: BrokerConfig = doc.section("broker")?;
    if broker.heartbeat_interval_ms == 0 {
        return Err(ConfigError::Invalid {
            path: "broker".into(),
            key: "heartbeat_interval_ms",
            detail: "must be above 0".into(),
        });
    }

    config.heartbeat_interval = Duration::from_millis(broker.heartbeat_interval_ms);

    Ok(config)
}

fn validate(config: &MultiConfig) -> Result<(), (&'static str, String)> {
    let zero = [
        ("partitions", config.partitions == 0),
        ("cache_idle_ms", config.cache_idle_ms == 0),
        ("max_inflight", config.max_inflight == 0),
        (
            "mail.default_expire_days",
            config.mail.default_expire_days == 0,
        ),
        ("mail.claim_retry_ms", config.mail.claim_retry_ms == 0),
        ("social.max_friends", config.social.max_friends == 0),
        ("social.max_asks", config.social.max_asks == 0),
        ("social.max_blacklist", config.social.max_blacklist == 0),
        ("social.chat_history", config.social.chat_history == 0),
        (
            "social.chat_text_max_bytes",
            config.social.chat_text_max_bytes == 0,
        ),
        (
            "match.guest_confirm_ms",
            config.r#match.guest_confirm_ms == 0,
        ),
        ("match.slot_ms", config.r#match.slot_ms == 0),
        ("match.host_timeout_ms", config.r#match.host_timeout_ms == 0),
        ("match.sync_timeout_ms", config.r#match.sync_timeout_ms == 0),
        (
            "match.gcg_team_confirm_ms",
            config.r#match.gcg_team_confirm_ms == 0,
        ),
    ];
    if let Some((key, _)) = zero.into_iter().find(|&(_, is_zero)| is_zero) {
        return Err((key, "must be above 0".into()));
    }

    let mut served = BTreeSet::new();
    for &Partition(partition) in &config.serve {
        if partition >= config.partitions {
            let detail = format!(
                "partition {partition} is outside the {} partitions",
                config.partitions
            );
            return Err(("serve", detail));
        }
        if !served.insert(partition) {
            return Err(("serve", format!("lists partition {partition} twice")));
        }
    }

    let mut services = BTreeSet::new();
    for &service in &config.services {
        if !services.insert(service) {
            return Err(("services", format!("lists {} twice", service.label())));
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load_with_env(body: &str, env: &[(&str, &str)]) -> Result<MultiConfig, ConfigError> {
        let text = format!("[multi]\n{body}\n[broker]\nkind = \"in_process\"\n");
        let env = env
            .iter()
            .map(|&(key, value)| (key.to_owned(), value.to_owned()));
        load_config(&ConfigDoc::from_parts(&text, env).unwrap())
    }

    fn load(body: &str) -> Result<MultiConfig, ConfigError> {
        load_with_env(body, &[])
    }

    fn rejected_key(result: Result<MultiConfig, ConfigError>) -> &'static str {
        match result {
            Err(ConfigError::Invalid { key, .. }) => key,
            other => panic!("expected an invalid key, got {other:?}"),
        }
    }

    #[test]
    fn an_empty_section_loads_the_defaults() {
        let config = load("").unwrap();
        assert!(config.services.is_empty());
        assert_eq!(config.partitions, 1);
        assert!(config.serve.is_empty());
        assert_eq!((config.cache_idle_ms, config.max_inflight), (600_000, 256));
        assert_eq!(config.heartbeat_interval, Duration::from_secs(5));
    }

    #[test]
    fn services_are_named_by_their_labels() {
        let config = load("services = [\"mail\", \"social\", \"match\", \"gcg\"]").unwrap();
        let expected = [
            MultiService::Mail,
            MultiService::Social,
            MultiService::Match,
            MultiService::Gcg,
        ];
        assert_eq!(config.services, expected);
        for service in MultiService::ALL {
            let body = format!("services = [\"{}\"]", service.label());
            assert_eq!(load(&body).unwrap().services, [service]);
        }
    }

    #[test]
    fn the_compose_overrides_set_the_count_and_the_served_partitions() {
        let env = [
            ("OPEN_SHEN__MULTI__PARTITIONS", "2"),
            ("OPEN_SHEN__MULTI__SERVE", "[1]"),
        ];
        let config = load_with_env("", &env).unwrap();
        assert_eq!((config.partitions, config.serve), (2, vec![Partition(1)]));
    }

    #[test]
    fn zero_partitions_cache_idle_or_inflight_fail_to_load() {
        for key in ["partitions", "cache_idle_ms", "max_inflight"] {
            assert_eq!(rejected_key(load(&format!("{key} = 0"))), key);
        }
    }

    #[test]
    fn a_served_partition_outside_the_count_or_listed_twice_fails_to_load() {
        assert_eq!(rejected_key(load("partitions = 2\nserve = [2]")), "serve");
        assert_eq!(
            rejected_key(load("partitions = 2\nserve = [1, 1]")),
            "serve"
        );
        assert_eq!(
            load("partitions = 2\nserve = [1, 0]").unwrap().serve.len(),
            2
        );
    }

    #[test]
    fn a_service_listed_twice_fails_to_load() {
        let twice = load("services = [\"mail\", \"social\", \"mail\"]");
        assert_eq!(rejected_key(twice), "services");
    }

    #[test]
    fn the_mail_section_defaults_and_refuses_zero() {
        let config = load("").unwrap();
        assert_eq!(config.mail.default_expire_days, 30);
        assert_eq!(config.mail.claim_retry_ms, 30_000);
        let set = load("[multi.mail]\ndefault_expire_days = 7").unwrap();
        assert_eq!(set.mail.default_expire_days, 7);
        for key in ["default_expire_days", "claim_retry_ms"] {
            let zero = load(&format!("[multi.mail]\n{key} = 0"));
            assert_eq!(rejected_key(zero), format!("mail.{key}"));
        }
    }

    #[test]
    fn the_social_section_defaults_and_refuses_zero() {
        let social = load("").unwrap().social;
        let caps = (social.max_friends, social.max_asks, social.max_blacklist);
        assert_eq!(caps, (45, 50, 50));
        assert_eq!(
            (social.chat_history, social.chat_text_max_bytes),
            (100, 500)
        );
        assert!(!social.friend_caps_at_ask);
        let set = load("[multi.social]\nmax_friends = 60").unwrap();
        assert_eq!(set.social.max_friends, 60);
        let keys = [
            "max_friends",
            "max_asks",
            "max_blacklist",
            "chat_history",
            "chat_text_max_bytes",
        ];
        for key in keys {
            let zero = load(&format!("[multi.social]\n{key} = 0"));
            assert_eq!(rejected_key(zero), format!("social.{key}"));
        }
    }

    #[test]
    fn the_match_section_defaults_to_the_official_timings_and_refuses_zero() {
        let rules = load("").unwrap().r#match;
        assert_eq!((rules.guest_confirm_ms, rules.rematch_limit), (30_000, 4));
        assert_eq!((rules.slot_ms, rules.host_timeout_ms), (360_000, 3_600_000));
        assert_eq!(
            (rules.sync_timeout_ms, rules.gcg_team_confirm_ms),
            (20_000, 60_000)
        );
        let set = load("[multi.match]\nrematch_limit = 0").unwrap();
        assert_eq!(set.r#match.rematch_limit, 0);
        let keys = [
            "guest_confirm_ms",
            "slot_ms",
            "host_timeout_ms",
            "sync_timeout_ms",
            "gcg_team_confirm_ms",
        ];
        for key in keys {
            let zero = load(&format!("[multi.match]\n{key} = 0"));
            assert_eq!(rejected_key(zero), format!("match.{key}"));
        }
    }

    #[test]
    fn a_misspelt_key_fails_to_load() {
        assert!(matches!(
            load("partition = 2"),
            Err(ConfigError::Section { .. })
        ));
    }
}
