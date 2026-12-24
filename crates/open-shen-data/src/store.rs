use std::fmt::Display;
use std::num::NonZeroU64;
use std::time::Instant;

use metrics::{counter, histogram};
use open_shen_types::{AccountId, BlockId, GrantMigration, PermissionSet, Uid, UnixMillis};
use tracing::{debug, info, warn};

#[cfg(feature = "mongodb")]
use crate::backend::mongo::MongoStore;
#[cfg(feature = "mysql")]
use crate::backend::mysql::MySqlStore;
#[cfg(feature = "postgres")]
use crate::backend::postgres::PgStore;
#[cfg(feature = "sqlite")]
use crate::backend::sqlite::SqliteStore;
use crate::{
    AccountRow, ApiKeyRow, AuditFilter, AuditRow, Backend, BlockRecord, BlockWrite, DataError,
    DataVersion, DatabaseConfig, DeadOfflineOpRow, GachaRecordRow, GachaRecordWrite, HomeRecord,
    HomeWrite, IdentityRow, MultiBlobKey, MultiBlobRecord, NewAccount, OfflineOpRequestId,
    OfflineOpRow, OfflineOpSeq, PlayerRecord, PlayerSummary, PlayerWrite, PluginKvExpect,
    PluginKvRow, PluginKvWrite, PluginKvWritten, SaveOutcome, SettingRow, TokenKind, TokenRow,
    UidRow,
};

pub enum Store {
    #[cfg(feature = "sqlite")]
    Sqlite(SqliteStore),
    #[cfg(feature = "postgres")]
    Postgres(PgStore),
    #[cfg(feature = "mysql")]
    MySql(MySqlStore),
    #[cfg(feature = "mongodb")]
    MongoDb(MongoStore),
}

/// Times the call into `db_operation_seconds` and counts its errors in `db_errors_total`.
macro_rules! forward {
    ($self:ident.$operation:ident($($arg:expr),*)) => {
        timed(stringify!($operation), async {
            match $self {
                #[cfg(feature = "sqlite")]
                Store::Sqlite(store) => store.$operation($($arg),*).await,
                #[cfg(feature = "postgres")]
                Store::Postgres(store) => store.$operation($($arg),*).await,
                #[cfg(feature = "mysql")]
                Store::MySql(store) => store.$operation($($arg),*).await,
                #[cfg(feature = "mongodb")]
                Store::MongoDb(store) => store.$operation($($arg),*).await,
            }
        })
        .await
    };
}

impl Store {
    /// Opens the pool and runs every pending migration.
    ///
    /// A newer unknown migration is an error.
    pub async fn connect(config: &DatabaseConfig) -> Result<Self, DataError> {
        let backend = Backend::from_url(&config.url)?;
        let (store, applied) = timed("connect", open(backend, config)).await?;
        info!("connected to the {backend:?} database, applied {applied} migrations");

        Ok(store)
    }

    pub fn backend(&self) -> Backend {
        match self {
            #[cfg(feature = "sqlite")]
            Self::Sqlite(_) => Backend::Sqlite,
            #[cfg(feature = "postgres")]
            Self::Postgres(_) => Backend::Postgres,
            #[cfg(feature = "mysql")]
            Self::MySql(_) => Backend::MySql,
            #[cfg(feature = "mongodb")]
            Self::MongoDb(_) => Backend::MongoDb,
        }
    }

    pub async fn close(&self) {
        match self {
            #[cfg(feature = "sqlite")]
            Self::Sqlite(store) => store.close().await,
            #[cfg(feature = "postgres")]
            Self::Postgres(store) => store.close().await,
            #[cfg(feature = "mysql")]
            Self::MySql(store) => store.close().await,
            #[cfg(feature = "mongodb")]
            Self::MongoDb(store) => store.close().await,
        }
    }

    pub async fn create_account(
        &self,
        new: &NewAccount,
        now: UnixMillis,
    ) -> Result<AccountRow, DataError> {
        forward!(self.create_account(new, now))
    }

    pub async fn account_by_id(&self, id: AccountId) -> Result<Option<AccountRow>, DataError> {
        forward!(self.account_by_id(id))
    }

