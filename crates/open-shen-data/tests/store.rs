#![cfg(feature = "sqlite")]

use std::collections::BTreeSet;
use std::num::NonZeroU64;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

#[cfg(feature = "mongodb")]
use ::mongodb::bson::{Binary, Document, doc, spec::BinarySubtype};
use metrics_util::debugging::{DebugValue, DebuggingRecorder};
use open_shen_data::{
    AccountRow, ApiKeyRow, AuditFilter, AuditRow, BAN_PERMANENT, Backend, BlobKind, BlockWrite,
    DataError, DataVersion, DatabaseConfig, DeadOfflineOpRow, GachaRecordWrite, HomeWrite,
    IdentityRow, MultiBlobKey, MultiBlobRecord, NewAccount, OfflineOpRequestId, OfflineOpRow,
    OfflineOpSeq, PLUGIN_KV_MAX_ROWS, PlayerSummary, PlayerWrite, PluginKvExpect, PluginKvRow,
    PluginKvWrite, PluginKvWritten, SaveOutcome, SealedBlob, SettingRow, Store, TokenKind,
    TokenRow,
};
use open_shen_types::{AccountId, BlockId, ItemId, PermissionSet, Uid, UnixMillis};

#[cfg(feature = "postgres")]
const POSTGRES_URL_VAR: &str = "OPEN_SHEN_TEST_POSTGRES_URL";
#[cfg(feature = "mysql")]
const MYSQL_URL_VAR: &str = "OPEN_SHEN_TEST_MYSQL_URL";
/// A replica set or mongos URL without a database path, such as `mongodb://host/?replicaSet=rs0`.
#[cfg(feature = "mongodb")]
const MONGODB_URL_VAR: &str = "OPEN_SHEN_TEST_MONGODB_URL";
#[cfg(feature = "mongodb")]
const MONGODB_STANDALONE_URL_VAR: &str = "OPEN_SHEN_TEST_MONGODB_STANDALONE_URL";
/// Mongod's own startup warning threshold.
///
/// A run opens thousands of WiredTiger files.
#[cfg(feature = "mongodb")]
const MONGODB_MIN_OPEN_FILES: i32 = 64_000;
const FIRST_UID: Uid = Uid(100_000_000);

static NEXT_DATABASE: AtomicU32 = AtomicU32::new(0);

struct TestDb {
    url: String,
    backend: Backend,
    cleanup: Cleanup,
}

enum Cleanup {
    Nothing,
    File(PathBuf),
    #[cfg(feature = "postgres")]
    Postgres {
        admin_url: String,
        schema: String,
    },
    #[cfg(feature = "mysql")]
    MySql {
        admin_url: String,
        database: String,
    },
    #[cfg(feature = "mongodb")]
    MongoDb,
}

#[cfg(feature = "postgres")]
const CREATE_SCHEMA: &str = "DO $$ BEGIN \
    EXECUTE format('CREATE SCHEMA %I', current_setting('open_shen.test_schema')); END $$";
#[cfg(feature = "postgres")]
const DROP_SCHEMA: &str = "DO $$ BEGIN \
    EXECUTE format('DROP SCHEMA %I CASCADE', current_setting('open_shen.test_schema')); END $$";

/// Identifiers can't be bound, so the schema name reaches `%I` through a session setting.
#[cfg(feature = "postgres")]
async fn on_test_schema(admin_url: &str, schema: &str, statement: &'static str) {
    use sqlx::Connection;

    let mut admin = sqlx::PgConnection::connect(admin_url).await.unwrap();
    sqlx::query("SELECT set_config('open_shen.test_schema', $1, false)")
        .bind(schema)
        .execute(&mut admin)
        .await
        .unwrap();
    sqlx::raw_sql(statement).execute(&mut admin).await.unwrap();
}

#[cfg(feature = "mysql")]
const CREATE_DATABASE_MYSQL: &str = "SET @s = CONCAT('CREATE DATABASE `', @test_database, '`'); \
    PREPARE s FROM @s; EXECUTE s; DEALLOCATE PREPARE s";
#[cfg(feature = "mysql")]
const DROP_DATABASE_MYSQL: &str = "SET @s = CONCAT('DROP DATABASE `', @test_database, '`'); \
    PREPARE s FROM @s; EXECUTE s; DEALLOCATE PREPARE s";

/// Identifiers can't be bound, so the database name reaches `PREPARE` through a user variable.
#[cfg(feature = "mysql")]
async fn on_test_database(admin_url: &str, database: &str, statement: &'static str) {
    use sqlx::Connection;

    let mut admin = sqlx::MySqlConnection::connect(admin_url).await.unwrap();
    sqlx::query("SET @test_database = ?")
        .bind(database)
        .execute(&mut admin)
        .await
        .unwrap();
    sqlx::raw_sql(statement).execute(&mut admin).await.unwrap();
}

/// Puts `database` into a URL that names none, keeping its query string.
#[cfg(feature = "mongodb")]
fn mongodb_url(base: &str, database: &str) -> String {
    let (address, query) = base.split_once('?').unwrap_or((base, ""));
    let address = address.trim_end_matches('/');

    match query {
        "" => format!("{address}/{database}"),
        query => format!("{address}/{database}?{query}"),
    }
}

/// WiredTiger aborts mongod when it runs out of files, so every later test fails on an EOF.
#[cfg(feature = "mongodb")]
async fn assert_mongodb_open_files(base: &str) {
    static CHECKED: tokio::sync::OnceCell<()> = tokio::sync::OnceCell::const_new();

    CHECKED.get_or_init(|| check_mongodb_open_files(base)).await;
}

#[cfg(feature = "mongodb")]
async fn check_mongodb_open_files(base: &str) {
    use ::mongodb::bson::Bson;
    use ::mongodb::error::{CommandError, ErrorKind};

    const UNAUTHORIZED: i32 = 13;

    let client = ::mongodb::Client::with_uri_str(base).await.unwrap();
    let admin = client.database("admin");

    // mongos answers for itself, never for the shards' mongod.
    let hello = admin.run_command(doc! { "hello": 1 }).await.unwrap();
    if hello.get_str("msg").is_ok_and(|msg| msg == "isdbgrid") {
        return;
    }

    let host = match admin.run_command(doc! { "hostInfo": 1 }).await {
        Ok(host) => host,
        Err(error) => match &*error.kind {
            // hostInfo needs clusterMonitor; a user without it runs unchecked.
            ErrorKind::Command(CommandError { code: UNAUTHORIZED, .. }) => return,
            _ => panic!("hostInfo failed: {error}"),
        },
    };

    // Only Linux reports the limit.
    let extra = host.get_document("extra").ok();
    let limit = match extra.and_then(|extra| extra.get("maxOpenFiles")) {
        None => return,
        Some(Bson::Int32(limit)) => *limit,
        Some(other) => panic!("hostInfo reports maxOpenFiles as {other:?}, not an int32"),
    };

    assert!(
        limit >= MONGODB_MIN_OPEN_FILES,
        "mongod may open {limit} files, the suite needs {MONGODB_MIN_OPEN_FILES}: raise its \
         limit, with `--ulimit nofile={MONGODB_MIN_OPEN_FILES}:{MONGODB_MIN_OPEN_FILES}` on \
         `docker run`"
    );
}

#[cfg(any(feature = "postgres", feature = "mysql", feature = "mongodb"))]
fn test_database_name() -> String {
    format!(
        "open_shen_test_{}_{}",
        std::process::id(),
        NEXT_DATABASE.fetch_add(1, Ordering::Relaxed)
    )
}

impl TestDb {
    async fn sqlite_memory() -> Option<Self> {
        Some(Self {
            url: "sqlite::memory:".into(),
            backend: Backend::Sqlite,
            cleanup: Cleanup::Nothing,
        })
    }

    async fn sqlite_file() -> Option<Self> {
        let path = std::env::temp_dir().join(format!(
            "open-shen-data-{}-{}.db",
            std::process::id(),
            NEXT_DATABASE.fetch_add(1, Ordering::Relaxed)
        ));
        Some(Self {
            url: format!("sqlite://{}", path.display()),
            backend: Backend::Sqlite,
            cleanup: Cleanup::File(path),
        })
    }

    #[cfg(feature = "postgres")]
    async fn postgres() -> Option<Self> {
        use sqlx::ConnectOptions;

        let admin_url = std::env::var(POSTGRES_URL_VAR).ok()?;
        let schema = test_database_name();
        on_test_schema(&admin_url, &schema, CREATE_SCHEMA).await;

        let options: sqlx::postgres::PgConnectOptions = admin_url.parse().unwrap();
        // `to_url_lossy` drops `options` but always ends in a query string, so append to it.
        let url = format!("{}&options[search_path]={schema}", options.to_url_lossy());

        Some(Self {
            url,
            backend: Backend::Postgres,
            cleanup: Cleanup::Postgres { admin_url, schema },
        })
    }

    #[cfg(feature = "mysql")]
    async fn mysql() -> Option<Self> {
        Self::mysql_named(test_database_name()).await
    }

    #[cfg(feature = "mysql")]
    async fn mysql_named(database: String) -> Option<Self> {
        use sqlx::ConnectOptions;

        let admin_url = std::env::var(MYSQL_URL_VAR).ok()?;
        on_test_database(&admin_url, &database, CREATE_DATABASE_MYSQL).await;

        let options: sqlx::mysql::MySqlConnectOptions = admin_url.parse().unwrap();
        let url = options.database(&database).to_url_lossy().to_string();

        Some(Self {
            url,
            backend: Backend::MySql,
            cleanup: Cleanup::MySql { admin_url, database },
        })
    }

    #[cfg(feature = "mongodb")]
    async fn mongodb() -> Option<Self> {
        let base = std::env::var(MONGODB_URL_VAR).ok()?;
        assert_mongodb_open_files(&base).await;

        Some(Self {
            url: mongodb_url(&base, &test_database_name()),
            backend: Backend::MongoDb,
            cleanup: Cleanup::MongoDb,
        })
    }

    async fn store(&self) -> Store {
        Store::connect(&config(&self.url)).await.unwrap()
    }

    #[cfg(feature = "mongodb")]
    async fn mongo(&self) -> ::mongodb::Database {
        let client = ::mongodb::Client::with_uri_str(&self.url).await.unwrap();
        client.default_database().unwrap()
    }

    async fn scalar(&self, sql: &'static str) -> i64 {
        match self.backend {
            Backend::Sqlite => {
                let pool = sqlx::SqlitePool::connect(&self.url).await.unwrap();
                sqlx::query_scalar(sql).fetch_one(&pool).await.unwrap()
            }
            #[cfg(feature = "postgres")]
            Backend::Postgres => {
                let pool = sqlx::PgPool::connect(&self.url).await.unwrap();
                sqlx::query_scalar(sql).fetch_one(&pool).await.unwrap()
            }
            #[cfg(feature = "mysql")]
            Backend::MySql => {
                let pool = sqlx::MySqlPool::connect(&self.url).await.unwrap();
                sqlx::query_scalar(sql).fetch_one(&pool).await.unwrap()
            }
            // MongoDB, or a backend this build leaves out.
            #[allow(unreachable_patterns)]
            _ => unreachable!("{:?} runs no sql tests in this build", self.backend),
        }
    }

    async fn run(&self, sql: &'static str) {
        match self.backend {
            Backend::Sqlite => {
                let pool = sqlx::SqlitePool::connect(&self.url).await.unwrap();
                sqlx::raw_sql(sql).execute(&pool).await.unwrap();
            }
            #[cfg(feature = "postgres")]
            Backend::Postgres => {
                let pool = sqlx::PgPool::connect(&self.url).await.unwrap();
                sqlx::raw_sql(sql).execute(&pool).await.unwrap();
            }
            #[cfg(feature = "mysql")]
            Backend::MySql => {
                let pool = sqlx::MySqlPool::connect(&self.url).await.unwrap();
                sqlx::raw_sql(sql).execute(&pool).await.unwrap();
            }
            // MongoDB, or a backend this build leaves out.
            #[allow(unreachable_patterns)]
            _ => unreachable!("{:?} runs no sql tests in this build", self.backend),
        }
    }

    async fn insert_future_migration(&self) {
        const SQL: &str = "INSERT INTO _sqlx_migrations \
            (version, description, success, checksum, execution_time) \
            VALUES (9999, 'from a newer binary', TRUE, $1, 0)";
        #[cfg(feature = "mysql")]
        const MYSQL: &str = "INSERT INTO _sqlx_migrations \
            (version, description, success, checksum, execution_time) \
            VALUES (9999, 'from a newer binary', TRUE, ?, 0)";
        match self.backend {
            Backend::Sqlite => {
                let pool = sqlx::SqlitePool::connect(&self.url).await.unwrap();
                sqlx::query(SQL)
                    .bind(vec![0u8])
                    .execute(&pool)
                    .await
                    .unwrap();
            }
            #[cfg(feature = "postgres")]
            Backend::Postgres => {
                let pool = sqlx::PgPool::connect(&self.url).await.unwrap();
                sqlx::query(SQL)
                    .bind(vec![0u8])
                    .execute(&pool)
                    .await
                    .unwrap();
            }
            #[cfg(feature = "mysql")]
            Backend::MySql => {
                let pool = sqlx::MySqlPool::connect(&self.url).await.unwrap();
                sqlx::query(MYSQL)
                    .bind(vec![0u8])
                    .execute(&pool)
                    .await
                    .unwrap();
            }
            #[cfg(feature = "mongodb")]
            Backend::MongoDb => {
                let counter = self.mongo().await.collection::<Document>("counter");
                let newer = doc! { "$set": { "version": 9999_i64 } };
                let schema = counter.update_one(doc! { "_id": "schema" }, newer);
                schema.upsert(true).await.unwrap();
            }
            // A backend this build leaves out.
            #[allow(unreachable_patterns)]
            _ => unreachable!("{:?} is not in this build", self.backend),
        }
    }

