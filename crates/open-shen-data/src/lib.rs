//! Storage layer for sdk and dbgate, plus the sealed blob frame every server shares.

mod blob;
#[cfg(any(
    feature = "sqlite",
    feature = "postgres",
    feature = "mysql",
    feature = "mongodb"
))]
mod config;
mod error;
#[cfg(feature = "mongodb")]
mod mongo;
#[cfg(feature = "mysql")]
mod mysql;
#[cfg(feature = "postgres")]
mod postgres;
mod rows;
#[cfg(any(feature = "sqlite", feature = "postgres", feature = "mysql"))]
mod sql;
#[cfg(feature = "sqlite")]
mod sqlite;
#[cfg(any(
    feature = "sqlite",
    feature = "postgres",
    feature = "mysql",
    feature = "mongodb"
))]
mod store;

pub use blob::{BlobError, BlobKind, MAX_UNCOMPRESSED, SealedBlob};
#[cfg(any(
    feature = "sqlite",
    feature = "postgres",
    feature = "mysql",
    feature = "mongodb"
))]
pub use config::{Backend, DatabaseConfig};
pub use error::DataError;
pub use rows::{
    AccountRow, AuditFilter, AuditRow, BAN_PERMANENT, BlockRecord, BlockWrite, DataVersion,
    DeadOfflineOpRow, GachaRecordRow, GachaRecordWrite, HomeRecord, HomeWrite, MultiBlobKey,
    MultiBlobRecord, NewAccount, OfflineOpRequestId, OfflineOpRow, OfflineOpSeq, PlayerRecord,
    PlayerSummary, PlayerWrite, SaveOutcome, SettingRow, TokenKind, TokenRow, UidRow,
};
#[cfg(any(
    feature = "sqlite",
    feature = "postgres",
    feature = "mysql",
    feature = "mongodb"
))]
pub use store::Store;
