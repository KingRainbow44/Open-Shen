//! MySQL backend: no `RETURNING` and no `ON CONFLICT`, so writes report through `rows_affected`.

use std::fmt::Display;
use std::num::NonZeroU64;

use futures_util::TryStreamExt;
use open_shen_types::{AccountId, BlockId, ItemId, PermissionSet, Uid, UnixMillis};
use sqlx::migrate::Migrator;
use sqlx::mysql::{MySqlArguments, MySqlPoolOptions, MySqlRow};
use sqlx::query::Query;
use sqlx::{AssertSqlSafe, MySql, Pool, Row, Transaction};
use tracing::warn;

use crate::backend::sql::{
    Columns, account_row, api_key_row, block_record, block_version, identity_row, is_current,
    is_unique_violation, migrate, multi_blob_label, multi_blob_record, offline_op_row, token_row,
    uid_row,
};
use crate::store::{
    COMMAND_GRANTS_STEP, INSERT_ATTEMPTS, ListBudget, MAX_PENDING_OFFLINE_OPS, log_command_grants,
    migrated_grants, random_replay_request, read_u32, read_u64, stored_bits, stored_ids,
    stored_millis, stored_u64, warn_raced_grants,
};
use crate::{
    AccountRow, ApiKeyRow, AuditFilter, AuditRow, Backend, BlockRecord, BlockWrite, DataError,
    DataVersion, DatabaseConfig, DeadOfflineOpRow, GachaRecordRow, GachaRecordWrite, HomeRecord,
    HomeWrite, IdentityRow, MultiBlobKey, MultiBlobRecord, NewAccount, OfflineOpRequestId,
    OfflineOpRow, OfflineOpSeq, PlayerRecord, PlayerSummary, PlayerWrite, PluginKvRow, SaveOutcome,
    SealedBlob, SettingRow, TokenKind, TokenRow, UidRow,
};

static MIGRATOR: Migrator = sqlx::migrate!("migrations/mysql");

// MariaDB reads sqlx's own `GET_LOCK(name, -1)` as invalid and locks nothing.
// Hashed, since MySQL refuses a lock name over 64 characters and a database name may be 64.
const MIGRATION_LOCK: &str = "SELECT GET_LOCK(CONCAT('open_shen_migrate.', SHA1(DATABASE())), 600)";
const MIGRATION_UNLOCK: &str =
    "SELECT RELEASE_LOCK(CONCAT('open_shen_migrate.', SHA1(DATABASE())))";

/// MySQL's deadlock SQLSTATE.
///
/// InnoDB picks a loser when two `INSERT ... SELECT`s race.
const DEADLOCK: &str = "40001";

macro_rules! account_columns {
    () => {
        "id, username, email, password_hash, permissions, banned_until, ban_reason, deleted_at, \
         purge_after, created_at, updated_at, password_changed_at, country, email_verified_at, \
         username_chosen"
    };
}

const CREATE_ACCOUNT: &str = "INSERT INTO account \
    (username, email, password_hash, permissions, username_chosen, created_at, updated_at) \
    VALUES (?, ?, ?, ?, ?, ?, ?)";
const ACCOUNT_BY_ID: &str = concat!("SELECT ", account_columns!(), " FROM account WHERE id = ?");
const ACCOUNT_BY_USERNAME: &str = concat!(
    "SELECT ",
    account_columns!(),
    " FROM account WHERE username = ?"
);
const ACCOUNT_BY_EMAIL: &str = concat!(
    "SELECT ",
    account_columns!(),
    " FROM account WHERE email = ?"
);
const UPDATE_ACCOUNT: &str = "UPDATE account SET username = ?, email = ?, password_hash = ?, \
    permissions = ?, password_changed_at = ?, country = ?, \
    updated_at = GREATEST(updated_at + 1, ?) WHERE id = ?";
const SET_ACCOUNT_PERMISSIONS: &str =
    "UPDATE account SET permissions = ?, updated_at = GREATEST(updated_at + 1, ?) WHERE id = ?";
const SET_ACCOUNT_COUNTRY: &str =
    "UPDATE account SET country = ?, updated_at = GREATEST(updated_at + 1, ?) WHERE id = ?";
const SET_ACCOUNT_BAN: &str = "UPDATE account SET banned_until = ?, ban_reason = ?, \
    updated_at = GREATEST(updated_at + 1, ?) WHERE id = ?";
const MARK_ACCOUNT_DELETED: &str = "UPDATE account SET deleted_at = ?, purge_after = ?, \
    updated_at = GREATEST(updated_at + 1, ?) WHERE id = ? AND deleted_at IS NULL";
const REACTIVATE_ACCOUNT: &str = "UPDATE account SET deleted_at = NULL, purge_after = NULL, \
    updated_at = GREATEST(updated_at + 1, ?) WHERE id = ? AND deleted_at IS NOT NULL";
const ACCOUNTS_DUE: &str = "SELECT id FROM account WHERE purge_after <= ? ORDER BY purge_after, id";
const DELETE_ACCOUNT_TOKENS: &str = "DELETE FROM account_token WHERE account_id = ?";
const DELETE_ACCOUNT_IDENTITIES: &str = "DELETE FROM account_identity WHERE account_id = ?";
const SET_ACCOUNT_PASSWORD: &str = "UPDATE account SET password_hash = ?, password_changed_at = ?, \
    updated_at = GREATEST(updated_at + 1, ?) WHERE id = ?";
const SET_ACCOUNT_USERNAME: &str = "UPDATE account SET username = ?, username_chosen = 1, \
    updated_at = GREATEST(updated_at + 1, ?) WHERE id = ?";
const SET_ACCOUNT_EMAIL: &str = "UPDATE account SET email = ?, email_verified_at = ?, \
    updated_at = GREATEST(updated_at + 1, ?) WHERE id = ?";
const DELETE_DUE_ACCOUNT: &str = "DELETE FROM account WHERE id = ? AND purge_after <= ?";
const ACCOUNTS_WITH_PERMISSIONS: &str = "SELECT id FROM account WHERE permissions = ?";
const REPLACE_PERMISSIONS: &str = "UPDATE account SET permissions = ?, \
    updated_at = GREATEST(updated_at + 1, ?) WHERE id = ? AND permissions = ?";
const CLAIM_PENDING_STEP: &str = "DELETE FROM pending_data_migration WHERE name = ?";
const ACCOUNT_PERMISSIONS: &str = "SELECT id, permissions FROM account ORDER BY id";

const INSERT_TOKEN: &str = "INSERT INTO account_token \
    (token_key, account_id, kind, created_at, expires_at, detail) VALUES (?, ?, ?, ?, ?, ?)";
const TOKEN: &str = "SELECT token_key, account_id, kind, created_at, expires_at, detail \
    FROM account_token WHERE token_key = ? AND kind = ?";
const DELETE_TOKEN: &str = "DELETE FROM account_token WHERE token_key = ? AND kind = ?";

const INSERT_API_KEY: &str =
    "INSERT INTO api_key (name, key_hash, created_at, created_by) VALUES (?, ?, ?, ?)";
const API_KEY_BY_HASH: &str =
    "SELECT name, key_hash, created_at, created_by FROM api_key WHERE key_hash = ?";
const LIST_API_KEYS: &str =
    "SELECT name, key_hash, created_at, created_by FROM api_key ORDER BY name";
const DELETE_API_KEY: &str = "DELETE FROM api_key WHERE name = ?";

const LINK_IDENTITY: &str = "INSERT INTO account_identity \
    (provider, subject, account_id, created_at) VALUES (?, ?, ?, ?)";
const IDENTITY: &str = "SELECT provider, subject, account_id, created_at FROM account_identity \
    WHERE provider = ? AND subject = ?";
const IDENTITIES: &str = "SELECT provider, subject, account_id, created_at FROM account_identity \
    WHERE account_id = ? ORDER BY created_at, provider, subject";
const UNLINK_IDENTITY: &str =
    "DELETE FROM account_identity WHERE account_id = ? AND provider = ? AND subject = ?";
const LIVE_TOKENS: &str = "SELECT token_key, account_id, kind, created_at, expires_at, detail \
    FROM account_token WHERE account_id = ? AND kind = ? AND expires_at > ?";
const DELETE_TOKENS: &str = "DELETE FROM account_token WHERE account_id = ? AND kind = ?";
const DELETE_EXPIRED_TOKENS: &str = "DELETE FROM account_token WHERE expires_at <= ?";

const LIST_SETTINGS: &str = "SELECT `key`, value, updated_at, updated_by FROM setting \
    WHERE LEFT(`key`, CHAR_LENGTH(?)) = ? AND value <> '' ORDER BY `key`";
const PUT_SETTING: &str = "INSERT INTO setting (`key`, value, updated_at, updated_by) \
    VALUES (?, ?, ?, ?) ON DUPLICATE KEY UPDATE value = ?, \
    updated_at = GREATEST(updated_at + 1, ?), updated_by = ?";
const DELETE_SETTING: &str = "UPDATE setting SET value = '', updated_by = ?, \
    updated_at = GREATEST(updated_at + 1, ?) WHERE `key` = ? AND value <> ''";
const SETTING_STAMP: &str = "SELECT updated_at FROM setting WHERE `key` = ?";

const PLUGIN_KV_GET: &str =
    "SELECT `key`, value, version FROM plugin_kv WHERE plugin = ? AND `key` = ?";
const PLUGIN_KV_LIST: &str = "SELECT `key`, value, version FROM plugin_kv \
    WHERE plugin = ? AND LEFT(`key`, LENGTH(?)) = ? ORDER BY `key`";
const PLUGIN_KV_ROWS: &str = "SELECT COUNT(*) AS held FROM plugin_kv WHERE plugin = ?";
const PLUGIN_KV_INSERT: &str =
    "INSERT INTO plugin_kv (plugin, `key`, value, version) VALUES (?, ?, ?, ?)";
const PLUGIN_KV_LOCK: &str =
    "SELECT version FROM plugin_kv WHERE plugin = ? AND `key` = ? FOR UPDATE";
