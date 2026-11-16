//! Storage layer for sdk and dbgate, plus the sealed blob frame every server shares.

mod blob;
#[cfg(any(feature = "sqlite", feature = "postgres"))]
mod config;
mod error;
mod rows;

pub use blob::{BlobError, BlobKind, MAX_UNCOMPRESSED, SealedBlob};
#[cfg(any(feature = "sqlite", feature = "postgres"))]
pub use config::{Backend, DatabaseConfig};
pub use error::DataError;
pub use rows::{
    AccountRow, AuditFilter, AuditRow, BAN_PERMANENT, BlockRecord, BlockWrite, DataVersion,
    DeadOfflineOpRow, GachaRecordRow, GachaRecordWrite, HomeRecord, HomeWrite, NewAccount,
    OfflineOpRow, OfflineOpSeq, PlayerRecord, PlayerSummary, PlayerWrite, SaveOutcome, SettingRow,
    TokenKind, TokenRow, UidRow,
};
