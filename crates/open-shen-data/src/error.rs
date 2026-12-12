use open_shen_types::{AccountId, Uid};

#[cfg(any(
    feature = "sqlite",
    feature = "postgres",
    feature = "mysql",
    feature = "mongodb"
))]
use crate::Backend;
use crate::{BlobError, OfflineOpSeq};

#[derive(Debug, thiserror::Error)]
pub enum DataError {
    #[cfg(any(feature = "sqlite", feature = "postgres", feature = "mysql"))]
    #[error("database: {0}")]
    Sql(#[from] sqlx::Error),
    #[cfg(any(feature = "sqlite", feature = "postgres", feature = "mysql"))]
    #[error("migration: {0}")]
    Migrate(#[from] sqlx::migrate::MigrateError),
    #[cfg(feature = "mongodb")]
    #[error("mongodb: {0}")]
    Mongo(#[from] mongodb::error::Error),
    #[cfg(feature = "mongodb")]
    #[error("the mongodb url names no database")]
    MongoNoDatabase,
    #[cfg(feature = "mongodb")]
    #[error("the mongodb database is at schema {stored}, newer than this binary's {known}")]
    MongoSchemaTooNew { stored: i64, known: i64 },
    #[cfg(feature = "mongodb")]
    #[error("the mongodb command grant rewrite lease lapsed and another connect took it over")]
    MongoGrantLeaseLost,
    #[cfg(feature = "mongodb")]
    #[error("a {size} byte blob is over the {limit} bytes a mongodb document leaves it")]
    MongoBlobTooLarge { size: usize, limit: usize },
    #[cfg(feature = "mysql")]
    #[error("the mysql migration lock was not granted (GET_LOCK returned {0:?})")]
    MySqlMigrationLock(Option<i64>),
    #[error("database url `{0}` has no supported scheme")]
    UnsupportedUrl(String),
    #[cfg(any(
        feature = "sqlite",
        feature = "postgres",
        feature = "mysql",
        feature = "mongodb"
    ))]
    #[error("backend {0:?} is not compiled into this binary")]
    BackendDisabled(Backend),
    #[error("username `{0}` is taken")]
    UsernameTaken(String),
    #[error("email `{0}` is taken")]
    EmailTaken(String),
    #[error("api key name `{0}` is taken")]
    ApiKeyTaken(String),
    #[error("identity {provider}/{subject} is linked to another account")]
    IdentityTaken { provider: String, subject: String },
    #[error("uid allocation for account {0} lost the race 8 times")]
    UidAllocationFailed(AccountId),
    #[error("the highest uid from {0} up is u32::MAX, so no next uid fits")]
    UidRangeExhausted(Uid),
    #[error("offline op queue for uid {0} is full")]
    OfflineQueueFull(Uid),
    #[error("trim of uid {uid} up to seq {} passes its last issued seq {}", upto.0, issued.0)]
    TrimPastIssued {
        uid: Uid,
        upto: OfflineOpSeq,
        issued: OfflineOpSeq,
    },
    #[error("{table} row {key}: column {column} holds {detail}")]
    Corrupt {
        table: &'static str,
        key: String,
        column: &'static str,
        detail: String,
    },
    #[error("blob: {0}")]
    Blob(#[from] BlobError),
}