    /// The rows of `ids` that exist, in no set order.
    pub async fn accounts_by_ids(&self, ids: &[AccountId]) -> Result<Vec<AccountRow>, DataError> {
        // Postgres and MySQL refuse an empty `IN ()`.
        if ids.is_empty() {
            return Ok(Vec::new());
        }

        forward!(self.accounts_by_ids(ids))
    }

    pub async fn account_by_username(&self, name: &str) -> Result<Option<AccountRow>, DataError> {
        forward!(self.account_by_username(name))
    }

    pub async fn account_by_email(&self, email: &str) -> Result<Option<AccountRow>, DataError> {
        forward!(self.account_by_email(email))
    }

    /// Leaves the ban and delete columns alone: only their own operations write those.
    pub async fn update_account(&self, row: &AccountRow, now: UnixMillis) -> Result<(), DataError> {
        forward!(self.update_account(row, now))
    }

    /// Writes only `permissions`, so a concurrent `set_account_country` keeps its change.
    pub async fn set_account_permissions(
        &self,
        account: AccountId,
        permissions: &PermissionSet,
        now: UnixMillis,
    ) -> Result<Option<AccountRow>, DataError> {
        forward!(self.set_account_permissions(account, permissions, now))
    }

    /// Writes only `country`.
    ///
    /// False when no such account exists.
    pub async fn set_account_country(
        &self,
        account: AccountId,
        country: &str,
        now: UnixMillis,
    ) -> Result<bool, DataError> {
        forward!(self.set_account_country(account, country, now))
    }

    /// `None` lifts the ban. `Some(BAN_PERMANENT)` never expires.
    pub async fn set_account_ban(
        &self,
        account: AccountId,
        until: Option<UnixMillis>,
        reason: &str,
        now: UnixMillis,
    ) -> Result<(), DataError> {
        forward!(self.set_account_ban(account, until, reason, now))
    }

    pub async fn mark_account_deleted(
        &self,
        account: AccountId,
        now: UnixMillis,
        purge_after: UnixMillis,
        stamp: UnixMillis,
    ) -> Result<(), DataError> {
        forward!(self.mark_account_deleted(account, now, purge_after, stamp))
    }

    pub async fn reactivate_account(
        &self,
        account: AccountId,
        now: UnixMillis,
    ) -> Result<bool, DataError> {
        forward!(self.reactivate_account(account, now))
    }

    /// Removes accounts whose `purge_after` has passed, oldest first, their tokens and identities.
    pub async fn purge_due(&self, now: UnixMillis) -> Result<Vec<AccountId>, DataError> {
        forward!(self.purge_due(now))
    }

    pub async fn insert_token(&self, row: &TokenRow) -> Result<(), DataError> {
        forward!(self.insert_token(row))
    }

    pub async fn token(&self, kind: TokenKind, key: &str) -> Result<Option<TokenRow>, DataError> {
        forward!(self.token(kind, key))
    }

    pub async fn delete_tokens(
        &self,
        account: AccountId,
        kind: TokenKind,
    ) -> Result<u64, DataError> {
        forward!(self.delete_tokens(account, kind))
    }

    /// The account's rows of `kind` that expire after `now`.
    pub async fn live_tokens(
        &self,
        account: AccountId,
        kind: TokenKind,
        now: UnixMillis,
    ) -> Result<Vec<TokenRow>, DataError> {
        forward!(self.live_tokens(account, kind, now))
    }

    pub async fn delete_expired_tokens(&self, now: UnixMillis) -> Result<u64, DataError> {
        forward!(self.delete_expired_tokens(now))
    }

    /// Deletes the token and returns it, expired or not.
    ///
    /// Of racing takes only one gets the row.
    pub async fn take_token(
        &self,
        kind: TokenKind,
        key: &str,
    ) -> Result<Option<TokenRow>, DataError> {
        forward!(self.take_token(kind, key))
    }

    /// Writes `password_hash` and stamps `password_changed_at` with `now`.
    ///
    /// False when no such account exists.
    pub async fn set_account_password(
        &self,
        account: AccountId,
        password_hash: &str,
        now: UnixMillis,
    ) -> Result<bool, DataError> {
        forward!(self.set_account_password(account, password_hash, now))
    }

