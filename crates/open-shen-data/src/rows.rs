use std::num::NonZeroU64;

use open_shen_types::{AccountId, BlockId, ItemId, PermissionSet, Uid, UnixMillis};

use crate::SealedBlob;

/// Per-aggregate save counter.
///
/// A save is accepted when the stored one is lower, or equal with the same blob.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DataVersion(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum TokenKind {
    Session = 1,
    Combo = 2,
    /// 3 was registration, dropped. Never reuse it.
    Authkey = 4,
    WebSession = 5,
    PasswordReset = 6,
    EmailVerify = 7,
    EmailChange = 8,
    GameLogin = 9,
    Operator = 10,
}

/// Stored as `i64::MAX` in `banned_until`.
pub const BAN_PERMANENT: UnixMillis = UnixMillis(i64::MAX as u64);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewAccount {
    pub username: String,
    pub email: Option<String>,
    pub password_hash: String,
    pub permissions: PermissionSet,
    /// False for a name made up for the player, such as a social sign-in's.
    pub username_chosen: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountRow {
    pub id: AccountId,
    pub username: String,
    pub email: Option<String>,
    pub password_hash: String,
    pub permissions: PermissionSet,
    pub banned_until: Option<UnixMillis>,
    pub ban_reason: Option<String>,
    pub deleted_at: Option<UnixMillis>,
    pub purge_after: Option<UnixMillis>,
    pub created_at: UnixMillis,
    pub updated_at: UnixMillis,
    pub password_changed_at: UnixMillis,
    /// ISO 3166 alpha-2, `""` when unknown.
    pub country: String,
    pub email_verified_at: Option<UnixMillis>,
    /// False until the player picks a name for an account made with a generated one.
    pub username_chosen: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TokenRow {
    pub token_key: String,
    pub account_id: AccountId,
    pub kind: TokenKind,
    pub created_at: UnixMillis,
    pub expires_at: UnixMillis,
    /// The email address an email token is bound to.
    pub detail: Option<String>,
}

/// Only the key's hash is stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApiKeyRow {
    pub name: String,
    /// Lowercase hex SHA-256 of the key.
    pub key_hash: String,
    pub created_at: UnixMillis,
    pub created_by: String,
}

/// A sign-in identity from an outside provider, unique per `(provider, subject)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdentityRow {
    pub provider: String,
    pub subject: String,
    pub account_id: AccountId,
    pub created_at: UnixMillis,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UidRow {
    pub uid: Uid,
    pub account_id: AccountId,
    pub banned_until: Option<UnixMillis>,
    pub ban_reason: Option<String>,
    pub deleted_at: Option<UnixMillis>,
    pub purge_after: Option<UnixMillis>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayerSummary {
    pub nickname: String,
    pub level: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayerRecord {
    pub uid: Uid,
    pub data_version: DataVersion,
    pub summary: PlayerSummary,
    pub blob: SealedBlob,
    pub updated_at: UnixMillis,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayerWrite {
    pub uid: Uid,
    pub data_version: DataVersion,
    pub summary: PlayerSummary,
    pub blob: SealedBlob,
    pub finished_res_collections: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockRecord {
    pub block_id: BlockId,
    pub data_version: DataVersion,
    pub blob: SealedBlob,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockWrite {
    pub block_id: BlockId,
    pub data_version: DataVersion,
    pub blob: SealedBlob,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HomeRecord {
    pub uid: Uid,
    pub data_version: DataVersion,
    pub blob: SealedBlob,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HomeWrite {
    pub uid: Uid,
    pub data_version: DataVersion,
    pub blob: SealedBlob,
}

/// `kind` is multi's `BlobKind`.
///
/// This crate never interprets it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MultiBlobKey {
    pub kind: u16,
    pub owner: u32,
    pub key: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MultiBlobRecord {
    pub key: MultiBlobKey,
    pub data_version: DataVersion,
    pub blob: Vec<u8>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct OfflineOpSeq(pub u64);

/// Random per logical op, chosen by the sender and reused on its retries.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct OfflineOpRequestId(pub NonZeroU64);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfflineOpRow {
    pub seq: OfflineOpSeq,
    /// Raw `OfflineOpKind`. This crate never interprets it.
    pub kind: u32,
    pub payload: Vec<u8>,
    pub created_at: UnixMillis,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeadOfflineOpRow {
    pub uid: Uid,
    pub op: OfflineOpRow,
    pub reason: String,
    pub replay_request: NonZeroU64,
    pub parked_at: UnixMillis,
}

/// `value` is JSON, at most 16 KiB, checked by sdk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingRow {
    pub key: String,
    pub value: String,
    pub updated_at: UnixMillis,
    pub updated_by: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuditRow {
    pub id: u64,
    pub at: UnixMillis,
    pub caller: String,
    pub op: String,
    pub region: String,
    pub target_uid: Option<Uid>,
    pub outcome: String,
    /// A command line as typed; `""` for a call that was no line.
    pub line: String,
    pub canonical_line: String,
}

/// `None` is no bound, both time bounds inclusive.
///
/// The caller clamps `limit`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AuditFilter {
    pub since: Option<UnixMillis>,
    pub until: Option<UnixMillis>,
    pub caller: Option<String>,
    pub target_uid: Option<Uid>,
    pub limit: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GachaRecordWrite {
    pub gacha_type: u32,
    pub schedule_id: u32,
    pub item_id: ItemId,
    pub at: UnixMillis,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GachaRecordRow {
    pub gacha_type: u32,
    pub seq: u64,
    pub schedule_id: u32,
    pub item_id: ItemId,
    pub at: UnixMillis,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveOutcome {
    Written,
    /// The stored row is newer, or another save at this version. Retrying never helps.
    Stale {
        stored: DataVersion,
    },
}

pub const PLUGIN_KV_MAX_KEY_BYTES: usize = 128;
pub const PLUGIN_KV_MAX_VALUE_BYTES: usize = 64 * 1024;
/// Rows one plugin may hold in one database: the region's, or sdk's global one.
pub const PLUGIN_KV_MAX_ROWS: u64 = 10_000;
/// Keys and values one list may answer with, well under the broker's 10 MiB payload cap.
pub const PLUGIN_KV_MAX_LIST_BYTES: usize = 4 * 1024 * 1024;

/// Why a plugin key-value call is refused before it reaches the table.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum PluginKvRefused {
    #[error("plugin key-value call without a plugin id")]
    NoPlugin,
    #[error("plugin key of {0} bytes is over {PLUGIN_KV_MAX_KEY_BYTES}")]
    KeyTooLong(usize),
    #[error("plugin value of {0} bytes is over {PLUGIN_KV_MAX_VALUE_BYTES}")]
    ValueTooLarge(usize),
}

/// The bounds a plugin host, dbgate and sdk all hold a call's fields to.
pub fn check_plugin_kv(
    plugin: &str,
    key: &str,
    value: Option<&[u8]>,
) -> Result<(), PluginKvRefused> {
    if plugin.is_empty() {
        return Err(PluginKvRefused::NoPlugin);
    }
    if key.len() > PLUGIN_KV_MAX_KEY_BYTES {
        return Err(PluginKvRefused::KeyTooLong(key.len()));
    }
    if let Some(value) = value.filter(|value| value.len() > PLUGIN_KV_MAX_VALUE_BYTES) {
        return Err(PluginKvRefused::ValueTooLarge(value.len()));
    }

    Ok(())
}

/// One row of a server plugin's key-value table; `version` only grows, across deletes too.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginKvRow {
    pub key: String,
    pub value: Vec<u8>,
    pub version: u64,
}

/// What a plugin row must be for a write to go ahead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PluginKvExpect {
    Any,
    Absent,
    At(u64),
}

/// One write to a plugin's row; a `None` value removes it.
#[derive(Clone, Copy, Debug)]
pub struct PluginKvWrite<'a> {
    pub plugin: &'a str,
    pub key: &'a str,
    pub expected: PluginKvExpect,
    pub value: Option<&'a [u8]>,
    /// A new row past this many of the plugin's is refused.
    pub max_rows: u64,
    /// Seeds a new row's version.
    pub now: UnixMillis,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PluginKvWritten {
    /// The row's version after the write.
    Stored(u64),
    /// One past the removed row's version; 0 when there was no row.
    Removed(u64),
    /// The row wasn't as expected.
    Lost,
    /// The plugin already holds `max_rows` rows.
    Full,
}
