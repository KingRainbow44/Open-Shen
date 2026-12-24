//! Operations shared by the SQLite and Postgres backends, which both accept `$n` and `ON CONFLICT`.
// A MySQL-only build compiles this file for the row readers alone.
#![cfg_attr(not(any(feature = "sqlite", feature = "postgres")), allow(dead_code))]

use std::fmt::Display;
use std::num::NonZeroU64;

use futures_util::TryStreamExt;
use open_shen_types::{AccountId, BlockId, ItemId, PermissionSet, Uid, UnixMillis};
use sqlx::migrate::{Migrate, MigrateError, Migrator};
use sqlx::{
    AssertSqlSafe, ColumnIndex, Database, Decode, Encode, Executor, IntoArguments, Pool, Row, Type,
};
use tracing::{debug, warn};

use crate::store::{
    COMMAND_GRANTS_STEP, INSERT_ATTEMPTS, ListBudget, MAX_PENDING_OFFLINE_OPS, log_command_grants,
    migrated_grants, random_replay_request, read_u32, read_u64, stored_bits, stored_ids,
    stored_millis, stored_u64, token_kind, warn_raced_grants,
};
use crate::{
    AccountRow, ApiKeyRow, AuditFilter, AuditRow, BlockRecord, BlockWrite, DataError, DataVersion,
    DeadOfflineOpRow, GachaRecordRow, GachaRecordWrite, HomeRecord, HomeWrite, IdentityRow,
    MultiBlobKey, MultiBlobRecord, NewAccount, OfflineOpRequestId, OfflineOpRow, OfflineOpSeq,
    PlayerRecord, PlayerSummary, PlayerWrite, PluginKvRow, SaveOutcome, SealedBlob, SettingRow,
    TokenKind, TokenRow, UidRow,
};

macro_rules! account_columns {
    () => {
        "id, username, email, password_hash, permissions, banned_until, ban_reason, deleted_at, \
         purge_after, created_at, updated_at, password_changed_at, country, email_verified_at, \
         username_chosen"
    };
}

/// `GREATEST(updated_at + 1, $n)`: SQLite has no `GREATEST`, Postgres no two-argument `MAX`.
macro_rules! stamp {
    ($param:literal) => {
        stamp!($param, "")
    };
    ($param:literal, $table:literal) => {
        concat!(
            "updated_at = CASE WHEN ",
            $table,
            "updated_at >= ",
            $param,
            " THEN ",
            $table,
            "updated_at + 1 ELSE ",
            $param,
            " END"
        )
    };
}

const CREATE_ACCOUNT: &str = concat!(
    "INSERT INTO account \
     (username, email, password_hash, permissions, username_chosen, created_at, updated_at) \
     VALUES ($1, $2, $3, $4, $5, $6, $6) RETURNING ",
    account_columns!()
);
const ACCOUNT_BY_ID: &str = concat!("SELECT ", account_columns!(), " FROM account WHERE id = $1");
const ACCOUNT_BY_USERNAME: &str = concat!(
    "SELECT ",
    account_columns!(),
    " FROM account WHERE username = $1"
);
const ACCOUNT_BY_EMAIL: &str = concat!(
    "SELECT ",
    account_columns!(),
    " FROM account WHERE email = $1"
);
const UPDATE_ACCOUNT: &str = concat!(
    "UPDATE account SET username = $2, email = $3, password_hash = $4, permissions = $5, \
     password_changed_at = $6, country = $7, ",
    stamp!("$8"),
    " WHERE id = $1"
);
const SET_ACCOUNT_PERMISSIONS: &str = concat!(
    "UPDATE account SET permissions = $2, ",
    stamp!("$3"),
    " WHERE id = $1 RETURNING ",
    account_columns!()
);
const SET_ACCOUNT_COUNTRY: &str = concat!(
    "UPDATE account SET country = $2, ",
    stamp!("$3"),
    " WHERE id = $1 RETURNING id"
);
const SET_ACCOUNT_BAN: &str = concat!(
    "UPDATE account SET banned_until = $2, ban_reason = $3, ",
    stamp!("$4"),
    " WHERE id = $1"
);
const MARK_ACCOUNT_DELETED: &str = concat!(
    "UPDATE account SET deleted_at = $2, purge_after = $3, ",
    stamp!("$4"),
    " WHERE id = $1 AND deleted_at IS NULL"
);
const REACTIVATE_ACCOUNT: &str = concat!(
    "UPDATE account SET deleted_at = NULL, purge_after = NULL, ",
    stamp!("$2"),
    " WHERE id = $1 AND deleted_at IS NOT NULL RETURNING id"
);
const ACCOUNTS_DUE: &str =
    "SELECT id FROM account WHERE purge_after <= $1 ORDER BY purge_after, id";
const DELETE_ACCOUNT_TOKENS: &str = "DELETE FROM account_token WHERE account_id = $1";
const DELETE_ACCOUNT_IDENTITIES: &str = "DELETE FROM account_identity WHERE account_id = $1";
const SET_ACCOUNT_PASSWORD: &str = concat!(
    "UPDATE account SET password_hash = $2, password_changed_at = $3, ",
    stamp!("$3"),
    " WHERE id = $1 RETURNING id"
);
const SET_ACCOUNT_USERNAME: &str = concat!(
    "UPDATE account SET username = $2, username_chosen = 1, ",
    stamp!("$3"),
    " WHERE id = $1 RETURNING ",
    account_columns!()
);
const SET_ACCOUNT_EMAIL: &str = concat!(
    "UPDATE account SET email = $2, email_verified_at = $3, ",
    stamp!("$4"),
    " WHERE id = $1 RETURNING id"
);
const DELETE_DUE_ACCOUNT: &str =
    "DELETE FROM account WHERE id = $1 AND purge_after <= $2 RETURNING id";
const REPLACE_PERMISSIONS: &str = concat!(
    "UPDATE account SET permissions = $2, ",
    stamp!("$3"),
    " WHERE permissions = $1 RETURNING ",
    account_columns!()
);
const CLAIM_PENDING_STEP: &str =
    "DELETE FROM pending_data_migration WHERE name = $1 RETURNING name";
const ACCOUNT_PERMISSIONS: &str = "SELECT id, permissions FROM account ORDER BY id";
const MIGRATE_PERMISSIONS: &str = concat!(
    "UPDATE account SET permissions = $2, ",
    stamp!("$3"),
    " WHERE id = $1 AND permissions = $4 RETURNING id"
);

const INSERT_TOKEN: &str = "INSERT INTO account_token \
    (token_key, account_id, kind, created_at, expires_at, detail) VALUES ($1, $2, $3, $4, $5, $6)";
const TOKEN: &str = "SELECT token_key, account_id, kind, created_at, expires_at, detail \
    FROM account_token WHERE token_key = $1 AND kind = $2";
const TAKE_TOKEN: &str = "DELETE FROM account_token WHERE token_key = $1 AND kind = $2 \
    RETURNING token_key, account_id, kind, created_at, expires_at, detail";

const INSERT_API_KEY: &str =
    "INSERT INTO api_key (name, key_hash, created_at, created_by) VALUES ($1, $2, $3, $4)";
const API_KEY_BY_HASH: &str =
    "SELECT name, key_hash, created_at, created_by FROM api_key WHERE key_hash = $1";
const LIST_API_KEYS: &str =
    "SELECT name, key_hash, created_at, created_by FROM api_key ORDER BY name";
const DELETE_API_KEY: &str = "DELETE FROM api_key WHERE name = $1 RETURNING name";

const LINK_IDENTITY: &str = "INSERT INTO account_identity \
    (provider, subject, account_id, created_at) VALUES ($1, $2, $3, $4)";
const IDENTITY: &str = "SELECT provider, subject, account_id, created_at FROM account_identity \
    WHERE provider = $1 AND subject = $2";