    /// Writes `username` and marks it chosen; a taken name is `UsernameTaken`.
    pub async fn set_account_username(
        &self,
        account: AccountId,
        username: &str,
        now: UnixMillis,
    ) -> Result<Option<AccountRow>, DataError> {
        forward!(self.set_account_username(account, username, now))
    }

    /// Writes only `email` and `email_verified_at`; a taken address is `EmailTaken`.
    ///
    /// False when no such account exists.
    pub async fn set_account_email(
        &self,
        account: AccountId,
        email: Option<&str>,
        verified_at: Option<UnixMillis>,
        now: UnixMillis,
    ) -> Result<bool, DataError> {
        forward!(self.set_account_email(account, email, verified_at, now))
    }

    /// A taken name is `ApiKeyTaken`.
    pub async fn insert_api_key(&self, row: &ApiKeyRow) -> Result<(), DataError> {
        forward!(self.insert_api_key(row))
    }

    pub async fn api_key_by_hash(&self, key_hash: &str) -> Result<Option<ApiKeyRow>, DataError> {
        forward!(self.api_key_by_hash(key_hash))
    }

    /// In name order.
    pub async fn list_api_keys(&self) -> Result<Vec<ApiKeyRow>, DataError> {
        forward!(self.list_api_keys())
    }

    /// False when no key has that name.
    pub async fn delete_api_key(&self, name: &str) -> Result<bool, DataError> {
        forward!(self.delete_api_key(name))
    }

    /// A pair linked to any account, this one included, is `IdentityTaken`.
    pub async fn link_identity(&self, row: &IdentityRow) -> Result<(), DataError> {
        forward!(self.link_identity(row))
    }

    pub async fn identity(
        &self,
        provider: &str,
        subject: &str,
    ) -> Result<Option<IdentityRow>, DataError> {
        forward!(self.identity(provider, subject))
    }

    /// Oldest link first.
    pub async fn identities(&self, account: AccountId) -> Result<Vec<IdentityRow>, DataError> {
        forward!(self.identities(account))
    }

    /// False when the pair is not linked to `account`.
    pub async fn unlink_identity(
        &self,
        account: AccountId,
        provider: &str,
        subject: &str,
    ) -> Result<bool, DataError> {
        forward!(self.unlink_identity(account, provider, subject))
    }

    /// Sets `to` on every account whose permissions equal `from`, returning the changed rows.
    pub async fn replace_account_permissions(
        &self,
        from: &str,
        to: &str,
        now: UnixMillis,
    ) -> Result<Vec<AccountRow>, DataError> {
        forward!(self.replace_account_permissions(from, to, now))
    }

    /// Keys starting with `prefix`, in key order, deleted ones left out.
    ///
    /// `""` lists every setting.
    pub async fn list_settings(&self, prefix: &str) -> Result<Vec<SettingRow>, DataError> {
        forward!(self.list_settings(prefix))
    }

    /// Stores and returns `GREATEST(updated_at + 1, row.updated_at)`: the stamp never moves back.
    pub async fn put_setting(&self, row: &SettingRow) -> Result<UnixMillis, DataError> {
        forward!(self.put_setting(row))
    }

    /// Leaves an empty-value row so a later put stamps past it.
    ///
    /// `None` when none was listed.
    pub async fn delete_setting(
        &self,
        key: &str,
        by: &str,
        now: UnixMillis,
    ) -> Result<Option<UnixMillis>, DataError> {
        forward!(self.delete_setting(key, by, now))
    }

    /// Ignores `row.id` and returns the assigned one.
    pub async fn append_audit(&self, row: &AuditRow) -> Result<u64, DataError> {
        forward!(self.append_audit(row))
    }

    /// Newest first, by `at` then `id`.
    pub async fn list_audit(&self, filter: &AuditFilter) -> Result<Vec<AuditRow>, DataError> {
        forward!(self.list_audit(filter))
    }

    pub async fn delete_audit_before(&self, at: UnixMillis) -> Result<u64, DataError> {
        forward!(self.delete_audit_before(at))
    }

    pub async fn uid_for_account(&self, account: AccountId) -> Result<Option<UidRow>, DataError> {
        forward!(self.uid_for_account(account))
    }