    /// The database an older binary leaves: migrations up to `last`, then `seed`.
    async fn migrate_up_to(&self, last: &str, seed: &'static str) {
        let dir = std::env::temp_dir().join(format!(
            "open-shen-data-migrations-{}-{}",
            std::process::id(),
            NEXT_DATABASE.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        for name in migration_files(&self.migration_dir()) {
            if name.as_str() <= last {
                std::fs::copy(self.migration_dir().join(&name), dir.join(&name)).unwrap();
            }
        }

        let migrator = sqlx::migrate::Migrator::new(dir.as_path()).await.unwrap();
        match self.backend {
            Backend::Sqlite => {
                let options: sqlx::sqlite::SqliteConnectOptions = self.url.parse().unwrap();
                let pool = sqlx::SqlitePool::connect_with(options.create_if_missing(true))
                    .await
                    .unwrap();
                migrator.run(&pool).await.unwrap();
                sqlx::raw_sql(seed).execute(&pool).await.unwrap();
                pool.close().await;
            }
            #[cfg(feature = "postgres")]
            Backend::Postgres => {
                let pool = sqlx::PgPool::connect(&self.url).await.unwrap();
                migrator.run(&pool).await.unwrap();
                sqlx::raw_sql(seed).execute(&pool).await.unwrap();
                pool.close().await;
            }
            #[cfg(feature = "mysql")]
            Backend::MySql => {
                let pool = sqlx::MySqlPool::connect(&self.url).await.unwrap();
                migrator.run(&pool).await.unwrap();
                sqlx::raw_sql(seed).execute(&pool).await.unwrap();
                pool.close().await;
            }
            // MongoDB, or a backend this build leaves out.
            #[allow(unreachable_patterns)]
            _ => unreachable!("{:?} runs no sql tests in this build", self.backend),
        }

        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A connection holding the lock `connect` migrates under, released on drop.
    #[cfg(any(feature = "postgres", feature = "mysql"))]
    async fn hold_migration_lock(&self) -> Box<dyn std::any::Any> {
        use sqlx::Connection;

        match self.backend {
            #[cfg(feature = "postgres")]
            Backend::Postgres => {
                use sqlx::migrate::Migrate;

                let mut connection = sqlx::PgConnection::connect(&self.url).await.unwrap();
                connection.lock().await.unwrap();
                Box::new(connection)
            }
            #[cfg(feature = "mysql")]
            Backend::MySql => {
                let sql = "SELECT GET_LOCK(CONCAT('open_shen_migrate.', SHA1(DATABASE())), 600)";
                let mut connection = sqlx::MySqlConnection::connect(&self.url).await.unwrap();
                let locked: Option<i64> = sqlx::query_scalar(sql)
                    .fetch_one(&mut connection)
                    .await
                    .unwrap();
                assert_eq!(locked, Some(1));
                Box::new(connection)
            }
            // A backend this build leaves out.
            #[allow(unreachable_patterns)]
            _ => unreachable!("{:?} has no migration lock", self.backend),
        }
    }

    fn migration_dir(&self) -> PathBuf {
        let name = match self.backend {
            Backend::Sqlite => "sqlite",
            Backend::Postgres => "postgres",
            Backend::MySql => "mysql",
            Backend::MongoDb => unreachable!("mongodb has no migration files"),
        };
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("migrations")
            .join(name)
    }

    async fn cleanup(self) {
        match self.cleanup {
            Cleanup::Nothing => {}
            Cleanup::File(path) => {
                for suffix in ["", "-wal", "-shm"] {
                    let mut file = path.clone().into_os_string();
                    file.push(suffix);
                    let _ = std::fs::remove_file(file);
                }
            }
            #[cfg(feature = "postgres")]
            Cleanup::Postgres { admin_url, schema } => {
                on_test_schema(&admin_url, &schema, DROP_SCHEMA).await;
            }
            #[cfg(feature = "mysql")]
            Cleanup::MySql { admin_url, database } => {
                on_test_database(&admin_url, &database, DROP_DATABASE_MYSQL).await;
            }
            #[cfg(feature = "mongodb")]
            Cleanup::MongoDb => {
                let client = ::mongodb::Client::with_uri_str(&self.url).await.unwrap();
                client.default_database().unwrap().drop().await.unwrap();
            }
        }
    }
}

macro_rules! instantiate {
    ($fixture:path, $url_var:expr => $($name:ident),* $(,)?) => {$(
        #[tokio::test(flavor = "multi_thread")]
        async fn $name() {
            let Some(db) = $fixture().await else {
                use std::io::Write as _;

                // libtest swallows `eprintln!` from a passing test; a raw stderr write shows.
                let _ = writeln!(
                    std::io::stderr(),
                    "skipped, not run: {}::{} ({} is not set)",
                    module_path!(),
                    stringify!($name),
                    $url_var
                );
                return;
            };
            super::$name(&db).await;
            db.cleanup().await;
        }
    )*};
}

/// `file` needs several connections, `raw` driver access, `sql` raw SQL, `server_sql` a server.
macro_rules! suite {
    (
        memory: [$($memory:ident),* $(,)?],
        file: [$($file:ident),* $(,)?],
        raw: [$($raw:ident),* $(,)?],
        sql: [$($sql:ident),* $(,)?],
        server_sql: [$($server:ident),* $(,)?],
        mongodb_only: [$($mongodb:ident),* $(,)?] $(,)?
    ) => {
        mod sqlite {
            instantiate!(super::TestDb::sqlite_memory, "" => $($memory),*);
            instantiate!(super::TestDb::sqlite_file, "" => $($file,)* $($raw,)* $($sql),*);
        }

        #[cfg(feature = "postgres")]
        mod postgres {
            instantiate!(super::TestDb::postgres, super::POSTGRES_URL_VAR =>
                $($memory,)* $($file,)* $($raw,)* $($sql,)* $($server),*);
        }

        #[cfg(feature = "mysql")]
        mod mysql {
            instantiate!(super::TestDb::mysql, super::MYSQL_URL_VAR =>
                $($memory,)* $($file,)* $($raw,)* $($sql,)* $($server),*);
        }

        #[cfg(feature = "mongodb")]
        mod mongodb {
            instantiate!(super::TestDb::mongodb, super::MONGODB_URL_VAR =>
                $($memory,)* $($file,)* $($raw,)* $($mongodb),*);
        }
    };
}

suite!(
    memory: [
        creating_an_account_with_a_taken_username_returns_username_taken,
        usernames_and_emails_are_matched_case_insensitively,
        accounts_by_ids_reads_every_known_id_in_one_call,
        permissions_round_trip_through_the_account_row,
        updating_an_account_from_a_stale_row_keeps_its_ban_and_delete,
        permission_and_country_writes_touch_only_their_own_column,
        expired_tokens_are_deleted_and_live_ones_kept,
        live_tokens_lists_one_accounts_unexpired_rows_of_one_kind,
        allocate_uid_returns_the_same_uid_for_the_same_account,
        the_first_allocated_uid_is_the_configured_first_uid,
        allocating_past_the_last_u32_uid_returns_uid_range_exhausted,
        a_first_save_inserts_the_player_row,
        the_player_row_keeps_the_finished_res_collections_of_its_last_save,
        a_save_with_a_lower_data_version_is_stale_and_reports_the_stored_version,
        another_player_save_at_the_stored_version_is_stale_but_a_resend_is_written,
        another_block_save_at_the_stored_version_is_stale_but_a_resend_is_written,
        another_home_save_at_the_stored_version_is_stale_but_a_resend_is_written,
        block_saves_report_an_outcome_per_block_and_keep_newer_blocks,
        a_stale_home_save_leaves_the_stored_home_untouched,
        nickname_search_returns_matching_players_up_to_the_limit,
        offline_ops_are_returned_in_sequence_order_after_the_cursor,
        trim_removes_offline_ops_up_to_and_including_the_sequence_only,
        trim_parks_the_dead_seqs_before_deleting_the_live_range,
        a_retried_trim_parks_each_dead_seq_once,
        appending_past_the_pending_limit_returns_offline_queue_full,
        a_timed_account_ban_is_active_until_it_expires,
        every_standing_write_stamps_updated_at,
        a_write_stamped_behind_the_row_never_moves_updated_at_back,
        a_region_ban_is_returned_by_uid_for_account_and_leaves_the_account_untouched,
        reactivating_within_the_grace_clears_the_delete_columns,
        purge_due_removes_only_accounts_past_purge_after,
        purge_due_takes_accounts_in_purge_after_order,
        purge_due_players_takes_uids_in_purge_after_order,
        purging_a_player_keeps_its_uid_row_so_the_uid_is_never_reused,
        a_purged_player_stays_purged_when_deleted_again,
        gacha_records_page_newest_first_per_gacha_type,
        gacha_records_before_since_are_kept_but_not_listed,
        gacha_records_of_several_types_list_together_newest_first,
        deleting_blocks_removes_only_the_listed_ids_and_counts_them,
        replacing_permissions_changes_only_accounts_with_the_exact_string,
        a_put_setting_overwrites_and_is_listed_by_prefix,
        a_setting_write_stamped_behind_the_row_never_moves_updated_at_back,
        audit_rows_list_newest_first_within_the_filter,
        deleting_audit_before_keeps_newer_rows,
        parking_an_offline_op_twice_keeps_one_dead_row,
        dead_offline_ops_page_by_uid_and_seq_and_filter_by_uid,
        parked_ops_do_not_count_toward_the_pending_limit,
        purging_a_player_removes_its_dead_offline_ops,
        an_offline_op_seq_is_never_reused_after_a_trim_empties_the_queue,
        a_trim_past_the_last_issued_seq_is_refused_and_changes_nothing,
        a_retried_trim_at_the_last_issued_seq_is_accepted_after_the_queue_empties,
        a_repeat_delete_keeps_the_first_grace,
        an_email_shaped_name_names_only_one_account,
        renaming_an_account_onto_another_accounts_email_is_refused,
        purging_an_account_frees_its_names,
        block_pages_after_a_cursor_are_ascending_and_capped_at_the_limit,
        block_versions_list_one_uids_ids_ascending_with_their_versions,
        a_zero_limit_returns_no_rows,
        uid_created_at_and_exists_read_the_player_uid_row,
        uid_row_reads_the_ban_and_delete_columns_by_uid,
        an_append_with_a_queued_request_id_returns_the_original_seq,
        the_same_request_id_on_two_uids_queues_on_both,
        appends_without_a_request_id_are_never_deduplicated,
        a_trim_parks_a_row_with_its_request_id_as_the_replay_request,
        a_request_id_resent_after_its_op_was_trimmed_is_still_a_duplicate,
        a_request_id_parked_by_a_trim_can_be_queued_again_for_its_replay,
        purging_a_player_forgets_its_trimmed_request_ids,
        multi_blobs_load_all_keys_of_one_owner_in_key_order,
        a_multi_blob_save_writes_only_one_past_the_stored_version,
        two_owners_saving_from_the_same_version_land_once,
        a_multi_blob_create_on_a_taken_key_is_stale_and_keeps_the_row,
        a_deleted_multi_blob_loads_as_absent,
        a_multi_blob_delete_at_another_version_keeps_the_row,
        a_taken_token_is_handed_out_once_with_its_detail,
        a_game_login_token_reads_back_as_its_kind,
        a_password_write_stamps_password_changed_at,
        an_email_write_sets_the_verified_stamp_and_refuses_a_taken_address,
        a_username_write_marks_the_name_chosen_and_refuses_a_taken_one,
        api_keys_are_listed_by_name_found_by_hash_and_deleted,
        identities_link_once_list_per_account_and_unlink_only_from_their_own,
        purging_an_account_removes_its_identities,
        a_plugin_kv_put_raises_the_version_and_lists_by_prefix,
        plugin_kv_cas_writes_only_while_the_row_is_as_expected,
        a_plugin_kv_delete_removes_the_row_whatever_its_version,
        a_plugin_reads_and_lists_only_its_own_kv_rows,
        a_plugin_at_its_row_quota_may_update_but_not_add_rows,
        a_plugin_kv_key_written_again_after_a_delete_never_takes_a_stale_cas,
        a_plugin_kv_list_past_its_byte_budget_answers_none,
        plugin_kv_keys_apart_only_by_trailing_spaces_are_two_rows,
    ],
    file: [
        a_second_connect_keeps_the_stored_rows,
        parallel_uid_allocations_for_different_accounts_never_collide,
        two_stores_allocating_a_thousand_uids_at_once_never_hand_out_one_twice,
        a_uid_taken_behind_the_sequence_is_skipped,
        concurrent_appends_stop_at_the_pending_limit,
        purging_a_player_raises_its_trim_mark_past_every_op,
        concurrent_creates_never_give_one_name_two_accounts,
    ],
    raw: [
        a_database_with_an_unknown_newer_migration_refuses_to_connect,
        a_permanent_ban_is_stored_as_i64_max,
        a_lower_trim_never_lowers_the_trim_mark,
        a_purge_that_fails_for_one_player_keeps_it_whole_and_purges_the_rest,
    ],
    sql: [
        migrations_apply_to_an_empty_database_and_a_second_connect_applies_none,
        a_purge_never_deletes_an_op_appended_after_its_mark,
        a_purge_that_cannot_clear_purge_after_keeps_the_players_data,
        migration_0009_claims_the_names_of_existing_accounts,
        a_database_migrated_through_0009_without_0003_gains_multi_blob,
        migration_0012_rewrites_the_exact_grants_of_split_commands,
        migration_0015_marks_only_generated_social_names_unchosen,
        the_uid_sequence_migration_starts_above_the_stored_uids,
        the_command_grant_rewrite_runs_once_and_a_rerun_changes_nothing,
        a_changed_migration_checksum_refuses_to_connect,
        a_dirty_migration_row_refuses_to_connect,
    ],
    server_sql: [
        a_connect_with_nothing_pending_takes_no_migration_lock,
        concurrent_connects_to_a_fresh_database_all_migrate_it,
        two_connects_racing_for_one_pending_migration_apply_it_once,
        an_append_racing_an_append_and_its_trim_never_reuses_their_seq,
    ],
    mongodb_only: [
        a_blob_over_the_mongodb_document_limit_is_refused_by_name,
        a_mongodb_stamp_below_12_rewrites_the_command_grants_once,
        a_mongodb_stamp_below_15_marks_only_generated_social_names_unchosen,
        a_mongodb_database_without_a_stamp_rewrites_the_command_grants,
        a_mongodb_connect_waits_out_a_held_command_grant_lease_without_rewriting,
        a_mongodb_connect_takes_over_a_lapsed_command_grant_lease,
        a_mongodb_database_without_a_uid_counter_allocates_above_the_stored_uids,
        reserved_uids_below_the_first_never_seed_the_mongodb_uid_counter,
        a_mongodb_uid_counter_ahead_of_the_stored_uids_is_never_lowered,
    ],
);

fn config(url: &str) -> DatabaseConfig {
    DatabaseConfig { url: url.into(), ..DatabaseConfig::default() }
}

fn new_account(username: &str, email: Option<&str>) -> NewAccount {
    NewAccount {
        username: username.into(),
        email: email.map(Into::into),
        password_hash: "$argon2id$v=19$m=19456,t=2,p=1$c2FsdA$aGFzaA".into(),
        permissions: PermissionSet::empty(),
        username_chosen: true,
    }
}

async fn account(store: &Store, username: &str) -> AccountRow {
    store
        .create_account(&new_account(username, None), UnixMillis(1000))
        .await
        .unwrap()
}

fn sealed(kind: BlobKind, text: &str) -> SealedBlob {
    SealedBlob::seal(kind, text.as_bytes()).unwrap()
}

fn player(uid: Uid, version: u32, nickname: &str, text: &str) -> PlayerWrite {
    PlayerWrite {
        uid,
        data_version: DataVersion(version),
        summary: PlayerSummary { nickname: nickname.into(), level: 1 },
        blob: sealed(BlobKind::Player, text),
        finished_res_collections: Vec::new(),
    }
}

fn block(id: u32, version: u32, text: &str) -> BlockWrite {
    BlockWrite {
        block_id: BlockId(id),
        data_version: DataVersion(version),
        blob: sealed(BlobKind::Block, text),
    }
}

fn home(uid: Uid, version: u32, text: &str) -> HomeWrite {
    HomeWrite {
        uid,
        data_version: DataVersion(version),
        blob: sealed(BlobKind::Home, text),
    }
}

fn multi_blob(kind: u16, owner: u32, key: u32, version: u32, blob: &[u8]) -> MultiBlobRecord {
    MultiBlobRecord {
        key: MultiBlobKey { kind, owner, key },
        data_version: DataVersion(version),
        blob: blob.to_vec(),
    }
}

fn dead(uid: Uid, seq: u64, reason: &str) -> DeadOfflineOpRow {
    DeadOfflineOpRow {
        uid,
        op: OfflineOpRow {
            seq: OfflineOpSeq(seq),
            kind: 7,
            payload: vec![1, 2, 3],
            created_at: UnixMillis(50),
        },
        reason: reason.into(),
        replay_request: NonZeroU64::new(u64::MAX - 1).unwrap(),
        parked_at: UnixMillis(60),
    }
}

fn wish(gacha_type: u32, item: u32, at: u64) -> GachaRecordWrite {
    GachaRecordWrite {
        gacha_type,
        schedule_id: 1,
        item_id: ItemId(item),
        at: UnixMillis(at),
    }
}

fn audit(at: u64, caller: &str, target: Option<u32>) -> AuditRow {
    AuditRow {
        id: 0,
        at: UnixMillis(at),
        caller: caller.into(),
        op: "player.ban".into(),
        region: "dev".into(),
        target_uid: target.map(Uid),
        outcome: "ok".into(),
        line: "/ban \"bad actor\"".into(),
        canonical_line: "ban @1 \"bad actor\"".into(),
    }
}

fn seqs(rows: &[OfflineOpRow]) -> Vec<u64> {
    rows.iter().map(|row| row.seq.0).collect()
}

async fn append_ops(store: &Store, uid: Uid, count: u32) {
    for kind in 0..count {
        store
            .append_offline_op(uid, None, kind, b"op", UnixMillis(10))
            .await
            .unwrap();
    }
}

fn request(id: u64) -> Option<OfflineOpRequestId> {
    Some(OfflineOpRequestId(NonZeroU64::new(id).unwrap()))
}

fn migration_files(dir: &Path) -> BTreeSet<String> {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| name.ends_with(".sql"))
        .collect()
}

async fn migrations_apply_to_an_empty_database_and_a_second_connect_applies_none(db: &TestDb) {
    let files = migration_files(&db.migration_dir()).len() as i64;
    let sql = "SELECT COUNT(*) FROM _sqlx_migrations";

    db.store().await.close().await;
    assert_eq!(db.scalar(sql).await, files);

    let again = db.store().await;

    assert_eq!(db.scalar(sql).await, files);

    assert!(again.account_by_id(AccountId(1)).await.unwrap().is_none());
    again.close().await;
}

async fn a_second_connect_keeps_the_stored_rows(db: &TestDb) {
    let store = db.store().await;
    let id = account(&store, "nahida").await.id;
    store.close().await;

    let again = db.store().await;
    let row = again.account_by_id(id).await.unwrap().unwrap();
    assert_eq!(row.username, "nahida");
}

async fn a_database_with_an_unknown_newer_migration_refuses_to_connect(db: &TestDb) {
    db.store().await.close().await;
    db.insert_future_migration().await;
    let refused = Store::connect(&config(&db.url)).await.err();
    match db.backend {
        #[cfg(feature = "mongodb")]
        Backend::MongoDb => assert!(
            matches!(
                refused,
                Some(DataError::MongoSchemaTooNew { stored: 9999, .. })
            ),
            "{refused:?}"
        ),
        _ => assert!(
            matches!(refused, Some(DataError::Migrate(_))),
            "{refused:?}"
        ),
    }
}

// Not SQLite: a fresh file's switch to WAL takes a lock sqlite3_busy_timeout can't wait on.
#[cfg(any(feature = "postgres", feature = "mysql"))]
async fn concurrent_connects_to_a_fresh_database_all_migrate_it(db: &TestDb) {
    let files = migration_files(&db.migration_dir()).len() as i64;
    let mut connects = tokio::task::JoinSet::new();
    for _ in 0..8 {
        let url = db.url.clone();
        connects.spawn(async move { Store::connect(&config(&url)).await.unwrap().close().await });
    }

    connects.join_all().await;

    let sql = "SELECT COUNT(*) FROM _sqlx_migrations";
    assert_eq!(db.scalar(sql).await, files);
}

/// Behind pgbouncer a session lock can leak onto a pooled connection and hang later starts.
#[cfg(any(feature = "postgres", feature = "mysql"))]
async fn a_connect_with_nothing_pending_takes_no_migration_lock(db: &TestDb) {
    db.store().await.close().await;

    connects_while_the_migration_lock_is_held(db).await;
}

#[cfg(any(feature = "postgres", feature = "mysql"))]
async fn two_connects_racing_for_one_pending_migration_apply_it_once(db: &TestDb) {
    let files = migration_files(&db.migration_dir());
    let before_last = files.iter().nth_back(1).unwrap();
    db.migrate_up_to(before_last, "SELECT 1").await;

    let (first, second) = tokio::join!(db.store(), db.store());
    first.close().await;
    second.close().await;

    let sql = "SELECT COUNT(*) FROM _sqlx_migrations";
    assert_eq!(db.scalar(sql).await, files.len() as i64);
    connects_while_the_migration_lock_is_held(db).await;
}

/// Fails on a `connect` that locks even when nothing is pending.
#[cfg(any(feature = "postgres", feature = "mysql"))]
async fn connects_while_the_migration_lock_is_held(db: &TestDb) {
    let holder = db.hold_migration_lock().await;
    let connect = tokio::time::timeout(Duration::from_secs(15), db.store()).await;
    drop(holder);

    let store = connect.expect("connect waited on the migration lock");
    store.close().await;
}

async fn a_changed_migration_checksum_refuses_to_connect(db: &TestDb) {
    db.store().await.close().await;
    db.run(
        "UPDATE _sqlx_migrations SET checksum = (SELECT checksum FROM \
         (SELECT checksum FROM _sqlx_migrations WHERE version = 2) AS other) WHERE version = 1",
    )
    .await;

    let refused = Store::connect(&config(&db.url)).await.err();
    assert!(
        matches!(
            refused,
            Some(DataError::Migrate(
                sqlx::migrate::MigrateError::VersionMismatch(1)
            ))
        ),
        "{refused:?}"
    );
}

async fn a_dirty_migration_row_refuses_to_connect(db: &TestDb) {
    db.store().await.close().await;
    db.run("UPDATE _sqlx_migrations SET success = FALSE WHERE version = 1")
        .await;

    let refused = Store::connect(&config(&db.url)).await.err();
    assert!(
        matches!(
            refused,
            Some(DataError::Migrate(sqlx::migrate::MigrateError::Dirty(1)))
        ),
        "{refused:?}"
    );
}

async fn creating_an_account_with_a_taken_username_returns_username_taken(db: &TestDb) {
    let store = db.store().await;
    let first = new_account("Traveler", Some("one@example.com"));
    store.create_account(&first, UnixMillis(1)).await.unwrap();

    let same_name = new_account("TRAVELER", Some("two@example.com"));
    let error = store
        .create_account(&same_name, UnixMillis(2))
        .await
        .unwrap_err();
    assert!(matches!(error, DataError::UsernameTaken(name) if name == "traveler"));

    let same_email = new_account("aether", Some("ONE@example.com"));
    let error = store
        .create_account(&same_email, UnixMillis(3))
        .await
        .unwrap_err();
    assert!(matches!(error, DataError::EmailTaken(email) if email == "one@example.com"));
}

async fn usernames_and_emails_are_matched_case_insensitively(db: &TestDb) {
    let store = db.store().await;
    let created = store
        .create_account(
            &new_account("Lumine", Some("Lumine@Example.com")),
            UnixMillis(5),
        )
        .await
        .unwrap();
    assert_eq!(created.username, "lumine");
    assert_eq!(created.email.as_deref(), Some("lumine@example.com"));
    assert_eq!(created.created_at, UnixMillis(5));
    assert_eq!(created.updated_at, UnixMillis(5));

    let by_name = store.account_by_username("LUMINE").await.unwrap();
    assert_eq!(by_name.as_ref(), Some(&created));

    let by_email = store.account_by_email("lumine@EXAMPLE.COM").await.unwrap();
    assert_eq!(by_email.as_ref(), Some(&created));
    assert_eq!(
        store.account_by_id(created.id).await.unwrap(),
        Some(created)
    );
    assert!(store.account_by_username("aether").await.unwrap().is_none());
}

async fn accounts_by_ids_reads_every_known_id_in_one_call(db: &TestDb) {
    let store = db.store().await;
    let mut created = Vec::new();
    for name in ["lumine", "aether", "paimon"] {
        created.push(account(&store, name).await);
    }
    let unknown = AccountId(created.iter().map(|row| row.id.0).max().unwrap() + 100);
    let asked = [created[2].id, unknown, created[0].id, created[0].id];

    let mut found = store.accounts_by_ids(&asked).await.unwrap();
    found.sort_by_key(|row| row.id);

    assert_eq!(found, [created[0].clone(), created[2].clone()]);
    assert!(store.accounts_by_ids(&[]).await.unwrap().is_empty());
}

async fn permissions_round_trip_through_the_account_row(db: &TestDb) {
    let store = db.store().await;
    let mut new = new_account("paimon", None);
    new.permissions = PermissionSet::parse("player.*, -player.ban, command.give").unwrap();

    let mut row = store.create_account(&new, UnixMillis(1)).await.unwrap();
    assert_eq!(row.permissions, new.permissions);

    row.permissions = PermissionSet::parse("*,-admin.*").unwrap();
    row.country = "SE".into();
    row.password_changed_at = UnixMillis(7);
    store.update_account(&row, UnixMillis(9)).await.unwrap();

    let stored = store.account_by_id(row.id).await.unwrap().unwrap();
    assert_eq!(stored.permissions, row.permissions);
    assert_eq!(stored.country, "SE");
    assert_eq!(stored.password_changed_at, UnixMillis(7));
    assert_eq!(stored.updated_at, UnixMillis(9));
}

async fn updating_an_account_from_a_stale_row_keeps_its_ban_and_delete(db: &TestDb) {
    let store = db.store().await;
    let mut stale = account(&store, "keqing").await;
    store
        .set_account_ban(stale.id, Some(BAN_PERMANENT), "botting", UnixMillis(10))
        .await
        .unwrap();
    store
        .mark_account_deleted(stale.id, UnixMillis(10), UnixMillis(20), UnixMillis(10))
        .await
        .unwrap();

    stale.country = "CN".into();
    store.update_account(&stale, UnixMillis(30)).await.unwrap();

    let stored = store.account_by_id(stale.id).await.unwrap().unwrap();
    assert_eq!(stored.country, "CN");
    assert_eq!(stored.banned_until, Some(BAN_PERMANENT));
    assert_eq!(stored.ban_reason.as_deref(), Some("botting"));
    assert_eq!(
        (stored.deleted_at, stored.purge_after),
        (Some(UnixMillis(10)), Some(UnixMillis(20)))
    );
}

async fn permission_and_country_writes_touch_only_their_own_column(db: &TestDb) {
    let store = db.store().await;
    let created = account(&store, "nahida").await;
    let set = PermissionSet::parse("command.*").unwrap();
    let row = store
        .set_account_permissions(created.id, &set, UnixMillis(2005))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.permissions, set);

    assert!(
        store
            .set_account_country(created.id, "IN", UnixMillis(2006))
            .await
            .unwrap()
    );

    let stored = store.account_by_id(created.id).await.unwrap().unwrap();
    assert_eq!(stored.permissions, set);
    assert_eq!(stored.country, "IN");
    assert_eq!(stored.updated_at, UnixMillis(2006));
    assert_eq!(stored.username, created.username);
    assert_eq!(stored.password_hash, created.password_hash);

    let missing = AccountId(created.id.0 + 1);
    let none = store.set_account_permissions(missing, &set, UnixMillis(7));
    assert!(none.await.unwrap().is_none());

    let none = store.set_account_country(missing, "IN", UnixMillis(7));
    assert!(!none.await.unwrap());
}

async fn expired_tokens_are_deleted_and_live_ones_kept(db: &TestDb) {
    let store = db.store().await;
    let owner = account(&store, "kaeya").await.id;
    let token = |key: &str, kind, expires_at| TokenRow {
        token_key: key.into(),
        account_id: owner,
        kind,
        created_at: UnixMillis(1),
        expires_at: UnixMillis(expires_at),
        detail: None,
    };

    store
        .insert_token(&token("old", TokenKind::Session, 100))
        .await
        .unwrap();
    store
        .insert_token(&token("live", TokenKind::Session, 200))
        .await
        .unwrap();
    store
        .insert_token(&token("combo", TokenKind::Combo, 300))
        .await
        .unwrap();

    assert_eq!(
        store.delete_expired_tokens(UnixMillis(150)).await.unwrap(),
        1
    );
    assert!(
        store
            .token(TokenKind::Session, "old")
            .await
            .unwrap()
            .is_none()
    );

    let live = store.token(TokenKind::Session, "live").await.unwrap();
    assert_eq!(live, Some(token("live", TokenKind::Session, 200)));
    assert!(
        store
            .token(TokenKind::Combo, "live")
            .await
            .unwrap()
            .is_none()
    );

    assert_eq!(
        store.delete_tokens(owner, TokenKind::Combo).await.unwrap(),
        1
    );
    assert!(
        store
            .token(TokenKind::Combo, "combo")
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        store
            .token(TokenKind::Session, "live")
            .await
            .unwrap()
            .is_some()
    );
}

async fn live_tokens_lists_one_accounts_unexpired_rows_of_one_kind(db: &TestDb) {
    let store = db.store().await;
    let owner = account(&store, "kaeya").await.id;
    let other = account(&store, "diluc").await.id;
    let token = |key: &str, account_id, kind, expires_at| TokenRow {
        token_key: key.into(),
        account_id,
        kind,
        created_at: UnixMillis(1),
        expires_at: UnixMillis(expires_at),
        detail: None,
    };
    let rows = [
        token("live", owner, TokenKind::Operator, 300),
        token("old", owner, TokenKind::Operator, 100),
        token("combo", owner, TokenKind::Combo, 300),
        token("theirs", other, TokenKind::Operator, 300),
    ];
    for row in &rows {
        store.insert_token(row).await.unwrap();
    }

    let live = store.live_tokens(owner, TokenKind::Operator, UnixMillis(100));
    assert_eq!(live.await.unwrap(), vec![rows[0].clone()]);
    let stored = store.token(TokenKind::Operator, "live").await.unwrap();
    assert_eq!(stored, Some(rows[0].clone()));
}

async fn allocate_uid_returns_the_same_uid_for_the_same_account(db: &TestDb) {
    let store = db.store().await;
    let uid = store
        .allocate_uid(AccountId(5), FIRST_UID, UnixMillis(1))
        .await
        .unwrap();
    let again = store
        .allocate_uid(AccountId(5), FIRST_UID, UnixMillis(2))
        .await
        .unwrap();
    assert_eq!(uid, again);

    let row = store.uid_for_account(AccountId(5)).await.unwrap().unwrap();
    assert_eq!((row.uid, row.account_id), (uid, AccountId(5)));
}

async fn the_first_allocated_uid_is_the_configured_first_uid(db: &TestDb) {
    let store = db.store().await;
    let first = store
        .allocate_uid(AccountId(1), FIRST_UID, UnixMillis(1))
        .await
        .unwrap();
    let second = store
        .allocate_uid(AccountId(2), FIRST_UID, UnixMillis(1))
        .await
        .unwrap();
    assert_eq!(first, FIRST_UID);
    assert_eq!(second, Uid(FIRST_UID.0 + 1));
}

async fn allocating_past_the_last_u32_uid_returns_uid_range_exhausted(db: &TestDb) {
    let store = db.store().await;
    let last = Uid(u32::MAX);
    let uid = store
        .allocate_uid(AccountId(1), last, UnixMillis(1))
        .await
        .unwrap();
    assert_eq!(uid, last);

    let error = store
        .allocate_uid(AccountId(2), last, UnixMillis(1))
        .await
        .unwrap_err();
    assert!(matches!(error, DataError::UidRangeExhausted(first) if first == last));
    assert!(store.uid_for_account(AccountId(2)).await.unwrap().is_none());
}

async fn parallel_uid_allocations_for_different_accounts_never_collide(db: &TestDb) {
    // Every allocation takes its own sequence value, so no racer needs the retry.
    let store = Arc::new(db.store().await);
    let mut racers = tokio::task::JoinSet::new();
    for account in 1..=8 {
        let store = Arc::clone(&store);
        racers.spawn(async move {
            store
                .allocate_uid(AccountId(account), FIRST_UID, UnixMillis(1))
                .await
                .unwrap()
        });
    }

    let uids: BTreeSet<Uid> = racers.join_all().await.into_iter().collect();
    let expected: BTreeSet<Uid> = (0..8).map(|offset| Uid(FIRST_UID.0 + offset)).collect();
    assert_eq!(uids, expected);
}

async fn two_stores_allocating_a_thousand_uids_at_once_never_hand_out_one_twice(db: &TestDb) {
    // One racer per pooled connection, so a slow server can't time out the pool instead.
    const RACERS: u32 = 32;

    let stores = [Arc::new(db.store().await), Arc::new(db.store().await)];
    let mut racers = tokio::task::JoinSet::new();
    for racer in 1..=RACERS {
        let store = Arc::clone(&stores[racer as usize % 2]);
        racers.spawn(async move {
            let mut uids = Vec::new();
            for account in (racer..=1000).step_by(RACERS as usize) {
                let allocated = store.allocate_uid(AccountId(account), FIRST_UID, UnixMillis(1));
                uids.push(allocated.await.unwrap());
            }

            uids
        });
    }

    let mut uids = BTreeSet::new();
    for uid in racers.join_all().await.into_iter().flatten() {
        assert!(uid >= FIRST_UID, "{uid:?}");
        assert!(uids.insert(uid), "{uid:?} was handed out twice");
    }

    assert_eq!(uids.len(), 1000);
}

async fn a_first_save_inserts_the_player_row(db: &TestDb) {
    let store = db.store().await;
    let write = player(FIRST_UID, 1, "Aether", "first");
    let outcome = store.save_player(&write, UnixMillis(77)).await.unwrap();
    assert_eq!(outcome, SaveOutcome::Written);

    let record = store.load_player(FIRST_UID).await.unwrap().unwrap();
    assert_eq!(record.uid, FIRST_UID);
    assert_eq!(record.data_version, DataVersion(1));
    assert_eq!(record.summary, write.summary);
    assert_eq!(record.blob, write.blob);
    assert_eq!(record.updated_at, UnixMillis(77));

    assert!(
        store
            .load_player(Uid(FIRST_UID.0 + 1))
            .await
            .unwrap()
            .is_none()
    );
}

async fn the_player_row_keeps_the_finished_res_collections_of_its_last_save(db: &TestDb) {
    let store = db.store().await;
    let finished = PlayerWrite {
        finished_res_collections: vec![1001, 1002],
        ..player(FIRST_UID, 1, "Aether", "first")
    };

    store.save_player(&finished, UnixMillis(1)).await.unwrap();

    let column = store.player_finished_res_collections(FIRST_UID).await;
    assert_eq!(column.unwrap(), [1001, 1002]);

    let cleared = player(FIRST_UID, 2, "Aether", "second");
    store.save_player(&cleared, UnixMillis(2)).await.unwrap();

    let column = store.player_finished_res_collections(FIRST_UID).await;
    assert_eq!(column.unwrap(), Vec::<u32>::new());

    let unknown = store
        .player_finished_res_collections(Uid(FIRST_UID.0 + 1))
        .await;
    assert_eq!(unknown.unwrap(), Vec::<u32>::new());
}

async fn a_save_with_a_lower_data_version_is_stale_and_reports_the_stored_version(db: &TestDb) {
    let store = db.store().await;
    store
        .save_player(&player(FIRST_UID, 5, "a", "five"), UnixMillis(1))
        .await
        .unwrap();

    let outcome = store
        .save_player(&player(FIRST_UID, 4, "a", "four"), UnixMillis(2))
        .await
        .unwrap();
    assert_eq!(outcome, SaveOutcome::Stale { stored: DataVersion(5) });

    let record = store.load_player(FIRST_UID).await.unwrap().unwrap();
    assert_eq!(record.blob.open(BlobKind::Player).unwrap(), b"five");
    assert_eq!(record.updated_at, UnixMillis(1));
}

async fn another_player_save_at_the_stored_version_is_stale_but_a_resend_is_written(db: &TestDb) {
    let store = db.store().await;
    let new_session = player(FIRST_UID, 5, "new", "new session");
    let late = player(FIRST_UID, 5, "old", "old session");
    let tied = SaveOutcome::Stale { stored: DataVersion(5) };

    let saved = store.save_player(&new_session, UnixMillis(1)).await;
    assert_eq!(saved.unwrap(), SaveOutcome::Written);
    let saved = store.save_player(&late, UnixMillis(2)).await;
    assert_eq!(saved.unwrap(), tied);
    let saved = store.save_player(&new_session, UnixMillis(3)).await;
    assert_eq!(saved.unwrap(), SaveOutcome::Written);

    let record = store.load_player(FIRST_UID).await.unwrap().unwrap();
    assert_eq!(record.blob, new_session.blob);
    assert_eq!(record.summary.nickname, "new");
}

async fn another_block_save_at_the_stored_version_is_stale_but_a_resend_is_written(db: &TestDb) {
    let store = db.store().await;
    let kept = [block(1, 2, "one"), block(2, 2, "two"), block(3, 2, "three")];
    store
        .save_blocks(FIRST_UID, &kept, UnixMillis(1))
        .await
        .unwrap();

    let again = [block(1, 2, "one"), block(2, 2, "late"), block(3, 3, "next")];
    let outcomes = store
        .save_blocks(FIRST_UID, &again, UnixMillis(2))
        .await
        .unwrap();
    assert_eq!(
        outcomes,
        [
            (BlockId(1), SaveOutcome::Written),
            (BlockId(2), SaveOutcome::Stale { stored: DataVersion(2) }),
            (BlockId(3), SaveOutcome::Written),
        ]
    );

    let stored = store.load_blocks(FIRST_UID).await.unwrap();
    let blobs: Vec<_> = stored.into_iter().map(|record| record.blob).collect();
    let [first, _, third] = again;
    let [_, second, _] = kept;
    assert_eq!(blobs, [first.blob, second.blob, third.blob]);
}

async fn another_home_save_at_the_stored_version_is_stale_but_a_resend_is_written(db: &TestDb) {
    let store = db.store().await;
    let kept = home(FIRST_UID, 3, "kept");
    let late = home(FIRST_UID, 3, "late");

    let saved = store.save_home(&kept, UnixMillis(1)).await;
    assert_eq!(saved.unwrap(), SaveOutcome::Written);
    let saved = store.save_home(&late, UnixMillis(2)).await;
    assert_eq!(
        saved.unwrap(),
        SaveOutcome::Stale { stored: DataVersion(3) }
    );
    let saved = store.save_home(&kept, UnixMillis(3)).await;
    assert_eq!(saved.unwrap(), SaveOutcome::Written);

    let stored = store.load_home(FIRST_UID).await.unwrap().unwrap();
    assert_eq!(stored.blob, kept.blob);
}

async fn block_saves_report_an_outcome_per_block_and_keep_newer_blocks(db: &TestDb) {
    let store = db.store().await;
    let first = [block(1, 2, "one v2"), block(2, 1, "two v1")];
    let outcomes = store
        .save_blocks(FIRST_UID, &first, UnixMillis(1))
        .await
        .unwrap();
    assert_eq!(
        outcomes,
        [
            (BlockId(1), SaveOutcome::Written),
            (BlockId(2), SaveOutcome::Written)
        ]
    );

    let second = [
        block(1, 1, "one v1"),
        block(2, 3, "two v3"),
        block(3, 1, "three"),
    ];
    let outcomes = store
        .save_blocks(FIRST_UID, &second, UnixMillis(2))
        .await
        .unwrap();
    assert_eq!(
        outcomes,
        [
            (BlockId(1), SaveOutcome::Stale { stored: DataVersion(2) }),
            (BlockId(2), SaveOutcome::Written),
            (BlockId(3), SaveOutcome::Written),
        ]
    );

    let mut stored = store.load_blocks(FIRST_UID).await.unwrap();
    stored.sort_by_key(|record| record.block_id);

    let texts: Vec<(u32, u32, Vec<u8>)> = stored
        .iter()
        .map(|record| {
            let text = record.blob.open(BlobKind::Block).unwrap();
            (record.block_id.0, record.data_version.0, text)
        })
        .collect();
    assert_eq!(
        texts,
        [
            (1, 2, b"one v2".to_vec()),
            (2, 3, b"two v3".to_vec()),
            (3, 1, b"three".to_vec())
        ]
    );
}

async fn a_stale_home_save_leaves_the_stored_home_untouched(db: &TestDb) {
    let store = db.store().await;
    let kept = home(FIRST_UID, 3, "kept");
    assert_eq!(
        store.save_home(&kept, UnixMillis(1)).await.unwrap(),
        SaveOutcome::Written
    );

    let outcome = store
        .save_home(&home(FIRST_UID, 2, "lost"), UnixMillis(2))
        .await
        .unwrap();
    assert_eq!(outcome, SaveOutcome::Stale { stored: DataVersion(3) });

    let stored = store.load_home(FIRST_UID).await.unwrap().unwrap();
    assert_eq!(
        (stored.uid, stored.data_version, stored.blob),
        (kept.uid, kept.data_version, kept.blob)
    );
}

async fn nickname_search_returns_matching_players_up_to_the_limit(db: &TestDb) {
    let store = db.store().await;
    for (offset, nickname) in [(0, "Paimon"), (1, "Paimon"), (2, "Paimon"), (3, "Amber")] {
        let write = player(Uid(FIRST_UID.0 + offset), 1, nickname, "x");
        store.save_player(&write, UnixMillis(1)).await.unwrap();
    }

    let found = store.find_players_by_nickname("Paimon", 2).await.unwrap();
    assert_eq!(found.len(), 2);
    assert!(
        found
            .iter()
            .all(|(_, summary)| summary.nickname == "Paimon")
    );

    let amber = store.find_players_by_nickname("Amber", 10).await.unwrap();
    let summary = PlayerSummary { nickname: "Amber".into(), level: 1 };
    assert_eq!(amber, [(Uid(FIRST_UID.0 + 3), summary)]);

    assert!(
        store
            .find_players_by_nickname("Nobody", 10)
            .await
            .unwrap()
            .is_empty()
    );
}

async fn offline_ops_are_returned_in_sequence_order_after_the_cursor(db: &TestDb) {
    let store = db.store().await;
    let other = Uid(FIRST_UID.0 + 1);
    for (kind, payload) in [(1, b"a"), (2, b"b"), (3, b"c")] {
        let seq = store
            .append_offline_op(FIRST_UID, None, kind, payload, UnixMillis(kind as u64))
            .await
            .unwrap();
        assert_eq!(seq, (OfflineOpSeq(kind as u64), true));
    }

    append_ops(&store, other, 1).await;

    let after_one = store
        .offline_ops_after(FIRST_UID, OfflineOpSeq(1), 10)
        .await
        .unwrap();
    assert_eq!(
        after_one,
        [
            OfflineOpRow {
                seq: OfflineOpSeq(2),
                kind: 2,
                payload: b"b".to_vec(),
                created_at: UnixMillis(2)
            },
            OfflineOpRow {
                seq: OfflineOpSeq(3),
                kind: 3,
                payload: b"c".to_vec(),
                created_at: UnixMillis(3)
            },
        ]
    );

    let limited = store
        .offline_ops_after(FIRST_UID, OfflineOpSeq(0), 1)
        .await
        .unwrap();
    assert_eq!(seqs(&limited), [1]);

    let others = store
        .offline_ops_after(other, OfflineOpSeq(0), 10)
        .await
        .unwrap();
    assert_eq!(seqs(&others), [1]);
}

async fn trim_removes_offline_ops_up_to_and_including_the_sequence_only(db: &TestDb) {
    let store = db.store().await;
    append_ops(&store, FIRST_UID, 4).await;

    let trimmed = store
        .trim_offline_ops(FIRST_UID, OfflineOpSeq(2), &[], UnixMillis(5))
        .await
        .unwrap();
    assert_eq!(trimmed, (2, 0));

    let left = store
        .offline_ops_after(FIRST_UID, OfflineOpSeq(0), 10)
        .await
        .unwrap();
    assert_eq!(seqs(&left), [3, 4]);
}

async fn trim_parks_the_dead_seqs_before_deleting_the_live_range(db: &TestDb) {
    let store = db.store().await;
    append_ops(&store, FIRST_UID, 3).await;

    let trimmed = store
        .trim_offline_ops(
            FIRST_UID,
            OfflineOpSeq(3),
            &[(OfflineOpSeq(2), "no such item")],
            UnixMillis(99),
        )
        .await
        .unwrap();
    assert_eq!(trimmed, (3, 1));

    assert!(
        store
            .offline_ops_after(FIRST_UID, OfflineOpSeq(0), 10)
            .await
            .unwrap()
            .is_empty()
    );

    let parked = store
        .dead_offline_ops(Some(FIRST_UID), (Uid(0), OfflineOpSeq(0)), 10)
        .await
        .unwrap();
    assert_eq!(parked.len(), 1);

    let row = &parked[0];
    assert_eq!(row.uid, FIRST_UID);
    assert_eq!(
        row.op,
        OfflineOpRow {
            seq: OfflineOpSeq(2),
            kind: 1,
            payload: b"op".to_vec(),
            created_at: UnixMillis(10)
        }
    );
    assert_eq!(row.reason, "no such item");
    assert_eq!(row.parked_at, UnixMillis(99));
}

async fn a_retried_trim_parks_each_dead_seq_once(db: &TestDb) {
    let store = db.store().await;
    append_ops(&store, FIRST_UID, 2).await;

    let dead = [(OfflineOpSeq(1), "rejected")];
    // A trim that parked and then lost its delete, as a crash between the statements would.
    let crashed = store
        .trim_offline_ops(FIRST_UID, OfflineOpSeq(0), &dead, UnixMillis(5))
        .await
        .unwrap();
    assert_eq!(crashed, (0, 1));

    let retried = store
        .trim_offline_ops(FIRST_UID, OfflineOpSeq(2), &dead, UnixMillis(6))
        .await
        .unwrap();
    assert_eq!(retried, (2, 0));

    let parked = store
        .dead_offline_ops(None, (Uid(0), OfflineOpSeq(0)), 10)
        .await
        .unwrap();
    assert_eq!(parked.len(), 1);
    assert_eq!(parked[0].parked_at, UnixMillis(5));
}

async fn appending_past_the_pending_limit_returns_offline_queue_full(db: &TestDb) {
    let store = db.store().await;
    append_ops(&store, FIRST_UID, 1000).await;

    let error = store
        .append_offline_op(FIRST_UID, None, 1, b"one too many", UnixMillis(1))
        .await
        .unwrap_err();
    assert!(matches!(error, DataError::OfflineQueueFull(uid) if uid == FIRST_UID));

    let other = Uid(FIRST_UID.0 + 1);
    assert!(
        store
            .append_offline_op(other, None, 1, b"", UnixMillis(1))
            .await
            .is_ok()
    );
}

async fn parked_ops_do_not_count_toward_the_pending_limit(db: &TestDb) {
    let store = db.store().await;
    append_ops(&store, FIRST_UID, 999).await;
    for seq in 5000..5005 {
        store
            .park_offline_op(&dead(FIRST_UID, seq, "parked"))
            .await
            .unwrap();
    }

    let thousandth = store
        .append_offline_op(FIRST_UID, None, 1, b"", UnixMillis(1))
        .await;
    assert_eq!(thousandth.unwrap(), (OfflineOpSeq(1000), true));

    let error = store
        .append_offline_op(FIRST_UID, None, 1, b"", UnixMillis(1))
        .await
        .unwrap_err();
    assert!(matches!(error, DataError::OfflineQueueFull(_)));
}

async fn concurrent_appends_stop_at_the_pending_limit(db: &TestDb) {
    let store = Arc::new(db.store().await);
    append_ops(&store, FIRST_UID, 996).await;

    let mut racers = tokio::task::JoinSet::new();
    for kind in 0..8 {
        let store = Arc::clone(&store);
        racers.spawn(async move {
            store
                .append_offline_op(FIRST_UID, None, kind, b"racer", UnixMillis(1))
                .await
        });
    }

    let mut written = 0;
    for result in racers.join_all().await {
        match result {
            Ok(_) => written += 1,
            Err(error) => assert!(matches!(error, DataError::OfflineQueueFull(_)), "{error}"),
        }
    }

    assert_eq!(written, 4);

    let pending = store
        .offline_ops_after(FIRST_UID, OfflineOpSeq(0), 2000)
        .await
        .unwrap();
    assert_eq!(pending.len(), 1000);
}

async fn a_timed_account_ban_is_active_until_it_expires(db: &TestDb) {
    let store = db.store().await;
    let id = account(&store, "diluc").await.id;
    store
        .set_account_ban(id, Some(UnixMillis(2000)), "spam", UnixMillis(10))
        .await
        .unwrap();

    let banned = store.account_by_id(id).await.unwrap().unwrap();
    assert_eq!(banned.banned_until, Some(UnixMillis(2000)));
    assert_eq!(banned.ban_reason.as_deref(), Some("spam"));

    store
        .set_account_ban(id, None, "", UnixMillis(20))
        .await
        .unwrap();

    let lifted = store.account_by_id(id).await.unwrap().unwrap();
    assert_eq!((lifted.banned_until, lifted.ban_reason), (None, None));
}

async fn updated_at(store: &Store, id: AccountId) -> UnixMillis {
    store.account_by_id(id).await.unwrap().unwrap().updated_at
}

async fn every_standing_write_stamps_updated_at(db: &TestDb) {
    let store = db.store().await;
    let id = account(&store, "kaeya").await.id;

    let ban = store.set_account_ban(id, Some(BAN_PERMANENT), "botting", UnixMillis(2010));
    ban.await.unwrap();

    assert_eq!(updated_at(&store, id).await, UnixMillis(2010));
    store
        .set_account_ban(id, None, "", UnixMillis(2020))
        .await
        .unwrap();
    assert_eq!(updated_at(&store, id).await, UnixMillis(2020));

    let delete =
        store.mark_account_deleted(id, UnixMillis(2030), UnixMillis(9000), UnixMillis(2030));
    delete.await.unwrap();

    assert_eq!(updated_at(&store, id).await, UnixMillis(2030));
    assert!(
        store
            .reactivate_account(id, UnixMillis(2040))
            .await
            .unwrap()
    );
    assert_eq!(updated_at(&store, id).await, UnixMillis(2040));
}

/// Asserts the row's `updated_at` moved past `floor`, then returns it as the new floor.
async fn not_behind(store: &Store, id: AccountId, floor: UnixMillis, write: &str) -> UnixMillis {
    let stamped = updated_at(store, id).await;
    assert!(
        stamped > floor,
        "{write} did not stamp past {floor:?}: {stamped:?}"
    );

    stamped
}

async fn a_write_stamped_behind_the_row_never_moves_updated_at_back(db: &TestDb) {
    let store = db.store().await;
    let row = account(&store, "xiao").await;
    let (id, behind) = (row.id, UnixMillis(10));
    let set = PermissionSet::parse("command.*").unwrap();
    store
        .set_account_country(id, "CN", UnixMillis(5000))
        .await
        .unwrap();

    let mut floor = UnixMillis(5000);

    store.update_account(&row, behind).await.unwrap();
    floor = not_behind(&store, id, floor, "update").await;

    let permissions = store.set_account_permissions(id, &set, behind);
    permissions.await.unwrap().unwrap();
    floor = not_behind(&store, id, floor, "permissions").await;
    store.set_account_country(id, "JP", behind).await.unwrap();
    floor = not_behind(&store, id, floor, "country").await;

    let ban = store.set_account_ban(id, Some(BAN_PERMANENT), "botting", behind);
    ban.await.unwrap();
    floor = not_behind(&store, id, floor, "ban").await;

    let delete = store.mark_account_deleted(id, behind, UnixMillis(9000), behind);
    delete.await.unwrap();
    floor = not_behind(&store, id, floor, "delete").await;
    assert!(store.reactivate_account(id, behind).await.unwrap());
    floor = not_behind(&store, id, floor, "reactivate").await;

    let replaced = store.replace_account_permissions("command.*", "player.*", behind);
    assert_eq!(replaced.await.unwrap().len(), 1);

    not_behind(&store, id, floor, "replace").await;
}

async fn a_permanent_ban_is_stored_as_i64_max(db: &TestDb) {
    let store = db.store().await;
    let id = account(&store, "dainsleif").await.id;
    store
        .set_account_ban(id, Some(BAN_PERMANENT), "cheating", UnixMillis(10))
        .await
        .unwrap();

    let row = store.account_by_id(id).await.unwrap().unwrap();
    assert_eq!(row.banned_until, Some(BAN_PERMANENT));

    store.close().await;

    let raw = match db.backend {
        #[cfg(feature = "mongodb")]
        Backend::MongoDb => {
            let accounts = db.mongo().await.collection::<Document>("account");
            let found = accounts.find_one(doc! {}).await.unwrap().unwrap();

            found.get_i64("banned_until").unwrap()
        }
        _ => db.scalar("SELECT banned_until FROM account").await,
    };

    assert_eq!(raw, i64::MAX);
}

async fn a_region_ban_is_returned_by_uid_for_account_and_leaves_the_account_untouched(db: &TestDb) {
    let store = db.store().await;
    let id = account(&store, "venti").await.id;
    let uid = store
        .allocate_uid(id, FIRST_UID, UnixMillis(1))
        .await
        .unwrap();
    store
        .set_uid_ban(uid, Some(UnixMillis(5000)), "griefing")
        .await
        .unwrap();

    let row = store.uid_for_account(id).await.unwrap().unwrap();
    assert_eq!(row.banned_until, Some(UnixMillis(5000)));
    assert_eq!(row.ban_reason.as_deref(), Some("griefing"));

    let account = store.account_by_id(id).await.unwrap().unwrap();
    assert_eq!((account.banned_until, account.ban_reason), (None, None));
}

async fn reactivating_within_the_grace_clears_the_delete_columns(db: &TestDb) {
    let store = db.store().await;
    let id = account(&store, "zhongli").await.id;
    store
        .mark_account_deleted(id, UnixMillis(1000), UnixMillis(5000), UnixMillis(1000))
        .await
        .unwrap();

    let deleted = store.account_by_id(id).await.unwrap().unwrap();
    assert_eq!(deleted.deleted_at, Some(UnixMillis(1000)));
    assert_eq!(deleted.purge_after, Some(UnixMillis(5000)));

    assert!(
        store
            .reactivate_account(id, UnixMillis(2000))
            .await
            .unwrap()
    );

    let back = store.account_by_id(id).await.unwrap().unwrap();
    assert_eq!((back.deleted_at, back.purge_after), (None, None));

    assert!(
        !store
            .reactivate_account(id, UnixMillis(2000))
            .await
            .unwrap()
    );
    assert!(
        !store
            .reactivate_account(AccountId(999), UnixMillis(2000))
            .await
            .unwrap()
    );

    let uid = store
        .allocate_uid(id, FIRST_UID, UnixMillis(1))
        .await
        .unwrap();
    store
        .mark_player_deleted(uid, UnixMillis(1000), UnixMillis(5000))
        .await
        .unwrap();

    let row = store.uid_for_account(id).await.unwrap().unwrap();
    assert_eq!(
        (row.deleted_at, row.purge_after),
        (Some(UnixMillis(1000)), Some(UnixMillis(5000)))
    );

    assert!(store.reactivate_player(uid).await.unwrap());

    let row = store.uid_for_account(id).await.unwrap().unwrap();
    assert_eq!((row.deleted_at, row.purge_after), (None, None));

    assert!(!store.reactivate_player(uid).await.unwrap());
}

async fn purge_due_removes_only_accounts_past_purge_after(db: &TestDb) {
    let store = db.store().await;
    let due = account(&store, "early").await.id;
    let later = account(&store, "later").await.id;
    let kept = account(&store, "kept").await.id;
    store
        .mark_account_deleted(due, UnixMillis(1), UnixMillis(100), UnixMillis(1))
        .await
        .unwrap();
    store
        .mark_account_deleted(later, UnixMillis(1), UnixMillis(300), UnixMillis(1))
        .await
        .unwrap();
    for (key, owner) in [("due", due), ("later", later), ("kept", kept)] {
        let token = TokenRow {
            token_key: key.into(),
            account_id: owner,
            kind: TokenKind::Session,
            created_at: UnixMillis(1),
            expires_at: UnixMillis(10_000),
            detail: None,
        };
        store.insert_token(&token).await.unwrap();
    }

    assert_eq!(store.purge_due(UnixMillis(200)).await.unwrap(), [due]);
    assert!(store.account_by_id(due).await.unwrap().is_none());
    assert!(
        store
            .token(TokenKind::Session, "due")
            .await
            .unwrap()
            .is_none()
    );
    assert!(store.account_by_id(later).await.unwrap().is_some());
    assert!(
        store
            .token(TokenKind::Session, "later")
            .await
            .unwrap()
            .is_some()
    );
    assert!(store.account_by_id(kept).await.unwrap().is_some());
    assert!(store.purge_due(UnixMillis(200)).await.unwrap().is_empty());
}

async fn purge_due_takes_accounts_in_purge_after_order(db: &TestDb) {
    let store = db.store().await;
    let mut ids = Vec::new();
    for (name, purge_after) in [("first", 300), ("second", 100), ("third", 200)] {
        let id = account(&store, name).await.id;
        store
            .mark_account_deleted(id, UnixMillis(1), UnixMillis(purge_after), UnixMillis(1))
            .await
            .unwrap();
        ids.push(id);
    }

    assert_eq!(
        store.purge_due(UnixMillis(400)).await.unwrap(),
        [ids[1], ids[2], ids[0]]
    );
}

async fn purge_due_players_takes_uids_in_purge_after_order(db: &TestDb) {
    let store = db.store().await;
    let mut uids = Vec::new();
    for (account, purge_after) in [(1, 300), (2, 100), (3, 200)] {
        let uid = store
            .allocate_uid(AccountId(account), FIRST_UID, UnixMillis(1))
            .await
            .unwrap();
        store
            .mark_player_deleted(uid, UnixMillis(1), UnixMillis(purge_after))
            .await
            .unwrap();
        uids.push(uid);
    }

    assert_eq!(
        store.purge_due_players(UnixMillis(400)).await.unwrap(),
        [uids[1], uids[2], uids[0]]
    );
}

async fn purging_a_player_keeps_its_uid_row_so_the_uid_is_never_reused(db: &TestDb) {
    let store = db.store().await;
    let uid = store
        .allocate_uid(AccountId(1), FIRST_UID, UnixMillis(1))
        .await
        .unwrap();
    store
        .save_player(&player(uid, 1, "gone", "x"), UnixMillis(1))
        .await
        .unwrap();
    store
        .save_blocks(uid, &[block(1, 1, "x")], UnixMillis(1))
        .await
        .unwrap();
    store
        .save_home(&home(uid, 1, "x"), UnixMillis(1))
        .await
        .unwrap();
    append_ops(&store, uid, 1).await;
    store
        .append_gacha_records(uid, &[wish(301, 1, 1)])
        .await
        .unwrap();
    store
        .mark_player_deleted(uid, UnixMillis(10), UnixMillis(100))
        .await
        .unwrap();

    assert_eq!(
        store.purge_due_players(UnixMillis(200)).await.unwrap(),
        [uid]
    );
    assert!(store.load_player(uid).await.unwrap().is_none());
    assert!(store.load_blocks(uid).await.unwrap().is_empty());
    assert!(store.load_home(uid).await.unwrap().is_none());
    assert!(
        store
            .offline_ops_after(uid, OfflineOpSeq(0), 10)
            .await
            .unwrap()
            .is_empty()
    );

    let wishes = store
        .gacha_records(uid, &[301], UnixMillis(0), 0, 10)
        .await
        .unwrap();
    assert!(wishes.is_empty());

    let row = store.uid_for_account(AccountId(1)).await.unwrap().unwrap();
    assert_eq!((row.uid, row.deleted_at), (uid, Some(UnixMillis(10))));
    assert!(!store.reactivate_player(uid).await.unwrap());
    assert!(
        store
            .purge_due_players(UnixMillis(200))
            .await
            .unwrap()
            .is_empty()
    );

    let next = store
        .allocate_uid(AccountId(2), FIRST_UID, UnixMillis(2))
        .await
        .unwrap();
    assert_eq!(next, Uid(uid.0 + 1));
}

async fn a_purged_player_stays_purged_when_deleted_again(db: &TestDb) {
    let store = db.store().await;
    let uid = store
        .allocate_uid(AccountId(1), FIRST_UID, UnixMillis(1))
        .await
        .unwrap();
    store
        .mark_player_deleted(uid, UnixMillis(10), UnixMillis(20))
        .await
        .unwrap();
    assert_eq!(
        store.purge_due_players(UnixMillis(30)).await.unwrap(),
        [uid]
    );

    store
        .mark_player_deleted(uid, UnixMillis(40), UnixMillis(50))
        .await
        .unwrap();
    assert!(!store.reactivate_player(uid).await.unwrap());

    let row = store.uid_for_account(AccountId(1)).await.unwrap().unwrap();
    assert_eq!(
        (row.deleted_at, row.purge_after),
        (Some(UnixMillis(10)), None)
    );
}

async fn purging_a_player_removes_its_dead_offline_ops(db: &TestDb) {
    let store = db.store().await;
    let uid = store
        .allocate_uid(AccountId(1), FIRST_UID, UnixMillis(1))
        .await
        .unwrap();
    let other = Uid(uid.0 + 1);
    store.park_offline_op(&dead(uid, 1, "x")).await.unwrap();
    store.park_offline_op(&dead(other, 1, "x")).await.unwrap();
    store
        .mark_player_deleted(uid, UnixMillis(10), UnixMillis(100))
        .await
        .unwrap();
    store.purge_due_players(UnixMillis(200)).await.unwrap();

    let left = store
        .dead_offline_ops(None, (Uid(0), OfflineOpSeq(0)), 10)
        .await
        .unwrap();
    let uids: Vec<Uid> = left.iter().map(|row| row.uid).collect();
    assert_eq!(uids, [other]);
}

async fn an_offline_op_seq_is_never_reused_after_a_trim_empties_the_queue(db: &TestDb) {
    let store = db.store().await;
    append_ops(&store, FIRST_UID, 3).await;

    let dead = [(OfflineOpSeq(3), "rejected")];
    store
        .trim_offline_ops(FIRST_UID, OfflineOpSeq(3), &dead, UnixMillis(5))
        .await
        .unwrap();

    let next = store
        .append_offline_op(FIRST_UID, None, 1, b"", UnixMillis(6))
        .await
        .unwrap();
    assert_eq!(next, (OfflineOpSeq(4), true));

    let dead = [(OfflineOpSeq(4), "rejected")];
    let trimmed = store
        .trim_offline_ops(FIRST_UID, OfflineOpSeq(4), &dead, UnixMillis(7))
        .await
        .unwrap();
    assert_eq!(trimmed, (1, 1));
}

async fn a_trim_past_the_last_issued_seq_is_refused_and_changes_nothing(db: &TestDb) {
    let store = db.store().await;
    append_ops(&store, FIRST_UID, 2).await;
    for upto in [3, u64::MAX] {
        let refused = store
            .trim_offline_ops(
                FIRST_UID,
                OfflineOpSeq(upto),
                &[(OfflineOpSeq(1), "rejected")],
                UnixMillis(5),
            )
            .await
            .unwrap_err();
        assert!(
            matches!(
                refused,
                DataError::TrimPastIssued { uid, upto: OfflineOpSeq(refused_upto), issued }
                    if uid == FIRST_UID && refused_upto == upto && issued == OfflineOpSeq(2)
            ),
            "{refused}"
        );
    }

    let live = store
        .offline_ops_after(FIRST_UID, OfflineOpSeq(0), 10)
        .await
        .unwrap();
    assert_eq!(seqs(&live), [1, 2]);

    let parked = store
        .dead_offline_ops(None, (Uid(0), OfflineOpSeq(0)), 10)
        .await
        .unwrap();
    assert!(parked.is_empty());

    let next = store
        .append_offline_op(FIRST_UID, None, 1, b"", UnixMillis(6))
        .await
        .unwrap();
    assert_eq!(next, (OfflineOpSeq(3), true));
}

async fn a_retried_trim_at_the_last_issued_seq_is_accepted_after_the_queue_empties(db: &TestDb) {
    let store = db.store().await;
    append_ops(&store, FIRST_UID, 2).await;
    for expected in [(2, 0), (0, 0)] {
        let trimmed = store
            .trim_offline_ops(FIRST_UID, OfflineOpSeq(2), &[], UnixMillis(5))
            .await
            .unwrap();
        assert_eq!(trimmed, expected);
    }

    let past = store
        .trim_offline_ops(FIRST_UID, OfflineOpSeq(3), &[], UnixMillis(6))
        .await;
    assert!(matches!(past, Err(DataError::TrimPastIssued { .. })));
}

async fn a_lower_trim_never_lowers_the_trim_mark(db: &TestDb) {
    let store = db.store().await;
    append_ops(&store, FIRST_UID, 5).await;
    store
        .trim_offline_ops(FIRST_UID, OfflineOpSeq(5), &[], UnixMillis(5))
        .await
        .unwrap();
    // A live row under the mark, as a trim that lost its delete to a racing trim leaves one.
    match db.backend {
        #[cfg(feature = "mongodb")]
        Backend::MongoDb => {
            let payload = Binary { subtype: BinarySubtype::Generic, bytes: Vec::new() };
            let stray = doc! {
                "uid": i64::from(FIRST_UID.0),
                "seq": 2_i64,
                "kind": 1_i64,
                "payload": payload,
                "created_at": 1_i64,
            };

            let ops = db.mongo().await.collection::<Document>("offline_op");
            ops.insert_one(stray).await.unwrap();
        }
        _ => {
            let stray = "INSERT INTO offline_op (uid, seq, kind, payload, created_at) \
                VALUES (100000000, 2, 1, '', 1)";
            db.run(stray).await;
        }
    }

    store
        .trim_offline_ops(FIRST_UID, OfflineOpSeq(2), &[], UnixMillis(6))
        .await
        .unwrap();

    let next = store
        .append_offline_op(FIRST_UID, None, 1, b"", UnixMillis(7))
        .await
        .unwrap();
    assert_eq!(next, (OfflineOpSeq(6), true));
}

const APPEND_ON_MARK_SQLITE: &str = "CREATE TRIGGER append_on_mark \
    AFTER INSERT ON offline_op_trimmed BEGIN \
    INSERT INTO offline_op (uid, seq, kind, payload, created_at) \
    VALUES (NEW.uid, NEW.seq + 1, 1, '', 1); END";
const APPEND_ON_MARK_POSTGRES: &str = "CREATE FUNCTION append_on_mark() RETURNS trigger \
    LANGUAGE plpgsql AS $$ BEGIN \
    INSERT INTO offline_op (uid, seq, kind, payload, created_at) \
    VALUES (NEW.uid, NEW.seq + 1, 1, '', 1); RETURN NULL; END $$; \
    CREATE TRIGGER append_on_mark AFTER INSERT OR UPDATE ON offline_op_trimmed \
    FOR EACH ROW EXECUTE FUNCTION append_on_mark()";

/// MySQL appends leave a mark row too, so the purge's mark step may be an update.
const APPEND_ON_MARK_MYSQL: &str = "CREATE TRIGGER append_on_mark \
    AFTER INSERT ON offline_op_trimmed FOR EACH ROW \
    INSERT INTO offline_op (uid, seq, kind, payload, created_at) \
    VALUES (NEW.uid, NEW.seq + 1, 1, '', 1); \
    CREATE TRIGGER append_on_mark_update \
    AFTER UPDATE ON offline_op_trimmed FOR EACH ROW \
    INSERT INTO offline_op (uid, seq, kind, payload, created_at) \
    VALUES (NEW.uid, NEW.seq + 1, 1, '', 1)";

/// Stands in for an append that commits between a purge's mark and its delete.
async fn append_on_mark(db: &TestDb) {
    on_backend(
        db,
        APPEND_ON_MARK_SQLITE,
        APPEND_ON_MARK_POSTGRES,
        APPEND_ON_MARK_MYSQL,
    )
    .await;
}

/// Holds a kind 99 append after it picked its seq, until the test frees advisory lock (7, 1).
#[cfg(feature = "postgres")]
const STALL_APPEND_POSTGRES: &str = "CREATE FUNCTION stall_append() RETURNS trigger \
    LANGUAGE plpgsql AS $$ BEGIN IF NEW.kind = 99 THEN \
    PERFORM pg_advisory_lock(7, 1); PERFORM pg_advisory_unlock(7, 1); END IF; \
    RETURN NEW; END $$; \
    CREATE TRIGGER stall_append BEFORE INSERT ON offline_op \
    FOR EACH ROW EXECUTE FUNCTION stall_append()";
/// While `stall_mark_on` has a row, holds an append's mark upsert on advisory lock (7, 2).
#[cfg(feature = "postgres")]
const STALL_MARK_POSTGRES: &str = "CREATE TABLE stall_mark_on (); \
    CREATE FUNCTION stall_mark() RETURNS trigger \
    LANGUAGE plpgsql AS $$ BEGIN IF EXISTS (SELECT FROM stall_mark_on) THEN \
    PERFORM pg_advisory_lock(7, 2); PERFORM pg_advisory_unlock(7, 2); END IF; \
    RETURN NEW; END $$; \
    CREATE TRIGGER stall_mark BEFORE INSERT ON offline_op_trimmed \
    FOR EACH ROW EXECUTE FUNCTION stall_mark()";
#[cfg(feature = "postgres")]
const WAITING_PID: &str = "SELECT pid FROM pg_locks WHERE locktype = 'advisory' \
    AND NOT granted AND classid = 7 AND objid::bigint = $1 AND objsubid = 2";
#[cfg(feature = "postgres")]
const BLOCKED_BY: &str =
    "SELECT COUNT(*) FROM pg_stat_activity WHERE $1 = ANY(pg_blocking_pids(pid))";

/// Mirrors the Postgres stall on locks `stall_append.<database>` and `stall_mark.<database>`.
#[cfg(feature = "mysql")]
const STALL_APPEND_MYSQL: &str = "CREATE TRIGGER stall_append BEFORE INSERT ON offline_op \
    FOR EACH ROW BEGIN IF NEW.kind = 99 THEN \
    SET @stall = GET_LOCK(CONCAT('stall_append.', DATABASE()), 600); \
    SET @stall = RELEASE_LOCK(CONCAT('stall_append.', DATABASE())); END IF; END";
/// Switched on by a lock, not a table: MySQL reads a table in a trigger under a shared row lock.
#[cfg(feature = "mysql")]
const STALL_MARK_MYSQL: &str = "CREATE TRIGGER stall_mark BEFORE INSERT ON offline_op_trimmed \
    FOR EACH ROW BEGIN IF IS_USED_LOCK(CONCAT('stall_marks_on.', DATABASE())) IS NOT NULL THEN \
    SET @stall = GET_LOCK(CONCAT('stall_mark.', DATABASE()), 600); \
    SET @stall = RELEASE_LOCK(CONCAT('stall_mark.', DATABASE())); END IF; END";
/// `INFO` names the trigger statement waiting, which names its lock, on MySQL and MariaDB alike.
#[cfg(feature = "mysql")]
const WAITING_ID: &str = "SELECT CAST(ID AS SIGNED) FROM information_schema.PROCESSLIST \
    WHERE DB = DATABASE() AND STATE = 'User lock' AND INFO LIKE CONCAT('%', ?, '.%')";
/// MySQL 8 moved `INNODB_LOCK_WAITS` here.
///
/// MariaDB still has only the old table.
#[cfg(feature = "mysql")]
const BLOCKED_BY_MYSQL: &str = "SELECT COUNT(*) FROM performance_schema.data_lock_waits AS waits \
    JOIN performance_schema.threads AS blocking ON blocking.THREAD_ID = waits.BLOCKING_THREAD_ID \
    WHERE blocking.PROCESSLIST_ID = ?";
#[cfg(feature = "mysql")]
const BLOCKED_BY_MARIADB: &str = "SELECT COUNT(*) \
    FROM information_schema.INNODB_LOCK_WAITS AS waits \
    JOIN information_schema.INNODB_TRX AS blocking ON blocking.trx_id = waits.blocking_trx_id \
    WHERE blocking.trx_mysql_thread_id = ?";

#[cfg(any(feature = "postgres", feature = "mysql"))]
const POLL_DEADLINE: Duration = Duration::from_secs(10);

#[cfg(any(feature = "postgres", feature = "mysql"))]
type AppendTask = tokio::task::JoinHandle<OfflineOpSeq>;

#[cfg(any(feature = "postgres", feature = "mysql"))]
#[derive(Clone, Copy, Debug)]
enum Stall {
    Append,
    Mark,
}

#[cfg(any(feature = "postgres", feature = "mysql"))]
impl Stall {
    #[cfg(feature = "postgres")]
    const fn advisory_objid(self) -> i32 {
        match self {
            Self::Append => 1,
            Self::Mark => 2,
        }
    }