const IDENTITIES: &str = "SELECT provider, subject, account_id, created_at FROM account_identity \
    WHERE account_id = $1 ORDER BY created_at, provider, subject";
const UNLINK_IDENTITY: &str = "DELETE FROM account_identity \
    WHERE account_id = $1 AND provider = $2 AND subject = $3 RETURNING provider";
const LIVE_TOKENS: &str = "SELECT token_key, account_id, kind, created_at, expires_at, detail \
    FROM account_token WHERE account_id = $1 AND kind = $2 AND expires_at > $3";
const DELETE_TOKENS: &str =
    "DELETE FROM account_token WHERE account_id = $1 AND kind = $2 RETURNING token_key";
const DELETE_EXPIRED_TOKENS: &str =
    "DELETE FROM account_token WHERE expires_at <= $1 RETURNING token_key";

const LIST_SETTINGS: &str = "SELECT key, value, updated_at, updated_by FROM setting \
    WHERE substr(key, 1, length($1)) = $1 AND value <> '' ORDER BY key";
/// Qualified, since `excluded` puts a second `updated_at` in scope.
const PUT_SETTING: &str = concat!(
    "INSERT INTO setting (key, value, updated_at, updated_by) VALUES ($1, $2, $3, $4) ",
    "ON CONFLICT (key) DO UPDATE SET value = excluded.value, ",
    stamp!("$3", "setting."),
    ", updated_by = excluded.updated_by RETURNING updated_at"
);
const DELETE_SETTING: &str = concat!(
    "UPDATE setting SET value = '', updated_by = $2, ",
    stamp!("$3"),
    " WHERE key = $1 AND value <> '' RETURNING updated_at"
);

const PLUGIN_KV_GET: &str =
    "SELECT key, value, version FROM plugin_kv WHERE plugin = $1 AND key = $2";
const PLUGIN_KV_LIST: &str = "SELECT key, value, version FROM plugin_kv \
    WHERE plugin = $1 AND substr(key, 1, length($2)) = $2 ORDER BY key";
const PLUGIN_KV_ROWS: &str = "SELECT COUNT(*) AS held FROM plugin_kv WHERE plugin = $1";
const PLUGIN_KV_INSERT: &str = "INSERT INTO plugin_kv (plugin, key, value, version) \
    VALUES ($1, $2, $3, $4) ON CONFLICT (plugin, key) DO NOTHING RETURNING version";
const PLUGIN_KV_UPDATE: &str = "UPDATE plugin_kv SET value = $3, version = version + 1 \
    WHERE plugin = $1 AND key = $2 AND ($4 IS NULL OR version = $4) RETURNING version";
const PLUGIN_KV_REMOVE: &str = "DELETE FROM plugin_kv \
    WHERE plugin = $1 AND key = $2 AND ($3 IS NULL OR version = $3) RETURNING version";

const APPEND_AUDIT: &str = "INSERT INTO admin_audit \
    (at, caller, op, region, target_uid, outcome, line, canonical_line) \
    VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING id";
const LIST_AUDIT: &str = "SELECT id, at, caller, op, region, target_uid, outcome, line, \
    canonical_line \
    FROM admin_audit WHERE ($1 IS NULL OR at >= $1) AND ($2 IS NULL OR at <= $2) \
    AND ($3 IS NULL OR caller = $3) AND ($4 IS NULL OR target_uid = $4) \
    ORDER BY at DESC, id DESC LIMIT $5";
const DELETE_AUDIT_BEFORE: &str = "DELETE FROM admin_audit WHERE at < $1 RETURNING id";

const UID_FOR_ACCOUNT: &str = "SELECT uid, account_id, banned_until, ban_reason, deleted_at, \
    purge_after FROM player_uid WHERE account_id = $1";
const UID_ROW: &str = "SELECT uid, account_id, banned_until, ban_reason, deleted_at, \
    purge_after FROM player_uid WHERE uid = $1";
const NEXT_UID_POSTGRES: &str = "SELECT nextval('player_uid_seq')";
const NEXT_UID_SQLITE: &str =
    "UPDATE player_uid_seq SET last_uid = last_uid + 1 RETURNING last_uid";
const TOP_UID: &str = "SELECT MAX(uid) FROM player_uid";
// Can lower it past a concurrent `nextval`; the uid it hands out again just collides once more.
const RAISE_UID_SEQ_POSTGRES: &str =
    "SELECT setval('player_uid_seq', $1) FROM player_uid_seq WHERE last_value < $1";
const RAISE_UID_SEQ_SQLITE: &str = "UPDATE player_uid_seq SET last_uid = MAX(last_uid, $1)";
const INSERT_UID: &str = "INSERT INTO player_uid (uid, account_id, created_at) VALUES ($1, $2, $3)";
const SET_UID_BAN: &str = "UPDATE player_uid SET banned_until = $2, ban_reason = $3 WHERE uid = $1";
const MARK_PLAYER_DELETED: &str = "UPDATE player_uid SET deleted_at = $2, purge_after = $3 \
    WHERE uid = $1 AND deleted_at IS NULL";
// A purged player keeps `deleted_at` but loses `purge_after`, so it can't come back.
const REACTIVATE_PLAYER: &str = "UPDATE player_uid SET deleted_at = NULL, purge_after = NULL \
    WHERE uid = $1 AND purge_after IS NOT NULL RETURNING uid";
const PLAYER_UID_CREATED_AT: &str = "SELECT created_at FROM player_uid WHERE uid = $1";
const PLAYERS_DUE: &str =
    "SELECT uid FROM player_uid WHERE purge_after <= $1 ORDER BY purge_after, uid";
// Live ops go through MARK_PURGED and TRIM_OFFLINE_OPS, so their seqs are never reissued.
const DELETE_PLAYER_DATA: [&str; 6] = [
    "DELETE FROM player WHERE uid = $1",
    "DELETE FROM block WHERE uid = $1",
    "DELETE FROM home WHERE uid = $1",
    "DELETE FROM offline_op_dead WHERE uid = $1",
    "DELETE FROM offline_op_trimmed_request WHERE uid = $1",
    "DELETE FROM gacha_record WHERE uid = $1",
];
const FINISH_PLAYER_PURGE: &str = "UPDATE player_uid SET purge_after = NULL \
    WHERE uid = $1 AND purge_after <= $2 RETURNING uid";

const LOAD_PLAYER: &str =
    "SELECT uid, data_version, nickname, level, blob, updated_at FROM player WHERE uid = $1";
const SAVE_PLAYER: &str = "INSERT INTO player \
    (uid, data_version, nickname, level, blob, updated_at, finished_res_collections) \
    VALUES ($1, $2, $3, $4, $5, $6, $7) \
    ON CONFLICT (uid) DO UPDATE SET data_version = excluded.data_version, \
    nickname = excluded.nickname, level = excluded.level, blob = excluded.blob, \
    updated_at = excluded.updated_at, \
    finished_res_collections = excluded.finished_res_collections \
    WHERE player.data_version < excluded.data_version RETURNING uid";
const PLAYER_VERSION: &str = "SELECT data_version FROM player WHERE uid = $1";
const PLAYER_FINISHED_RES_COLLECTIONS: &str =
    "SELECT finished_res_collections FROM player WHERE uid = $1";
const FIND_BY_NICKNAME: &str =
    "SELECT uid, nickname, level FROM player WHERE nickname = $1 ORDER BY uid LIMIT $2";

const LOAD_BLOCKS: &str =
    "SELECT block_id, data_version, blob FROM block WHERE uid = $1 ORDER BY block_id";
const BLOCK_VERSIONS: &str =
    "SELECT block_id, data_version FROM block WHERE uid = $1 ORDER BY block_id";
const LOAD_BLOCKS_AFTER: &str = "SELECT block_id, data_version, blob FROM block \
    WHERE uid = $1 AND block_id > $2 ORDER BY block_id LIMIT $3";