const PLUGIN_KV_UPDATE: &str =
    "UPDATE plugin_kv SET value = ?, version = ? WHERE plugin = ? AND `key` = ?";
const PLUGIN_KV_REMOVE: &str = "DELETE FROM plugin_kv WHERE plugin = ? AND `key` = ?";

const APPEND_AUDIT: &str = "INSERT INTO admin_audit \
    (at, caller, op, region, target_uid, outcome, line, canonical_line) \
    VALUES (?, ?, ?, ?, ?, ?, ?, ?)";
const LIST_AUDIT: &str = "SELECT id, at, caller, op, region, target_uid, outcome, line, \
    canonical_line \
    FROM admin_audit WHERE (? IS NULL OR at >= ?) AND (? IS NULL OR at <= ?) \
    AND (? IS NULL OR caller = ?) AND (? IS NULL OR target_uid = ?) \
    ORDER BY at DESC, id DESC LIMIT ?";
const DELETE_AUDIT_BEFORE: &str = "DELETE FROM admin_audit WHERE at < ?";

const UID_FOR_ACCOUNT: &str = "SELECT uid, account_id, banned_until, ban_reason, deleted_at, \
    purge_after FROM player_uid WHERE account_id = ?";
const UID_ROW: &str = "SELECT uid, account_id, banned_until, ban_reason, deleted_at, \
    purge_after FROM player_uid WHERE uid = ?";
/// `LAST_INSERT_ID(expr)` hands the new value back in the statement's own result.
const NEXT_UID: &str = "UPDATE player_uid_seq SET last_uid = LAST_INSERT_ID(last_uid + 1)";
const TOP_UID: &str = "SELECT MAX(uid) FROM player_uid";
const RAISE_UID_SEQ: &str = "UPDATE player_uid_seq SET last_uid = GREATEST(last_uid, ?)";
const INSERT_UID: &str = "INSERT INTO player_uid (uid, account_id, created_at) VALUES (?, ?, ?)";
const SET_UID_BAN: &str = "UPDATE player_uid SET banned_until = ?, ban_reason = ? WHERE uid = ?";
const MARK_PLAYER_DELETED: &str = "UPDATE player_uid SET deleted_at = ?, purge_after = ? \
    WHERE uid = ? AND deleted_at IS NULL";
// A purged player keeps `deleted_at` but loses `purge_after`, so it can't come back.
const REACTIVATE_PLAYER: &str = "UPDATE player_uid SET deleted_at = NULL, purge_after = NULL \
    WHERE uid = ? AND purge_after IS NOT NULL";
const PLAYER_UID_CREATED_AT: &str = "SELECT created_at FROM player_uid WHERE uid = ?";
const PLAYERS_DUE: &str =
    "SELECT uid FROM player_uid WHERE purge_after <= ? ORDER BY purge_after, uid";
const LIVE_TOP_SEQ: &str = "SELECT MAX(seq) AS top FROM offline_op WHERE uid = ?";
// Live ops go through the mark and TRIM_OFFLINE_OPS, so their seqs are never reissued.
const DELETE_PLAYER_DATA: [&str; 6] = [
    "DELETE FROM player WHERE uid = ?",
    "DELETE FROM block WHERE uid = ?",
    "DELETE FROM home WHERE uid = ?",
    "DELETE FROM offline_op_dead WHERE uid = ?",
    "DELETE FROM offline_op_trimmed_request WHERE uid = ?",
    "DELETE FROM gacha_record WHERE uid = ?",
];
const FINISH_PLAYER_PURGE: &str =
    "UPDATE player_uid SET purge_after = NULL WHERE uid = ? AND purge_after <= ?";

const LOAD_PLAYER: &str =
    "SELECT uid, data_version, nickname, level, `blob`, updated_at FROM player WHERE uid = ?";
const UPDATE_PLAYER: &str = "UPDATE player SET data_version = ?, nickname = ?, level = ?, \
    `blob` = ?, updated_at = ?, finished_res_collections = ? WHERE uid = ? AND data_version <= ?";
const INSERT_PLAYER: &str = "INSERT INTO player (data_version, nickname, level, `blob`, \
    updated_at, finished_res_collections, uid) VALUES (?, ?, ?, ?, ?, ?, ?)";
const PLAYER_VERSION: &str = "SELECT data_version FROM player WHERE uid = ?";
const PLAYER_FINISHED_RES_COLLECTIONS: &str =
    "SELECT finished_res_collections FROM player WHERE uid = ?";
const FIND_BY_NICKNAME: &str =
    "SELECT uid, nickname, level FROM player WHERE nickname = ? ORDER BY uid LIMIT ?";

const LOAD_BLOCKS: &str =
    "SELECT block_id, data_version, `blob` FROM block WHERE uid = ? ORDER BY block_id";
const BLOCK_VERSIONS: &str =
    "SELECT block_id, data_version FROM block WHERE uid = ? ORDER BY block_id";
const LOAD_BLOCKS_AFTER: &str = "SELECT block_id, data_version, `blob` FROM block \
    WHERE uid = ? AND block_id > ? ORDER BY block_id LIMIT ?";
const UPDATE_BLOCK: &str = "UPDATE block SET data_version = ?, `blob` = ?, updated_at = ? \
    WHERE uid = ? AND block_id = ? AND data_version <= ?";
const INSERT_BLOCK: &str = "INSERT INTO block \
    (data_version, `blob`, updated_at, uid, block_id) VALUES (?, ?, ?, ?, ?)";
const BLOCK_VERSION: &str = "SELECT data_version FROM block WHERE uid = ? AND block_id = ?";
const DELETE_BLOCK: &str = "DELETE FROM block WHERE uid = ? AND block_id = ?";

const LOAD_HOME: &str = "SELECT uid, data_version, `blob` FROM home WHERE uid = ?";
const UPDATE_HOME: &str = "UPDATE home SET data_version = ?, `blob` = ?, updated_at = ? \
    WHERE uid = ? AND data_version <= ?";
const INSERT_HOME: &str =
    "INSERT INTO home (data_version, `blob`, updated_at, uid) VALUES (?, ?, ?, ?)";
const HOME_VERSION: &str = "SELECT data_version FROM home WHERE uid = ?";

macro_rules! select_multi_blob {
    () => {
        "SELECT kind, owner, `key`, data_version, `blob` FROM multi_blob \
         WHERE kind = ? AND owner = ?"
    };
}

const LOAD_MULTI_BLOB: &str = concat!(select_multi_blob!(), " AND `key` = ?");
const LOAD_MULTI_BLOBS: &str = concat!(select_multi_blob!(), " ORDER BY `key`");
const UPDATE_MULTI_BLOB: &str = "UPDATE multi_blob SET data_version = ?, `blob` = ?, \
    updated_at = ? WHERE kind = ? AND owner = ? AND `key` = ? AND data_version = ?";
const INSERT_MULTI_BLOB: &str = "INSERT INTO multi_blob \
    (data_version, `blob`, updated_at, kind, owner, `key`) VALUES (?, ?, ?, ?, ?, ?)";
const MULTI_BLOB_VERSION: &str =
    "SELECT data_version FROM multi_blob WHERE kind = ? AND owner = ? AND `key` = ?";
const DELETE_MULTI_BLOB: &str =
    "DELETE FROM multi_blob WHERE kind = ? AND owner = ? AND `key` = ? AND data_version = ?";

// An exclusive lock on the mark row, even before the uid's first trim; appends queue on it.
const LOCK_TRIM_MARK: &str = "INSERT INTO offline_op_trimmed (uid, seq) VALUES (?, 0) \
    ON DUPLICATE KEY UPDATE seq = seq";
const TRIM_MARK: &str = "SELECT seq FROM offline_op_trimmed WHERE uid = ? FOR UPDATE";
const LIVE_QUEUE: &str = "SELECT COALESCE(MAX(seq), 0) AS live, COUNT(*) AS pending \
    FROM offline_op WHERE uid = ? FOR UPDATE";
const INSERT_OFFLINE_OP: &str = "INSERT INTO offline_op \
    (uid, seq, kind, payload, created_at, request_id) VALUES (?, ?, ?, ?, ?, ?)";
const LAST_ISSUED_OFFLINE_OP: &str = "SELECT GREATEST(COALESCE(MAX(seq), 0), \
    COALESCE((SELECT seq FROM offline_op_trimmed WHERE uid = ?), 0)) AS issued \
    FROM offline_op WHERE uid = ?";
const OFFLINE_OP_BY_REQUEST: &str = "SELECT seq FROM offline_op WHERE uid = ? AND request_id = ?";
const TRIMMED_OFFLINE_OP_BY_REQUEST: &str =
    "SELECT seq FROM offline_op_trimmed_request WHERE uid = ? AND request_id = ?";
const OFFLINE_OPS_AFTER: &str = "SELECT seq, kind, payload, created_at FROM offline_op \
    WHERE uid = ? AND seq > ? ORDER BY seq LIMIT ?";
const PARK_LIVE_OFFLINE_OP: &str = "INSERT INTO offline_op_dead \
    (uid, seq, kind, payload, reason, replay_request, created_at, parked_at) \
    SELECT uid, seq, kind, payload, ?, COALESCE(request_id, ?), created_at, ? FROM offline_op \
    WHERE uid = ? AND seq = ?";
const MARK_TRIMMED: &str = "INSERT INTO offline_op_trimmed (uid, seq) VALUES (?, ?) \
    ON DUPLICATE KEY UPDATE seq = GREATEST(seq, ?)";
// Copied before the delete, so a request id resent after its op was applied stays a duplicate.
const KEEP_TRIMMED_REQUESTS: &str = "INSERT INTO offline_op_trimmed_request \
    (uid, request_id, seq) SELECT uid, request_id, seq FROM offline_op \
    WHERE uid = ? AND seq <= ? AND request_id IS NOT NULL \
    ON DUPLICATE KEY UPDATE seq = offline_op_trimmed_request.seq";
// A parked row's request id is its replay request, which must queue again.
const FORGET_PARKED_REQUEST: &str =
    "DELETE FROM offline_op_trimmed_request WHERE uid = ? AND seq = ?";