    #[cfg(feature = "mysql")]
    const fn lock_name(self) -> &'static str {
        match self {
            Self::Append => "stall_append",
            Self::Mark => "stall_mark",
        }
    }
}

/// The test's own connection: it holds the stall locks and watches who waits on them.
#[cfg(any(feature = "postgres", feature = "mysql"))]
enum Gate {
    #[cfg(feature = "postgres")]
    Postgres(sqlx::PgConnection),
    #[cfg(feature = "mysql")]
    MySql {
        gate: sqlx::MySqlConnection,
        mariadb: bool,
    },
}

#[cfg(any(feature = "postgres", feature = "mysql"))]
impl Gate {
    /// Installs the stall triggers, then connects.
    async fn open(db: &TestDb) -> Self {
        use sqlx::Connection;

        match db.backend {
            #[cfg(feature = "postgres")]
            Backend::Postgres => {
                db.run(STALL_APPEND_POSTGRES).await;
                db.run(STALL_MARK_POSTGRES).await;

                Self::Postgres(sqlx::PgConnection::connect(&db.url).await.unwrap())
            }
            #[cfg(feature = "mysql")]
            Backend::MySql => {
                db.run(STALL_APPEND_MYSQL).await;
                db.run(STALL_MARK_MYSQL).await;

                let mut gate = sqlx::MySqlConnection::connect(&db.url).await.unwrap();
                let version = sqlx::query_scalar::<_, String>("SELECT VERSION()");
                let mariadb = version
                    .fetch_one(&mut gate)
                    .await
                    .unwrap()
                    .contains("MariaDB");

                Self::MySql { gate, mariadb }
            }
            // SQLite and MongoDB, or a backend this build leaves out.
            #[allow(unreachable_patterns)]
            _ => unreachable!("{:?} has no stall triggers", db.backend),
        }
    }

