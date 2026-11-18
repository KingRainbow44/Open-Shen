use open_shen_bootstrap::{ConfigDoc, ConfigError};
use open_shen_data::{Backend, DatabaseConfig};
use serde::Deserialize;
use tokio::sync::Semaphore;

pub(crate) const MAX_BLOCK_PAGE: u32 = 30;

#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DbgateConfig {
    /// `[dbgate.database]`; dbgate opens its own database, never sdk's.
    pub database: DatabaseConfig,
    pub first_uid: u32,
    pub lanes: usize,
    pub lane_queue: usize,
    pub block_page: u32,
    pub drain_timeout_ms: u64,
    pub delete_grace_secs: u64,
}

impl Default for DbgateConfig {
    fn default() -> Self {
        Self {
            database: DatabaseConfig::default(),
            first_uid: 100_000_000,
            lanes: 16,
            lane_queue: 256,
            block_page: 16,
            drain_timeout_ms: 10_000,
            delete_grace_secs: 7 * 24 * 60 * 60,
        }
    }
}

pub fn load_config(doc: &ConfigDoc) -> Result<DbgateConfig, ConfigError> {
    let config: DbgateConfig = doc.section("dbgate")?;
    validate(&config).map_err(|(key, detail)| ConfigError::Invalid {
        path: "dbgate".into(),
        key,
        detail,
    })?;
    Ok(config)
}

fn validate(config: &DbgateConfig) -> Result<(), (&'static str, String)> {
    let zero = [
        ("lanes", config.lanes == 0),
        ("lane_queue", config.lane_queue == 0),
        ("first_uid", config.first_uid == 0),
        ("delete_grace_secs", config.delete_grace_secs == 0),
    ];
    if let Some((key, _)) = zero.into_iter().find(|&(_, is_zero)| is_zero) {
        return Err((key, "must be above 0".into()));
    }
    if config.lane_queue > Semaphore::MAX_PERMITS {
        let detail = format!("must be at most {}", Semaphore::MAX_PERMITS);
        return Err(("lane_queue", detail));
    }
    if !(1..=MAX_BLOCK_PAGE).contains(&config.block_page) {
        return Err(("block_page", format!("must be 1 to {MAX_BLOCK_PAGE}")));
    }
    Backend::from_url(&config.database.url).map_err(|error| ("database", error.to_string()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(body: &str) -> Result<DbgateConfig, ConfigError> {
        let text = format!("[dbgate]\n{body}\n[dbgate.database]\nurl = \"sqlite::memory:\"\n");
        load_config(&ConfigDoc::from_parts(&text, Vec::new()).unwrap())
    }

    fn rejected_key(result: Result<DbgateConfig, ConfigError>) -> &'static str {
        match result {
            Err(ConfigError::Invalid { key, .. }) => key,
            other => panic!("expected an invalid key, got {other:?}"),
        }
    }

    #[test]
    fn an_empty_section_loads_the_defaults() {
        let config = load("").unwrap();
        assert_eq!(config.first_uid, 100_000_000);
        assert_eq!((config.lanes, config.lane_queue), (16, 256));
        assert_eq!(config.block_page, 16);
        assert_eq!(config.drain_timeout_ms, 10_000);
        assert_eq!(config.delete_grace_secs, 604_800);
    }

    #[test]
    fn zero_lanes_queue_uid_and_grace_fail_to_load() {
        for key in ["lanes", "lane_queue", "first_uid", "delete_grace_secs"] {
            assert_eq!(rejected_key(load(&format!("{key} = 0"))), key);
        }
    }

    #[test]
    fn a_lane_queue_over_the_tokio_channel_limit_fails_to_load() {
        let over = Semaphore::MAX_PERMITS + 1;
        let result = load(&format!("lane_queue = {over}"));
        assert_eq!(rejected_key(result), "lane_queue");
    }

    #[test]
    fn a_block_page_outside_one_to_thirty_fails_to_load() {
        for page in [0, 31] {
            assert_eq!(
                rejected_key(load(&format!("block_page = {page}"))),
                "block_page"
            );
        }
        assert_eq!(load("block_page = 30").unwrap().block_page, 30);
    }

    #[test]
    fn a_database_url_without_a_backend_fails_to_load() {
        let doc = ConfigDoc::from_parts("[dbgate]\n", Vec::new()).unwrap();
        assert_eq!(rejected_key(load_config(&doc)), "database");
    }

    #[test]
    fn a_misspelt_key_fails_to_load() {
        assert!(matches!(load("lane = 4"), Err(ConfigError::Section { .. })));
    }
}
