use open_shen_types::UnixMillis;
use sqlx::Postgres;
use sqlx::migrate::Migrator;
use sqlx::postgres::PgPoolOptions;

use crate::backend::sql::{SqlStore, migrate};
use crate::{Backend, DataError, DatabaseConfig};

pub type PgStore = SqlStore<Postgres>;

static MIGRATOR: Migrator = sqlx::migrate!("migrations/postgres");

impl PgStore {
    /// `migrate` holds sqlx's advisory lock, so dbgates starting together migrate once.
    pub(crate) async fn connect(config: &DatabaseConfig) -> Result<(Self, usize), DataError> {
        let pool = PgPoolOptions::new()
            .max_connections(config.pool_size(Backend::Postgres))
            .acquire_timeout(config.acquire_timeout)
            .connect(&config.url)
            .await?;
        let applied = migrate(&MIGRATOR, &mut *pool.acquire().await?).await?;

        let store = Self { pool };
        store
            .migrate_command_grants("BEGIN", UnixMillis::now())
            .await?;

        Ok((store, applied))
    }
}