    async fn hold(&mut self, stall: Stall) {
        match self {
            #[cfg(feature = "postgres")]
            Self::Postgres(gate) => {
                let lock = sqlx::query("SELECT pg_advisory_lock(7, $1)");
                lock.bind(stall.advisory_objid())
                    .execute(gate)
                    .await
                    .unwrap();
            }
            #[cfg(feature = "mysql")]
            Self::MySql { gate, .. } => {
                let lock =
                    sqlx::query_scalar::<_, i64>("SELECT GET_LOCK(CONCAT(?, '.', DATABASE()), 0)");
                assert_eq!(
                    lock.bind(stall.lock_name()).fetch_one(gate).await.unwrap(),
                    1
                );
            }
        }
    }

    async fn free(&mut self, stall: Stall) {
        match self {
            #[cfg(feature = "postgres")]
            Self::Postgres(gate) => {
                let unlock = sqlx::query("SELECT pg_advisory_unlock(7, $1)");
                unlock
                    .bind(stall.advisory_objid())
                    .execute(gate)
                    .await
                    .unwrap();
            }
            #[cfg(feature = "mysql")]
            Self::MySql { gate, .. } => {
                let unlock = sqlx::query("SELECT RELEASE_LOCK(CONCAT(?, '.', DATABASE()))");
                unlock.bind(stall.lock_name()).execute(gate).await.unwrap();
            }
        }
    }

