//! Storage layer for sdk and dbgate, plus the sealed blob frame every server shares.

#[cfg(any(
    feature = "sqlite",
    feature = "postgres",
    feature = "mysql",
    feature = "mongodb"
))]
mod backend;
mod blob;
#[cfg(any(
    feature = "sqlite",
    feature = "postgres",
    feature = "mysql",
    feature = "mongodb"
))]
mod config;
mod error;
mod rows;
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
    AccountRow, ApiKeyRow, AuditFilter, AuditRow, BAN_PERMANENT, BlockRecord, BlockWrite,
    DataVersion, DeadOfflineOpRow, GachaRecordRow, GachaRecordWrite, HomeRecord, HomeWrite,
    IdentityRow, MultiBlobKey, MultiBlobRecord, NewAccount, OfflineOpRequestId, OfflineOpRow,
    OfflineOpSeq, PLUGIN_KV_MAX_KEY_BYTES, PLUGIN_KV_MAX_LIST_BYTES, PLUGIN_KV_MAX_ROWS,
    PLUGIN_KV_MAX_VALUE_BYTES, PlayerRecord, PlayerSummary, PlayerWrite, PluginKvExpect,
    PluginKvRefused, PluginKvRow, PluginKvWrite, PluginKvWritten, SaveOutcome, SettingRow,
    TokenKind, TokenRow, UidRow, check_plugin_kv,
};
#[cfg(any(
    feature = "sqlite",
    feature = "postgres",
    feature = "mysql",
    feature = "mongodb"
))]
pub use store::Store;