// Capped at the mark, so an op appended since the mark keeps its seq and its row.
const TRIM_OFFLINE_OPS: &str = "DELETE FROM offline_op WHERE uid = ? AND seq <= ? \
    AND seq <= (SELECT seq FROM offline_op_trimmed WHERE uid = ?)";
const PARK_OFFLINE_OP: &str = "INSERT INTO offline_op_dead \
    (uid, seq, kind, payload, reason, replay_request, created_at, parked_at) \
    VALUES (?, ?, ?, ?, ?, ?, ?, ?)";
const DEAD_OFFLINE_OPS: &str = "SELECT uid, seq, kind, payload, reason, replay_request, \
    created_at, parked_at FROM offline_op_dead WHERE (? IS NULL OR uid = ?) \
    AND (uid > ? OR (uid = ? AND seq > ?)) ORDER BY uid, seq LIMIT ?";
const DELETE_DEAD_OFFLINE_OP: &str = "DELETE FROM offline_op_dead WHERE uid = ? AND seq = ?";

const APPEND_GACHA_RECORD: &str = "INSERT INTO gacha_record \
    (uid, gacha_type, seq, schedule_id, item_id, at) \
    SELECT ?, ?, COALESCE(MAX(seq), 0) + 1, ?, ?, ? FROM gacha_record \
    WHERE uid = ? AND gacha_type = ?";

type MySqlQuery<'q> = Query<'q, MySql, MySqlArguments>;

/// A versioned row's statements.
///
/// Both writes bind the shared columns first, the key after.
struct Versioned {
    table: &'static str,
    update: &'static str,
    insert: &'static str,
    version: &'static str,
}

const PLAYER: Versioned = Versioned {
    table: "player",
    update: UPDATE_PLAYER,
    insert: INSERT_PLAYER,
    version: PLAYER_VERSION,
};
const BLOCK: Versioned = Versioned {
    table: "block",
    update: UPDATE_BLOCK,
    insert: INSERT_BLOCK,
    version: BLOCK_VERSION,
};
const HOME: Versioned = Versioned {
    table: "home",
    update: UPDATE_HOME,
    insert: INSERT_HOME,
    version: HOME_VERSION,
};

pub struct MySqlStore {
    pool: Pool<MySql>,
}

impl MySqlStore {
    /// Migrates under a named lock, taken only when a migration is pending.
    pub(crate) async fn connect(config: &DatabaseConfig) -> Result<(Self, usize), DataError> {
        let pool = MySqlPoolOptions::new()
            .max_connections(config.pool_size(Backend::MySql))
            .acquire_timeout(config.acquire_timeout)
            .connect(&config.url)
            .await?;

        let mut connection = pool.acquire().await?;
        let mut applied = 0;
        // `migrate` reads the ledger again under the lock, so a racing dbgate's work isn't redone.
        if !is_current(&MIGRATOR, &mut *connection).await {
            let locked = sqlx::query_scalar::<_, Option<i64>>(MIGRATION_LOCK)
                .fetch_one(&mut *connection)
                .await?;
            // 0 after the 600 s wait, NULL on an error: migrating anyway races another dbgate.
            if locked != Some(1) {
                return Err(DataError::MySqlMigrationLock(locked));
            }

            applied = migrate(&MIGRATOR, &mut *connection).await?;

            sqlx::query(MIGRATION_UNLOCK)
                .execute(&mut *connection)
                .await?;
        }
        drop(connection);

        let store = Self { pool };
        store.migrate_command_grants(UnixMillis::now()).await?;

        Ok((store, applied))
    }

    /// Runs the command grant rewrite migration 0012 left pending, once.
    ///
    /// Deleting the pending row first claims it, so of several racing connects one rewrites.
    async fn migrate_command_grants(&self, now: UnixMillis) -> Result<(), DataError> {
        let mut step = self.pool.begin().await?;
        let claimed = sqlx::query(CLAIM_PENDING_STEP)
            .bind(COMMAND_GRANTS_STEP)
            .execute(&mut *step)
            .await?;
        if claimed.rows_affected() == 0 {
            return Ok(());
        }

        let accounts = sqlx::query(ACCOUNT_PERMISSIONS)
            .fetch_all(&mut *step)
            .await?;
        let mut changed = 0;
        for account in &accounts {
            let id: i64 = account.try_get("id")?;
            let stored: String = account.try_get("permissions")?;
            let Some(permissions) = migrated_grants(id, &stored) else {
                continue;
            };

            let updated = sqlx::query(REPLACE_PERMISSIONS)
                .bind(permissions)
                .bind(stored_millis(now))
                .bind(id)
                .bind(stored)
                .execute(&mut *step)
                .await?;
            match updated.rows_affected() {
                0 => warn_raced_grants(id),
                _ => changed += 1,
            }
        }

        step.commit().await?;
        log_command_grants(changed, accounts.len());

        Ok(())
    }

    pub async fn close(&self) {
        self.pool.close().await;
    }

    pub async fn create_account(
        &self,
        new: &NewAccount,
        now: UnixMillis,
    ) -> Result<AccountRow, DataError> {
        let username = new.username.to_lowercase();
        let email = new.email.as_deref().map(str::to_lowercase);
        let mut attempts = 1;
        let created = loop {
            let created = sqlx::query(CREATE_ACCOUNT)
                .bind(username.as_str())
                .bind(email.as_deref())
                .bind(new.password_hash.as_str())
                .bind(new.permissions.to_db_string())
                .bind(i64::from(new.username_chosen))
                .bind(stored_millis(now))
                .bind(stored_millis(now))
                .execute(&self.pool)
                .await;
            // Racing creates deadlock on the `account_name` keys; the rerun sees who won.
            match created {
                Err(error) if is_deadlock(&error) && attempts < INSERT_ATTEMPTS => attempts += 1,
                created => break created,
            }
        };

        let id = match created {
            Ok(created) => created.last_insert_id(),
            Err(error) if is_unique_violation(&error) => {
                return Err(self.taken(None, username, email).await);
            }
            Err(error) => return Err(error.into()),
        };

        let id = AccountId(read_u32("account", id, "id", stored_u64(id))?);
        let row = self.account_by_id(id).await?;

        Ok(row.expect("the account row inserted above"))
    }

    pub async fn account_by_id(&self, id: AccountId) -> Result<Option<AccountRow>, DataError> {
        let row = sqlx::query(ACCOUNT_BY_ID)
            .bind(i64::from(id.0))
            .fetch_optional(&self.pool)
            .await?;
        row.as_ref().map(account_row).transpose()
    }

    pub async fn accounts_by_ids(&self, ids: &[AccountId]) -> Result<Vec<AccountRow>, DataError> {
        let slots = vec!["?"; ids.len()].join(", ");
        let query = format!(
            "SELECT {} FROM account WHERE id IN ({slots})",
            account_columns!()
        );
        let mut select = sqlx::query(AssertSqlSafe(query));
        for id in ids {
            select = select.bind(i64::from(id.0));
        }

        let rows = select.fetch_all(&self.pool).await?;
        rows.iter().map(account_row).collect()
    }

    pub async fn account_by_username(&self, name: &str) -> Result<Option<AccountRow>, DataError> {
        let row = sqlx::query(ACCOUNT_BY_USERNAME)
            .bind(name.to_lowercase())
            .fetch_optional(&self.pool)
            .await?;
        row.as_ref().map(account_row).transpose()
    }

    pub async fn account_by_email(&self, email: &str) -> Result<Option<AccountRow>, DataError> {
        let row = sqlx::query(ACCOUNT_BY_EMAIL)
            .bind(email.to_lowercase())
            .fetch_optional(&self.pool)
            .await?;
        row.as_ref().map(account_row).transpose()
    }

    pub async fn update_account(&self, row: &AccountRow, now: UnixMillis) -> Result<(), DataError> {
        let username = row.username.to_lowercase();
        let email = row.email.as_deref().map(str::to_lowercase);
        let mut attempts = 1;
        let updated = loop {
            let updated = sqlx::query(UPDATE_ACCOUNT)
                .bind(username.as_str())
                .bind(email.as_deref())
                .bind(row.password_hash.as_str())
                .bind(row.permissions.to_db_string())
                .bind(stored_millis(row.password_changed_at))
                .bind(row.country.as_str())
                .bind(stored_millis(now))
                .bind(i64::from(row.id.0))
                .execute(&self.pool)
                .await;
            match updated {
                Err(error) if is_deadlock(&error) && attempts < INSERT_ATTEMPTS => attempts += 1,
                updated => break updated,
            }
        };

        match updated {
            Ok(_) => Ok(()),
            Err(error) if is_unique_violation(&error) => {
                Err(self.taken(Some(row.id), username, email).await)
            }
            Err(error) => Err(error.into()),
        }
    }

    pub async fn set_account_permissions(
        &self,
        account: AccountId,
        permissions: &PermissionSet,
        now: UnixMillis,
    ) -> Result<Option<AccountRow>, DataError> {
        let updated = sqlx::query(SET_ACCOUNT_PERMISSIONS)
            .bind(permissions.to_db_string())
            .bind(stored_millis(now))
            .bind(i64::from(account.0))
            .execute(&self.pool)
            .await?;
        if updated.rows_affected() == 0 {
            return Ok(None);
        }

        self.account_by_id(account).await
    }

    /// `rows_affected` counts matched rows: sqlx connects with `CLIENT_FOUND_ROWS`.
    pub async fn set_account_country(
        &self,
        account: AccountId,
        country: &str,
        now: UnixMillis,
    ) -> Result<bool, DataError> {
        let updated = sqlx::query(SET_ACCOUNT_COUNTRY)
            .bind(country)
            .bind(stored_millis(now))
            .bind(i64::from(account.0))
            .execute(&self.pool)
            .await?;
        Ok(updated.rows_affected() > 0)
    }