    /// While on, an append's mark upsert waits on `Stall::Mark`.
    async fn stall_marks(&mut self, on: bool) {
        let statement = match (&self, on) {
            #[cfg(feature = "postgres")]
            (Self::Postgres(_), true) => "INSERT INTO stall_mark_on DEFAULT VALUES",
            #[cfg(feature = "postgres")]
            (Self::Postgres(_), false) => "DELETE FROM stall_mark_on",
            #[cfg(feature = "mysql")]
            (Self::MySql { .. }, true) => {
                "SELECT GET_LOCK(CONCAT('stall_marks_on.', DATABASE()), 0)"
            }
            #[cfg(feature = "mysql")]
            (Self::MySql { .. }, false) => {
                "SELECT RELEASE_LOCK(CONCAT('stall_marks_on.', DATABASE()))"
            }
        };

        match self {
            #[cfg(feature = "postgres")]
            Self::Postgres(gate) => {
                sqlx::query(statement).execute(gate).await.unwrap();
            }
            #[cfg(feature = "mysql")]
            Self::MySql { gate, .. } => {
                sqlx::query(statement).execute(gate).await.unwrap();
            }
        }
    }

    /// The session waiting in the trigger that `stall` holds, if one is.
    async fn waiter(&mut self, stall: Stall) -> Option<i64> {
        match self {
            #[cfg(feature = "postgres")]
            Self::Postgres(gate) => {
                let pid = sqlx::query_scalar::<_, i32>(WAITING_PID)
                    .bind(i64::from(stall.advisory_objid()))
                    .fetch_optional(gate);
                pid.await.unwrap().map(i64::from)
            }
            #[cfg(feature = "mysql")]
            Self::MySql { gate, .. } => {
                let id = sqlx::query_scalar::<_, i64>(WAITING_ID)
                    .bind(stall.lock_name())
                    .fetch_optional(gate);
                id.await.unwrap()
            }
        }
    }

    /// True once another session waits on a lock that `holder` holds.
    async fn blocks_anyone(&mut self, holder: i64) -> bool {
        match self {
            #[cfg(feature = "postgres")]
            Self::Postgres(gate) => {
                let blocked = sqlx::query_scalar::<_, i64>(BLOCKED_BY)
                    .bind(i32::try_from(holder).unwrap())
                    .fetch_one(gate);
                blocked.await.unwrap() > 0
            }
            #[cfg(feature = "mysql")]
            Self::MySql { gate, mariadb } => {
                let query = if *mariadb {
                    // MariaDB refreshes its `INNODB_*` tables only after 100 ms without a read.
                    tokio::time::sleep(Duration::from_millis(150)).await;
                    BLOCKED_BY_MARIADB
                } else {
                    BLOCKED_BY_MYSQL
                };

                let blocked = sqlx::query_scalar::<_, i64>(query)
                    .bind(holder)
                    .fetch_one(gate);

                blocked.await.unwrap() > 0
            }
        }
    }
}

#[cfg(any(feature = "postgres", feature = "mysql"))]
async fn an_append_racing_an_append_and_its_trim_never_reuses_their_seq(db: &TestDb) {
    let store = Arc::new(db.store().await);
    let earlier = Uid(FIRST_UID.0 + 1);
    let fresh = Uid(FIRST_UID.0 + 2);
    append_ops(&store, FIRST_UID, 1).await;
    append_ops(&store, earlier, 2).await;

    let trim = store.trim_offline_ops(earlier, OfflineOpSeq(1), &[], UnixMillis(1));
    trim.await.unwrap();

    let mut gate = Gate::open(db).await;
    // A uid's first op, then one with only the zero mark an append leaves, then a real trim mark.
    for uid in [fresh, FIRST_UID, earlier] {
        let (stalled, raced) = race_an_append_and_its_trim(&store, &mut gate, uid).await;
        assert_ne!(stalled, raced, "uid {uid:?}");
    }

    let late = Uid(FIRST_UID.0 + 3);
    let (trimmed, late_seq) = append_after_an_append_and_its_trim(&store, &mut gate, late).await;
    assert!(
        late_seq > trimmed,
        "{late_seq:?} reissued a seq up to {trimmed:?}"
    );
}

/// Spawns an append of `kind`.
///
/// Kind 99 stalls on `Stall::Append` after picking its seq.
#[cfg(any(feature = "postgres", feature = "mysql"))]
fn spawn_append(store: &Arc<Store>, uid: Uid, kind: u32) -> AppendTask {
    let store = Arc::clone(store);
    tokio::spawn(async move {
        let appended = store.append_offline_op(uid, None, kind, b"", UnixMillis(2));
        appended.await.unwrap().0
    })
}

/// The session waiting on `stall`.
///
/// Panics if `append` ends without waiting.
#[cfg(any(feature = "postgres", feature = "mysql"))]
async fn waiting_on(gate: &mut Gate, stall: Stall, append: &mut AppendTask) -> i64 {
    let poll = async {
        loop {
            if let Some(session) = gate.waiter(stall).await {
                return Some(session);
            }

            if append.is_finished() {
                return None;
            }

            tokio::task::yield_now().await;
        }
    };

    let waiting = tokio::time::timeout(POLL_DEADLINE, poll).await;
    match waiting.unwrap_or_else(|_| panic!("no append waited on {stall:?}")) {
        Some(session) => session,
        None => {
            let seq = append.await.unwrap();
            panic!("append took {seq:?} without waiting on {stall:?}")
        }
    }
}

/// The stalled append's seq, then the racer's, which the trim removed if the racer won.
#[cfg(any(feature = "postgres", feature = "mysql"))]
async fn race_an_append_and_its_trim(
    store: &Arc<Store>,
    gate: &mut Gate,
    uid: Uid,
) -> (OfflineOpSeq, OfflineOpSeq) {
    gate.hold(Stall::Append).await;

    let mut stalled = spawn_append(store, uid, 99);
    let stalled_session = waiting_on(gate, Stall::Append, &mut stalled).await;
    let racer = spawn_append(store, uid, 1);
    let poll = async {
        loop {
            if racer.is_finished() || gate.blocks_anyone(stalled_session).await {
                break;
            }
            tokio::task::yield_now().await;
        }
    };

    let polled = tokio::time::timeout(POLL_DEADLINE, poll).await;
    polled.expect("the racing append neither finished nor waited on the stalled one");

    // Unlocked, the racer commits under the stalled append's snapshot and is trimmed away.
    let raced = if racer.is_finished() {
        let raced = racer.await.unwrap();
        let trim = store.trim_offline_ops(uid, raced, &[], UnixMillis(3));
        trim.await.unwrap();

        gate.free(Stall::Append).await;

        raced
    } else {
        gate.free(Stall::Append).await;
        racer.await.unwrap()
    };

    (stalled.await.unwrap(), raced)
}

/// The trimmed seq, then that of an append whose snapshot predates both its append and its trim.
#[cfg(any(feature = "postgres", feature = "mysql"))]
async fn append_after_an_append_and_its_trim(
    store: &Arc<Store>,
    gate: &mut Gate,
    uid: Uid,
) -> (OfflineOpSeq, OfflineOpSeq) {
    gate.hold(Stall::Append).await;
    gate.hold(Stall::Mark).await;

    let mut stalled = spawn_append(store, uid, 99);
    waiting_on(gate, Stall::Append, &mut stalled).await;
    gate.stall_marks(true).await;

    // Held in its mark upsert's trigger: its transaction is open, its mark row not yet locked.
    let mut late = spawn_append(store, uid, 1);
    waiting_on(gate, Stall::Mark, &mut late).await;
    gate.free(Stall::Append).await;

    let trimmed = stalled.await.unwrap();

    gate.stall_marks(false).await;

    let trim = store.trim_offline_ops(uid, trimmed, &[], UnixMillis(3));
    trim.await.unwrap();

    gate.free(Stall::Mark).await;

    (trimmed, late.await.unwrap())
}

async fn a_purge_never_deletes_an_op_appended_after_its_mark(db: &TestDb) {
    let store = db.store().await;
    let uid = store
        .allocate_uid(AccountId(1), FIRST_UID, UnixMillis(1))
        .await
        .unwrap();
    append_ops(&store, uid, 5).await;

    append_on_mark(db).await;

    store
        .mark_player_deleted(uid, UnixMillis(10), UnixMillis(100))
        .await
        .unwrap();
    store.purge_due_players(UnixMillis(200)).await.unwrap();

    let live = store
        .offline_ops_after(uid, OfflineOpSeq(0), 10)
        .await
        .unwrap();
    let seqs: Vec<OfflineOpSeq> = live.iter().map(|op| op.seq).collect();
    assert_eq!(seqs, [OfflineOpSeq(6)]);
}

async fn purging_a_player_raises_its_trim_mark_past_every_op(db: &TestDb) {
    let store = db.store().await;
    let uid = store
        .allocate_uid(AccountId(1), FIRST_UID, UnixMillis(1))
        .await
        .unwrap();
    append_ops(&store, uid, 2).await;
    store
        .trim_offline_ops(uid, OfflineOpSeq(1), &[], UnixMillis(2))
        .await
        .unwrap();
    store
        .mark_player_deleted(uid, UnixMillis(10), UnixMillis(100))
        .await
        .unwrap();
    store.purge_due_players(UnixMillis(200)).await.unwrap();

    let next = store
        .append_offline_op(uid, None, 1, b"", UnixMillis(300))
        .await
        .unwrap();
    assert_eq!(next, (OfflineOpSeq(3), true));
}

const FAIL_PURGE_SQLITE: &str = "CREATE TRIGGER fail_purge BEFORE DELETE ON gacha_record \
    BEGIN SELECT RAISE(ABORT, 'crash'); END";
const FAIL_PURGE_POSTGRES: &str = "CREATE FUNCTION fail_purge() RETURNS trigger \
    LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'crash'; END $$; \
    CREATE TRIGGER fail_purge BEFORE DELETE ON gacha_record \
    FOR EACH ROW EXECUTE FUNCTION fail_purge()";
const REACTIVATE_ON_PURGE_SQLITE: &str = "CREATE TRIGGER reactivate_on_purge \
    AFTER DELETE ON gacha_record BEGIN \
    UPDATE player_uid SET deleted_at = NULL, purge_after = NULL WHERE uid = OLD.uid; END";
const FAIL_PURGE_MYSQL: &str = "CREATE TRIGGER fail_purge BEFORE DELETE ON gacha_record \
    FOR EACH ROW SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'crash'";
const REACTIVATE_ON_PURGE_MYSQL: &str = "CREATE TRIGGER reactivate_on_purge \
    AFTER DELETE ON gacha_record FOR EACH ROW \
    UPDATE player_uid SET deleted_at = NULL, purge_after = NULL WHERE uid = OLD.uid";
const REACTIVATE_ON_PURGE_POSTGRES: &str = "CREATE FUNCTION reactivate_on_purge() \
    RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN \
    UPDATE player_uid SET deleted_at = NULL, purge_after = NULL WHERE uid = OLD.uid; \
    RETURN NULL; END $$; \
    CREATE TRIGGER reactivate_on_purge AFTER DELETE ON gacha_record \
    FOR EACH ROW EXECUTE FUNCTION reactivate_on_purge()";

async fn on_backend(
    db: &TestDb,
    sqlite: &'static str,
    postgres: &'static str,
    mysql: &'static str,
) {
    let sql = match db.backend {
        Backend::Sqlite => sqlite,
        Backend::Postgres => postgres,
        Backend::MySql => mysql,
        Backend::MongoDb => unreachable!("mongodb runs no sql tests"),
    };
    db.run(sql).await;
}

/// Fails the purge of `FIRST_UID`: its gacha delete on SQL, its `purge_after` clear on MongoDB.
async fn fail_purge(db: &TestDb) {
    match db.backend {
        #[cfg(feature = "mongodb")]
        Backend::MongoDb => {
            let kept = doc! { "$or": [
                { "_id": { "$ne": i64::from(FIRST_UID.0) } },
                { "purge_after": { "$ne": null } },
            ] };
            let validate = doc! { "collMod": "player_uid", "validator": kept };
            db.mongo().await.run_command(validate).await.unwrap();
        }
        _ => on_backend(db, FAIL_PURGE_SQLITE, FAIL_PURGE_POSTGRES, FAIL_PURGE_MYSQL).await,
    }
}

async fn allow_purge(db: &TestDb) {
    match db.backend {
        #[cfg(feature = "mongodb")]
        Backend::MongoDb => {
            let validate = doc! { "collMod": "player_uid", "validator": {} };
            db.mongo().await.run_command(validate).await.unwrap();
        }
        _ => {
            on_backend(
                db,
                "DROP TRIGGER fail_purge",
                "DROP TRIGGER fail_purge ON gacha_record",
                "DROP TRIGGER fail_purge",
            )
            .await
        }
    }
}

/// A deleted player holding a row in every table the purge clears.
async fn deleted_player_with_data(store: &Store) -> Uid {
    let uid = store
        .allocate_uid(AccountId(1), FIRST_UID, UnixMillis(1))
        .await
        .unwrap();
    store
        .save_player(&player(uid, 1, "gone", "x"), UnixMillis(1))
        .await
        .unwrap();
    store
        .save_blocks(uid, &[block(1, 1, "chest")], UnixMillis(1))
        .await
        .unwrap();
    store
        .save_home(&home(uid, 1, "teapot"), UnixMillis(1))
        .await
        .unwrap();
    append_ops(store, uid, 2).await;
    store
        .park_offline_op(&dead(uid, 2, "parked"))
        .await
        .unwrap();
    store
        .append_gacha_records(uid, &[wish(301, 1, 1)])
        .await
        .unwrap();
    store
        .mark_player_deleted(uid, UnixMillis(10), UnixMillis(100))
        .await
        .unwrap();

    uid
}

async fn assert_player_data_kept(store: &Store, uid: Uid) {
    assert!(store.load_player(uid).await.unwrap().is_some());
    assert_eq!(store.load_blocks(uid).await.unwrap().len(), 1);
    assert!(store.load_home(uid).await.unwrap().is_some());

    let live = store
        .offline_ops_after(uid, OfflineOpSeq(0), 10)
        .await
        .unwrap();
    assert_eq!(seqs(&live), [1, 2]);

    let parked = store
        .dead_offline_ops(Some(uid), (Uid(0), OfflineOpSeq(0)), 10)
        .await
        .unwrap();
    assert_eq!(parked.len(), 1);

    let wishes = store
        .gacha_records(uid, &[301], UnixMillis(0), 0, 10)
        .await
        .unwrap();
    assert_eq!(wishes.len(), 1);
}

async fn a_purge_that_fails_for_one_player_keeps_it_whole_and_purges_the_rest(db: &TestDb) {
    let store = db.store().await;
    let uid = deleted_player_with_data(&store).await;
    let later = store
        .allocate_uid(AccountId(2), FIRST_UID, UnixMillis(1))
        .await
        .unwrap();
    store
        .save_player(&player(later, 1, "later", "x"), UnixMillis(1))
        .await
        .unwrap();
    store
        .mark_player_deleted(later, UnixMillis(10), UnixMillis(150))
        .await
        .unwrap();

    fail_purge(db).await;

    assert_eq!(
        store.purge_due_players(UnixMillis(200)).await.unwrap(),
        [later]
    );
    assert!(store.load_player(later).await.unwrap().is_none());

    assert_player_data_kept(&store, uid).await;

    let row = store.uid_row(uid).await.unwrap().unwrap();
    assert_eq!(row.purge_after, Some(UnixMillis(100)));

    allow_purge(db).await;

    assert_eq!(
        store.purge_due_players(UnixMillis(200)).await.unwrap(),
        [uid]
    );
    assert!(store.load_player(uid).await.unwrap().is_none());
}

/// The trigger stands in for a reactivate committing between the purge's deletes and its clear.
async fn a_purge_that_cannot_clear_purge_after_keeps_the_players_data(db: &TestDb) {
    let store = db.store().await;
    let uid = deleted_player_with_data(&store).await;

    on_backend(
        db,
        REACTIVATE_ON_PURGE_SQLITE,
        REACTIVATE_ON_PURGE_POSTGRES,
        REACTIVATE_ON_PURGE_MYSQL,
    )
    .await;

    assert!(
        store
            .purge_due_players(UnixMillis(200))
            .await
            .unwrap()
            .is_empty()
    );

    assert_player_data_kept(&store, uid).await;
}

async fn a_repeat_delete_keeps_the_first_grace(db: &TestDb) {
    let store = db.store().await;
    let id = account(&store, "venti").await.id;
    for (now, purge_after) in [(10, 100), (50, 500)] {
        store
            .mark_account_deleted(
                id,
                UnixMillis(now),
                UnixMillis(purge_after),
                UnixMillis(now),
            )
            .await
            .unwrap();
    }

    let row = store.account_by_id(id).await.unwrap().unwrap();
    assert_eq!(
        (row.deleted_at, row.purge_after),
        (Some(UnixMillis(10)), Some(UnixMillis(100)))
    );

    let uid = store
        .allocate_uid(id, FIRST_UID, UnixMillis(1))
        .await
        .unwrap();
    for (now, purge_after) in [(10, 100), (50, 500)] {
        store
            .mark_player_deleted(uid, UnixMillis(now), UnixMillis(purge_after))
            .await
            .unwrap();
    }

    let row = store.uid_for_account(id).await.unwrap().unwrap();
    assert_eq!(
        (row.deleted_at, row.purge_after),
        (Some(UnixMillis(10)), Some(UnixMillis(100)))
    );
}

async fn an_email_shaped_name_names_only_one_account(db: &TestDb) {
    let store = db.store().await;
    let lumine = new_account("Lumine@Teyvat.com", None);
    store.create_account(&lumine, UnixMillis(1)).await.unwrap();

    let shadow = new_account("mallory", Some("lumine@teyvat.com"));
    let error = store
        .create_account(&shadow, UnixMillis(2))
        .await
        .unwrap_err();
    assert!(matches!(&error, DataError::EmailTaken(email) if email == "lumine@teyvat.com"));

    let aether = new_account("aether", Some("aether@teyvat.com"));
    store.create_account(&aether, UnixMillis(3)).await.unwrap();

    let squat = new_account("AETHER@teyvat.com", None);
    let error = store
        .create_account(&squat, UnixMillis(4))
        .await
        .unwrap_err();
    assert!(matches!(&error, DataError::UsernameTaken(name) if name == "aether@teyvat.com"));

    let own = new_account("paimon@teyvat.com", Some("Paimon@Teyvat.com"));
    store.create_account(&own, UnixMillis(5)).await.unwrap();
}

async fn renaming_an_account_onto_another_accounts_email_is_refused(db: &TestDb) {
    let store = db.store().await;
    let kaeya = new_account("kaeya", Some("kaeya@teyvat.com"));
    store.create_account(&kaeya, UnixMillis(1)).await.unwrap();

    let diluc = new_account("diluc@teyvat.com", None);
    store.create_account(&diluc, UnixMillis(1)).await.unwrap();

    let lumine = account(&store, "lumine").await;

    let mut renamed = lumine.clone();
    renamed.username = "kaeya@teyvat.com".into();

    let error = store.update_account(&renamed, UnixMillis(2)).await;
    assert!(
        matches!(error, Err(DataError::UsernameTaken(_))),
        "{error:?}"
    );

    let mut emailed = lumine.clone();
    emailed.email = Some("diluc@teyvat.com".into());

    let error = store.update_account(&emailed, UnixMillis(2)).await;
    assert!(matches!(error, Err(DataError::EmailTaken(_))), "{error:?}");

    let mut moved = lumine;
    moved.username = "lumi".into();
    store.update_account(&moved, UnixMillis(3)).await.unwrap();
    account(&store, "lumine").await;
}

async fn purging_an_account_frees_its_names(db: &TestDb) {
    let store = db.store().await;
    let venti = new_account("venti@teyvat.com", None);
    let id = store
        .create_account(&venti, UnixMillis(1))
        .await
        .unwrap()
        .id;
    store
        .mark_account_deleted(id, UnixMillis(2), UnixMillis(3), UnixMillis(2))
        .await
        .unwrap();
    assert_eq!(store.purge_due(UnixMillis(4)).await.unwrap(), [id]);

    let heir = new_account("barbatos", Some("venti@teyvat.com"));
    store.create_account(&heir, UnixMillis(5)).await.unwrap();
}

async fn concurrent_creates_never_give_one_name_two_accounts(db: &TestDb) {
    let store = Arc::new(db.store().await);
    let mut racers = tokio::task::JoinSet::new();
    for racer in 0..8 {
        let store = Arc::clone(&store);
        let new = if racer % 2 == 0 {
            new_account("shared@teyvat.com", None)
        } else {
            new_account(&format!("racer{racer}"), Some("shared@teyvat.com"))
        };

        racers.spawn(async move { store.create_account(&new, UnixMillis(1)).await });
    }

    let mut created = 0;
    for result in racers.join_all().await {
        match result {
            Ok(_) => created += 1,
            Err(DataError::UsernameTaken(_) | DataError::EmailTaken(_)) => {}
            Err(error) => panic!("{error}"),
        }
    }

    assert_eq!(created, 1);
}

