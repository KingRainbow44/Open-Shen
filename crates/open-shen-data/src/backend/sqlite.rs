use std::str::FromStr;

use open_shen_types::UnixMillis;
use sqlx::Sqlite;
use sqlx::migrate::Migrator;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};

use crate::backend::sql::{SqlStore, migrate};
use crate::config::is_in_memory_sqlite;
use crate::{Backend, DataError, DatabaseConfig};

pub type SqliteStore = SqlStore<Sqlite>;

static MIGRATOR: Migrator = sqlx::migrate!("migrations/sqlite");

impl SqliteStore {
    pub(crate) async fn connect(config: &DatabaseConfig) -> Result<(Self, usize), DataError> {
        let options = SqliteConnectOptions::from_str(&config.url)?
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal)
            .foreign_keys(true)
            .busy_timeout(config.sqlite_busy_timeout);
        let mut pool = SqlitePoolOptions::new()
            .max_connections(config.pool_size(Backend::Sqlite))
            .acquire_timeout(config.acquire_timeout);
        if is_in_memory_sqlite(&config.url) {
            pool = pool.idle_timeout(None).max_lifetime(None);
        }

        let pool = pool.connect_with(options).await?;
        let applied = migrate(&MIGRATOR, &mut *pool.acquire().await?).await?;

        let store = Self { pool };
        store
            .migrate_command_grants("BEGIN IMMEDIATE", UnixMillis::now())
            .await?;

        Ok((store, applied))
    }
}

#[cfg(test)]
mod tests {
    use sqlx::{Connection, SqliteConnection};

    use super::*;

    #[tokio::test]
    async fn migrate_counts_every_migration_once_then_none() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/migrations/sqlite");
        let files = std::fs::read_dir(dir).unwrap().count();
        let mut connection = SqliteConnection::connect("sqlite::memory:").await.unwrap();
        assert_eq!(migrate(&MIGRATOR, &mut connection).await.unwrap(), files);
        assert_eq!(migrate(&MIGRATOR, &mut connection).await.unwrap(), 0);
    }
}