const SAVE_BLOCK: &str = "INSERT INTO block (uid, block_id, data_version, blob, updated_at) \
    VALUES ($1, $2, $3, $4, $5) ON CONFLICT (uid, block_id) DO UPDATE SET \
    data_version = excluded.data_version, blob = excluded.blob, updated_at = excluded.updated_at \
    WHERE block.data_version < excluded.data_version RETURNING uid";
const BLOCK_VERSION: &str = "SELECT data_version FROM block WHERE uid = $1 AND block_id = $2";
const DELETE_BLOCK: &str = "DELETE FROM block WHERE uid = $1 AND block_id = $2 RETURNING uid";

const LOAD_HOME: &str = "SELECT uid, data_version, blob FROM home WHERE uid = $1";
const SAVE_HOME: &str = "INSERT INTO home (uid, data_version, blob, updated_at) \
    VALUES ($1, $2, $3, $4) ON CONFLICT (uid) DO UPDATE SET \
    data_version = excluded.data_version, blob = excluded.blob, updated_at = excluded.updated_at \
    WHERE home.data_version < excluded.data_version RETURNING uid";
const HOME_VERSION: &str = "SELECT data_version FROM home WHERE uid = $1";

macro_rules! select_multi_blob {
    () => {
        "SELECT kind, owner, key, data_version, blob FROM multi_blob WHERE kind = $1 AND owner = $2"
    };
}

const LOAD_MULTI_BLOB: &str = concat!(select_multi_blob!(), " AND key = $3");
const LOAD_MULTI_BLOBS: &str = concat!(select_multi_blob!(), " ORDER BY key");
const UPDATE_MULTI_BLOB: &str = "UPDATE multi_blob SET data_version = $1, blob = $2, \
    updated_at = $3 WHERE kind = $4 AND owner = $5 AND key = $6 AND data_version = $7 \
    RETURNING kind";
const CREATE_MULTI_BLOB: &str = "INSERT INTO multi_blob \
    (kind, owner, key, data_version, blob, updated_at) VALUES ($1, $2, $3, $4, $5, $6) \
    ON CONFLICT (kind, owner, key) DO NOTHING RETURNING kind";
const MULTI_BLOB_VERSION: &str =
    "SELECT data_version FROM multi_blob WHERE kind = $1 AND owner = $2 AND key = $3";
const DELETE_MULTI_BLOB: &str = "DELETE FROM multi_blob \
    WHERE kind = $1 AND owner = $2 AND key = $3 AND data_version = $4 RETURNING kind";

// One statement so racers can't overfill or slip under the trim mark; seq clashes retry.
const APPEND_OFFLINE_OP: &str = "INSERT INTO offline_op \
    (uid, seq, kind, payload, created_at, request_id) \
    SELECT $1, CASE WHEN live > trimmed THEN live ELSE trimmed END + 1, $2, $3, $4, $6 \
    FROM (SELECT COALESCE(MAX(seq), 0) AS live, COUNT(*) AS pending, \
    COALESCE((SELECT seq FROM offline_op_trimmed WHERE uid = $1), 0) AS trimmed \
    FROM offline_op WHERE uid = $1) AS queue WHERE pending < $5 RETURNING seq";
// Postgres: the upsert locks the trim mark row, even a missing one, and reads its latest seq.
const APPEND_OFFLINE_OP_LOCKED: &str = "WITH mark AS \
    (INSERT INTO offline_op_trimmed (uid, seq) VALUES ($1, 0) \
    ON CONFLICT (uid) DO UPDATE SET seq = offline_op_trimmed.seq RETURNING seq) \
    INSERT INTO offline_op (uid, seq, kind, payload, created_at, request_id) \
    SELECT $1, CASE WHEN live > trimmed THEN live ELSE trimmed END + 1, $2, $3, $4, $6 \
    FROM (SELECT COALESCE(MAX(seq), 0) AS live, COUNT(*) AS pending, \
    (SELECT seq FROM mark) AS trimmed \
    FROM offline_op WHERE uid = $1) AS queue WHERE pending < $5 RETURNING seq";
const LAST_ISSUED_OFFLINE_OP: &str = "SELECT CASE WHEN live > trimmed THEN live ELSE trimmed END \
    AS issued FROM (SELECT COALESCE(MAX(seq), 0) AS live, \
    COALESCE((SELECT seq FROM offline_op_trimmed WHERE uid = $1), 0) AS trimmed \
    FROM offline_op WHERE uid = $1) AS queue";
const OFFLINE_OP_BY_REQUEST: &str = "SELECT seq FROM offline_op WHERE uid = $1 AND request_id = $2";
const TRIMMED_OFFLINE_OP_BY_REQUEST: &str =
    "SELECT seq FROM offline_op_trimmed_request WHERE uid = $1 AND request_id = $2";
const OFFLINE_OPS_AFTER: &str = "SELECT seq, kind, payload, created_at FROM offline_op \
    WHERE uid = $1 AND seq > $2 ORDER BY seq LIMIT $3";
// SQLite needs the WHERE here: without it, `ON CONFLICT` parses as a join constraint.
const PARK_LIVE_OFFLINE_OP: &str = "INSERT INTO offline_op_dead \
    (uid, seq, kind, payload, reason, replay_request, created_at, parked_at) \
    SELECT uid, seq, kind, payload, $3, CASE WHEN request_id <> 0 THEN request_id ELSE $4 END, \
    created_at, $5 FROM offline_op \
    WHERE uid = $1 AND seq = $2 ON CONFLICT DO NOTHING RETURNING seq";
const MARK_TRIMMED: &str = "INSERT INTO offline_op_trimmed (uid, seq) VALUES ($1, $2) \
    ON CONFLICT (uid) DO UPDATE SET seq = excluded.seq \
    WHERE offline_op_trimmed.seq < excluded.seq";
// From live rows, since the purge's `upto` is `i64::MAX` and would end the sequence.
const MARK_PURGED: &str = "INSERT INTO offline_op_trimmed (uid, seq) \
    SELECT $1, top FROM (SELECT MAX(seq) AS top FROM offline_op WHERE uid = $1 AND seq <= $2) \
    AS trimmed WHERE top IS NOT NULL ON CONFLICT (uid) DO UPDATE SET seq = excluded.seq \
    WHERE offline_op_trimmed.seq < excluded.seq";
// Copied before the delete, so a request id resent after its op was applied stays a duplicate.
const KEEP_TRIMMED_REQUESTS: &str = "INSERT INTO offline_op_trimmed_request \
    (uid, request_id, seq) SELECT uid, request_id, seq FROM offline_op \
    WHERE uid = $1 AND seq <= $2 AND request_id <> 0 ON CONFLICT DO NOTHING";
// A parked row's request id is its replay request, which must queue again.
const FORGET_PARKED_REQUEST: &str =
    "DELETE FROM offline_op_trimmed_request WHERE uid = $1 AND seq = $2";
// Capped at the mark, so an op appended since MARK_PURGED keeps its seq and its row.
const TRIM_OFFLINE_OPS: &str = "DELETE FROM offline_op WHERE uid = $1 AND seq <= $2 \
    AND seq <= (SELECT seq FROM offline_op_trimmed WHERE uid = $1) RETURNING seq";
const PARK_OFFLINE_OP: &str = "INSERT INTO offline_op_dead \
    (uid, seq, kind, payload, reason, replay_request, created_at, parked_at) \
    VALUES ($1, $2, $3, $4, $5, $6, $7, $8) ON CONFLICT DO NOTHING";
const DEAD_OFFLINE_OPS: &str = "SELECT uid, seq, kind, payload, reason, replay_request, \
    created_at, parked_at FROM offline_op_dead WHERE ($1 IS NULL OR uid = $1) \
    AND (uid > $2 OR (uid = $2 AND seq > $3)) ORDER BY uid, seq LIMIT $4";