async fn migration_0009_claims_the_names_of_existing_accounts(db: &TestDb) {
    let seed = "INSERT INTO account (username, email, password_hash, created_at, updated_at) \
        VALUES ('lumine@teyvat.com', NULL, 'x', 1, 1), ('aether', 'aether@teyvat.com', 'x', 1, 1)";
    db.migrate_up_to("0008_offline_op_trimmed.sql", seed).await;

    let store = db.store().await;
    let shadow = new_account("mallory", Some("lumine@teyvat.com"));
    let error = store.create_account(&shadow, UnixMillis(2)).await;
    assert!(matches!(error, Err(DataError::EmailTaken(_))), "{error:?}");

    let squat = new_account("aether@teyvat.com", None);
    let error = store.create_account(&squat, UnixMillis(2)).await;
    assert!(
        matches!(error, Err(DataError::UsernameTaken(_))),
        "{error:?}"
    );
}

async fn migration_0015_marks_only_generated_social_names_unchosen(db: &TestDb) {
    let seed = "INSERT INTO account (username, email, password_hash, created_at, updated_at) \
        VALUES ('discord-a1b2c3d4e5', NULL, '', 1, 1), ('lumine', NULL, 'x', 1, 1), \
        ('discord-f6g7h8i9j0', NULL, 'x', 1, 1); \
        INSERT INTO account_identity (provider, subject, account_id, created_at) \
        VALUES ('discord', '1', 1, 1), ('discord', '2', 2, 1)";
    db.migrate_up_to("0014_sdk_frontend.sql", seed).await;

    let store = db.store().await;
    for (id, chosen) in [(1, false), (2, true), (3, true)] {
        let row = store.account_by_id(AccountId(id)).await.unwrap().unwrap();
        assert_eq!(row.username_chosen, chosen, "{}", row.username);
    }
}

async fn the_uid_sequence_migration_starts_above_the_stored_uids(db: &TestDb) {
    let seed = "INSERT INTO player_uid (uid, account_id, created_at) \
        VALUES (100000004, 1, 1), (100000009, 2, 1)";
    db.migrate_up_to("0016_plugin_kv.sql", seed).await;

    let store = db.store().await;
    let sequence = match db.backend {
        Backend::Postgres => "SELECT last_value FROM player_uid_seq",
        _ => "SELECT last_uid FROM player_uid_seq",
    };
    assert_eq!(db.scalar(sequence).await, 100_000_009);

    let uid = store
        .allocate_uid(AccountId(3), FIRST_UID, UnixMillis(2))
        .await
        .unwrap();
    assert_eq!(uid, Uid(100_000_010));
}

/// An older dbgate still allocating `MAX(uid) + 1` during a rolling update.
async fn a_uid_taken_behind_the_sequence_is_skipped(db: &TestDb) {
    let store = db.store().await;
    let first = store
        .allocate_uid(AccountId(1), FIRST_UID, UnixMillis(1))
        .await
        .unwrap();
    assert_eq!(first, FIRST_UID);

    insert_taken_uid(db).await;

    let next = store
        .allocate_uid(AccountId(2), FIRST_UID, UnixMillis(1))
        .await
        .unwrap();
    assert_eq!(next, Uid(FIRST_UID.0 + 2));
}

/// A `player_uid` row written behind the store's back, as an older dbgate would.
async fn insert_taken_uid(db: &TestDb) {
    match db.backend {
        #[cfg(feature = "mongodb")]
        Backend::MongoDb => insert_mongodb_uid(db, FIRST_UID.0 + 1, 99).await,
        _ => {
            db.run(
                "INSERT INTO player_uid (uid, account_id, created_at) VALUES (100000001, 99, 1)",
            )
            .await;
        }
    }
}

#[cfg(feature = "mongodb")]
async fn insert_mongodb_uid(db: &TestDb, uid: u32, account: u32) {
    let row = doc! {
        "_id": i64::from(uid),
        "account_id": i64::from(account),
        "banned_until": null,
        "ban_reason": null,
        "purge_after": null,
        "created_at": 1_i64,
    };
    let rows = db.mongo().await.collection::<Document>("player_uid");
    rows.insert_one(row).await.unwrap();
}

#[cfg(feature = "mongodb")]
async fn mongodb_uid_counter(db: &TestDb) -> Option<i64> {
    let counters = db.mongo().await.collection::<Document>("counter");
    let found = counters
        .find_one(doc! { "_id": "player_uid" })
        .await
        .unwrap();
    found.map(|found| found.get_i64("seq").unwrap())
}

/// Players stored before the counter existed: the first allocation lands above them.
#[cfg(feature = "mongodb")]
async fn a_mongodb_database_without_a_uid_counter_allocates_above_the_stored_uids(db: &TestDb) {
    let store = db.store().await;
    insert_mongodb_uid(db, FIRST_UID.0 + 4, 1).await;
    insert_mongodb_uid(db, FIRST_UID.0 + 9, 2).await;
    assert_eq!(mongodb_uid_counter(db).await, None);

    let uid = store
        .allocate_uid(AccountId(3), FIRST_UID, UnixMillis(2))
        .await
        .unwrap();
    assert_eq!(uid, Uid(FIRST_UID.0 + 10));
    assert_eq!(
        mongodb_uid_counter(db).await,
        Some(i64::from(FIRST_UID.0 + 10))
    );
}

#[cfg(feature = "mongodb")]
async fn reserved_uids_below_the_first_never_seed_the_mongodb_uid_counter(db: &TestDb) {
    let store = db.store().await;
    insert_mongodb_uid(db, 5, 1).await;

    let uid = store
        .allocate_uid(AccountId(2), FIRST_UID, UnixMillis(2))
        .await
        .unwrap();
    assert_eq!(uid, FIRST_UID);
}

/// A collision raises the counter to the highest stored uid, never down to it.
#[cfg(feature = "mongodb")]
async fn a_mongodb_uid_counter_ahead_of_the_stored_uids_is_never_lowered(db: &TestDb) {
    let store = db.store().await;
    insert_mongodb_uid(db, FIRST_UID.0 + 9, 1).await;
    let ahead = doc! { "$set": { "seq": i64::from(FIRST_UID.0 + 50) } };
    let counters = db.mongo().await.collection::<Document>("counter");
    counters
        .update_one(doc! { "_id": "player_uid" }, ahead)
        .upsert(true)
        .await
        .unwrap();

    let uid = store
        .allocate_uid(AccountId(2), FIRST_UID, UnixMillis(2))
        .await
        .unwrap();
    assert_eq!(uid, Uid(FIRST_UID.0 + 51));

    insert_mongodb_uid(db, FIRST_UID.0 + 52, 99).await;
    let uid = store
        .allocate_uid(AccountId(3), FIRST_UID, UnixMillis(2))
        .await
        .unwrap();
    assert_eq!(uid, Uid(FIRST_UID.0 + 53));
    assert_eq!(
        mongodb_uid_counter(db).await,
        Some(i64::from(FIRST_UID.0 + 53))
    );
}

const QUEST_MIGRATED: &str =
    "-command.quest.force,-command.quest.others,command.quest,command.quest.*";

async fn permissions_of(store: &Store, id: AccountId) -> (String, UnixMillis) {
    let row = store.account_by_id(id).await.unwrap().unwrap();
    (row.permissions.to_db_string(), row.updated_at)
}

async fn migration_0012_rewrites_the_exact_grants_of_split_commands(db: &TestDb) {
    let seed = "INSERT INTO account \
        (username, email, password_hash, permissions, created_at, updated_at) VALUES \
        ('quest', NULL, 'x', 'command.quest', 1, 1), ('give', NULL, 'x', 'command.give', 1, 1)";
    db.migrate_up_to("0011_player_finished_res_collections.sql", seed)
        .await;

    let store = db.store().await;
    let quest = store.account_by_username("quest").await.unwrap().unwrap();
    assert_eq!(quest.permissions.to_db_string(), QUEST_MIGRATED);
    assert!(quest.updated_at > UnixMillis(1));

    let give = store.account_by_username("give").await.unwrap().unwrap();
    assert_eq!(give.permissions.to_db_string(), "command.give");
    assert_eq!(give.updated_at, UnixMillis(1));
}

async fn the_command_grant_rewrite_runs_once_and_a_rerun_changes_nothing(db: &TestDb) {
    const PENDING: &str = "INSERT INTO pending_data_migration (name) VALUES ('command_grants')";

    let store = db.store().await;
    let id = account(&store, "nahida").await.id;
    let quest = PermissionSet::parse("command.quest").unwrap();
    store
        .set_account_permissions(id, &quest, UnixMillis(2000))
        .await
        .unwrap();
    store.close().await;

    let again = db.store().await;
    assert_eq!(permissions_of(&again, id).await.0, "command.quest");
    again.close().await;

    db.run(PENDING).await;
    let rerun = db.store().await;
    let migrated = permissions_of(&rerun, id).await;
    assert_eq!(migrated.0, QUEST_MIGRATED);
    rerun.close().await;

    db.run(PENDING).await;
    let twice = db.store().await;
    assert_eq!(permissions_of(&twice, id).await, migrated);
}

/// A database an 11-stamped binary left, with an account it granted `command.quest`.
#[cfg(feature = "mongodb")]
async fn a_mongodb_stamp_below_12_rewrites_the_command_grants_once(db: &TestDb) {
    let quest = PermissionSet::parse("command.quest").unwrap();
    let id = mongodb_quest_holder_at_schema_11(db).await;

    let again = db.store().await;
    assert_eq!(permissions_of(&again, id).await.0, QUEST_MIGRATED);
    again
        .set_account_permissions(id, &quest, UnixMillis(3000))
        .await
        .unwrap();
    again.close().await;

    let stamped = db.store().await;
    assert_eq!(permissions_of(&stamped, id).await.0, "command.quest");
}

/// Accounts made before `username_chosen` existed, the stamp set back to 14.
#[cfg(feature = "mongodb")]
async fn a_mongodb_stamp_below_15_marks_only_generated_social_names_unchosen(db: &TestDb) {
    let store = db.store().await;
    let generated = account(&store, "discord-a1b2c3d4e5").await.id;
    let renamed = account(&store, "lumine").await.id;
    for (account_id, subject) in [(generated, "1"), (renamed, "2")] {
        let link = IdentityRow {
            provider: "discord".into(),
            subject: subject.into(),
            account_id,
            created_at: UnixMillis(1),
        };
        store.link_identity(&link).await.unwrap();
    }
    store.close().await;

    let mongo = db.mongo().await;
    let older = doc! { "$unset": { "username_chosen": "" } };
    let accounts = mongo.collection::<Document>("account");
    accounts.update_many(doc! {}, older).await.unwrap();
    let counter = mongo.collection::<Document>("counter");
    let schema = doc! { "$set": { "version": 14_i64 } };
    counter
        .update_one(doc! { "_id": "schema" }, schema)
        .await
        .unwrap();

    let again = db.store().await;
    for (id, chosen) in [(generated, false), (renamed, true)] {
        let row = again.account_by_id(id).await.unwrap().unwrap();
        assert_eq!(row.username_chosen, chosen, "{}", row.username);
    }
}

/// A database from before the schema stamp, with an account it granted `command.quest`.
#[cfg(feature = "mongodb")]
async fn a_mongodb_database_without_a_stamp_rewrites_the_command_grants(db: &TestDb) {
    let quest = PermissionSet::parse("command.quest").unwrap();
    let store = db.store().await;
    let id = account(&store, "nahida").await.id;
    store
        .set_account_permissions(id, &quest, UnixMillis(2000))
        .await
        .unwrap();
    store.close().await;

    let counter = db.mongo().await.collection::<Document>("counter");
    counter.delete_one(doc! { "_id": "schema" }).await.unwrap();

    let again = db.store().await;
    assert_eq!(permissions_of(&again, id).await.0, QUEST_MIGRATED);
}

/// An account granted `command.quest` under schema 11, with the stamp set back to 11.
#[cfg(feature = "mongodb")]
async fn mongodb_quest_holder_at_schema_11(db: &TestDb) -> AccountId {
    let quest = PermissionSet::parse("command.quest").unwrap();
    let store = db.store().await;
    let id = account(&store, "nahida").await.id;
    store
        .set_account_permissions(id, &quest, UnixMillis(2000))
        .await
        .unwrap();
    store.close().await;

    let counter = db.mongo().await.collection::<Document>("counter");
    let older = doc! { "$set": { "version": 11_i64 } };
    counter
        .update_one(doc! { "_id": "schema" }, older)
        .await
        .unwrap();

    id
}

/// Another server's rewrite is running, then stamps 12 and serves its post-rewrite grants.
#[cfg(feature = "mongodb")]
async fn a_mongodb_connect_waits_out_a_held_command_grant_lease_without_rewriting(db: &TestDb) {
    const HELD_FOR: Duration = Duration::from_millis(2500);

    let id = mongodb_quest_holder_at_schema_11(db).await;
    let counter = db.mongo().await.collection::<Document>("counter");
    let held = doc! { "_id": "command_grants_lease", "holder": "other", "expires_at": i64::MAX };
    counter.insert_one(held).await.unwrap();

    let started = std::time::Instant::now();
    let finish_other = async {
        tokio::time::sleep(HELD_FOR).await;
        let stamp = doc! { "$set": { "version": 12_i64 } };
        counter
            .update_one(doc! { "_id": "schema" }, stamp)
            .await
            .unwrap();
    };
    let (store, ()) = tokio::join!(db.store(), finish_other);

    assert!(started.elapsed() >= HELD_FOR);
    assert_eq!(permissions_of(&store, id).await.0, "command.quest");
}

/// A server that died mid-rewrite left its lease behind.
#[cfg(feature = "mongodb")]
async fn a_mongodb_connect_takes_over_a_lapsed_command_grant_lease(db: &TestDb) {
    let id = mongodb_quest_holder_at_schema_11(db).await;
    let counter = db.mongo().await.collection::<Document>("counter");
    let lapsed = doc! { "_id": "command_grants_lease", "holder": "dead", "expires_at": 0_i64 };
    counter.insert_one(lapsed).await.unwrap();

    let store = db.store().await;
    assert_eq!(permissions_of(&store, id).await.0, QUEST_MIGRATED);

    let lease = counter
        .find_one(doc! { "_id": "command_grants_lease" })
        .await
        .unwrap();
    assert_eq!(lease, None);
}

async fn gacha_records_page_newest_first_per_gacha_type(db: &TestDb) {
    let store = db.store().await;
    let records = [
        wish(301, 10, 10),
        wish(301, 20, 20),
        wish(200, 15, 15),
        wish(301, 30, 30),
    ];
    store
        .append_gacha_records(FIRST_UID, &records)
        .await
        .unwrap();

    let page = store
        .gacha_records(FIRST_UID, &[301], UnixMillis(0), 0, 2)
        .await
        .unwrap();
    let seen: Vec<(u64, u32, u64)> = page
        .iter()
        .map(|row| (row.seq, row.item_id.0, row.at.0))
        .collect();
    assert_eq!(seen, [(3, 30, 30), (2, 20, 20)]);

    let next = store
        .gacha_records(FIRST_UID, &[301], UnixMillis(0), 2, 2)
        .await
        .unwrap();
    let seen: Vec<(u64, u32)> = next.iter().map(|row| (row.seq, row.item_id.0)).collect();
    assert_eq!(seen, [(1, 10)]);

    let standard = store
        .gacha_records(FIRST_UID, &[200], UnixMillis(0), 0, 10)
        .await
        .unwrap();
    assert_eq!(standard.len(), 1);
    assert_eq!(
        (
            standard[0].gacha_type,
            standard[0].seq,
            standard[0].schedule_id
        ),
        (200, 1, 1)
    );
}

async fn gacha_records_before_since_are_kept_but_not_listed(db: &TestDb) {
    let store = db.store().await;
    store
        .append_gacha_records(FIRST_UID, &[wish(301, 1, 10), wish(301, 2, 20)])
        .await
        .unwrap();

    let recent = store
        .gacha_records(FIRST_UID, &[301], UnixMillis(15), 0, 10)
        .await
        .unwrap();
    assert_eq!(recent.iter().map(|row| row.at.0).collect::<Vec<_>>(), [20]);

    let all = store
        .gacha_records(FIRST_UID, &[301], UnixMillis(0), 0, 10)
        .await
        .unwrap();
    assert_eq!(all.len(), 2);
}

async fn gacha_records_of_several_types_list_together_newest_first(db: &TestDb) {
    let store = db.store().await;
    let records = [
        wish(301, 1, 10),
        wish(400, 2, 20),
        wish(200, 3, 25),
        wish(301, 4, 30),
    ];
    store
        .append_gacha_records(FIRST_UID, &records)
        .await
        .unwrap();

    let both = store
        .gacha_records(FIRST_UID, &[301, 400], UnixMillis(0), 0, 10)
        .await
        .unwrap();
    let seen: Vec<(u32, u64, u32)> = both
        .iter()
        .map(|row| (row.gacha_type, row.seq, row.item_id.0))
        .collect();
    assert_eq!(seen, [(301, 2, 4), (400, 1, 2), (301, 1, 1)]);

    let none = store
        .gacha_records(FIRST_UID, &[], UnixMillis(0), 0, 10)
        .await
        .unwrap();
    assert!(none.is_empty());
}

/// MongoDB reads a zero limit as no limit at all.
async fn a_zero_limit_returns_no_rows(db: &TestDb) {
    let store = db.store().await;
    let uid = store
        .allocate_uid(AccountId(1), FIRST_UID, UnixMillis(1))
        .await
        .unwrap();
    store
        .save_player(&player(uid, 1, "paimon", "x"), UnixMillis(1))
        .await
        .unwrap();
    store
        .save_blocks(uid, &[block(1, 1, "b")], UnixMillis(1))
        .await
        .unwrap();
    append_ops(&store, uid, 2).await;
    store
        .park_offline_op(&dead(uid, 9, "parked"))
        .await
        .unwrap();
    store
        .append_gacha_records(uid, &[wish(301, 1, 1)])
        .await
        .unwrap();
    store.append_audit(&audit(1, "admin", None)).await.unwrap();

    let blocks = store.load_blocks_after(uid, BlockId(0), 0).await.unwrap();
    assert!(blocks.is_empty());

    let ops = store
        .offline_ops_after(uid, OfflineOpSeq(0), 0)
        .await
        .unwrap();
    assert!(ops.is_empty());

    let parked = store
        .dead_offline_ops(None, (Uid(0), OfflineOpSeq(0)), 0)
        .await
        .unwrap();
    assert!(parked.is_empty());

    let wishes = store
        .gacha_records(uid, &[301], UnixMillis(0), 0, 0)
        .await
        .unwrap();
    assert!(wishes.is_empty());

    let players = store.find_players_by_nickname("paimon", 0).await.unwrap();
    assert!(players.is_empty());

    let filter = AuditFilter { limit: 0, ..AuditFilter::default() };
    assert!(store.list_audit(&filter).await.unwrap().is_empty());
}

async fn block_pages_after_a_cursor_are_ascending_and_capped_at_the_limit(db: &TestDb) {
    let store = db.store().await;
    let writes: Vec<_> = [9, 3, 5, 7, 1].map(|id| block(id, 1, "b")).into();
    store
        .save_blocks(FIRST_UID, &writes, UnixMillis(1))
        .await
        .unwrap();

    let other = Uid(FIRST_UID.0 + 1);
    store
        .save_blocks(other, &[block(4, 1, "o")], UnixMillis(1))
        .await
        .unwrap();

    let ids = |blocks: Vec<open_shen_data::BlockRecord>| -> Vec<u32> {
        blocks.iter().map(|block| block.block_id.0).collect()
    };

    let first = store
        .load_blocks_after(FIRST_UID, BlockId(0), 2)
        .await
        .unwrap();
    assert_eq!(ids(first), [1, 3]);

    let next = store
        .load_blocks_after(FIRST_UID, BlockId(3), 2)
        .await
        .unwrap();
    assert_eq!(ids(next), [5, 7]);

    let last = store
        .load_blocks_after(FIRST_UID, BlockId(7), 2)
        .await
        .unwrap();
    assert_eq!(ids(last), [9]);

    let past = store
        .load_blocks_after(FIRST_UID, BlockId(9), 2)
        .await
        .unwrap();
    assert!(past.is_empty());
}

async fn block_versions_list_one_uids_ids_ascending_with_their_versions(db: &TestDb) {
    let store = db.store().await;
    let writes = [block(9, 4, "b"), block(3, 1, "b"), block(5, 2, "b")];
    store
        .save_blocks(FIRST_UID, &writes, UnixMillis(1))
        .await
        .unwrap();

    let other = Uid(FIRST_UID.0 + 1);
    store
        .save_blocks(other, &[block(4, 1, "o")], UnixMillis(1))
        .await
        .unwrap();

    let versions = store.block_versions(FIRST_UID).await.unwrap();

    let expected =
        [(3, 1), (5, 2), (9, 4)].map(|(id, version)| (BlockId(id), DataVersion(version)));
    assert_eq!(versions, expected);
}

async fn uid_created_at_and_exists_read_the_player_uid_row(db: &TestDb) {
    let store = db.store().await;
    let uid = store
        .allocate_uid(AccountId(1), FIRST_UID, UnixMillis(4242))
        .await
        .unwrap();
    assert!(store.player_uid_exists(uid).await.unwrap());
    assert_eq!(
        store.uid_created_at(uid).await.unwrap(),
        Some(UnixMillis(4242))
    );

    let unknown = Uid(uid.0 + 1);
    assert!(!store.player_uid_exists(unknown).await.unwrap());
    assert_eq!(store.uid_created_at(unknown).await.unwrap(), None);
}

async fn uid_row_reads_the_ban_and_delete_columns_by_uid(db: &TestDb) {
    let store = db.store().await;
    let uid = store
        .allocate_uid(AccountId(9), FIRST_UID, UnixMillis(1))
        .await
        .unwrap();
    store
        .set_uid_ban(uid, Some(UnixMillis(500)), "botting")
        .await
        .unwrap();
    store
        .mark_player_deleted(uid, UnixMillis(10), UnixMillis(20))
        .await
        .unwrap();

    let row = store.uid_row(uid).await.unwrap().unwrap();
    assert_eq!(
        row,
        store.uid_for_account(AccountId(9)).await.unwrap().unwrap()
    );
    assert_eq!(row.banned_until, Some(UnixMillis(500)));
    assert_eq!(row.ban_reason.as_deref(), Some("botting"));
    assert_eq!(row.deleted_at, Some(UnixMillis(10)));
    assert_eq!(row.purge_after, Some(UnixMillis(20)));
    assert_eq!(store.uid_row(Uid(uid.0 + 1)).await.unwrap(), None);
}

