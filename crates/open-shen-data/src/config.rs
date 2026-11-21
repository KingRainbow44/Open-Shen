use std::time::Duration;

use serde::{Deserialize, Deserializer};

use crate::DataError;

const SQLITE_POOL: u32 = 4;
const SERVER_POOL: u32 = 16;

#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DatabaseConfig {
    /// `sqlite://data/region-dev.db`, `postgres://`, `mysql://` or `mongodb://user:pass@host/db`.
    pub url: String,
    /// `None` is 4 for SQLite and 16 for a server; an in-memory SQLite URL always gets 1.
    pub max_connections: Option<u32>,
    #[serde(rename = "acquire_timeout_ms", deserialize_with = "millis")]
    pub acquire_timeout: Duration,
    /// Ignored by every backend but SQLite.
    #[serde(rename = "sqlite_busy_timeout_ms", deserialize_with = "millis")]
    pub sqlite_busy_timeout: Duration,
}

fn millis<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Duration, D::Error> {
    u64::deserialize(deserializer).map(Duration::from_millis)
}

impl Default for DatabaseConfig {
    fn default() -> Self {
        Self {
            url: String::new(),
            max_connections: None,
            acquire_timeout: Duration::from_secs(10),
            sqlite_busy_timeout: Duration::from_secs(5),
        }
    }
}

impl DatabaseConfig {
    pub(crate) fn pool_size(&self, backend: Backend) -> u32 {
        if backend == Backend::Sqlite && is_in_memory_sqlite(&self.url) {
            return 1;
        }
        self.max_connections.unwrap_or(match backend {
            Backend::Sqlite => SQLITE_POOL,
            Backend::Postgres | Backend::MySql | Backend::MongoDb => SERVER_POOL,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    Sqlite,
    Postgres,
    MySql,
    MongoDb,
}

impl Backend {
    /// Scheme decides the backend: `sqlite:`, `postgres:`, `postgresql:`, `mysql:`, `mongodb:` or
    /// `mongodb+srv:`.
    pub fn from_url(url: &str) -> Result<Self, DataError> {
        match url.split_once(':').map(|(scheme, _)| scheme) {
            Some("sqlite") => Ok(Self::Sqlite),
            Some("postgres" | "postgresql") => Ok(Self::Postgres),
            Some("mysql") => Ok(Self::MySql),
            Some("mongodb" | "mongodb+srv") => Ok(Self::MongoDb),
            _ => Err(DataError::UnsupportedUrl(url.to_owned())),
        }
    }
}

/// Every `:memory:` pool is its own database, gone once its last connection closes.
pub(crate) fn is_in_memory_sqlite(url: &str) -> bool {
    let rest = url.trim_start_matches("sqlite:").trim_start_matches("//");
    let (database, params) = rest.split_once('?').unwrap_or((rest, ""));
    database == ":memory:" || params.split('&').any(|param| param == "mode=memory")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sqlite_and_postgres_url_schemes_select_their_backend() {
        for url in [
            "sqlite://data/region-dev.db",
            "sqlite::memory:",
            "sqlite:x.db",
        ] {
            assert_eq!(Backend::from_url(url).unwrap(), Backend::Sqlite, "{url}");
        }
        for url in ["postgres://u:p@localhost/db", "postgresql://localhost/db"] {
            assert_eq!(Backend::from_url(url).unwrap(), Backend::Postgres, "{url}");
        }
    }

    #[test]
    fn mysql_and_mongodb_url_schemes_select_their_backend() {
        assert_eq!(
            Backend::from_url("mysql://u:p@localhost/db").unwrap(),
            Backend::MySql
        );
        for url in ["mongodb://localhost/db", "mongodb+srv://cluster.example/db"] {
            assert_eq!(Backend::from_url(url).unwrap(), Backend::MongoDb, "{url}");
        }
    }

    #[test]
    fn a_url_without_a_supported_scheme_is_rejected_with_the_url_named() {
        for url in [
            "mariadb://localhost/db",
            "mongo://localhost/db",
            "data/region.db",
            "",
            "sqlitex://a.db",
        ] {
            let error = Backend::from_url(url).unwrap_err();
            assert!(
                matches!(&error, DataError::UnsupportedUrl(named) if named == url),
                "{url}"
            );
        }
    }

    #[test]
    fn an_in_memory_sqlite_url_forces_a_single_connection() {
        for url in [
            "sqlite::memory:",
            "sqlite://:memory:",
            "sqlite://?mode=memory",
        ] {
            let config = DatabaseConfig {
                url: url.into(),
                max_connections: Some(8),
                ..DatabaseConfig::default()
            };
            assert_eq!(config.pool_size(Backend::Sqlite), 1, "{url}");
        }
        let file = DatabaseConfig {
            url: "sqlite://data/a.db".into(),
            ..Default::default()
        };
        assert_eq!(file.pool_size(Backend::Sqlite), 4);
        let postgres = DatabaseConfig {
            url: "postgres://h/db".into(),
            ..Default::default()
        };
        assert_eq!(postgres.pool_size(Backend::Postgres), 16);
        let sized = DatabaseConfig {
            max_connections: Some(3),
            ..postgres
        };
        assert_eq!(sized.pool_size(Backend::Postgres), 3);
        for backend in [Backend::MySql, Backend::MongoDb] {
            assert_eq!(
                DatabaseConfig::default().pool_size(backend),
                16,
                "{backend:?}"
            );
        }
    }

    #[test]
    fn a_misspelt_database_key_is_rejected_instead_of_keeping_the_default() {
        let error = serde_json::from_str::<DatabaseConfig>(r#"{"acquire_timout": 10}"#)
            .unwrap_err()
            .to_string();
        assert!(error.contains("acquire_timout"), "{error}");
    }

    #[test]
    fn database_timeouts_are_read_as_integer_milliseconds() {
        let json = r#"{"acquire_timeout_ms": 2500, "sqlite_busy_timeout_ms": 0}"#;
        let config: DatabaseConfig = serde_json::from_str(json).unwrap();
        assert_eq!(config.acquire_timeout, Duration::from_millis(2500));
        assert_eq!(config.sqlite_busy_timeout, Duration::ZERO);
        let defaults: DatabaseConfig = serde_json::from_str("{}").unwrap();
        assert_eq!(defaults.acquire_timeout, Duration::from_secs(10));
        assert_eq!(defaults.sqlite_busy_timeout, Duration::from_secs(5));
    }
}