    pub async fn uid_row(&self, uid: Uid) -> Result<Option<UidRow>, DataError> {
        forward!(self.uid_row(uid))
    }

    pub async fn player_uid_exists(&self, uid: Uid) -> Result<bool, DataError> {
        forward!(self.player_uid_exists(uid))
    }

    /// `player_uid.created_at`.
    ///
    /// `None` when the uid has no row.
    pub async fn uid_created_at(&self, uid: Uid) -> Result<Option<UnixMillis>, DataError> {
        forward!(self.uid_created_at(uid))
    }

    pub async fn allocate_uid(
        &self,
        account: AccountId,
        first: Uid,
        now: UnixMillis,
    ) -> Result<Uid, DataError> {
        forward!(self.allocate_uid(account, first, now))
    }

    pub async fn set_uid_ban(
        &self,
        uid: Uid,
        until: Option<UnixMillis>,
        reason: &str,
    ) -> Result<(), DataError> {
        forward!(self.set_uid_ban(uid, until, reason))
    }

    pub async fn mark_player_deleted(
        &self,
        uid: Uid,
        now: UnixMillis,
        purge_after: UnixMillis,
    ) -> Result<(), DataError> {
        forward!(self.mark_player_deleted(uid, now, purge_after))
    }

    pub async fn reactivate_player(&self, uid: Uid) -> Result<bool, DataError> {
        forward!(self.reactivate_player(uid))
    }

    /// Oldest `purge_after` first.
    ///
    /// Game data and wish rows go, `player_uid` and the trim mark stay.
    pub async fn purge_due_players(&self, now: UnixMillis) -> Result<Vec<Uid>, DataError> {
        forward!(self.purge_due_players(now))
    }

    pub async fn load_player(&self, uid: Uid) -> Result<Option<PlayerRecord>, DataError> {
        forward!(self.load_player(uid))
    }

    /// Empty when the uid has no player row yet.
    pub async fn player_finished_res_collections(&self, uid: Uid) -> Result<Vec<u32>, DataError> {
        forward!(self.player_finished_res_collections(uid))
    }

    /// Writes only over a lower version; a resend of the stored save counts as written.
    pub async fn save_player(
        &self,
        write: &PlayerWrite,
        now: UnixMillis,
    ) -> Result<SaveOutcome, DataError> {
        let mut outcome = forward!(self.save_player(write, now))?;
        let tie = SaveOutcome::Stale { stored: write.data_version };
        if outcome == tie {
            let stored = self.load_player(write.uid).await?;
            if stored.is_some_and(|stored| stored.blob == write.blob) {
                outcome = SaveOutcome::Written;
            }
        }

        count_save("player", write.uid, write.data_version, outcome);

        Ok(outcome)
    }

    pub async fn load_blocks(&self, uid: Uid) -> Result<Vec<BlockRecord>, DataError> {
        forward!(self.load_blocks(uid))
    }

    /// Every block's id and version without its blob, ascending.
    pub async fn block_versions(&self, uid: Uid) -> Result<Vec<(BlockId, DataVersion)>, DataError> {
        forward!(self.block_versions(uid))
    }

    /// At most `limit` blocks with an id above `after`, ascending.
    pub async fn load_blocks_after(
        &self,
        uid: Uid,
        after: BlockId,
        limit: u32,
    ) -> Result<Vec<BlockRecord>, DataError> {
        forward!(self.load_blocks_after(uid, after, limit))
    }

    /// Like `save_player`, for each block on its own.
    pub async fn save_blocks(
        &self,
        uid: Uid,
        writes: &[BlockWrite],
        now: UnixMillis,
    ) -> Result<Vec<(BlockId, SaveOutcome)>, DataError> {
        let mut outcomes = forward!(self.save_blocks(uid, writes, now))?;
        for (write, (id, outcome)) in writes.iter().zip(&mut outcomes) {
            let tie = SaveOutcome::Stale { stored: write.data_version };
            if *outcome == tie {
                let before = BlockId(id.0.saturating_sub(1));
                let stored = self.load_blocks_after(uid, before, 1).await?;
                let mut resent = stored.iter().filter(|stored| stored.block_id == *id);
                if resent.any(|stored| stored.blob == write.blob) {
                    *outcome = SaveOutcome::Written;
                }
            }

            count_save("block", uid, write.data_version, *outcome);
        }

        Ok(outcomes)
    }