const DELETE_DEAD_OFFLINE_OP: &str =
    "DELETE FROM offline_op_dead WHERE uid = $1 AND seq = $2 RETURNING seq";

const APPEND_GACHA_RECORD: &str = "INSERT INTO gacha_record \
    (uid, gacha_type, seq, schedule_id, item_id, at) \
    SELECT $1, $2, COALESCE(MAX(seq), 0) + 1, $3, $4, $5 FROM gacha_record \
    WHERE uid = $1 AND gacha_type = $2";

/// One pool of either backend.
///
/// `DB` is only ever `Sqlite` or `Postgres`.
pub struct SqlStore<DB: Database> {
    pub(crate) pool: Pool<DB>,
}

impl<DB> SqlStore<DB>
where
    DB: Database,
    DB::Arguments: IntoArguments<DB>,
    for<'c> &'c mut DB::Connection: Executor<'c, Database = DB>,
    for<'a> &'a str: ColumnIndex<DB::Row> + Encode<'a, DB> + Type<DB>,
    for<'a> &'a [u8]: Encode<'a, DB> + Type<DB>,
    for<'a> i64: Encode<'a, DB> + Decode<'a, DB> + Type<DB>,
    for<'a> String: Encode<'a, DB> + Decode<'a, DB> + Type<DB>,
    for<'a> Vec<u8>: Decode<'a, DB> + Type<DB>,
    for<'a> Option<i64>: Encode<'a, DB>,
    for<'a> Option<&'a str>: Encode<'a, DB>,
    usize: ColumnIndex<DB::Row>,
{
    pub async fn close(&self) {
        self.pool.close().await;
    }

    /// Runs the command grant rewrite migration 0012 left pending, once.
    ///
    /// Deleting the pending row first claims it, so of several racing connects one rewrites.
    pub(crate) async fn migrate_command_grants(
        &self,
        begin: &'static str,
        now: UnixMillis,
    ) -> Result<(), DataError> {
        let mut step = self.pool.begin_with(begin).await?;
        let claimed = sqlx::query(CLAIM_PENDING_STEP)
            .bind(COMMAND_GRANTS_STEP)
            .fetch_optional(&mut *step)
            .await?;
        if claimed.is_none() {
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

            let updated = sqlx::query(MIGRATE_PERMISSIONS)
                .bind(id)
                .bind(permissions)
                .bind(stored_millis(now))
                .bind(stored)
                .fetch_optional(&mut *step)
                .await?;
            match updated {
                Some(_) => changed += 1,
                None => warn_raced_grants(id),
            }
        }

        step.commit().await?;
        log_command_grants(changed, accounts.len());

        Ok(())
    }

    pub async fn create_account(
        &self,
        new: &NewAccount,
        now: UnixMillis,
    ) -> Result<AccountRow, DataError> {
        let username = new.username.to_lowercase();
        let email = new.email.as_deref().map(str::to_lowercase);
        let created = sqlx::query(CREATE_ACCOUNT)
            .bind(username.as_str())
            .bind(email.as_deref())
            .bind(new.password_hash.as_str())
            .bind(new.permissions.to_db_string())
            .bind(i64::from(new.username_chosen))
            .bind(stored_millis(now))
            .fetch_one(&self.pool)
            .await;

        match created {
            Ok(row) => account_row(&row),
            Err(error) if is_unique_violation(&error) => {
                Err(self.taken(None, username, email).await)
            }
            Err(error) => Err(error.into()),
        }
    }

    pub async fn account_by_id(&self, id: AccountId) -> Result<Option<AccountRow>, DataError> {
        let row = sqlx::query(ACCOUNT_BY_ID)
            .bind(i64::from(id.0))
            .fetch_optional(&self.pool)
            .await?;
        row.as_ref().map(account_row).transpose()
    }

    pub async fn accounts_by_ids(&self, ids: &[AccountId]) -> Result<Vec<AccountRow>, DataError> {
        let slots: Vec<String> = (1..=ids.len()).map(|slot| format!("${slot}")).collect();
        let query = format!(
            "SELECT {} FROM account WHERE id IN ({})",
            account_columns!(),
            slots.join(", ")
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
        let updated = sqlx::query(UPDATE_ACCOUNT)
            .bind(i64::from(row.id.0))
            .bind(username.as_str())
            .bind(email.as_deref())
            .bind(row.password_hash.as_str())
            .bind(row.permissions.to_db_string())
            .bind(stored_millis(row.password_changed_at))
            .bind(row.country.as_str())
            .bind(stored_millis(now))
            .execute(&self.pool)
            .await;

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
        let row = sqlx::query(SET_ACCOUNT_PERMISSIONS)
            .bind(i64::from(account.0))
            .bind(permissions.to_db_string())
            .bind(stored_millis(now))
            .fetch_optional(&self.pool)
            .await?;
        row.as_ref().map(account_row).transpose()
    }

    pub async fn set_account_country(
        &self,
        account: AccountId,
        country: &str,
        now: UnixMillis,
    ) -> Result<bool, DataError> {
        let row = sqlx::query(SET_ACCOUNT_COUNTRY)
            .bind(i64::from(account.0))
            .bind(country)
            .bind(stored_millis(now))
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.is_some())
    }

    /// Which name a failed write hit.
    ///
    /// Neither backend names the column portably.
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
            .bind(i64::from(account.0))
            .bind(until.map(stored_millis))
            .bind(until.map(|_| reason))
            .bind(stored_millis(now))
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
            .bind(i64::from(account.0))
            .bind(stored_millis(now))
            .bind(stored_millis(purge_after))
            .bind(stored_millis(stamp))
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn reactivate_account(
        &self,
        account: AccountId,
        now: UnixMillis,
    ) -> Result<bool, DataError> {
        let row = sqlx::query(REACTIVATE_ACCOUNT)
            .bind(i64::from(account.0))
            .bind(stored_millis(now))
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.is_some())
    }

    pub async fn purge_due(&self, now: UnixMillis) -> Result<Vec<AccountId>, DataError> {
        let due = sqlx::query(ACCOUNTS_DUE)
            .bind(stored_millis(now))
            .fetch_all(&self.pool)
            .await?;
        let mut purged = Vec::with_capacity(due.len());
        for row in &due {
            let id: i64 = row.try_get(0)?;
            // One transaction, so a failed delete leaves no identity pointing at a gone account.
            let mut purge = self.pool.begin().await?;
            // Account first, so a reactivation since the select keeps its tokens.
            let deleted = sqlx::query(DELETE_DUE_ACCOUNT)
                .bind(id)
                .bind(stored_millis(now))
                .fetch_optional(&mut *purge)
                .await?;
            if deleted.is_none() {
                continue;
            }

            for statement in [DELETE_ACCOUNT_TOKENS, DELETE_ACCOUNT_IDENTITIES] {
                sqlx::query(statement).bind(id).execute(&mut *purge).await?;
            }

            purge.commit().await?;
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

    pub async fn take_token(
        &self,
        kind: TokenKind,
        key: &str,
    ) -> Result<Option<TokenRow>, DataError> {
        let row = sqlx::query(TAKE_TOKEN)
            .bind(key)
            .bind(i64::from(kind as u8))
            .fetch_optional(&self.pool)
            .await?;
        row.as_ref().map(|row| token_row(row, key)).transpose()
    }

    pub async fn set_account_password(
        &self,
        account: AccountId,
        password_hash: &str,
        now: UnixMillis,
    ) -> Result<bool, DataError> {
        let row = sqlx::query(SET_ACCOUNT_PASSWORD)
            .bind(i64::from(account.0))
            .bind(password_hash)
            .bind(stored_millis(now))
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.is_some())
    }

    pub async fn set_account_username(
        &self,
        account: AccountId,
        username: &str,
        now: UnixMillis,
    ) -> Result<Option<AccountRow>, DataError> {
        let username = username.to_lowercase();
        let updated = sqlx::query(SET_ACCOUNT_USERNAME)
            .bind(i64::from(account.0))
            .bind(username.as_str())
            .bind(stored_millis(now))
            .fetch_optional(&self.pool)
            .await;

        match updated {
            Ok(row) => row.as_ref().map(account_row).transpose(),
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
        let updated = sqlx::query(SET_ACCOUNT_EMAIL)
            .bind(i64::from(account.0))
            .bind(email.as_deref())
            .bind(verified_at.map(stored_millis))
            .bind(stored_millis(now))
            .fetch_optional(&self.pool)
            .await;

        match updated {
            Ok(row) => Ok(row.is_some()),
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
        let row = sqlx::query(DELETE_API_KEY)
            .bind(name)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.is_some())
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
        let row = sqlx::query(UNLINK_IDENTITY)
            .bind(i64::from(account.0))
            .bind(provider)
            .bind(subject)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.is_some())
    }

    pub async fn delete_tokens(
        &self,
        account: AccountId,
        kind: TokenKind,
    ) -> Result<u64, DataError> {
        let deleted = sqlx::query(DELETE_TOKENS)
            .bind(i64::from(account.0))
            .bind(i64::from(kind as u8))
            .fetch_all(&self.pool)
            .await?;
        Ok(deleted.len() as u64)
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
            .fetch_all(&self.pool)
            .await?;
        Ok(deleted.len() as u64)
    }

    pub async fn replace_account_permissions(
        &self,
        from: &str,
        to: &str,
        now: UnixMillis,
    ) -> Result<Vec<AccountRow>, DataError> {
        let rows = sqlx::query(REPLACE_PERMISSIONS)
            .bind(from)
            .bind(to)
            .bind(stored_millis(now))
            .fetch_all(&self.pool)
            .await?;
        rows.iter().map(account_row).collect()
    }

    pub async fn list_settings(&self, prefix: &str) -> Result<Vec<SettingRow>, DataError> {
        let rows = sqlx::query(LIST_SETTINGS)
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
        let stored = sqlx::query(PUT_SETTING)
            .bind(row.key.as_str())
            .bind(row.value.as_str())
            .bind(stored_millis(row.updated_at))
            .bind(row.updated_by.as_str())
            .fetch_one(&self.pool)
            .await?;
        Columns::new(&stored, "setting", &row.key).millis("updated_at")
    }

    pub async fn delete_setting(
        &self,
        key: &str,
        by: &str,
        now: UnixMillis,
    ) -> Result<Option<UnixMillis>, DataError> {
        let deleted = sqlx::query(DELETE_SETTING)
            .bind(key)
            .bind(by)
            .bind(stored_millis(now))
            .fetch_optional(&self.pool)
            .await?;
        let Some(deleted) = deleted else {
            return Ok(None);
        };

        Columns::new(&deleted, "setting", key)
            .millis("updated_at")
            .map(Some)
    }

    pub async fn append_audit(&self, row: &AuditRow) -> Result<u64, DataError> {
        let id: i64 = sqlx::query(APPEND_AUDIT)
            .bind(stored_millis(row.at))
            .bind(row.caller.as_str())
            .bind(row.op.as_str())
            .bind(row.region.as_str())
            .bind(row.target_uid.map(|uid| i64::from(uid.0)))
            .bind(row.outcome.as_str())
            .bind(row.line.as_str())
            .bind(row.canonical_line.as_str())
            .fetch_one(&self.pool)
            .await?
            .try_get(0)?;
        read_u64("admin_audit", id, "id", id)
    }

    pub async fn list_audit(&self, filter: &AuditFilter) -> Result<Vec<AuditRow>, DataError> {
        let rows = sqlx::query(LIST_AUDIT)
            .bind(filter.since.map(stored_millis))
            .bind(filter.until.map(stored_millis))
            .bind(filter.caller.as_deref())
            .bind(filter.target_uid.map(|uid| i64::from(uid.0)))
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
            .fetch_all(&self.pool)
            .await?;
        Ok(deleted.len() as u64)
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

            let statement = match DB::NAME {
                "PostgreSQL" => NEXT_UID_POSTGRES,
                _ => NEXT_UID_SQLITE,
            };
            let next: i64 = sqlx::query(statement)
                .fetch_one(&self.pool)
                .await?
                .try_get(0)?;
            if next < i64::from(first.0) {
                self.raise_uid_seq(first).await?;
                continue;
            }

            let Ok(uid) = u32::try_from(next) else {
                return Err(DataError::UidRangeExhausted(first));
            };

            let inserted = sqlx::query(INSERT_UID)
                .bind(next)
                .bind(i64::from(account.0))
                .bind(stored_millis(now))
                .execute(&self.pool)
                .await;
            match inserted {
                Ok(_) => return Ok(Uid(uid)),
                // Either another dbgate gave this account a uid, or an older one took this uid.
                Err(error) if is_unique_violation(&error) => self.raise_uid_seq(first).await?,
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

        let statement = match DB::NAME {
            "PostgreSQL" => RAISE_UID_SEQ_POSTGRES,
            _ => RAISE_UID_SEQ_SQLITE,
        };
        sqlx::query(statement)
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
            .bind(i64::from(uid.0))
            .bind(until.map(stored_millis))
            .bind(until.map(|_| reason))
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
            .bind(i64::from(uid.0))
            .bind(stored_millis(now))
            .bind(stored_millis(purge_after))
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn reactivate_player(&self, uid: Uid) -> Result<bool, DataError> {
        let row = sqlx::query(REACTIVATE_PLAYER)
            .bind(i64::from(uid.0))
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.is_some())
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

    async fn purge_player(&self, uid: i64, now: UnixMillis) -> Result<bool, DataError> {
        let mut purge = self.pool.begin().await?;
        for statement in [MARK_PURGED, TRIM_OFFLINE_OPS] {
            sqlx::query(statement)
                .bind(uid)
                .bind(i64::MAX)
                .execute(&mut *purge)
                .await?;
        }

        for statement in DELETE_PLAYER_DATA {
            sqlx::query(statement)
                .bind(uid)
                .execute(&mut *purge)
                .await?;
        }

        let finished = sqlx::query(FINISH_PLAYER_PURGE)
            .bind(uid)
            .bind(stored_millis(now))
            .fetch_optional(&mut *purge)
            .await?;
        // A reactivate or another instance's purge got there first: undo every delete.
        if finished.is_none() {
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
        let uid = i64::from(write.uid.0);
        let finished = stored_ids(&write.finished_res_collections);
        let written = sqlx::query(SAVE_PLAYER)
            .bind(uid)
            .bind(i64::from(write.data_version.0))
            .bind(write.summary.nickname.as_str())
            .bind(i64::from(write.summary.level))
            .bind(write.blob.as_bytes())
            .bind(stored_millis(now))
            .bind(finished.as_slice())
            .fetch_optional(&self.pool)
            .await?;
        if written.is_some() {
            return Ok(SaveOutcome::Written);
        }

        let stored = sqlx::query(PLAYER_VERSION).bind(uid);

        self.stale(stored, "player", write.uid).await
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
            let written = sqlx::query(SAVE_BLOCK)
                .bind(i64::from(uid.0))
                .bind(i64::from(write.block_id.0))
                .bind(i64::from(write.data_version.0))
                .bind(write.blob.as_bytes())
                .bind(stored_millis(now))
                .fetch_optional(&self.pool)
                .await?;
            let outcome = if written.is_some() {
                SaveOutcome::Written
            } else {
                let stored = sqlx::query(BLOCK_VERSION)
                    .bind(i64::from(uid.0))
                    .bind(i64::from(write.block_id.0));
                self.stale(stored, "block", uid).await?
            };

            outcomes.push((write.block_id, outcome));
        }

        Ok(outcomes)
    }

    pub async fn delete_blocks(&self, uid: Uid, ids: &[BlockId]) -> Result<u64, DataError> {
        let mut deleted = 0;
        for id in ids {
            let row = sqlx::query(DELETE_BLOCK)
                .bind(i64::from(uid.0))
                .bind(i64::from(id.0))
                .fetch_optional(&self.pool)
                .await?;
            deleted += u64::from(row.is_some());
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
        let uid = i64::from(write.uid.0);
        let written = sqlx::query(SAVE_HOME)
            .bind(uid)
            .bind(i64::from(write.data_version.0))
            .bind(write.blob.as_bytes())
            .bind(stored_millis(now))
            .fetch_optional(&self.pool)
            .await?;
        if written.is_some() {
            return Ok(SaveOutcome::Written);
        }

        let stored = sqlx::query(HOME_VERSION).bind(uid);

        self.stale(stored, "home", write.uid).await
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
            .fetch_optional(&self.pool)
            .await?;
        Ok(updated.is_some())
    }

    pub async fn create_multi_blob(
        &self,
        record: &MultiBlobRecord,
        now: UnixMillis,
    ) -> Result<SaveOutcome, DataError> {
        let key = record.key;
        let written = sqlx::query(CREATE_MULTI_BLOB)
            .bind(i64::from(key.kind))
            .bind(i64::from(key.owner))
            .bind(i64::from(key.key))
            .bind(i64::from(record.data_version.0))
            .bind(record.blob.as_slice())
            .bind(stored_millis(now))
            .fetch_optional(&self.pool)
            .await?;
        if written.is_some() {
            return Ok(SaveOutcome::Written);
        }

        let stored = sqlx::query(MULTI_BLOB_VERSION)
            .bind(i64::from(key.kind))
            .bind(i64::from(key.owner))
            .bind(i64::from(key.key));

        self.stale(stored, "multi_blob", multi_blob_label(key))
            .await
    }

    pub async fn delete_multi_blob(
        &self,
        key: MultiBlobKey,
        version: DataVersion,
    ) -> Result<bool, DataError> {
        let row = sqlx::query(DELETE_MULTI_BLOB)
            .bind(i64::from(key.kind))
            .bind(i64::from(key.owner))
            .bind(i64::from(key.key))
            .bind(i64::from(version.0))
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.is_some())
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
            .fetch_optional(&self.pool)
            .await?;
        Ok(inserted.is_some())
    }

    /// The new version, or `None` when no row is at `expected` (any version when `None`).
    pub async fn plugin_kv_update(
        &self,
        plugin: &str,
        key: &str,
        value: &[u8],
        expected: Option<u64>,
    ) -> Result<Option<u64>, DataError> {
        let updated = sqlx::query(PLUGIN_KV_UPDATE)
            .bind(plugin)
            .bind(key)
            .bind(value)
            .bind(expected.map(stored_u64))
            .fetch_optional(&self.pool)
            .await?;
        let Some(updated) = updated else {
            return Ok(None);
        };

        Columns::new(&updated, "plugin_kv", key)
            .u64("version")
            .map(Some)
    }

    pub async fn plugin_kv_remove(
        &self,
        plugin: &str,
        key: &str,
        expected: Option<u64>,
    ) -> Result<Option<u64>, DataError> {
        let removed = sqlx::query(PLUGIN_KV_REMOVE)
            .bind(plugin)
            .bind(key)
            .bind(expected.map(stored_u64))
            .fetch_optional(&self.pool)
            .await?;
        removed
            .map(|removed| Columns::new(&removed, "plugin_kv", key).u64("version"))
            .transpose()
    }

    /// The upsert's `WHERE` failed, so a row exists and holds this version or a newer one.
    async fn stale<'q>(
        &self,
        version: sqlx::query::Query<'q, DB, DB::Arguments>,
        table: &'static str,
        key: impl Display,
    ) -> Result<SaveOutcome, DataError> {
        let row = version.fetch_one(&self.pool).await?;
        let stored = Columns::new(&row, table, key).u32("data_version")?;

        Ok(SaveOutcome::Stale { stored: DataVersion(stored) })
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
        let request_bits = request_id.map_or(0, |id| stored_bits(id.0));
        let mut lost = None;
        for _ in 0..INSERT_ATTEMPTS {
            if let Some(seq) = self.queued_request(uid, request_bits).await? {
                return Ok((seq, false));
            }

            let statement = match DB::NAME {
                "PostgreSQL" => APPEND_OFFLINE_OP_LOCKED,
                _ => APPEND_OFFLINE_OP,
            };

            let inserted = sqlx::query(statement)
                .bind(i64::from(uid.0))
                .bind(i64::from(kind))
                .bind(payload)
                .bind(stored_millis(now))
                .bind(MAX_PENDING_OFFLINE_OPS)
                .bind(request_bits)
                .fetch_optional(&self.pool)
                .await;
            match inserted {
                Ok(Some(row)) => {
                    let seq: i64 = row.try_get(0)?;
                    return Ok((OfflineOpSeq(read_u64("offline_op", uid, "seq", seq)?), true));
                }
                Ok(None) => return Err(DataError::OfflineQueueFull(uid)),
                // A racer took the seq or queued this request id; the next pass tells which.
                Err(error) if is_unique_violation(&error) => lost = Some(error),
                Err(error) => return Err(error.into()),
            }
        }

        Err(lost.expect("the loop ran at least once").into())
    }

    /// `request_bits` 0 is no request id, so nothing is ever queued under it.
    async fn queued_request(
        &self,
        uid: Uid,
        request_bits: i64,
    ) -> Result<Option<OfflineOpSeq>, DataError> {
        if request_bits == 0 {
            return Ok(None);
        }

        // Live first: a trim copies the row out before deleting it, so one of the two holds it.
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
        let issued = self.last_issued_offline_op(uid).await?;
        if upto > issued {
            return Err(DataError::TrimPastIssued { uid, upto, issued });
        }

        let mut parked = 0;
        for &(seq, reason) in dead {
            let row = sqlx::query(PARK_LIVE_OFFLINE_OP)
                .bind(i64::from(uid.0))
                .bind(stored_u64(seq.0))
                .bind(reason)
                .bind(stored_bits(random_replay_request()))
                .bind(stored_millis(now))
                .fetch_optional(&self.pool)
                .await?;
            parked += u64::from(row.is_some());
        }

        for statement in [MARK_TRIMMED, KEEP_TRIMMED_REQUESTS] {
            sqlx::query(statement)
                .bind(i64::from(uid.0))
                .bind(stored_u64(upto.0))
                .execute(&self.pool)
                .await?;
        }

        for &(seq, _) in dead {
            sqlx::query(FORGET_PARKED_REQUEST)
                .bind(i64::from(uid.0))
                .bind(stored_u64(seq.0))
                .execute(&self.pool)
                .await?;
        }

        let removed = sqlx::query(TRIM_OFFLINE_OPS)
            .bind(i64::from(uid.0))
            .bind(stored_u64(upto.0))
            .fetch_all(&self.pool)
            .await?;

        Ok((removed.len() as u64, parked))
    }

    /// Issued seqs only grow, so a trim checked against this stays valid without a lock.
    async fn last_issued_offline_op(&self, uid: Uid) -> Result<OfflineOpSeq, DataError> {
        let row = sqlx::query(LAST_ISSUED_OFFLINE_OP)
            .bind(i64::from(uid.0))
            .fetch_one(&self.pool)
            .await?;
        Columns::new(&row, "offline_op", uid)
            .u64("issued")
            .map(OfflineOpSeq)
    }

    pub async fn park_offline_op(&self, op: &DeadOfflineOpRow) -> Result<(), DataError> {
        sqlx::query(PARK_OFFLINE_OP)
            .bind(i64::from(op.uid.0))
            .bind(stored_u64(op.op.seq.0))
            .bind(i64::from(op.op.kind))
            .bind(op.op.payload.as_slice())
            .bind(op.reason.as_str())
            .bind(stored_bits(op.replay_request))
            .bind(stored_millis(op.op.created_at))
            .bind(stored_millis(op.parked_at))
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn dead_offline_ops(
        &self,
        uid: Option<Uid>,
        after: (Uid, OfflineOpSeq),
        limit: u32,
    ) -> Result<Vec<DeadOfflineOpRow>, DataError> {
        let rows = sqlx::query(DEAD_OFFLINE_OPS)
            .bind(uid.map(|uid| i64::from(uid.0)))
            .bind(i64::from(after.0.0))
            .bind(stored_u64(after.1.0))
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
        let row = sqlx::query(DELETE_DEAD_OFFLINE_OP)
            .bind(i64::from(uid.0))
            .bind(stored_u64(seq.0))
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.is_some())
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
                .execute(&self.pool)
                .await;
            match inserted {
                Ok(_) => return Ok(()),
                Err(error) if is_unique_violation(&error) => lost = Some(error),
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

/// Newest first: `$2` onwards are the types, then `since`, the limit and the offset.
fn gacha_records_query(types: usize) -> String {
    let since = types + 2;
    let slots: Vec<String> = (2..since).map(|slot| format!("${slot}")).collect();

    format!(
        "SELECT gacha_type, seq, schedule_id, item_id, at FROM gacha_record \
         WHERE uid = $1 AND gacha_type IN ({}) AND at >= ${since} ORDER BY at DESC, seq DESC \
         LIMIT ${} OFFSET ${}",
        slots.join(", "),
        since + 1,
        since + 2,
    )
}

/// Reads typed columns, turning anything that doesn't fit its Rust type into `Corrupt`.
pub(crate) struct Columns<'r, R> {
    row: &'r R,
    table: &'static str,
    key: String,
}

impl<'r, R> Columns<'r, R>
where
    R: Row,
    for<'a> &'a str: ColumnIndex<R>,
    for<'a> i64: Decode<'a, R::Database> + Type<R::Database>,
    for<'a> String: Decode<'a, R::Database> + Type<R::Database>,
    for<'a> Vec<u8>: Decode<'a, R::Database> + Type<R::Database>,
{
    pub(crate) fn new(row: &'r R, table: &'static str, key: impl Display) -> Self {
        Self { row, table, key: key.to_string() }
    }

    pub(crate) fn corrupt(&self, column: &'static str, detail: impl Display) -> DataError {
        DataError::Corrupt {
            table: self.table,
            key: self.key.clone(),
            column,
            detail: detail.to_string(),
        }
    }

    pub(crate) fn int(&self, column: &'static str) -> Result<i64, DataError> {
        Ok(self.row.try_get(column)?)
    }

    pub(crate) fn u32(&self, column: &'static str) -> Result<u32, DataError> {
        let value = self.int(column)?;
        u32::try_from(value).map_err(|_| self.corrupt(column, value))
    }

    pub(crate) fn opt_u32(&self, column: &'static str) -> Result<Option<u32>, DataError> {
        let value: Option<i64> = self.row.try_get(column)?;
        value
            .map(|value| u32::try_from(value).map_err(|_| self.corrupt(column, value)))
            .transpose()
    }

    pub(crate) fn u64(&self, column: &'static str) -> Result<u64, DataError> {
        let value = self.int(column)?;
        u64::try_from(value).map_err(|_| self.corrupt(column, value))
    }

    pub(crate) fn millis(&self, column: &'static str) -> Result<UnixMillis, DataError> {
        self.u64(column).map(UnixMillis)
    }

    pub(crate) fn opt_millis(&self, column: &'static str) -> Result<Option<UnixMillis>, DataError> {
        let value: Option<i64> = self.row.try_get(column)?;
        value
            .map(|value| {
                u64::try_from(value)
                    .map(UnixMillis)
                    .map_err(|_| self.corrupt(column, value))
            })
            .transpose()
    }

    pub(crate) fn text(&self, column: &'static str) -> Result<String, DataError> {
        Ok(self.row.try_get(column)?)
    }

    pub(crate) fn opt_text(&self, column: &'static str) -> Result<Option<String>, DataError> {
        Ok(self.row.try_get(column)?)
    }

    pub(crate) fn bytes(&self, column: &'static str) -> Result<Vec<u8>, DataError> {
        Ok(self.row.try_get(column)?)
    }

    /// A NULL reads as no ids.
    ///
    /// A length off a multiple of 4 is corrupt.
    pub(crate) fn ids(&self, column: &'static str) -> Result<Vec<u32>, DataError> {
        let stored: Option<Vec<u8>> = self.row.try_get(column)?;
        let stored = stored.unwrap_or_default();
        if !stored.len().is_multiple_of(4) {
            return Err(self.corrupt(column, format!("{} bytes", stored.len())));
        }

        let (ids, _) = stored.as_chunks::<4>();

        Ok(ids.iter().map(|id| u32::from_le_bytes(*id)).collect())
    }
}

pub(crate) fn plugin_kv_row<R>(row: &R, plugin: &str) -> Result<PluginKvRow, DataError>
where
    R: Row,
    for<'a> &'a str: ColumnIndex<R>,
    for<'a> i64: Decode<'a, R::Database> + Type<R::Database>,
    for<'a> String: Decode<'a, R::Database> + Type<R::Database>,
    for<'a> Vec<u8>: Decode<'a, R::Database> + Type<R::Database>,
{
    let key: String = row.try_get("key")?;
    let columns = Columns::new(row, "plugin_kv", format!("{plugin}/{key}"));

    Ok(PluginKvRow {
        value: columns.bytes("value")?,
        version: columns.u64("version")?,
        key,
    })
}

pub(crate) fn multi_blob_label(key: MultiBlobKey) -> String {
    format!("{}/{}/{}", key.kind, key.owner, key.key)
}

pub(crate) fn multi_blob_record<R>(row: &R) -> Result<MultiBlobRecord, DataError>
where
    R: Row,
    for<'a> &'a str: ColumnIndex<R>,
    for<'a> i64: Decode<'a, R::Database> + Type<R::Database>,
    for<'a> String: Decode<'a, R::Database> + Type<R::Database>,
    for<'a> Vec<u8>: Decode<'a, R::Database> + Type<R::Database>,
{
    let kind: i64 = row.try_get("kind")?;
    let owner: i64 = row.try_get("owner")?;
    let key: i64 = row.try_get("key")?;
    let columns = Columns::new(row, "multi_blob", format!("{kind}/{owner}/{key}"));
    let kind = u16::try_from(kind).map_err(|_| columns.corrupt("kind", kind))?;
    let key = MultiBlobKey {
        kind,
        owner: columns.u32("owner")?,
        key: columns.u32("key")?,
    };

    Ok(MultiBlobRecord {
        key,
        data_version: DataVersion(columns.u32("data_version")?),
        blob: columns.bytes("blob")?,
    })
}

pub(crate) fn account_row<R>(row: &R) -> Result<AccountRow, DataError>
where
    R: Row,
    for<'a> &'a str: ColumnIndex<R>,
    for<'a> i64: Decode<'a, R::Database> + Type<R::Database>,
    for<'a> String: Decode<'a, R::Database> + Type<R::Database>,
    for<'a> Vec<u8>: Decode<'a, R::Database> + Type<R::Database>,
{
    let id: i64 = row.try_get("id")?;
    let columns = Columns::new(row, "account", id);
    let permissions = columns.text("permissions")?;

    Ok(AccountRow {
        id: AccountId(columns.u32("id")?),
        username: columns.text("username")?,
        email: columns.opt_text("email")?,
        password_hash: columns.text("password_hash")?,
        permissions: PermissionSet::parse(&permissions)
            .map_err(|error| columns.corrupt("permissions", error))?,
        banned_until: columns.opt_millis("banned_until")?,
        ban_reason: columns.opt_text("ban_reason")?,
        deleted_at: columns.opt_millis("deleted_at")?,
        purge_after: columns.opt_millis("purge_after")?,
        created_at: columns.millis("created_at")?,
        updated_at: columns.millis("updated_at")?,
        password_changed_at: columns.millis("password_changed_at")?,
        country: columns.text("country")?,
        email_verified_at: columns.opt_millis("email_verified_at")?,
        username_chosen: columns.int("username_chosen")? != 0,
    })
}

pub(crate) fn token_row<R>(row: &R, key: &str) -> Result<TokenRow, DataError>
where
    R: Row,
    for<'a> &'a str: ColumnIndex<R>,
    for<'a> i64: Decode<'a, R::Database> + Type<R::Database>,
    for<'a> String: Decode<'a, R::Database> + Type<R::Database>,
    for<'a> Vec<u8>: Decode<'a, R::Database> + Type<R::Database>,
{
    let columns = Columns::new(row, "account_token", key);
    let kind = columns.int("kind")?;

    Ok(TokenRow {
        token_key: columns.text("token_key")?,
        account_id: AccountId(columns.u32("account_id")?),
        kind: token_kind(kind).ok_or_else(|| columns.corrupt("kind", kind))?,
        created_at: columns.millis("created_at")?,
        expires_at: columns.millis("expires_at")?,
        detail: columns.opt_text("detail")?,
    })
}

pub(crate) fn api_key_row<R>(row: &R) -> Result<ApiKeyRow, DataError>
where
    R: Row,
    for<'a> &'a str: ColumnIndex<R>,
    for<'a> i64: Decode<'a, R::Database> + Type<R::Database>,
    for<'a> String: Decode<'a, R::Database> + Type<R::Database>,
    for<'a> Vec<u8>: Decode<'a, R::Database> + Type<R::Database>,
{
    let name: String = row.try_get("name")?;
    let columns = Columns::new(row, "api_key", &name);

    Ok(ApiKeyRow {
        key_hash: columns.text("key_hash")?,
        created_at: columns.millis("created_at")?,
        created_by: columns.text("created_by")?,
        name,
    })
}

pub(crate) fn identity_row<R>(row: &R) -> Result<IdentityRow, DataError>
where
    R: Row,
    for<'a> &'a str: ColumnIndex<R>,
    for<'a> i64: Decode<'a, R::Database> + Type<R::Database>,
    for<'a> String: Decode<'a, R::Database> + Type<R::Database>,
    for<'a> Vec<u8>: Decode<'a, R::Database> + Type<R::Database>,
{
    let provider: String = row.try_get("provider")?;
    let subject: String = row.try_get("subject")?;
    let columns = Columns::new(row, "account_identity", format!("{provider}/{subject}"));

    Ok(IdentityRow {
        account_id: AccountId(columns.u32("account_id")?),
        created_at: columns.millis("created_at")?,
        provider,
        subject,
    })
}

pub(crate) fn uid_row<R>(row: &R, key: impl Display) -> Result<UidRow, DataError>
where
    R: Row,
    for<'a> &'a str: ColumnIndex<R>,
    for<'a> i64: Decode<'a, R::Database> + Type<R::Database>,
    for<'a> String: Decode<'a, R::Database> + Type<R::Database>,
    for<'a> Vec<u8>: Decode<'a, R::Database> + Type<R::Database>,
{
    let columns = Columns::new(row, "player_uid", key);
    Ok(UidRow {
        uid: Uid(columns.u32("uid")?),
        account_id: AccountId(columns.u32("account_id")?),
        banned_until: columns.opt_millis("banned_until")?,
        ban_reason: columns.opt_text("ban_reason")?,
        deleted_at: columns.opt_millis("deleted_at")?,
        purge_after: columns.opt_millis("purge_after")?,
    })
}

pub(crate) fn block_version<R>(row: &R, uid: Uid) -> Result<(BlockId, DataVersion), DataError>
where
    R: Row,
    for<'a> &'a str: ColumnIndex<R>,
    for<'a> i64: Decode<'a, R::Database> + Type<R::Database>,
    for<'a> String: Decode<'a, R::Database> + Type<R::Database>,
    for<'a> Vec<u8>: Decode<'a, R::Database> + Type<R::Database>,
{
    let columns = Columns::new(row, "block", uid);
    let block_id = BlockId(columns.u32("block_id")?);

    Ok((block_id, DataVersion(columns.u32("data_version")?)))
}

pub(crate) fn block_record<R>(row: &R, uid: Uid) -> Result<BlockRecord, DataError>
where
    R: Row,
    for<'a> &'a str: ColumnIndex<R>,
    for<'a> i64: Decode<'a, R::Database> + Type<R::Database>,
    for<'a> String: Decode<'a, R::Database> + Type<R::Database>,
    for<'a> Vec<u8>: Decode<'a, R::Database> + Type<R::Database>,
{
    let columns = Columns::new(row, "block", uid);
    Ok(BlockRecord {
        block_id: BlockId(columns.u32("block_id")?),
        data_version: DataVersion(columns.u32("data_version")?),
        blob: SealedBlob::from_stored(columns.bytes("blob")?),
    })
}

pub(crate) fn offline_op_row<R>(columns: &Columns<'_, R>) -> Result<OfflineOpRow, DataError>
where
    R: Row,
    for<'a> &'a str: ColumnIndex<R>,
    for<'a> i64: Decode<'a, R::Database> + Type<R::Database>,
    for<'a> String: Decode<'a, R::Database> + Type<R::Database>,
    for<'a> Vec<u8>: Decode<'a, R::Database> + Type<R::Database>,
{
    Ok(OfflineOpRow {
        seq: OfflineOpSeq(columns.u64("seq")?),
        kind: columns.u32("kind")?,
        payload: columns.bytes("payload")?,
        created_at: columns.millis("created_at")?,
    })
}

pub(crate) fn is_unique_violation(error: &sqlx::Error) -> bool {
    matches!(error, sqlx::Error::Database(database) if database.is_unique_violation())
}

/// Applies what the database lacks and returns how many that was.
///
/// A newer unknown one errors.
pub(crate) async fn migrate(
    migrator: &Migrator,
    connection: &mut impl Migrate,
) -> Result<usize, DataError> {
    if is_current(migrator, connection).await {
        return Ok(0);
    }

    // Lock before reading the ledger; Postgres advisory locks nest, so `run_direct` relocks.
    connection.lock().await?;
    connection
        .ensure_migrations_table(&migrator.table_name)
        .await?;

    let applied = connection
        .list_applied_migrations(&migrator.table_name)
        .await?;
    let pending = migrator
        .iter()
        .filter(|migration| migration.migration_type.is_up_migration())
        .filter(|migration| applied.iter().all(|done| done.version != migration.version))
        .count();

    // Not `Migrator::run`: its `Acquire` bound leaves `Store::connect` not provably `Send`.
    migrator.run_direct(None, connection, false).await?;
    connection.unlock().await?;

    Ok(pending)
}

/// Does the ledger hold exactly the embedded migrations, clean? An error answers no.
pub(crate) async fn is_current(migrator: &Migrator, connection: &mut impl Migrate) -> bool {
    let table = &migrator.table_name;
    let ledger = async {
        let dirty = connection.dirty_version(table).await?;
        Ok::<_, MigrateError>((dirty, connection.list_applied_migrations(table).await?))
    };
    let applied = match ledger.await {
        Ok((None, applied)) => applied,
        Ok((Some(_), _)) => return false,
        Err(error) => {
            debug!("ledger read failed, taking the locked path: {error}");
            return false;
        }
    };

    let mut embedded = migrator
        .iter()
        .filter(|migration| migration.migration_type.is_up_migration());
    applied.len() == embedded.clone().count()
        && embedded.all(|migration| {
            applied.iter().any(|done| {
                done.version == migration.version && done.checksum == migration.checksum
            })
        })
}