    /// Which name a failed write hit.
    ///
    /// MySQL names only the key, not whose name it is.
    async fn taken(
        &self,
        own: Option<AccountId>,
        username: String,
        email: Option<String>,
    ) -> DataError {
        // `account_name` also refuses a username that is another account's email.
        for holder in [
            self.account_by_username(&username).await,
            self.account_by_email(&username).await,
        ] {
            match holder {
                Ok(Some(holder)) if Some(holder.id) != own => {
                    return DataError::UsernameTaken(username);
                }
                Ok(_) => {}
                Err(error) => return error,
            }
        }
        DataError::EmailTaken(email.unwrap_or_default())
    }

    pub async fn set_account_ban(
        &self,
        account: AccountId,
        until: Option<UnixMillis>,
        reason: &str,
        now: UnixMillis,
    ) -> Result<(), DataError> {
        sqlx::query(SET_ACCOUNT_BAN)
            .bind(until.map(stored_millis))
            .bind(until.map(|_| reason))
            .bind(stored_millis(now))
            .bind(i64::from(account.0))
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn mark_account_deleted(
        &self,
        account: AccountId,
        now: UnixMillis,
        purge_after: UnixMillis,
        stamp: UnixMillis,
    ) -> Result<(), DataError> {
        sqlx::query(MARK_ACCOUNT_DELETED)
            .bind(stored_millis(now))
            .bind(stored_millis(purge_after))
            .bind(stored_millis(stamp))
            .bind(i64::from(account.0))
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn reactivate_account(
        &self,
        account: AccountId,
        now: UnixMillis,
    ) -> Result<bool, DataError> {
        let updated = sqlx::query(REACTIVATE_ACCOUNT)
            .bind(stored_millis(now))
            .bind(i64::from(account.0))
            .execute(&self.pool)
            .await?;
        Ok(updated.rows_affected() > 0)
    }

    pub async fn purge_due(&self, now: UnixMillis) -> Result<Vec<AccountId>, DataError> {
        let due = sqlx::query(ACCOUNTS_DUE)
            .bind(stored_millis(now))
            .fetch_all(&self.pool)
            .await?;

        let mut purged = Vec::with_capacity(due.len());
        for row in &due {
            let id: i64 = row.try_get(0)?;
            // Account first, so a reactivation since the select keeps its tokens; strays expire.
            let deleted = sqlx::query(DELETE_DUE_ACCOUNT)
                .bind(id)
                .bind(stored_millis(now))
                .execute(&self.pool)
                .await?;
            if deleted.rows_affected() == 0 {
                continue;
            }

            sqlx::query(DELETE_ACCOUNT_TOKENS)
                .bind(id)
                .execute(&self.pool)
                .await?;
            sqlx::query(DELETE_ACCOUNT_IDENTITIES)
                .bind(id)
                .execute(&self.pool)
                .await?;
            purged.push(AccountId(read_u32("account", id, "id", id)?));
        }

        Ok(purged)
    }

    pub async fn insert_token(&self, row: &TokenRow) -> Result<(), DataError> {
        sqlx::query(INSERT_TOKEN)
            .bind(row.token_key.as_str())
            .bind(i64::from(row.account_id.0))
            .bind(i64::from(row.kind as u8))
            .bind(stored_millis(row.created_at))
            .bind(stored_millis(row.expires_at))
            .bind(row.detail.as_deref())
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn token(&self, kind: TokenKind, key: &str) -> Result<Option<TokenRow>, DataError> {
        let row = sqlx::query(TOKEN)
            .bind(key)
            .bind(i64::from(kind as u8))
            .fetch_optional(&self.pool)
            .await?;
        row.as_ref().map(|row| token_row(row, key)).transpose()
    }

    /// No `RETURNING`: the row is read first, and only the delete that removed it hands it out.
    pub async fn take_token(
        &self,
        kind: TokenKind,
        key: &str,
    ) -> Result<Option<TokenRow>, DataError> {
        let Some(row) = self.token(kind, key).await? else {
            return Ok(None);
        };

        let deleted = sqlx::query(DELETE_TOKEN)
            .bind(key)
            .bind(i64::from(kind as u8))
            .execute(&self.pool)
            .await?;

        Ok((deleted.rows_affected() > 0).then_some(row))
    }

    pub async fn set_account_password(
        &self,
        account: AccountId,
        password_hash: &str,
        now: UnixMillis,
    ) -> Result<bool, DataError> {
        let updated = sqlx::query(SET_ACCOUNT_PASSWORD)
            .bind(password_hash)
            .bind(stored_millis(now))
            .bind(stored_millis(now))
            .bind(i64::from(account.0))
            .execute(&self.pool)
            .await?;
        Ok(updated.rows_affected() > 0)
    }

    pub async fn set_account_username(
        &self,
        account: AccountId,
        username: &str,
        now: UnixMillis,
    ) -> Result<Option<AccountRow>, DataError> {
        let username = username.to_lowercase();
        let mut attempts = 1;
        let updated = loop {
            let updated = sqlx::query(SET_ACCOUNT_USERNAME)
                .bind(username.as_str())
                .bind(stored_millis(now))
                .bind(i64::from(account.0))
                .execute(&self.pool)
                .await;
            match updated {
                Err(error) if is_deadlock(&error) && attempts < INSERT_ATTEMPTS => attempts += 1,
                updated => break updated,
            }
        };

        match updated {
            Ok(_) => self.account_by_id(account).await,
            Err(error) if is_unique_violation(&error) => {
                Err(self.taken(Some(account), username, None).await)
            }
            Err(error) => Err(error.into()),
        }
    }

    pub async fn set_account_email(
        &self,
        account: AccountId,
        email: Option<&str>,
        verified_at: Option<UnixMillis>,
        now: UnixMillis,
    ) -> Result<bool, DataError> {
        let email = email.map(str::to_lowercase);
        let mut attempts = 1;
        let updated = loop {
            let updated = sqlx::query(SET_ACCOUNT_EMAIL)
                .bind(email.as_deref())
                .bind(verified_at.map(stored_millis))
                .bind(stored_millis(now))
                .bind(i64::from(account.0))
                .execute(&self.pool)
                .await;
            match updated {
                Err(error) if is_deadlock(&error) && attempts < INSERT_ATTEMPTS => attempts += 1,
                updated => break updated,
            }
        };

        match updated {
            Ok(updated) => Ok(updated.rows_affected() > 0),
            Err(error) if is_unique_violation(&error) => {
                Err(DataError::EmailTaken(email.unwrap_or_default()))
            }
            Err(error) => Err(error.into()),
        }
    }

    pub async fn insert_api_key(&self, row: &ApiKeyRow) -> Result<(), DataError> {
        let inserted = sqlx::query(INSERT_API_KEY)
            .bind(row.name.as_str())
            .bind(row.key_hash.as_str())
            .bind(stored_millis(row.created_at))
            .bind(row.created_by.as_str())
            .execute(&self.pool)
            .await;

        match inserted {
            Ok(_) => Ok(()),
            Err(error) if is_unique_violation(&error) => {
                Err(DataError::ApiKeyTaken(row.name.clone()))
            }
            Err(error) => Err(error.into()),
        }
    }

    pub async fn api_key_by_hash(&self, key_hash: &str) -> Result<Option<ApiKeyRow>, DataError> {
        let row = sqlx::query(API_KEY_BY_HASH)
            .bind(key_hash)
            .fetch_optional(&self.pool)
            .await?;
        row.as_ref().map(api_key_row).transpose()
    }

    pub async fn list_api_keys(&self) -> Result<Vec<ApiKeyRow>, DataError> {
        let rows = sqlx::query(LIST_API_KEYS).fetch_all(&self.pool).await?;
        rows.iter().map(api_key_row).collect()
    }

    pub async fn delete_api_key(&self, name: &str) -> Result<bool, DataError> {
        let deleted = sqlx::query(DELETE_API_KEY)
            .bind(name)
            .execute(&self.pool)
            .await?;
        Ok(deleted.rows_affected() > 0)
    }

    pub async fn link_identity(&self, row: &IdentityRow) -> Result<(), DataError> {
        let inserted = sqlx::query(LINK_IDENTITY)
            .bind(row.provider.as_str())
            .bind(row.subject.as_str())
            .bind(i64::from(row.account_id.0))
            .bind(stored_millis(row.created_at))
            .execute(&self.pool)
            .await;

        match inserted {
            Ok(_) => Ok(()),
            Err(error) if is_unique_violation(&error) => Err(DataError::IdentityTaken {
                provider: row.provider.clone(),
                subject: row.subject.clone(),
            }),
            Err(error) => Err(error.into()),
        }
    }

    pub async fn identity(
        &self,
        provider: &str,
        subject: &str,
    ) -> Result<Option<IdentityRow>, DataError> {
        let row = sqlx::query(IDENTITY)
            .bind(provider)
            .bind(subject)
            .fetch_optional(&self.pool)
            .await?;
        row.as_ref().map(identity_row).transpose()
    }

    pub async fn identities(&self, account: AccountId) -> Result<Vec<IdentityRow>, DataError> {
        let rows = sqlx::query(IDENTITIES)
            .bind(i64::from(account.0))
            .fetch_all(&self.pool)
            .await?;
        rows.iter().map(identity_row).collect()
    }

    pub async fn unlink_identity(
        &self,
        account: AccountId,
        provider: &str,
        subject: &str,
    ) -> Result<bool, DataError> {
        let deleted = sqlx::query(UNLINK_IDENTITY)
            .bind(i64::from(account.0))
            .bind(provider)
            .bind(subject)
            .execute(&self.pool)
            .await?;
        Ok(deleted.rows_affected() > 0)
    }

    pub async fn delete_tokens(
        &self,
        account: AccountId,
        kind: TokenKind,
    ) -> Result<u64, DataError> {
        let deleted = sqlx::query(DELETE_TOKENS)
            .bind(i64::from(account.0))
            .bind(i64::from(kind as u8))
            .execute(&self.pool)
            .await?;
        Ok(deleted.rows_affected())
    }

    pub async fn live_tokens(
        &self,
        account: AccountId,
        kind: TokenKind,
        now: UnixMillis,
    ) -> Result<Vec<TokenRow>, DataError> {
        let rows = sqlx::query(LIVE_TOKENS)
            .bind(i64::from(account.0))
            .bind(i64::from(kind as u8))
            .bind(stored_millis(now))
            .fetch_all(&self.pool)
            .await?;
        let key = account.to_string();
        rows.iter().map(|row| token_row(row, &key)).collect()
    }

    pub async fn delete_expired_tokens(&self, now: UnixMillis) -> Result<u64, DataError> {
        let deleted = sqlx::query(DELETE_EXPIRED_TOKENS)
            .bind(stored_millis(now))
            .execute(&self.pool)
            .await?;
        Ok(deleted.rows_affected())
    }

    /// Each matching account is its own guarded update, so a racing change keeps its value.
    pub async fn replace_account_permissions(
        &self,
        from: &str,
        to: &str,
        now: UnixMillis,
    ) -> Result<Vec<AccountRow>, DataError> {
        let matching = sqlx::query(ACCOUNTS_WITH_PERMISSIONS)
            .bind(from)
            .fetch_all(&self.pool)
            .await?;

        let mut changed = Vec::with_capacity(matching.len());
        for row in &matching {
            let id: i64 = row.try_get(0)?;
            let updated = sqlx::query(REPLACE_PERMISSIONS)
                .bind(to)
                .bind(stored_millis(now))
                .bind(id)
                .bind(from)
                .execute(&self.pool)
                .await?;
            if updated.rows_affected() == 0 {
                continue;
            }

            let id = AccountId(read_u32("account", id, "id", id)?);
            changed.extend(self.account_by_id(id).await?);
        }

        Ok(changed)
    }

    pub async fn list_settings(&self, prefix: &str) -> Result<Vec<SettingRow>, DataError> {
        let rows = sqlx::query(LIST_SETTINGS)
            .bind(prefix)
            .bind(prefix)
            .fetch_all(&self.pool)
            .await?;

        let mut settings = Vec::with_capacity(rows.len());
        for row in &rows {
            let key: String = row.try_get("key")?;
            let columns = Columns::new(row, "setting", &key);
            settings.push(SettingRow {
                value: columns.text("value")?,
                updated_at: columns.millis("updated_at")?,
                updated_by: columns.text("updated_by")?,
                key,
            });
        }

        Ok(settings)
    }

    pub async fn put_setting(&self, row: &SettingRow) -> Result<UnixMillis, DataError> {
        let mut put = self.pool.begin().await?;
        sqlx::query(PUT_SETTING)
            .bind(row.key.as_str())
            .bind(row.value.as_str())
            .bind(stored_millis(row.updated_at))
            .bind(row.updated_by.as_str())
            .bind(row.value.as_str())
            .bind(stored_millis(row.updated_at))
            .bind(row.updated_by.as_str())
            .execute(&mut *put)
            .await?;

        let stamp = setting_stamp(&mut put, &row.key).await?;

        put.commit().await?;

        Ok(stamp)
    }

    pub async fn delete_setting(
        &self,
        key: &str,
        by: &str,
        now: UnixMillis,
    ) -> Result<Option<UnixMillis>, DataError> {
        let mut delete = self.pool.begin().await?;
        let deleted = sqlx::query(DELETE_SETTING)
            .bind(by)
            .bind(stored_millis(now))
            .bind(key)
            .execute(&mut *delete)
            .await?;
        if deleted.rows_affected() == 0 {
            return Ok(None);
        }

        let stamp = setting_stamp(&mut delete, key).await?;

        delete.commit().await?;

        Ok(Some(stamp))
    }

    pub async fn append_audit(&self, row: &AuditRow) -> Result<u64, DataError> {
        let appended = sqlx::query(APPEND_AUDIT)
            .bind(stored_millis(row.at))
            .bind(row.caller.as_str())
            .bind(row.op.as_str())
            .bind(row.region.as_str())
            .bind(row.target_uid.map(|uid| i64::from(uid.0)))
            .bind(row.outcome.as_str())
            .bind(row.line.as_str())
            .bind(row.canonical_line.as_str())
            .execute(&self.pool)
            .await?;
        Ok(appended.last_insert_id())
    }

    pub async fn list_audit(&self, filter: &AuditFilter) -> Result<Vec<AuditRow>, DataError> {
        let since = filter.since.map(stored_millis);
        let until = filter.until.map(stored_millis);
        let caller = filter.caller.as_deref();
        let target = filter.target_uid.map(|uid| i64::from(uid.0));
        let rows = sqlx::query(LIST_AUDIT)
            .bind(since)
            .bind(since)
            .bind(until)
            .bind(until)
            .bind(caller)
            .bind(caller)
            .bind(target)
            .bind(target)
            .bind(i64::from(filter.limit))
            .fetch_all(&self.pool)
            .await?;

        let mut audit = Vec::with_capacity(rows.len());
        for row in &rows {
            let id: i64 = row.try_get("id")?;
            let columns = Columns::new(row, "admin_audit", id);
            audit.push(AuditRow {
                id: columns.u64("id")?,
                at: columns.millis("at")?,
                caller: columns.text("caller")?,
                op: columns.text("op")?,
                region: columns.text("region")?,
                target_uid: columns.opt_u32("target_uid")?.map(Uid),
                outcome: columns.text("outcome")?,
                line: columns.opt_text("line")?.unwrap_or_default(),
                canonical_line: columns.opt_text("canonical_line")?.unwrap_or_default(),
            });
        }

        Ok(audit)
    }

    pub async fn delete_audit_before(&self, at: UnixMillis) -> Result<u64, DataError> {
        let deleted = sqlx::query(DELETE_AUDIT_BEFORE)
            .bind(stored_millis(at))
            .execute(&self.pool)
            .await?;
        Ok(deleted.rows_affected())
    }

    pub async fn uid_for_account(&self, account: AccountId) -> Result<Option<UidRow>, DataError> {
        let row = sqlx::query(UID_FOR_ACCOUNT)
            .bind(i64::from(account.0))
            .fetch_optional(&self.pool)
            .await?;
        row.map(|row| uid_row(&row, format!("for account {account}")))
            .transpose()
    }

    pub async fn uid_row(&self, uid: Uid) -> Result<Option<UidRow>, DataError> {
        let row = sqlx::query(UID_ROW)
            .bind(i64::from(uid.0))
            .fetch_optional(&self.pool)
            .await?;
        row.map(|row| uid_row(&row, uid)).transpose()
    }

    pub async fn player_uid_exists(&self, uid: Uid) -> Result<bool, DataError> {
        Ok(self.uid_created_at(uid).await?.is_some())
    }

    pub async fn uid_created_at(&self, uid: Uid) -> Result<Option<UnixMillis>, DataError> {
        let row = sqlx::query(PLAYER_UID_CREATED_AT)
            .bind(i64::from(uid.0))
            .fetch_optional(&self.pool)
            .await?;
        row.map(|row| Columns::new(&row, "player_uid", uid).millis("created_at"))
            .transpose()
    }

    pub async fn allocate_uid(
        &self,
        account: AccountId,
        first: Uid,
        now: UnixMillis,
    ) -> Result<Uid, DataError> {
        for _ in 0..INSERT_ATTEMPTS {
            if let Some(existing) = self.uid_for_account(account).await? {
                return Ok(existing.uid);
            }

            let next = sqlx::query(NEXT_UID)
                .execute(&self.pool)
                .await?
                .last_insert_id();
            if next < u64::from(first.0) {
                self.raise_uid_seq(first).await?;
                continue;
            }

            let Ok(uid) = u32::try_from(next) else {
                return Err(DataError::UidRangeExhausted(first));
            };

            let inserted = sqlx::query(INSERT_UID)
                .bind(i64::from(uid))
                .bind(i64::from(account.0))
                .bind(stored_millis(now))
                .execute(&self.pool)
                .await;
            match inserted {
                Ok(_) => return Ok(Uid(uid)),
                // Either another dbgate gave this account a uid, or an older one took this uid.
                Err(error) if is_lost_race(&error) => self.raise_uid_seq(first).await?,
                Err(error) => return Err(error.into()),
            }
        }

        Err(DataError::UidAllocationFailed(account))
    }

    /// Moves the uid sequence up to the highest stored uid, or to just below `first`.
    async fn raise_uid_seq(&self, first: Uid) -> Result<(), DataError> {
        let top: Option<i64> = sqlx::query(TOP_UID)
            .fetch_one(&self.pool)
            .await?
            .try_get(0)?;
        let target = top.unwrap_or(0).max(i64::from(first.0) - 1);

        sqlx::query(RAISE_UID_SEQ)
            .bind(target)
            .execute(&self.pool)
            .await?;

        Ok(())
    }

    pub async fn set_uid_ban(
        &self,
        uid: Uid,
        until: Option<UnixMillis>,
        reason: &str,
    ) -> Result<(), DataError> {
        sqlx::query(SET_UID_BAN)
            .bind(until.map(stored_millis))
            .bind(until.map(|_| reason))
            .bind(i64::from(uid.0))
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn mark_player_deleted(
        &self,
        uid: Uid,
        now: UnixMillis,
        purge_after: UnixMillis,
    ) -> Result<(), DataError> {
        sqlx::query(MARK_PLAYER_DELETED)
            .bind(stored_millis(now))
            .bind(stored_millis(purge_after))
            .bind(i64::from(uid.0))
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn reactivate_player(&self, uid: Uid) -> Result<bool, DataError> {
        let updated = sqlx::query(REACTIVATE_PLAYER)
            .bind(i64::from(uid.0))
            .execute(&self.pool)
            .await?;
        Ok(updated.rows_affected() > 0)
    }

    pub async fn purge_due_players(&self, now: UnixMillis) -> Result<Vec<Uid>, DataError> {
        let due = sqlx::query(PLAYERS_DUE)
            .bind(stored_millis(now))
            .fetch_all(&self.pool)
            .await?;

        let mut purged = Vec::with_capacity(due.len());
        for row in &due {
            let uid: i64 = row.try_get(0)?;
            // Due rows come oldest first: one uid that always fails would block every later one.
            match self.purge_player(uid, now).await {
                Ok(true) => purged.push(Uid(read_u32("player_uid", uid, "uid", uid)?)),
                Ok(false) => {}
                Err(error) => warn!("purge of uid {uid} failed, retried next run: {error}"),
            }
        }

        Ok(purged)
    }

    /// The mark comes from a read, then an upsert: MySQL refuses a trigger on a table read too.
    async fn purge_player(&self, uid: i64, now: UnixMillis) -> Result<bool, DataError> {
        let mut purge = self.pool.begin().await?;
        let top: Option<i64> = sqlx::query(LIVE_TOP_SEQ)
            .bind(uid)
            .fetch_one(&mut *purge)
            .await?
            .try_get("top")?;
        if let Some(top) = top {
            sqlx::query(MARK_TRIMMED)
                .bind(uid)
                .bind(top)
                .bind(top)
                .execute(&mut *purge)
                .await?;
        }

        sqlx::query(TRIM_OFFLINE_OPS)
            .bind(uid)
            .bind(i64::MAX)
            .bind(uid)
            .execute(&mut *purge)
            .await?;
        for statement in DELETE_PLAYER_DATA {
            sqlx::query(statement)
                .bind(uid)
                .execute(&mut *purge)
                .await?;
        }

        let finished = sqlx::query(FINISH_PLAYER_PURGE)
            .bind(uid)
            .bind(stored_millis(now))
            .execute(&mut *purge)
            .await?;
        // A reactivate or another instance's purge got there first: undo every delete.
        if finished.rows_affected() == 0 {
            purge.rollback().await?;
            return Ok(false);
        }

        purge.commit().await?;

        Ok(true)
    }

    pub async fn load_player(&self, uid: Uid) -> Result<Option<PlayerRecord>, DataError> {
        let row = sqlx::query(LOAD_PLAYER)
            .bind(i64::from(uid.0))
            .fetch_optional(&self.pool)
            .await?;
        let Some(row) = row else {
            return Ok(None);
        };

        let columns = Columns::new(&row, "player", uid);

        Ok(Some(PlayerRecord {
            uid: Uid(columns.u32("uid")?),
            data_version: DataVersion(columns.u32("data_version")?),
            summary: PlayerSummary {
                nickname: columns.text("nickname")?,
                level: columns.u32("level")?,
            },
            blob: SealedBlob::from_stored(columns.bytes("blob")?),
            updated_at: columns.millis("updated_at")?,
        }))
    }

    pub async fn player_finished_res_collections(&self, uid: Uid) -> Result<Vec<u32>, DataError> {
        let row = sqlx::query(PLAYER_FINISHED_RES_COLLECTIONS)
            .bind(i64::from(uid.0))
            .fetch_optional(&self.pool)
            .await?;
        let Some(row) = row else {
            return Ok(Vec::new());
        };

        Columns::new(&row, "player", uid).ids("finished_res_collections")
    }

    pub async fn save_player(
        &self,
        write: &PlayerWrite,
        now: UnixMillis,
    ) -> Result<SaveOutcome, DataError> {
        let fields = binder(|query| {
            query
                .bind(i64::from(write.data_version.0))
                .bind(write.summary.nickname.as_str())
                .bind(i64::from(write.summary.level))
                .bind(write.blob.as_bytes())
                .bind(stored_millis(now))
                .bind(stored_ids(&write.finished_res_collections))
        });
        let key = binder(|query| query.bind(i64::from(write.uid.0)));

        self.save_versioned(&PLAYER, write.data_version, fields, key, write.uid)
            .await
    }

    /// Update, else insert.
    ///
    /// A duplicate key reads the row the update refused.
    async fn save_versioned<'q>(
        &self,
        statements: &Versioned,
        version: DataVersion,
        fields: impl Fn(MySqlQuery<'q>) -> MySqlQuery<'q>,
        key: impl Fn(MySqlQuery<'q>) -> MySqlQuery<'q>,
        label: impl Display,
    ) -> Result<SaveOutcome, DataError> {
        let mut lost = None;
        for _ in 0..INSERT_ATTEMPTS {
            let update = key(fields(sqlx::query(statements.update)));
            let updated = update
                .bind(i64::from(version.0))
                .execute(&self.pool)
                .await?;
            if updated.rows_affected() > 0 {
                return Ok(SaveOutcome::Written);
            }

            let insert = key(fields(sqlx::query(statements.insert)));
            match insert.execute(&self.pool).await {
                Ok(_) => return Ok(SaveOutcome::Written),
                Err(error) if is_unique_violation(&error) => lost = Some(error),
                Err(error) => return Err(error.into()),
            }

            let stored = key(sqlx::query(statements.version))
                .fetch_optional(&self.pool)
                .await?;
            if let Some(stored) = stored {
                let stored = Columns::new(&stored, statements.table, &label).u32("data_version")?;
                if DataVersion(stored) > version {
                    return Ok(SaveOutcome::Stale { stored: DataVersion(stored) });
                }
            }
        }

        Err(lost.expect("the loop ran at least once").into())
    }

    pub async fn load_blocks(&self, uid: Uid) -> Result<Vec<BlockRecord>, DataError> {
        let rows = sqlx::query(LOAD_BLOCKS)
            .bind(i64::from(uid.0))
            .fetch_all(&self.pool)
            .await?;
        rows.iter().map(|row| block_record(row, uid)).collect()
    }

    pub async fn block_versions(&self, uid: Uid) -> Result<Vec<(BlockId, DataVersion)>, DataError> {
        let rows = sqlx::query(BLOCK_VERSIONS)
            .bind(i64::from(uid.0))
            .fetch_all(&self.pool)
            .await?;
        rows.iter().map(|row| block_version(row, uid)).collect()
    }

    pub async fn load_blocks_after(
        &self,
        uid: Uid,
        after: BlockId,
        limit: u32,
    ) -> Result<Vec<BlockRecord>, DataError> {
        let rows = sqlx::query(LOAD_BLOCKS_AFTER)
            .bind(i64::from(uid.0))
            .bind(i64::from(after.0))
            .bind(i64::from(limit))
            .fetch_all(&self.pool)
            .await?;
        rows.iter().map(|row| block_record(row, uid)).collect()
    }

    pub async fn save_blocks(
        &self,
        uid: Uid,
        writes: &[BlockWrite],
        now: UnixMillis,
    ) -> Result<Vec<(BlockId, SaveOutcome)>, DataError> {
        let mut outcomes = Vec::with_capacity(writes.len());
        for write in writes {
            let fields = binder(|query| {
                query
                    .bind(i64::from(write.data_version.0))
                    .bind(write.blob.as_bytes())
                    .bind(stored_millis(now))
            });

            let key = binder(|query| {
                query
                    .bind(i64::from(uid.0))
                    .bind(i64::from(write.block_id.0))
            });

            let outcome = self
                .save_versioned(&BLOCK, write.data_version, fields, key, uid)
                .await?;
            outcomes.push((write.block_id, outcome));
        }

        Ok(outcomes)
    }

    pub async fn delete_blocks(&self, uid: Uid, ids: &[BlockId]) -> Result<u64, DataError> {
        let mut deleted = 0;
        for id in ids {
            let removed = sqlx::query(DELETE_BLOCK)
                .bind(i64::from(uid.0))
                .bind(i64::from(id.0))
                .execute(&self.pool)
                .await?;
            deleted += removed.rows_affected();
        }

        Ok(deleted)
    }

    pub async fn load_home(&self, uid: Uid) -> Result<Option<HomeRecord>, DataError> {
        let row = sqlx::query(LOAD_HOME)
            .bind(i64::from(uid.0))
            .fetch_optional(&self.pool)
            .await?;
        let Some(row) = row else {
            return Ok(None);
        };

        let columns = Columns::new(&row, "home", uid);

        Ok(Some(HomeRecord {
            uid: Uid(columns.u32("uid")?),
            data_version: DataVersion(columns.u32("data_version")?),
            blob: SealedBlob::from_stored(columns.bytes("blob")?),
        }))
    }

    pub async fn save_home(
        &self,
        write: &HomeWrite,
        now: UnixMillis,
    ) -> Result<SaveOutcome, DataError> {
        let fields = binder(|query| {
            query
                .bind(i64::from(write.data_version.0))
                .bind(write.blob.as_bytes())
                .bind(stored_millis(now))
        });
        let key = binder(|query| query.bind(i64::from(write.uid.0)));

        self.save_versioned(&HOME, write.data_version, fields, key, write.uid)
            .await
    }

    pub async fn load_multi_blob(
        &self,
        key: MultiBlobKey,
    ) -> Result<Option<MultiBlobRecord>, DataError> {
        let row = sqlx::query(LOAD_MULTI_BLOB)
            .bind(i64::from(key.kind))
            .bind(i64::from(key.owner))
            .bind(i64::from(key.key))
            .fetch_optional(&self.pool)
            .await?;
        row.map(|row| multi_blob_record(&row)).transpose()
    }

    pub async fn load_multi_blobs(
        &self,
        kind: u16,
        owner: u32,
        keys: &[u32],
    ) -> Result<Vec<MultiBlobRecord>, DataError> {
        if keys.is_empty() {
            let rows = sqlx::query(LOAD_MULTI_BLOBS)
                .bind(i64::from(kind))
                .bind(i64::from(owner))
                .fetch_all(&self.pool)
                .await?;
            return rows.iter().map(multi_blob_record).collect();
        }

        let mut keys = keys.to_vec();
        keys.sort_unstable();
        keys.dedup();

        let mut records = Vec::with_capacity(keys.len());
        for key in keys {
            let found = self
                .load_multi_blob(MultiBlobKey { kind, owner, key })
                .await?;
            records.extend(found);
        }

        Ok(records)
    }

    pub async fn update_multi_blob(
        &self,
        record: &MultiBlobRecord,
        expected: DataVersion,
        now: UnixMillis,
    ) -> Result<bool, DataError> {
        let key = record.key;
        let updated = sqlx::query(UPDATE_MULTI_BLOB)
            .bind(i64::from(record.data_version.0))
            .bind(record.blob.as_slice())
            .bind(stored_millis(now))
            .bind(i64::from(key.kind))
            .bind(i64::from(key.owner))
            .bind(i64::from(key.key))
            .bind(i64::from(expected.0))
            .execute(&self.pool)
            .await?;
        Ok(updated.rows_affected() > 0)
    }

    pub async fn create_multi_blob(
        &self,
        record: &MultiBlobRecord,
        now: UnixMillis,
    ) -> Result<SaveOutcome, DataError> {
        let key = record.key;
        let inserted = sqlx::query(INSERT_MULTI_BLOB)
            .bind(i64::from(record.data_version.0))
            .bind(record.blob.as_slice())
            .bind(stored_millis(now))
            .bind(i64::from(key.kind))
            .bind(i64::from(key.owner))
            .bind(i64::from(key.key))
            .execute(&self.pool)
            .await;
        let taken = match inserted {
            Ok(_) => return Ok(SaveOutcome::Written),
            Err(error) if is_unique_violation(&error) => error,
            Err(error) => return Err(error.into()),
        };

        let stored = sqlx::query(MULTI_BLOB_VERSION)
            .bind(i64::from(key.kind))
            .bind(i64::from(key.owner))
            .bind(i64::from(key.key))
            .fetch_optional(&self.pool)
            .await?;
        let Some(stored) = stored else {
            return Err(taken.into());
        };

        let stored =
            Columns::new(&stored, "multi_blob", multi_blob_label(key)).u32("data_version")?;
        Ok(SaveOutcome::Stale { stored: DataVersion(stored) })
    }

    pub async fn delete_multi_blob(
        &self,
        key: MultiBlobKey,
        version: DataVersion,
    ) -> Result<bool, DataError> {
        let deleted = sqlx::query(DELETE_MULTI_BLOB)
            .bind(i64::from(key.kind))
            .bind(i64::from(key.owner))
            .bind(i64::from(key.key))
            .bind(i64::from(version.0))
            .execute(&self.pool)
            .await?;
        Ok(deleted.rows_affected() > 0)
    }

    pub async fn plugin_kv_get(
        &self,
        plugin: &str,
        key: &str,
    ) -> Result<Option<PluginKvRow>, DataError> {
        let row = sqlx::query(PLUGIN_KV_GET)
            .bind(plugin)
            .bind(key)
            .fetch_optional(&self.pool)
            .await?;
        row.map(|row| plugin_kv_row(&row, plugin)).transpose()
    }

    pub async fn plugin_kv_list(
        &self,
        plugin: &str,
        prefix: &str,
        max_bytes: usize,
    ) -> Result<Option<Vec<PluginKvRow>>, DataError> {
        let mut found = sqlx::query(PLUGIN_KV_LIST)
            .bind(plugin)
            .bind(prefix)
            .bind(prefix)
            .fetch(&self.pool);
        let mut rows = ListBudget::new(max_bytes);
        while let Some(row) = found.try_next().await? {
            if !rows.push(plugin_kv_row(&row, plugin)?) {
                return Ok(None);
            }
        }

        Ok(Some(rows.into_rows()))
    }

    pub async fn plugin_kv_rows(&self, plugin: &str) -> Result<u64, DataError> {
        let counted = sqlx::query(PLUGIN_KV_ROWS)
            .bind(plugin)
            .fetch_one(&self.pool)
            .await?;
        Columns::new(&counted, "plugin_kv", plugin).u64("held")
    }

    /// False when the row already exists.
    pub async fn plugin_kv_insert(
        &self,
        plugin: &str,
        key: &str,
        value: &[u8],
        version: u64,
    ) -> Result<bool, DataError> {
        let inserted = sqlx::query(PLUGIN_KV_INSERT)
            .bind(plugin)
            .bind(key)
            .bind(value)
            .bind(stored_u64(version))
            .execute(&self.pool)
            .await;
        match inserted {
            Ok(_) => Ok(true),
            Err(error) if is_unique_violation(&error) => Ok(false),
            Err(error) => Err(error.into()),
        }
    }

    /// The new version, or `None` when no row is at `expected` (any version when `None`).
    pub async fn plugin_kv_update(
        &self,
        plugin: &str,
        key: &str,
        value: &[u8],
        expected: Option<u64>,
    ) -> Result<Option<u64>, DataError> {
        let mut update = self.pool.begin().await?;
        let locked = locked_plugin_kv(&mut update, plugin, key, expected).await?;
        let Some(version) = locked else {
            return Ok(None);
        };

        let next = version + 1;
        sqlx::query(PLUGIN_KV_UPDATE)
            .bind(value)
            .bind(stored_u64(next))
            .bind(plugin)
            .bind(key)
            .execute(&mut *update)
            .await?;
        update.commit().await?;

        Ok(Some(next))
    }

    pub async fn plugin_kv_remove(
        &self,
        plugin: &str,
        key: &str,
        expected: Option<u64>,
    ) -> Result<Option<u64>, DataError> {
        let mut remove = self.pool.begin().await?;
        let locked = locked_plugin_kv(&mut remove, plugin, key, expected).await?;
        let Some(version) = locked else {
            return Ok(None);
        };

        sqlx::query(PLUGIN_KV_REMOVE)
            .bind(plugin)
            .bind(key)
            .execute(&mut *remove)
            .await?;
        remove.commit().await?;

        Ok(Some(version))
    }

    pub async fn find_players_by_nickname(
        &self,
        nickname: &str,
        limit: u32,
    ) -> Result<Vec<(Uid, PlayerSummary)>, DataError> {
        let rows = sqlx::query(FIND_BY_NICKNAME)
            .bind(nickname)
            .bind(i64::from(limit))
            .fetch_all(&self.pool)
            .await?;

        let mut players = Vec::with_capacity(rows.len());
        for row in &rows {
            let uid: i64 = row.try_get("uid")?;
            let columns = Columns::new(row, "player", uid);
            let summary = PlayerSummary {
                nickname: columns.text("nickname")?,
                level: columns.u32("level")?,
            };
            players.push((Uid(columns.u32("uid")?), summary));
        }

        Ok(players)
    }

    pub async fn append_offline_op(
        &self,
        uid: Uid,
        request_id: Option<OfflineOpRequestId>,
        kind: u32,
        payload: &[u8],
        now: UnixMillis,
    ) -> Result<(OfflineOpSeq, bool), DataError> {
        let request_bits = request_id.map(|id| stored_bits(id.0));
        let mut lost = None;
        for _ in 0..INSERT_ATTEMPTS {
            if let Some(seq) = self.queued_request(uid, request_bits).await? {
                return Ok((seq, false));
            }

            match self
                .append_locked(uid, request_bits, kind, payload, now)
                .await
            {
                Ok(Some(seq)) => {
                    return Ok((OfflineOpSeq(read_u64("offline_op", uid, "seq", seq)?), true));
                }
                Ok(None) => return Err(DataError::OfflineQueueFull(uid)),
                // A racer queued this request id; the next pass finds it.
                Err(DataError::Sql(error)) if is_lost_race(&error) => {
                    lost = Some(error);
                }
                Err(error) => return Err(error),
            }
        }

        Err(lost.expect("the loop ran at least once").into())
    }

    /// Holds the uid's trim mark row while it reads the queue, so racers queue behind it.
    async fn append_locked(
        &self,
        uid: Uid,
        request_bits: Option<i64>,
        kind: u32,
        payload: &[u8],
        now: UnixMillis,
    ) -> Result<Option<i64>, DataError> {
        let uid_key = i64::from(uid.0);
        let mut append = self.pool.begin().await?;
        sqlx::query(LOCK_TRIM_MARK)
            .bind(uid_key)
            .execute(&mut *append)
            .await?;

        let mark = sqlx::query(TRIM_MARK)
            .bind(uid_key)
            .fetch_one(&mut *append)
            .await?;
        let queue = sqlx::query(LIVE_QUEUE)
            .bind(uid_key)
            .fetch_one(&mut *append)
            .await?;

        let trimmed = Columns::new(&mark, "offline_op_trimmed", uid).int("seq")?;
        let queue = Columns::new(&queue, "offline_op", uid);
        if queue.int("pending")? >= MAX_PENDING_OFFLINE_OPS {
            append.rollback().await?;
            return Ok(None);
        }

        let seq = queue.int("live")?.max(trimmed) + 1;
        sqlx::query(INSERT_OFFLINE_OP)
            .bind(uid_key)
            .bind(seq)
            .bind(i64::from(kind))
            .bind(payload)
            .bind(stored_millis(now))
            .bind(request_bits)
            .execute(&mut *append)
            .await?;
        append.commit().await?;

        Ok(Some(seq))
    }

    /// Live first: a trim copies the row out before deleting it, so one of the two holds it.
    async fn queued_request(
        &self,
        uid: Uid,
        request_bits: Option<i64>,
    ) -> Result<Option<OfflineOpSeq>, DataError> {
        let Some(request_bits) = request_bits else {
            return Ok(None);
        };

        for (statement, table) in [
            (OFFLINE_OP_BY_REQUEST, "offline_op"),
            (TRIMMED_OFFLINE_OP_BY_REQUEST, "offline_op_trimmed_request"),
        ] {
            let row = sqlx::query(statement)
                .bind(i64::from(uid.0))
                .bind(request_bits)
                .fetch_optional(&self.pool)
                .await?;
            if let Some(row) = row {
                return Columns::new(&row, table, uid)
                    .u64("seq")
                    .map(|seq| Some(OfflineOpSeq(seq)));
            }
        }

        Ok(None)
    }

    pub async fn offline_ops_after(
        &self,
        uid: Uid,
        after: OfflineOpSeq,
        limit: u32,
    ) -> Result<Vec<OfflineOpRow>, DataError> {
        let rows = sqlx::query(OFFLINE_OPS_AFTER)
            .bind(i64::from(uid.0))
            .bind(stored_u64(after.0))
            .bind(i64::from(limit))
            .fetch_all(&self.pool)
            .await?;
        rows.iter()
            .map(|row| offline_op_row(&Columns::new(row, "offline_op", uid)))
            .collect()
    }

    pub async fn trim_offline_ops(
        &self,
        uid: Uid,
        upto: OfflineOpSeq,
        dead: &[(OfflineOpSeq, &str)],
        now: UnixMillis,
    ) -> Result<(u64, u64), DataError> {
        let uid_key = i64::from(uid.0);
        let issued = self.last_issued_offline_op(uid).await?;
        if upto > issued {
            return Err(DataError::TrimPastIssued { uid, upto, issued });
        }

        let mut parked = 0;
        for &(seq, reason) in dead {
            let copied = sqlx::query(PARK_LIVE_OFFLINE_OP)
                .bind(reason)
                .bind(stored_bits(random_replay_request()))
                .bind(stored_millis(now))
                .bind(uid_key)
                .bind(stored_u64(seq.0))
                .execute(&self.pool)
                .await;
            match copied {
                Ok(copied) => parked += copied.rows_affected(),
                Err(error) if is_unique_violation(&error) => {}
                Err(error) => return Err(error.into()),
            }
        }

        sqlx::query(MARK_TRIMMED)
            .bind(uid_key)
            .bind(stored_u64(upto.0))
            .bind(stored_u64(upto.0))
            .execute(&self.pool)
            .await?;
        sqlx::query(KEEP_TRIMMED_REQUESTS)
            .bind(uid_key)
            .bind(stored_u64(upto.0))
            .execute(&self.pool)
            .await?;
        for &(seq, _) in dead {
            sqlx::query(FORGET_PARKED_REQUEST)
                .bind(uid_key)
                .bind(stored_u64(seq.0))
                .execute(&self.pool)
                .await?;
        }

        let removed = sqlx::query(TRIM_OFFLINE_OPS)
            .bind(uid_key)
            .bind(stored_u64(upto.0))
            .bind(uid_key)
            .execute(&self.pool)
            .await?;

        Ok((removed.rows_affected(), parked))
    }

    /// Issued seqs only grow, so a trim checked against this stays valid without a lock.
    async fn last_issued_offline_op(&self, uid: Uid) -> Result<OfflineOpSeq, DataError> {
        let row = sqlx::query(LAST_ISSUED_OFFLINE_OP)
            .bind(i64::from(uid.0))
            .bind(i64::from(uid.0))
            .fetch_one(&self.pool)
            .await?;
        Columns::new(&row, "offline_op", uid)
            .u64("issued")
            .map(OfflineOpSeq)
    }

    /// A duplicate `(uid, seq)` means the op is parked already, so the second park is a no-op.
    pub async fn park_offline_op(&self, op: &DeadOfflineOpRow) -> Result<(), DataError> {
        let parked = sqlx::query(PARK_OFFLINE_OP)
            .bind(i64::from(op.uid.0))
            .bind(stored_u64(op.op.seq.0))
            .bind(i64::from(op.op.kind))
            .bind(op.op.payload.as_slice())
            .bind(op.reason.as_str())
            .bind(stored_bits(op.replay_request))
            .bind(stored_millis(op.op.created_at))
            .bind(stored_millis(op.parked_at))
            .execute(&self.pool)
            .await;
        match parked {
            Err(error) if !is_unique_violation(&error) => Err(error.into()),
            _ => Ok(()),
        }
    }

    pub async fn dead_offline_ops(
        &self,
        uid: Option<Uid>,
        after: (Uid, OfflineOpSeq),
        limit: u32,
    ) -> Result<Vec<DeadOfflineOpRow>, DataError> {
        let only = uid.map(|uid| i64::from(uid.0));
        let (after_uid, after_seq) = (i64::from(after.0.0), stored_u64(after.1.0));
        let rows = sqlx::query(DEAD_OFFLINE_OPS)
            .bind(only)
            .bind(only)
            .bind(after_uid)
            .bind(after_uid)
            .bind(after_seq)
            .bind(i64::from(limit))
            .fetch_all(&self.pool)
            .await?;

        let mut dead = Vec::with_capacity(rows.len());
        for row in &rows {
            let uid: i64 = row.try_get("uid")?;
            let columns = Columns::new(row, "offline_op_dead", uid);
            let replay = columns.int("replay_request")? as u64;
            dead.push(DeadOfflineOpRow {
                uid: Uid(columns.u32("uid")?),
                op: offline_op_row(&columns)?,
                reason: columns.text("reason")?,
                replay_request: NonZeroU64::new(replay)
                    .ok_or_else(|| columns.corrupt("replay_request", 0))?,
                parked_at: columns.millis("parked_at")?,
            });
        }

        Ok(dead)
    }

    pub async fn delete_dead_offline_op(
        &self,
        uid: Uid,
        seq: OfflineOpSeq,
    ) -> Result<bool, DataError> {
        let deleted = sqlx::query(DELETE_DEAD_OFFLINE_OP)
            .bind(i64::from(uid.0))
            .bind(stored_u64(seq.0))
            .execute(&self.pool)
            .await?;
        Ok(deleted.rows_affected() > 0)
    }

    pub async fn append_gacha_records(
        &self,
        uid: Uid,
        records: &[GachaRecordWrite],
    ) -> Result<(), DataError> {
        for record in records {
            self.append_gacha_record(uid, record).await?;
        }
        Ok(())
    }

    async fn append_gacha_record(
        &self,
        uid: Uid,
        record: &GachaRecordWrite,
    ) -> Result<(), DataError> {
        let mut lost = None;
        for _ in 0..INSERT_ATTEMPTS {
            let inserted = sqlx::query(APPEND_GACHA_RECORD)
                .bind(i64::from(uid.0))
                .bind(i64::from(record.gacha_type))
                .bind(i64::from(record.schedule_id))
                .bind(i64::from(record.item_id.0))
                .bind(stored_millis(record.at))
                .bind(i64::from(uid.0))
                .bind(i64::from(record.gacha_type))
                .execute(&self.pool)
                .await;
            match inserted {
                Ok(_) => return Ok(()),
                Err(error) if is_lost_race(&error) => lost = Some(error),
                Err(error) => return Err(error.into()),
            }
        }

        Err(lost.expect("the loop ran at least once").into())
    }

    pub async fn gacha_records(
        &self,
        uid: Uid,
        gacha_types: &[u32],
        since: UnixMillis,
        offset: u32,
        limit: u32,
    ) -> Result<Vec<GachaRecordRow>, DataError> {
        let query = AssertSqlSafe(gacha_records_query(gacha_types.len()));
        let mut select = sqlx::query(query).bind(i64::from(uid.0));
        for gacha_type in gacha_types {
            select = select.bind(i64::from(*gacha_type));
        }

        let rows = select
            .bind(stored_millis(since))
            .bind(i64::from(limit))
            .bind(i64::from(offset))
            .fetch_all(&self.pool)
            .await?;

        let mut records = Vec::with_capacity(rows.len());
        for row in &rows {
            let columns = Columns::new(row, "gacha_record", uid);
            records.push(GachaRecordRow {
                gacha_type: columns.u32("gacha_type")?,
                seq: columns.u64("seq")?,
                schedule_id: columns.u32("schedule_id")?,
                item_id: ItemId(columns.u32("item_id")?),
                at: columns.millis("at")?,
            });
        }

        Ok(records)
    }
}

/// Read before the write commits, while it still locks the row, so no later write shows.
async fn setting_stamp(
    write: &mut Transaction<'_, MySql>,
    key: &str,
) -> Result<UnixMillis, DataError> {
    let stored = sqlx::query(SETTING_STAMP)
        .bind(key)
        .fetch_one(&mut **write)
        .await?;
    Columns::new(&stored, "setting", key).millis("updated_at")
}

/// Newest first: the uid, one `?` per type, then `since`, the limit and the offset.
fn gacha_records_query(types: usize) -> String {
    let slots = vec!["?"; types].join(", ");
    format!(
        "SELECT gacha_type, seq, schedule_id, item_id, at FROM gacha_record \
         WHERE uid = ? AND gacha_type IN ({slots}) AND at >= ? ORDER BY at DESC, seq DESC \
         LIMIT ? OFFSET ?"
    )
}

/// The key is `VARBINARY`, so it decodes as bytes.
fn plugin_kv_row(row: &MySqlRow, plugin: &str) -> Result<PluginKvRow, DataError> {
    let columns = Columns::new(row, "plugin_kv", plugin);
    let key =
        String::from_utf8(columns.bytes("key")?).map_err(|error| columns.corrupt("key", error))?;
    let columns = Columns::new(row, "plugin_kv", format!("{plugin}/{key}"));

    Ok(PluginKvRow {
        value: columns.bytes("value")?,
        version: columns.u64("version")?,
        key,
    })
}

/// Locks the row and reads its version, `None` when it is absent or not at `expected`.
async fn locked_plugin_kv(
    step: &mut Transaction<'_, MySql>,
    plugin: &str,
    key: &str,
    expected: Option<u64>,
) -> Result<Option<u64>, DataError> {
    let locked = sqlx::query(PLUGIN_KV_LOCK)
        .bind(plugin)
        .bind(key)
        .fetch_optional(&mut **step)
        .await?;
    let Some(locked) = locked else {
        return Ok(None);
    };

    let version = Columns::new(&locked, "plugin_kv", key).u64("version")?;
    Ok(expected
        .is_none_or(|expected| expected == version)
        .then_some(version))
}

/// Ties a binder's input and output lifetimes, which an annotated closure keeps apart.
fn binder<'q>(
    bind: impl Fn(MySqlQuery<'q>) -> MySqlQuery<'q>,
) -> impl Fn(MySqlQuery<'q>) -> MySqlQuery<'q> {
    bind
}

/// A unique violation or a deadlock: either way another writer won and a retry may not.
fn is_lost_race(error: &sqlx::Error) -> bool {
    is_deadlock(error) || is_unique_violation(error)
}

fn is_deadlock(error: &sqlx::Error) -> bool {
    error
        .as_database_error()
        .and_then(|database| database.code())
        .is_some_and(|code| code == DEADLOCK)
}