    /// Ids the uid does not hold count 0, so a retry is harmless.
    ///
    /// The `dbgate` import commit calls it.
    pub async fn delete_blocks(&self, uid: Uid, ids: &[BlockId]) -> Result<u64, DataError> {
        forward!(self.delete_blocks(uid, ids))
    }

    pub async fn load_home(&self, uid: Uid) -> Result<Option<HomeRecord>, DataError> {
        forward!(self.load_home(uid))
    }

    /// Like `save_player`.
    pub async fn save_home(
        &self,
        write: &HomeWrite,
        now: UnixMillis,
    ) -> Result<SaveOutcome, DataError> {
        let mut outcome = forward!(self.save_home(write, now))?;
        let tie = SaveOutcome::Stale { stored: write.data_version };
        if outcome == tie {
            let stored = self.load_home(write.uid).await?;
            if stored.is_some_and(|stored| stored.blob == write.blob) {
                outcome = SaveOutcome::Written;
            }
        }

        count_save("home", write.uid, write.data_version, outcome);

        Ok(outcome)
    }

    pub async fn load_multi_blob(
        &self,
        key: MultiBlobKey,
    ) -> Result<Option<MultiBlobRecord>, DataError> {
        forward!(self.load_multi_blob(key))
    }

    /// Records of `(kind, owner)` with a key in `keys` (empty: every key), ascending by key.
    pub async fn load_multi_blobs(
        &self,
        kind: u16,
        owner: u32,
        keys: &[u32],
    ) -> Result<Vec<MultiBlobRecord>, DataError> {
        forward!(self.load_multi_blobs(kind, owner, keys))
    }

    /// Writes only one past the stored version; a resend of the stored write counts as written.
    pub async fn save_multi_blob(
        &self,
        record: &MultiBlobRecord,
        now: UnixMillis,
    ) -> Result<SaveOutcome, DataError> {
        let written = match record.data_version.0.checked_sub(1) {
            None => false,
            Some(0) => self.create_multi_blob(record, now).await? == SaveOutcome::Written,
            Some(expected) => {
                let expected = DataVersion(expected);
                forward!(self.update_multi_blob(record, expected, now))?
            }
        };
        if written {
            return Ok(SaveOutcome::Written);
        }

        let stored = self.load_multi_blob(record.key).await?;
        Ok(match stored {
            Some(stored) if stored == *record => SaveOutcome::Written,
            Some(stored) => SaveOutcome::Stale { stored: stored.data_version },
            None => SaveOutcome::Stale { stored: DataVersion(0) },
        })
    }

    /// Inserts only: a taken key answers `Stale` with the stored version and is left alone.
    pub async fn create_multi_blob(
        &self,
        record: &MultiBlobRecord,
        now: UnixMillis,
    ) -> Result<SaveOutcome, DataError> {
        forward!(self.create_multi_blob(record, now))
    }

    pub async fn delete_multi_blob(
        &self,
        key: MultiBlobKey,
        version: DataVersion,
    ) -> Result<bool, DataError> {
        forward!(self.delete_multi_blob(key, version))
    }

    pub async fn plugin_kv_get(
        &self,
        plugin: &str,
        key: &str,
    ) -> Result<Option<PluginKvRow>, DataError> {
        forward!(self.plugin_kv_get(plugin, key))
    }

    /// In key order, `None` once the keys and values read pass `max_bytes`.
    pub async fn plugin_kv_list(
        &self,
        plugin: &str,
        prefix: &str,
        max_bytes: usize,
    ) -> Result<Option<Vec<PluginKvRow>>, DataError> {
        forward!(self.plugin_kv_list(plugin, prefix, max_bytes))
    }