async fn an_append_with_a_queued_request_id_returns_the_original_seq(db: &TestDb) {
    let store = db.store().await;
    append_ops(&store, FIRST_UID, 2).await;

    let first = store
        .append_offline_op(FIRST_UID, request(77), 5, b"mail", UnixMillis(1))
        .await
        .unwrap();
    assert_eq!(first, (OfflineOpSeq(3), true));

    let retried = store
        .append_offline_op(FIRST_UID, request(77), 5, b"mail", UnixMillis(2))
        .await
        .unwrap();
    assert_eq!(retried, (OfflineOpSeq(3), false));

    let queued = store
        .offline_ops_after(FIRST_UID, OfflineOpSeq(0), 10)
        .await
        .unwrap();
    assert_eq!(seqs(&queued), [1, 2, 3]);
}

async fn the_same_request_id_on_two_uids_queues_on_both(db: &TestDb) {
    let store = db.store().await;
    let other = Uid(FIRST_UID.0 + 1);
    for uid in [FIRST_UID, other] {
        let appended = store
            .append_offline_op(uid, request(u64::MAX), 1, b"", UnixMillis(1))
            .await
            .unwrap();
        assert_eq!(appended, (OfflineOpSeq(1), true));
    }
}

async fn appends_without_a_request_id_are_never_deduplicated(db: &TestDb) {
    let store = db.store().await;
    for seq in 1..=2 {
        let appended = store
            .append_offline_op(FIRST_UID, None, 1, b"same", UnixMillis(1))
            .await
            .unwrap();
        assert_eq!(appended, (OfflineOpSeq(seq), true));
    }
}

async fn a_trim_parks_a_row_with_its_request_id_as_the_replay_request(db: &TestDb) {
    let store = db.store().await;
    store
        .append_offline_op(FIRST_UID, request(u64::MAX - 4), 1, b"a", UnixMillis(1))
        .await
        .unwrap();
    append_ops(&store, FIRST_UID, 1).await;

    let dead = [(OfflineOpSeq(1), "kept id"), (OfflineOpSeq(2), "fresh id")];
    let trimmed = store
        .trim_offline_ops(FIRST_UID, OfflineOpSeq(2), &dead, UnixMillis(9))
        .await
        .unwrap();
    assert_eq!(trimmed, (2, 2));

    let parked = store
        .dead_offline_ops(Some(FIRST_UID), (Uid(0), OfflineOpSeq(0)), 10)
        .await
        .unwrap();
    assert_eq!(parked[0].replay_request.get(), u64::MAX - 4);
    assert_eq!(parked[1].reason, "fresh id");
    assert_ne!(parked[1].replay_request.get(), u64::MAX - 4);
}

async fn a_request_id_resent_after_its_op_was_trimmed_is_still_a_duplicate(db: &TestDb) {
    let store = db.store().await;
    append_ops(&store, FIRST_UID, 1).await;

    let first = store
        .append_offline_op(FIRST_UID, request(41), 1, b"grant", UnixMillis(1))
        .await
        .unwrap();
    assert_eq!(first, (OfflineOpSeq(2), true));
    store
        .trim_offline_ops(FIRST_UID, OfflineOpSeq(2), &[], UnixMillis(2))
        .await
        .unwrap();

    let resent = store
        .append_offline_op(FIRST_UID, request(41), 1, b"grant", UnixMillis(3))
        .await
        .unwrap();
    assert_eq!(resent, (OfflineOpSeq(2), false));

    let queued = store
        .offline_ops_after(FIRST_UID, OfflineOpSeq(0), 10)
        .await
        .unwrap();
    assert!(queued.is_empty());
}

async fn a_request_id_parked_by_a_trim_can_be_queued_again_for_its_replay(db: &TestDb) {
    let store = db.store().await;
    store
        .append_offline_op(FIRST_UID, request(42), 1, b"grant", UnixMillis(1))
        .await
        .unwrap();

    let dead = [(OfflineOpSeq(1), "rejected")];
    store
        .trim_offline_ops(FIRST_UID, OfflineOpSeq(1), &dead, UnixMillis(2))
        .await
        .unwrap();

    let replayed = store
        .append_offline_op(FIRST_UID, request(42), 1, b"grant", UnixMillis(3))
        .await
        .unwrap();
    assert_eq!(replayed, (OfflineOpSeq(2), true));
}

async fn purging_a_player_forgets_its_trimmed_request_ids(db: &TestDb) {
    let store = db.store().await;
    let uid = store
        .allocate_uid(AccountId(1), FIRST_UID, UnixMillis(1))
        .await
        .unwrap();
    store
        .append_offline_op(uid, request(43), 1, b"grant", UnixMillis(1))
        .await
        .unwrap();
    store
        .trim_offline_ops(uid, OfflineOpSeq(1), &[], UnixMillis(2))
        .await
        .unwrap();
    store
        .mark_player_deleted(uid, UnixMillis(10), UnixMillis(100))
        .await
        .unwrap();
    store.purge_due_players(UnixMillis(200)).await.unwrap();

    let after = store
        .append_offline_op(uid, request(43), 1, b"grant", UnixMillis(300))
        .await
        .unwrap();
    assert_eq!(after, (OfflineOpSeq(2), true));
}

async fn deleting_blocks_removes_only_the_listed_ids_and_counts_them(db: &TestDb) {
    let store = db.store().await;
    let other = Uid(FIRST_UID.0 + 1);
    let blocks = [block(1, 1, "a"), block(2, 1, "b"), block(3, 1, "c")];
    store
        .save_blocks(FIRST_UID, &blocks, UnixMillis(1))
        .await
        .unwrap();
    store
        .save_blocks(other, &[block(1, 1, "theirs")], UnixMillis(1))
        .await
        .unwrap();

    let ids = [BlockId(1), BlockId(3), BlockId(9)];
    assert_eq!(store.delete_blocks(FIRST_UID, &ids).await.unwrap(), 2);
    assert_eq!(store.delete_blocks(FIRST_UID, &ids).await.unwrap(), 0);

    let left: Vec<BlockId> = store
        .load_blocks(FIRST_UID)
        .await
        .unwrap()
        .iter()
        .map(|r| r.block_id)
        .collect();
    assert_eq!(left, [BlockId(2)]);
    assert_eq!(store.load_blocks(other).await.unwrap().len(), 1);
}

async fn replacing_permissions_changes_only_accounts_with_the_exact_string(db: &TestDb) {
    let store = db.store().await;
    let mut ids = Vec::new();
    for (name, permissions) in [
        ("a", "player.*"),
        ("b", "admin.*,player.*"),
        ("c", "player.*"),
    ] {
        let mut new = new_account(name, None);
        new.permissions = PermissionSet::parse(permissions).unwrap();
        ids.push(store.create_account(&new, UnixMillis(1)).await.unwrap().id);
    }

    let mut changed = store
        .replace_account_permissions("player.*", "command.*", UnixMillis(50))
        .await
        .unwrap();
    changed.sort_by_key(|row| row.id);

    let command = PermissionSet::parse("command.*").unwrap();

    assert_eq!(
        changed.iter().map(|row| row.id).collect::<Vec<_>>(),
        [ids[0], ids[2]]
    );
    assert!(changed.iter().all(|row| row.permissions == command));
    assert!(changed.iter().all(|row| row.updated_at == UnixMillis(50)));

    let untouched = store.account_by_id(ids[1]).await.unwrap().unwrap();
    assert_eq!(untouched.permissions.to_db_string(), "admin.*,player.*");
    assert_eq!(untouched.updated_at, UnixMillis(1));
}

async fn a_put_setting_overwrites_and_is_listed_by_prefix(db: &TestDb) {
    let store = db.store().await;
    let setting = |key: &str, value: &str, at| SettingRow {
        key: key.into(),
        value: value.into(),
        updated_at: UnixMillis(at),
        updated_by: "admin".into(),
    };

    store
        .put_setting(&setting("dispatch.motd", "\"hi\"", 1))
        .await
        .unwrap();
    store
        .put_setting(&setting("dispatch.maintenance", "{}", 1))
        .await
        .unwrap();
    store
        .put_setting(&setting("sdk.country", "true", 1))
        .await
        .unwrap();

    let maintenance = setting("dispatch.maintenance", "{\"on\":true}", 2);
    store.put_setting(&maintenance).await.unwrap();

    let dispatch = store.list_settings("dispatch.").await.unwrap();
    assert_eq!(
        dispatch,
        [maintenance, setting("dispatch.motd", "\"hi\"", 1)]
    );
    assert_eq!(store.list_settings("").await.unwrap().len(), 3);
    assert!(store.list_settings("gate.").await.unwrap().is_empty());

    let deleted = store.delete_setting("sdk.country", "admin", UnixMillis(3));
    assert!(deleted.await.unwrap().is_some());

    let again = store.delete_setting("sdk.country", "admin", UnixMillis(4));
    assert_eq!(again.await.unwrap(), None);
    assert_eq!(store.list_settings("").await.unwrap().len(), 2);
}

async fn a_setting_write_stamped_behind_the_row_never_moves_updated_at_back(db: &TestDb) {
    let store = db.store().await;
    let (key, behind) = ("clock/dev", UnixMillis(10));
    let setting = |value: &str, at| SettingRow {
        key: key.into(),
        value: value.into(),
        updated_at: at,
        updated_by: "admin".into(),
    };

    let ahead = store.put_setting(&setting("1", UnixMillis(5000))).await;
    assert_eq!(ahead.unwrap(), UnixMillis(5000));

    let put = store.put_setting(&setting("2", behind)).await.unwrap();
    let listed = store.list_settings(key).await.unwrap();
    assert!(
        put > UnixMillis(5000),
        "put did not stamp past the row: {put:?}"
    );
    assert_eq!(listed, [setting("2", put)]);

    let deleted = store.delete_setting(key, "admin", behind).await.unwrap();
    let deleted = deleted.expect("the setting was stored");
    assert!(
        deleted > put,
        "delete did not stamp past the put: {deleted:?}"
    );
    assert!(store.list_settings(key).await.unwrap().is_empty());

    let again = store.put_setting(&setting("3", behind)).await.unwrap();
    assert!(
        again > deleted,
        "a put after the delete did not stamp past it: {again:?}"
    );
    assert_eq!(
        store.list_settings(key).await.unwrap(),
        [setting("3", again)]
    );
}

async fn audit_rows_list_newest_first_within_the_filter(db: &TestDb) {
    let store = db.store().await;
    let mut ids = Vec::new();
    for row in [
        audit(10, "alice", Some(1)),
        audit(20, "bob", None),
        audit(20, "alice", Some(2)),
        audit(30, "alice", Some(1)),
    ] {
        ids.push(store.append_audit(&row).await.unwrap());
    }

    assert!(ids.windows(2).all(|pair| pair[0] < pair[1]));

    let list = |filter: AuditFilter| {
        let store = &store;
        async move {
            let rows = store.list_audit(&filter).await.unwrap();
            rows.iter().map(|row| row.id).collect::<Vec<_>>()
        }
    };

    let every = AuditFilter { limit: 10, ..AuditFilter::default() };
    assert_eq!(list(every.clone()).await, [ids[3], ids[2], ids[1], ids[0]]);

    let window = AuditFilter {
        since: Some(UnixMillis(15)),
        until: Some(UnixMillis(25)),
        ..every.clone()
    };

    assert_eq!(list(window).await, [ids[2], ids[1]]);

    let alice = AuditFilter { caller: Some("alice".into()), ..every.clone() };
    assert_eq!(list(alice).await, [ids[3], ids[2], ids[0]]);

    let target = AuditFilter { target_uid: Some(Uid(1)), ..every.clone() };
    assert_eq!(list(target).await, [ids[3], ids[0]]);
    assert_eq!(list(AuditFilter { limit: 1, ..every }).await, [ids[3]]);

    let newest = AuditFilter { limit: 1, ..AuditFilter::default() };
    let newest = store.list_audit(&newest).await.unwrap().remove(0);
    assert_eq!(
        newest,
        AuditRow { id: ids[3], ..audit(30, "alice", Some(1)) }
    );
}

async fn deleting_audit_before_keeps_newer_rows(db: &TestDb) {
    let store = db.store().await;
    for at in [10, 20, 30] {
        store.append_audit(&audit(at, "alice", None)).await.unwrap();
    }

    assert_eq!(store.delete_audit_before(UnixMillis(20)).await.unwrap(), 1);

    let filter = AuditFilter { limit: 10, ..AuditFilter::default() };
    let left = store.list_audit(&filter).await.unwrap();
    assert_eq!(
        left.iter().map(|row| row.at.0).collect::<Vec<_>>(),
        [30, 20]
    );
}

async fn parking_an_offline_op_twice_keeps_one_dead_row(db: &TestDb) {
    let store = db.store().await;
    let first = dead(FIRST_UID, 4, "first reason");
    store.park_offline_op(&first).await.unwrap();
    store
        .park_offline_op(&dead(FIRST_UID, 4, "second reason"))
        .await
        .unwrap();

    let parked = store
        .dead_offline_ops(None, (Uid(0), OfflineOpSeq(0)), 10)
        .await
        .unwrap();
    assert_eq!(parked, [first]);
}

async fn dead_offline_ops_page_by_uid_and_seq_and_filter_by_uid(db: &TestDb) {
    let store = db.store().await;
    let (one, two) = (Uid(1), Uid(2));
    for (uid, seq) in [(two, 1), (one, 2), (one, 1)] {
        store.park_offline_op(&dead(uid, seq, "x")).await.unwrap();
    }

    let keys = |rows: Vec<DeadOfflineOpRow>| -> Vec<(u32, u64)> {
        rows.iter().map(|row| (row.uid.0, row.op.seq.0)).collect()
    };

    let start = (Uid(0), OfflineOpSeq(0));
    let first = store.dead_offline_ops(None, start, 2).await.unwrap();
    assert_eq!(keys(first), [(1, 1), (1, 2)]);

    let second = store
        .dead_offline_ops(None, (one, OfflineOpSeq(2)), 2)
        .await
        .unwrap();
    assert_eq!(keys(second), [(2, 1)]);

    let only_one = store.dead_offline_ops(Some(one), start, 10).await.unwrap();
    assert_eq!(keys(only_one), [(1, 1), (1, 2)]);

    assert!(
        store
            .delete_dead_offline_op(one, OfflineOpSeq(1))
            .await
            .unwrap()
    );
    assert!(
        !store
            .delete_dead_offline_op(one, OfflineOpSeq(1))
            .await
            .unwrap()
    );

    let left = store.dead_offline_ops(None, start, 10).await.unwrap();
    assert_eq!(keys(left), [(1, 2), (2, 1)]);
}

#[test]
fn a_stale_save_is_counted_in_db_saves_total() {
    let recorder = DebuggingRecorder::new();
    let snapshotter = recorder.snapshotter();
    metrics::with_local_recorder(&recorder, || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let store = Store::connect(&config("sqlite::memory:")).await.unwrap();
            store
                .save_player(&player(FIRST_UID, 2, "a", "x"), UnixMillis(1))
                .await
                .unwrap();
            store
                .save_player(&player(FIRST_UID, 1, "a", "x"), UnixMillis(2))
                .await
                .unwrap();
        });
    });

    // A snapshot drains the counters, so take exactly one.
    let snapshot = snapshotter.snapshot().into_vec();
    let counter = |outcome: &str| {
        snapshot.iter().find_map(|(key, _, _, value)| {
            let key = key.key();
            let labels: Vec<(&str, &str)> = key
                .labels()
                .map(|label| (label.key(), label.value()))
                .collect();
            let wanted = key.name() == "db_saves_total"
                && labels.contains(&("table", "player"))
                && labels.contains(&("outcome", outcome));
            match value {
                DebugValue::Counter(count) if wanted => Some(*count),
                _ => None,
            }
        })
    };

    assert_eq!(counter("stale"), Some(1));
    assert_eq!(counter("written"), Some(1));
}

#[cfg(feature = "mongodb")]
#[tokio::test]
async fn a_mongodb_url_without_a_database_is_refused() {
    let refused = Store::connect(&config("mongodb://127.0.0.1:1/?directConnection=true")).await;
    assert!(
        matches!(refused, Err(DataError::MongoNoDatabase)),
        "{:?}",
        refused.err()
    );
}

#[cfg(feature = "mongodb")]
#[tokio::test(flavor = "multi_thread")]
async fn a_standalone_mongodb_server_appends_trims_and_purges_without_transactions() {
    use std::io::Write as _;

    let Ok(base) = std::env::var(MONGODB_STANDALONE_URL_VAR) else {
        let _ = writeln!(
            std::io::stderr(),
            "skipped, not run: \
             a_standalone_mongodb_server_appends_trims_and_purges_without_transactions \
             ({} is not set)",
            MONGODB_STANDALONE_URL_VAR
        );
        return;
    };

    let db = TestDb {
        url: mongodb_url(&base, &test_database_name()),
        backend: Backend::MongoDb,
        cleanup: Cleanup::MongoDb,
    };

    purging_a_player_raises_its_trim_mark_past_every_op(&db).await;
    db.cleanup().await;
}

/// The longest name MySQL allows.
///
/// Its migration lock name must still fit in 64 characters.
#[cfg(feature = "mysql")]
#[tokio::test]
async fn a_mysql_database_with_a_64_character_name_migrates() {
    use std::io::Write as _;

    let Some(db) = TestDb::mysql_named(format!("{:_<64}", test_database_name())).await else {
        let _ = writeln!(
            std::io::stderr(),
            "skipped, not run: a_mysql_database_with_a_64_character_name_migrates ({} is not set)",
            MYSQL_URL_VAR
        );
        return;
    };

    db.store().await.close().await;
    db.cleanup().await;
}

/// SQLite and Postgres take the same blob.
///
/// MongoDB caps a whole document at 16 MiB.
#[cfg(feature = "mongodb")]
async fn a_blob_over_the_mongodb_document_limit_is_refused_by_name(db: &TestDb) {
    let store = db.store().await;
    let uid = store
        .allocate_uid(AccountId(1), FIRST_UID, UnixMillis(1))
        .await
        .unwrap();
    let over = vec![7; 16 * 1024 * 1024];
    let mut write = player(uid, 1, "paimon", "x");
    write.blob = SealedBlob::from_stored(over.clone());

    let refused = store.save_player(&write, UnixMillis(1)).await;
    let Err(DataError::MongoBlobTooLarge { size, limit }) = refused else {
        panic!("{:?}", refused.map(|_| ()));
    };

    assert_eq!(size, over.len());

    let refused = store
        .save_multi_blob(&multi_blob(5, 7, 1, 1, &over), UnixMillis(1))
        .await;
    assert!(
        matches!(refused, Err(DataError::MongoBlobTooLarge { .. })),
        "{:?}",
        refused.map(|_| ())
    );
    assert!(store.load_player(uid).await.unwrap().is_none());

    write.blob = SealedBlob::from_stored(vec![7; limit]);

    let saved = store.save_player(&write, UnixMillis(2)).await.unwrap();
    assert_eq!(saved, SaveOutcome::Written);
}

#[test]
fn every_migration_file_has_a_row_in_the_migration_ledger() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let plan = std::fs::read_to_string(root.join("../../docs/agents/014_DATA_STORAGE.md")).unwrap();
    let ledger: BTreeSet<String> = plan
        .lines()
        .filter_map(|line| {
            let mut cells = line.split('|').map(str::trim).skip(1);
            let number = cells.next()?;
            let file = cells.next()?.trim_matches('`');
            let numbered = number.len() == 4 && number.bytes().all(|b| b.is_ascii_digit());

            (numbered && file.starts_with(number)).then(|| file.to_owned())
        })
        .collect();
    assert!(ledger.contains("0001_initial.sql"));

    let sqlite = migration_files(&root.join("migrations/sqlite"));
    let postgres = migration_files(&root.join("migrations/postgres"));
    let mysql = migration_files(&root.join("migrations/mysql"));
    assert_eq!(
        sqlite, postgres,
        "both backends ship the same migration files"
    );
    assert_eq!(sqlite, mysql, "mysql ships the same migration files");
    for file in &sqlite {
        assert!(
            ledger.contains(file),
            "{file} has no row in the migration ledger"
        );
    }

    let highest: u32 = ledger.last().unwrap()[..4].parse().unwrap();
    let pinned = format!("const SCHEMA_VERSION: i64 = {highest};");
    assert!(
        include_str!("../src/backend/mongo.rs").contains(&pinned),
        "map migration {highest} onto mongodb, then raise its `SCHEMA_VERSION`"
    );
}

async fn multi_blobs_load_all_keys_of_one_owner_in_key_order(db: &TestDb) {
    let store = db.store().await;
    let rows = [
        multi_blob(5, 7, 3, 1, b"three"),
        multi_blob(5, 7, 1, 1, b"one"),
        multi_blob(5, 7, 2, 1, b"two"),
        multi_blob(5, 8, 0, 1, b"other owner"),
        multi_blob(6, 7, 0, 1, b"other kind"),
    ];
    for row in &rows {
        let saved = store.save_multi_blob(row, UnixMillis(1)).await.unwrap();
        assert_eq!(saved, SaveOutcome::Written);
    }

    let keys = |records: Vec<MultiBlobRecord>| -> Vec<(u32, u32, Vec<u8>)> {
        records
            .into_iter()
            .map(|record| (record.key.key, record.data_version.0, record.blob))
            .collect()
    };

    let all = store.load_multi_blobs(5, 7, &[]).await.unwrap();
    assert_eq!(
        keys(all),
        [
            (1, 1, b"one".to_vec()),
            (2, 1, b"two".to_vec()),
            (3, 1, b"three".to_vec())
        ]
    );

    let picked = store.load_multi_blobs(5, 7, &[3, 9, 1, 3]).await.unwrap();
    assert_eq!(
        keys(picked),
        [(1, 1, b"one".to_vec()), (3, 1, b"three".to_vec())]
    );

    let one = MultiBlobKey { kind: 6, owner: 7, key: 0 };
    let stored = store.load_multi_blob(one).await.unwrap().unwrap();
    assert_eq!(stored, rows[4]);
}