    /// Every step is one statement, so racing writers through other dbgates stay correct.
    pub async fn plugin_kv_write(
        &self,
        write: &PluginKvWrite<'_>,
    ) -> Result<PluginKvWritten, DataError> {
        let (plugin, key) = (write.plugin, write.key);
        let Some(value) = write.value else {
            return self.remove_plugin_kv(plugin, key, write.expected).await;
        };

        match write.expected {
            PluginKvExpect::At(version) => {
                let updated = forward!(self.plugin_kv_update(plugin, key, value, Some(version)))?;
                Ok(updated.map_or(PluginKvWritten::Lost, PluginKvWritten::Stored))
            }
            PluginKvExpect::Absent => self.insert_plugin_kv(write, value).await,
            PluginKvExpect::Any => self.put_plugin_kv(write, value).await,
        }
    }

    /// An insert racing ours may win, so we update its row instead.
    async fn put_plugin_kv(
        &self,
        write: &PluginKvWrite<'_>,
        value: &[u8],
    ) -> Result<PluginKvWritten, DataError> {
        let (plugin, key) = (write.plugin, write.key);
        for _ in 0..INSERT_ATTEMPTS {
            if let Some(version) = forward!(self.plugin_kv_update(plugin, key, value, None))? {
                return Ok(PluginKvWritten::Stored(version));
            }
            match self.insert_plugin_kv(write, value).await? {
                PluginKvWritten::Lost => continue,
                written => return Ok(written),
            }
        }

        Ok(PluginKvWritten::Lost)
    }

    /// Counted before the insert, so inserts racing through several dbgates may pass the quota.
    async fn insert_plugin_kv(
        &self,
        write: &PluginKvWrite<'_>,
        value: &[u8],
    ) -> Result<PluginKvWritten, DataError> {
        let rows = forward!(self.plugin_kv_rows(write.plugin))?;
        if rows >= write.max_rows {
            return Ok(PluginKvWritten::Full);
        }

        let version = first_plugin_kv_version(write.now);
        let inserted = forward!(self.plugin_kv_insert(write.plugin, write.key, value, version))?;
        if inserted {
            Ok(PluginKvWritten::Stored(version))
        } else {
            Ok(PluginKvWritten::Lost)
        }
    }

    async fn remove_plugin_kv(
        &self,
        plugin: &str,
        key: &str,
        expected: PluginKvExpect,
    ) -> Result<PluginKvWritten, DataError> {
        let at = match expected {
            PluginKvExpect::Absent => {
                let absent = forward!(self.plugin_kv_get(plugin, key))?.is_none();
                return Ok(if absent {
                    PluginKvWritten::Removed(0)
                } else {
                    PluginKvWritten::Lost
                });
            }
            PluginKvExpect::Any => None,
            PluginKvExpect::At(version) => Some(version),
        };

        let removed = forward!(self.plugin_kv_remove(plugin, key, at))?;
        Ok(match (removed, at) {
            (Some(version), _) => PluginKvWritten::Removed(version + 1),
            (None, None) => PluginKvWritten::Removed(0),
            (None, Some(_)) => PluginKvWritten::Lost,
        })
    }

    pub async fn find_players_by_nickname(
        &self,
        nickname: &str,
        limit: u32,
    ) -> Result<Vec<(Uid, PlayerSummary)>, DataError> {
        forward!(self.find_players_by_nickname(nickname, limit))
    }

    /// A request id already queued for `uid` returns its original seq and `false`.
    pub async fn append_offline_op(
        &self,
        uid: Uid,
        request_id: Option<OfflineOpRequestId>,
        kind: u32,
        payload: &[u8],
        now: UnixMillis,
    ) -> Result<(OfflineOpSeq, bool), DataError> {
        forward!(self.append_offline_op(uid, request_id, kind, payload, now))
    }

    pub async fn offline_ops_after(
        &self,
        uid: Uid,
        after: OfflineOpSeq,
        limit: u32,
    ) -> Result<Vec<OfflineOpRow>, DataError> {
        forward!(self.offline_ops_after(uid, after, limit))
    }

    /// Parks the `dead` seqs, raises the trim mark to `upto`, then deletes the live ops up to it.
    pub async fn trim_offline_ops(
        &self,
        uid: Uid,
        upto: OfflineOpSeq,
        dead: &[(OfflineOpSeq, &str)],
        now: UnixMillis,
    ) -> Result<(u64, u64), DataError> {
        forward!(self.trim_offline_ops(uid, upto, dead, now))
    }

    /// Insert guarded by `(uid, seq)`: a second park of the same op changes nothing.
    pub async fn park_offline_op(&self, op: &DeadOfflineOpRow) -> Result<(), DataError> {
        forward!(self.park_offline_op(op))
    }

    /// Ordered by `(uid, seq)`, strictly after `after`.
    ///
    /// `uid` set keeps to that player.
    pub async fn dead_offline_ops(
        &self,
        uid: Option<Uid>,
        after: (Uid, OfflineOpSeq),
        limit: u32,
    ) -> Result<Vec<DeadOfflineOpRow>, DataError> {
        forward!(self.dead_offline_ops(uid, after, limit))
    }

    pub async fn delete_dead_offline_op(
        &self,
        uid: Uid,
        seq: OfflineOpSeq,
    ) -> Result<bool, DataError> {
        forward!(self.delete_dead_offline_op(uid, seq))
    }

    pub async fn append_gacha_records(
        &self,
        uid: Uid,
        records: &[GachaRecordWrite],
    ) -> Result<(), DataError> {
        forward!(self.append_gacha_records(uid, records))
    }

    /// Every type in `gacha_types` together, newest first from `since`, past the `offset` newest.
    pub async fn gacha_records(
        &self,
        uid: Uid,
        gacha_types: &[u32],
        since: UnixMillis,
        offset: u32,
        limit: u32,
    ) -> Result<Vec<GachaRecordRow>, DataError> {
        // Postgres and MySQL refuse an empty `IN ()`.
        if gacha_types.is_empty() {
            return Ok(Vec::new());
        }

        forward!(self.gacha_records(uid, gacha_types, since, offset, limit))
    }
}

async fn open(backend: Backend, config: &DatabaseConfig) -> Result<(Store, usize), DataError> {
    match backend {
        #[cfg(feature = "sqlite")]
        Backend::Sqlite => {
            let (store, applied) = SqliteStore::connect(config).await?;
            Ok((Store::Sqlite(store), applied))
        }
        #[cfg(feature = "postgres")]
        Backend::Postgres => {
            let (store, applied) = PgStore::connect(config).await?;
            Ok((Store::Postgres(store), applied))
        }
        #[cfg(feature = "mysql")]
        Backend::MySql => {
            let (store, applied) = MySqlStore::connect(config).await?;
            Ok((Store::MySql(store), applied))
        }
        #[cfg(feature = "mongodb")]
        Backend::MongoDb => {
            let (store, applied) = MongoStore::connect(config).await?;
            Ok((Store::MongoDb(store), applied))
        }
        // Reachable only in a build with a backend feature off.
        #[allow(unreachable_patterns)]
        disabled => Err(DataError::BackendDisabled(disabled)),
    }
}

async fn timed<T>(
    operation: &'static str,
    call: impl Future<Output = Result<T, DataError>>,
) -> Result<T, DataError> {
    let started = Instant::now();
    let result = call.await;
    histogram!("db_operation_seconds", "operation" => operation)
        .record(started.elapsed().as_secs_f64());
    if result.is_err() {
        counter!("db_errors_total", "operation" => operation).increment(1);
    }

    result
}

fn count_save(table: &'static str, uid: Uid, attempted: DataVersion, outcome: SaveOutcome) {
    match outcome {
        SaveOutcome::Written => {
            debug!(
                "{table} save for uid {uid} written at version {}",
                attempted.0
            );
            counter!("db_saves_total", "table" => table, "outcome" => "written").increment(1);
        }
        SaveOutcome::Stale { stored } => {
            warn!(
                "stale {table} save for uid {uid}: version {} is below the stored {}",
                attempted.0, stored.0
            );
            counter!("db_saves_total", "table" => table, "outcome" => "stale").increment(1);
        }
    }
}

pub(crate) const INSERT_ATTEMPTS: u32 = 8;
/// A row's own writes count in these low bits of its version, under the clock that seeded it.
const PLUGIN_KV_WRITE_BITS: u32 = 16;
pub(crate) const MAX_PENDING_OFFLINE_OPS: i64 = 1000;
/// Migration 0012's `pending_data_migration` row.
pub(crate) const COMMAND_GRANTS_STEP: &str = "command_grants";

/// A list's rows, held to a byte budget while they are read.
pub(crate) struct ListBudget {
    rows: Vec<PluginKvRow>,
    left: usize,
}