async fn a_multi_blob_save_writes_only_one_past_the_stored_version(db: &TestDb) {
    let store = db.store().await;
    for version in 1..=3 {
        let row = multi_blob(1, FIRST_UID.0, 0, version, b"kept");
        let saved = store.save_multi_blob(&row, UnixMillis(1)).await.unwrap();
        assert_eq!(saved, SaveOutcome::Written);
    }
    let kept = multi_blob(1, FIRST_UID.0, 0, 3, b"kept");

    let refused = [
        multi_blob(1, FIRST_UID.0, 0, 2, b"lower"),
        multi_blob(1, FIRST_UID.0, 0, 3, b"equal"),
        multi_blob(1, FIRST_UID.0, 0, 5, b"skipped"),
        multi_blob(1, FIRST_UID.0, 0, 0, b"zero"),
    ];
    for row in &refused {
        let outcome = store.save_multi_blob(row, UnixMillis(2)).await.unwrap();
        assert_eq!(
            outcome,
            SaveOutcome::Stale { stored: DataVersion(3) },
            "{row:?}"
        );
    }

    let resent = store.save_multi_blob(&kept, UnixMillis(3)).await.unwrap();
    assert_eq!(resent, SaveOutcome::Written);
    let absent = multi_blob(1, FIRST_UID.0, 1, 2, b"absent");
    let outcome = store.save_multi_blob(&absent, UnixMillis(3)).await.unwrap();
    assert_eq!(outcome, SaveOutcome::Stale { stored: DataVersion(0) });

    let stored = store.load_multi_blob(kept.key).await.unwrap();
    assert_eq!(stored, Some(kept));
    assert_eq!(store.load_multi_blob(absent.key).await.unwrap(), None);
}

async fn two_owners_saving_from_the_same_version_land_once(db: &TestDb) {
    let store = db.store().await;
    for version in 1..=2 {
        let row = multi_blob(1, FIRST_UID.0, 0, version, b"shared");
        store.save_multi_blob(&row, UnixMillis(1)).await.unwrap();
    }
    let (old, new) = (
        multi_blob(1, FIRST_UID.0, 0, 3, b"stalled owner"),
        multi_blob(1, FIRST_UID.0, 0, 3, b"new owner"),
    );

    let (first, second) = tokio::join!(
        store.save_multi_blob(&old, UnixMillis(2)),
        store.save_multi_blob(&new, UnixMillis(2)),
    );

    let outcomes = [first.unwrap(), second.unwrap()];
    let stale = SaveOutcome::Stale { stored: DataVersion(3) };
    let winner = match outcomes {
        [SaveOutcome::Written, outcome] if outcome == stale => old,
        [outcome, SaveOutcome::Written] if outcome == stale => new,
        outcomes => panic!("one save should land, the other be stale: {outcomes:?}"),
    };
    assert_eq!(
        store.load_multi_blob(winner.key).await.unwrap(),
        Some(winner)
    );
}

async fn a_multi_blob_create_on_a_taken_key_is_stale_and_keeps_the_row(db: &TestDb) {
    let store = db.store().await;
    let (mine, theirs) = (
        multi_blob(8, 0, 5, 1, b"mine"),
        multi_blob(8, 0, 5, 1, b"theirs"),
    );

    let (first, second) = tokio::join!(
        store.create_multi_blob(&mine, UnixMillis(1)),
        store.create_multi_blob(&theirs, UnixMillis(1)),
    );

    let mut outcomes = [first.unwrap(), second.unwrap()];
    outcomes.sort_by_key(|outcome| *outcome != SaveOutcome::Written);
    assert_eq!(
        outcomes,
        [
            SaveOutcome::Written,
            SaveOutcome::Stale { stored: DataVersion(1) }
        ]
    );
    let stored = store.load_multi_blob(mine.key).await.unwrap().unwrap();
    assert!(stored == mine || stored == theirs);

    let later = multi_blob(8, 0, 5, 7, b"later");
    let refused = store
        .create_multi_blob(&later, UnixMillis(2))
        .await
        .unwrap();
    assert_eq!(refused, SaveOutcome::Stale { stored: DataVersion(1) });
    assert_eq!(store.load_multi_blob(mine.key).await.unwrap(), Some(stored));
}

async fn a_deleted_multi_blob_loads_as_absent(db: &TestDb) {
    let store = db.store().await;
    let row = multi_blob(8, 0, 42, 1, b"layout");
    store.save_multi_blob(&row, UnixMillis(1)).await.unwrap();
    assert!(
        store
            .delete_multi_blob(row.key, DataVersion(1))
            .await
            .unwrap()
    );
    assert!(
        !store
            .delete_multi_blob(row.key, DataVersion(1))
            .await
            .unwrap()
    );
    assert_eq!(store.load_multi_blob(row.key).await.unwrap(), None);
    assert!(store.load_multi_blobs(8, 0, &[]).await.unwrap().is_empty());
}

async fn a_multi_blob_delete_at_another_version_keeps_the_row(db: &TestDb) {
    let store = db.store().await;
    for version in 1..=2 {
        let row = multi_blob(9, 1, 7, version, b"room");
        store.save_multi_blob(&row, UnixMillis(1)).await.unwrap();
    }
    let key = MultiBlobKey { kind: 9, owner: 1, key: 7 };

    for behind in [0, 1, 3] {
        let deleted = store.delete_multi_blob(key, DataVersion(behind)).await;
        assert!(!deleted.unwrap(), "deleted at version {behind}");
    }
    let stored = store.load_multi_blob(key).await.unwrap().unwrap();
    assert_eq!(stored.data_version, DataVersion(2));

    assert!(store.delete_multi_blob(key, DataVersion(2)).await.unwrap());
    assert_eq!(store.load_multi_blob(key).await.unwrap(), None);
}

const KV_PLUGIN: &str = "login_guard";
const KV_BUDGET: usize = 1024;

fn kv_write<'a>(
    key: &'a str,
    expected: PluginKvExpect,
    value: Option<&'a [u8]>,
) -> PluginKvWrite<'a> {
    PluginKvWrite {
        plugin: KV_PLUGIN,
        key,
        expected,
        value,
        max_rows: PLUGIN_KV_MAX_ROWS,
        now: UnixMillis(0),
    }
}

fn kv_put<'a>(key: &'a str, value: &'a [u8]) -> PluginKvWrite<'a> {
    kv_write(key, PluginKvExpect::Any, Some(value))
}

fn kv_row(key: &str, value: &[u8], version: u64) -> PluginKvRow {
    PluginKvRow { key: key.into(), value: value.to_vec(), version }
}

async fn a_plugin_kv_put_raises_the_version_and_lists_by_prefix(db: &TestDb) {
    let store = db.store().await;
    let first = store.plugin_kv_write(&kv_put("ip/1", b"a")).await.unwrap();
    let second = store.plugin_kv_write(&kv_put("ip/1", b"b")).await.unwrap();
    store.plugin_kv_write(&kv_put("ip/0", b"c")).await.unwrap();
    store.plugin_kv_write(&kv_put("uid/7", b"d")).await.unwrap();

    assert_eq!(
        (first, second),
        (PluginKvWritten::Stored(1), PluginKvWritten::Stored(2))
    );
    assert_eq!(
        store.plugin_kv_get(KV_PLUGIN, "ip/1").await.unwrap(),
        Some(kv_row("ip/1", b"b", 2))
    );
    assert_eq!(
        store
            .plugin_kv_list(KV_PLUGIN, "ip/", KV_BUDGET)
            .await
            .unwrap(),
        Some(vec![kv_row("ip/0", b"c", 1), kv_row("ip/1", b"b", 2)])
    );
    let every = store
        .plugin_kv_list(KV_PLUGIN, "", KV_BUDGET)
        .await
        .unwrap();
    assert_eq!(every.map(|rows| rows.len()), Some(3));
}

async fn plugin_kv_cas_writes_only_while_the_row_is_as_expected(db: &TestDb) {
    let store = db.store().await;
    let cas = async |expected, value: Option<&[u8]>| {
        let write = kv_write("n", expected, value);
        store.plugin_kv_write(&write).await.unwrap()
    };

    let created = cas(PluginKvExpect::Absent, Some(b"1")).await;
    let taken = cas(PluginKvExpect::Absent, Some(b"2")).await;
    let behind = cas(PluginKvExpect::At(9), Some(b"2")).await;
    let raised = cas(PluginKvExpect::At(1), Some(b"2")).await;
    let removed = cas(PluginKvExpect::At(2), None).await;
    let gone = cas(PluginKvExpect::At(2), None).await;
    let still_absent = cas(PluginKvExpect::Absent, None).await;

    assert_eq!(created, PluginKvWritten::Stored(1));
    assert_eq!(taken, PluginKvWritten::Lost);
    assert_eq!(behind, PluginKvWritten::Lost);
    assert_eq!(raised, PluginKvWritten::Stored(2));
    assert_eq!(removed, PluginKvWritten::Removed(3));
    assert_eq!(gone, PluginKvWritten::Lost);
    assert_eq!(still_absent, PluginKvWritten::Removed(0));
    assert_eq!(store.plugin_kv_get(KV_PLUGIN, "n").await.unwrap(), None);
}

async fn a_plugin_kv_delete_removes_the_row_whatever_its_version(db: &TestDb) {
    let store = db.store().await;
    let put = kv_write("k", PluginKvExpect::Any, Some(b"v"));
    store.plugin_kv_write(&put).await.unwrap();
    store.plugin_kv_write(&put).await.unwrap();

    let delete = kv_write("k", PluginKvExpect::Any, None);
    let deleted = store.plugin_kv_write(&delete).await.unwrap();
    let again = store.plugin_kv_write(&delete).await.unwrap();

    assert_eq!(
        (deleted, again),
        (PluginKvWritten::Removed(3), PluginKvWritten::Removed(0))
    );
    assert_eq!(store.plugin_kv_get(KV_PLUGIN, "k").await.unwrap(), None);
}

async fn a_plugin_reads_and_lists_only_its_own_kv_rows(db: &TestDb) {
    let store = db.store().await;
    let put = kv_write("secret", PluginKvExpect::Any, Some(b"mine"));
    store.plugin_kv_write(&put).await.unwrap();

    let other = PluginKvWrite { plugin: "other", ..put };
    let stored = store.plugin_kv_write(&other).await.unwrap();

    assert_eq!(stored, PluginKvWritten::Stored(1));
    assert_eq!(
        store.plugin_kv_get(KV_PLUGIN, "secret").await.unwrap(),
        Some(kv_row("secret", b"mine", 1))
    );
    assert!(
        store
            .plugin_kv_get("third", "secret")
            .await
            .unwrap()
            .is_none()
    );
    let listed = store.plugin_kv_list("third", "", KV_BUDGET).await.unwrap();
    assert_eq!(listed, Some(Vec::new()));
}

async fn a_plugin_kv_key_written_again_after_a_delete_never_takes_a_stale_cas(db: &TestDb) {
    let store = db.store().await;
    let read = store.plugin_kv_write(&kv_put("k", b"x")).await.unwrap();
    let delete = kv_write("k", PluginKvExpect::Any, None);
    store.plugin_kv_write(&delete).await.unwrap();
    let again = PluginKvWrite { now: UnixMillis(1), ..kv_put("k", b"y") };
    let rewritten = store.plugin_kv_write(&again).await.unwrap();

    let stale = kv_write("k", PluginKvExpect::At(1), Some(b"x+1"));
    let lost = store.plugin_kv_write(&stale).await.unwrap();

    assert_eq!(read, PluginKvWritten::Stored(1));
    assert!(matches!(rewritten, PluginKvWritten::Stored(version) if version > 2));
    assert_eq!(lost, PluginKvWritten::Lost);
    let kept = store.plugin_kv_get(KV_PLUGIN, "k").await.unwrap();
    assert_eq!(kept.map(|row| row.value), Some(b"y".to_vec()));
}

async fn a_plugin_kv_list_past_its_byte_budget_answers_none(db: &TestDb) {
    let store = db.store().await;
    store.plugin_kv_write(&kv_put("a", b"1234")).await.unwrap();
    store.plugin_kv_write(&kv_put("b", b"1234")).await.unwrap();

    let fits = store.plugin_kv_list(KV_PLUGIN, "", 10).await.unwrap();
    let over = store.plugin_kv_list(KV_PLUGIN, "", 9).await.unwrap();

    assert_eq!(fits.map(|rows| rows.len()), Some(2));
    assert_eq!(over, None);
}

async fn plugin_kv_keys_apart_only_by_trailing_spaces_are_two_rows(db: &TestDb) {
    let store = db.store().await;
    store.plugin_kv_write(&kv_put("k", b"bare")).await.unwrap();
    let padded = store
        .plugin_kv_write(&kv_put("k ", b"padded"))
        .await
        .unwrap();

    let bare = store.plugin_kv_get(KV_PLUGIN, "k").await.unwrap();
    let listed = store
        .plugin_kv_list(KV_PLUGIN, "k ", KV_BUDGET)
        .await
        .unwrap();

    assert_eq!(padded, PluginKvWritten::Stored(1));
    assert_eq!(bare.map(|row| row.value), Some(b"bare".to_vec()));
    assert_eq!(listed, Some(vec![kv_row("k ", b"padded", 1)]));
}

async fn a_plugin_at_its_row_quota_may_update_but_not_add_rows(db: &TestDb) {
    let store = db.store().await;
    let put = |key| PluginKvWrite { max_rows: 2, ..kv_put(key, b"v") };
    store.plugin_kv_write(&put("a")).await.unwrap();
    store.plugin_kv_write(&put("b")).await.unwrap();

    let added = store.plugin_kv_write(&put("c")).await.unwrap();
    let created = PluginKvWrite { expected: PluginKvExpect::Absent, ..put("c") };
    let cas_added = store.plugin_kv_write(&created).await.unwrap();
    let updated = store.plugin_kv_write(&put("a")).await.unwrap();
    let elsewhere = PluginKvWrite { plugin: "other", ..put("c") };
    let other_plugin = store.plugin_kv_write(&elsewhere).await.unwrap();

    assert_eq!(added, PluginKvWritten::Full);
    assert_eq!(cas_added, PluginKvWritten::Full);
    assert_eq!(updated, PluginKvWritten::Stored(2));
    assert_eq!(other_plugin, PluginKvWritten::Stored(1));
}

async fn a_database_migrated_through_0009_without_0003_gains_multi_blob(db: &TestDb) {
    db.store().await.close().await;
    db.run("DROP TABLE multi_blob; DELETE FROM _sqlx_migrations WHERE version = 3")
        .await;

    let store = db.store().await;
    let row = multi_blob(2, 0, 1, 1, b"late");
    let saved = store.save_multi_blob(&row, UnixMillis(1)).await.unwrap();
    assert_eq!(saved, SaveOutcome::Written);
}

async fn a_taken_token_is_handed_out_once_with_its_detail(db: &TestDb) {
    let store = db.store().await;
    let token = TokenRow {
        token_key: "reset".into(),
        account_id: account(&store, "nahida").await.id,
        kind: TokenKind::EmailChange,
        created_at: UnixMillis(1),
        expires_at: UnixMillis(10),
        detail: Some("nahida@sumeru.com".into()),
    };
    store.insert_token(&token).await.unwrap();

    let wrong_kind = store.take_token(TokenKind::EmailVerify, "reset").await;
    assert_eq!(wrong_kind.unwrap(), None);
    let taken = store.take_token(TokenKind::EmailChange, "reset").await;
    assert_eq!(taken.unwrap(), Some(token));
    let again = store.take_token(TokenKind::EmailChange, "reset").await;
    assert_eq!(again.unwrap(), None);
}

async fn a_game_login_token_reads_back_as_its_kind(db: &TestDb) {
    let store = db.store().await;
    let token = TokenRow {
        token_key: "ticket".into(),
        account_id: account(&store, "kirara").await.id,
        kind: TokenKind::GameLogin,
        created_at: UnixMillis(1),
        expires_at: UnixMillis(10),
        detail: None,
    };
    store.insert_token(&token).await.unwrap();

    let read = store.token(TokenKind::GameLogin, "ticket").await;
    assert_eq!(read.unwrap(), Some(token.clone()));
    let taken = store.take_token(TokenKind::GameLogin, "ticket").await;
    assert_eq!(taken.unwrap(), Some(token));
}

async fn a_password_write_stamps_password_changed_at(db: &TestDb) {
    let store = db.store().await;
    let id = account(&store, "alhaitham").await.id;

    assert!(
        store
            .set_account_password(id, "", UnixMillis(5000))
            .await
            .unwrap()
    );
    let row = store.account_by_id(id).await.unwrap().unwrap();
    assert_eq!(row.password_hash, "");
    assert_eq!(row.password_changed_at, UnixMillis(5000));

    let missing = store.set_account_password(AccountId(999), "", UnixMillis(1));
    assert!(!missing.await.unwrap());
}

async fn an_email_write_sets_the_verified_stamp_and_refuses_a_taken_address(db: &TestDb) {
    let store = db.store().await;
    let first = account(&store, "kaveh").await.id;
    let second = account(&store, "tighnari").await.id;
    assert_eq!(
        store
            .account_by_id(first)
            .await
            .unwrap()
            .unwrap()
            .email_verified_at,
        None
    );

    let verified = Some(UnixMillis(2000));
    let set = store.set_account_email(first, Some("Kaveh@Sumeru.com"), verified, UnixMillis(2000));
    assert!(set.await.unwrap());
    let row = store.account_by_id(first).await.unwrap().unwrap();
    assert_eq!(row.email.as_deref(), Some("kaveh@sumeru.com"));
    assert_eq!(row.email_verified_at, verified);
    assert_eq!(
        store
            .account_by_email("kaveh@sumeru.com")
            .await
            .unwrap()
            .unwrap()
            .id,
        first
    );

    let taken = store.set_account_email(second, Some("kaveh@sumeru.com"), None, UnixMillis(3));
    assert!(matches!(taken.await, Err(DataError::EmailTaken(_))));
    let username = store.set_account_email(second, Some("kaveh"), None, UnixMillis(3));
    assert!(matches!(username.await, Err(DataError::EmailTaken(_))));

    assert!(
        store
            .set_account_email(first, None, None, UnixMillis(4))
            .await
            .unwrap()
    );
    let cleared = store.account_by_id(first).await.unwrap().unwrap();
    assert_eq!((cleared.email, cleared.email_verified_at), (None, None));
    let freed = store.set_account_email(second, Some("kaveh@sumeru.com"), None, UnixMillis(5));
    assert!(freed.await.unwrap());
}

async fn a_username_write_marks_the_name_chosen_and_refuses_a_taken_one(db: &TestDb) {
    let store = db.store().await;
    let generated = NewAccount {
        username_chosen: false,
        ..new_account("discord-a1b2c3d4e5", None)
    };
    let first = store
        .create_account(&generated, UnixMillis(1))
        .await
        .unwrap();
    assert!(!first.username_chosen);
    assert!(
        !store
            .account_by_id(first.id)
            .await
            .unwrap()
            .unwrap()
            .username_chosen
    );
    let kaveh = new_account("kaveh", Some("kaveh@sumeru.com"));
    store.create_account(&kaveh, UnixMillis(1)).await.unwrap();

    let renamed = store
        .set_account_username(first.id, "Tighnari", UnixMillis(2))
        .await;
    let renamed = renamed.unwrap().unwrap();
    assert_eq!(
        (renamed.username.as_str(), renamed.username_chosen),
        ("tighnari", true)
    );
    let found = store
        .account_by_username("tighnari")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(found, renamed);
    assert!(
        store
            .account_by_username("discord-a1b2c3d4e5")
            .await
            .unwrap()
            .is_none()
    );

    for taken in ["kaveh", "kaveh@sumeru.com"] {
        let error = store
            .set_account_username(first.id, taken, UnixMillis(3))
            .await;
        assert!(
            matches!(error, Err(DataError::UsernameTaken(_))),
            "{error:?}"
        );
    }

    let missing = store
        .set_account_username(AccountId(999), "cyno", UnixMillis(3))
        .await;
    assert_eq!(missing.unwrap(), None);
}

async fn api_keys_are_listed_by_name_found_by_hash_and_deleted(db: &TestDb) {
    let store = db.store().await;
    let key = |name: &str, hash: &str| ApiKeyRow {
        name: name.into(),
        key_hash: hash.into(),
        created_at: UnixMillis(7),
        created_by: "ops".into(),
    };
    store.insert_api_key(&key("website", "aa")).await.unwrap();
    store.insert_api_key(&key("discord", "bb")).await.unwrap();

    let taken = store.insert_api_key(&key("website", "cc")).await;
    assert!(matches!(taken, Err(DataError::ApiKeyTaken(name)) if name == "website"));
    let names: Vec<_> = store
        .list_api_keys()
        .await
        .unwrap()
        .into_iter()
        .map(|row| row.name)
        .collect();
    assert_eq!(names, ["discord", "website"]);
    assert_eq!(
        store.api_key_by_hash("aa").await.unwrap(),
        Some(key("website", "aa"))
    );

    assert!(store.delete_api_key("website").await.unwrap());
    assert!(!store.delete_api_key("website").await.unwrap());
    assert_eq!(store.api_key_by_hash("aa").await.unwrap(), None);
}

async fn identities_link_once_list_per_account_and_unlink_only_from_their_own(db: &TestDb) {
    let store = db.store().await;
    let owner = account(&store, "cyno").await.id;
    let other = account(&store, "collei").await.id;
    let identity = |provider: &str, subject: &str, account_id, created_at| IdentityRow {
        provider: provider.into(),
        subject: subject.into(),
        account_id,
        created_at: UnixMillis(created_at),
    };

    let discord = identity("discord", "1234", owner, 2);
    let github = identity("github", "cyno", owner, 1);
    store.link_identity(&discord).await.unwrap();
    store.link_identity(&github).await.unwrap();
    let taken = store
        .link_identity(&identity("discord", "1234", other, 3))
        .await;
    assert!(matches!(taken, Err(DataError::IdentityTaken { .. })));

    assert_eq!(
        store.identities(owner).await.unwrap(),
        [github.clone(), discord.clone()]
    );
    assert_eq!(
        store.identity("discord", "1234").await.unwrap(),
        Some(discord)
    );
    assert!(store.identities(other).await.unwrap().is_empty());

    assert!(
        !store
            .unlink_identity(other, "github", "cyno")
            .await
            .unwrap()
    );
    assert!(
        store
            .unlink_identity(owner, "github", "cyno")
            .await
            .unwrap()
    );
    assert_eq!(store.identity("github", "cyno").await.unwrap(), None);
}

async fn purging_an_account_removes_its_identities(db: &TestDb) {
    let store = db.store().await;
    let id = account(&store, "dehya").await.id;
    let identity = IdentityRow {
        provider: "discord".into(),
        subject: "42".into(),
        account_id: id,
        created_at: UnixMillis(1),
    };
    store.link_identity(&identity).await.unwrap();
    store
        .mark_account_deleted(id, UnixMillis(2), UnixMillis(3), UnixMillis(2))
        .await
        .unwrap();

    assert_eq!(store.purge_due(UnixMillis(4)).await.unwrap(), [id]);
    assert_eq!(store.identity("discord", "42").await.unwrap(), None);
}