impl ListBudget {
    pub(crate) fn new(max_bytes: usize) -> Self {
        Self { rows: Vec::new(), left: max_bytes }
    }

    /// False once the keys and values pass the budget.
    pub(crate) fn push(&mut self, row: PluginKvRow) -> bool {
        let Some(left) = self.left.checked_sub(row.key.len() + row.value.len()) else {
            return false;
        };

        self.left = left;
        self.rows.push(row);

        true
    }

    pub(crate) fn into_rows(self) -> Vec<PluginKvRow> {
        self.rows
    }
}

/// Clock-seeded, so a key deleted and written again never repeats a version a stale cas holds.
fn first_plugin_kv_version(now: UnixMillis) -> u64 {
    (now.0 << PLUGIN_KV_WRITE_BITS).max(1)
}

/// The permissions the command grant rewrite stores for an account, `None` to leave the row.
pub(crate) fn migrated_grants(account: i64, stored: &str) -> Option<String> {
    let grants = match PermissionSet::parse(stored) {
        Ok(grants) => grants,
        Err(error) => {
            warn!("account {account} keeps its unreadable permissions {stored:?}: {error}");
            return None;
        }
    };

    match grants.migrate_command_grants() {
        GrantMigration::Unchanged => None,
        GrantMigration::Rewritten(migrated) => {
            let migrated = migrated.to_db_string();
            debug!("account {account} permissions {stored:?} rewritten to {migrated:?}");
            Some(migrated)
        }
        GrantMigration::OverCap(nodes) => {
            warn!(
                "account {account} keeps its permissions {stored:?}: the command grant rewrite \
                 would hold {nodes} nodes, over 64"
            );
            None
        }
    }
}

pub(crate) fn log_command_grants(changed: usize, accounts: usize) {
    info!("command grant rewrite changed {changed} of {accounts} accounts' permissions");
}

pub(crate) fn warn_raced_grants(account: i64) {
    warn!(
        "account {account} permissions changed during the command grant rewrite, left as written"
    );
}

pub(crate) fn read_u32(
    table: &'static str,
    key: impl Display,
    column: &'static str,
    value: i64,
) -> Result<u32, DataError> {
    u32::try_from(value).map_err(|_| corrupt(table, key, column, value))
}

pub(crate) fn read_u64(
    table: &'static str,
    key: impl Display,
    column: &'static str,
    value: i64,
) -> Result<u64, DataError> {
    u64::try_from(value).map_err(|_| corrupt(table, key, column, value))
}

fn corrupt(table: &'static str, key: impl Display, column: &'static str, value: i64) -> DataError {
    DataError::Corrupt {
        table,
        key: key.to_string(),
        column,
        detail: value.to_string(),
    }
}

/// Saturates at `i64::MAX`, which is also `BAN_PERMANENT`, so "forever" stays forever.
pub(crate) fn stored_millis(at: UnixMillis) -> i64 {
    stored_u64(at.0)
}

pub(crate) fn stored_u64(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

/// Bit-for-bit, not saturating: a replay request id uses all 64 bits.
pub(crate) fn stored_bits(value: NonZeroU64) -> i64 {
    value.get() as i64
}

/// Each id as 4 little-endian bytes, the SQL backends' `finished_res_collections` column.
pub(crate) fn stored_ids(ids: &[u32]) -> Vec<u8> {
    ids.iter().flat_map(|id| id.to_le_bytes()).collect()
}

pub(crate) fn random_replay_request() -> NonZeroU64 {
    NonZeroU64::new(rand::random()).unwrap_or(NonZeroU64::MIN)
}

pub(crate) fn token_kind(code: i64) -> Option<TokenKind> {
    match code {
        1 => Some(TokenKind::Session),
        2 => Some(TokenKind::Combo),
        4 => Some(TokenKind::Authkey),
        5 => Some(TokenKind::WebSession),
        6 => Some(TokenKind::PasswordReset),
        7 => Some(TokenKind::EmailVerify),
        8 => Some(TokenKind::EmailChange),
        9 => Some(TokenKind::GameLogin),
        10 => Some(TokenKind::Operator),
        _ => None,
    }
}
