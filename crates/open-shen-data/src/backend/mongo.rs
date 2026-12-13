//! MongoDB backend: one collection per table, and a transaction wherever SQL needs one statement.

use std::fmt::Display;
use std::num::NonZeroU64;
use std::time::{Duration, Instant};

use mongodb::bson::oid::ObjectId;
use mongodb::bson::spec::BinarySubtype;
use mongodb::bson::{Binary, Bson, Document, doc};
use mongodb::error::{Error as MongoError, ErrorKind, WriteFailure};
use mongodb::options::{ClientOptions, IndexOptions, ReturnDocument};
use mongodb::{Client, ClientSession, Collection, Cursor, Database, IndexModel};
use open_shen_types::{AccountId, BlockId, ItemId, PermissionSet, Uid, UnixMillis};
use tracing::warn;

use crate::store::{
    INSERT_ATTEMPTS, ListBudget, MAX_PENDING_OFFLINE_OPS, log_command_grants, migrated_grants,
    random_replay_request, read_u32, read_u64, stored_bits, stored_millis, stored_u64, token_kind,
    warn_raced_grants,
};
use crate::{
    AccountRow, ApiKeyRow, AuditFilter, AuditRow, Backend, BlockRecord, BlockWrite, DataError,
    DataVersion, DatabaseConfig, DeadOfflineOpRow, GachaRecordRow, GachaRecordWrite, HomeRecord,
    HomeWrite, IdentityRow, MultiBlobKey, MultiBlobRecord, NewAccount, OfflineOpRequestId,
    OfflineOpRow, OfflineOpSeq, PlayerRecord, PlayerSummary, PlayerWrite, PluginKvRow, SaveOutcome,
    SealedBlob, SettingRow, TokenKind, TokenRow, UidRow,
};

const DUPLICATE_KEY: i32 = 11000;
/// MongoDB's 16 MiB document cap, less room for the key and summary fields beside the blob.
const MAX_BLOB_BYTES: usize = 16 * 1024 * 1024 - 64 * 1024;
/// The last migration ledger number mapped here.
///
/// A database stamped higher is refused.
const SCHEMA_VERSION: i64 = 17;
/// The ledger number of the command grant rewrite, run while the stamp is below it.
const COMMAND_GRANTS_SCHEMA: i64 = 12;
const USERNAME_CHOSEN_SCHEMA: i64 = 15;
/// `_id` of the `counter` document holding the stamped version, beside the per-table id counters.
const SCHEMA: &str = "schema";
/// `_id` of the `counter` document leasing the command grant rewrite to one connect.
const GRANTS_LEASE: &str = "command_grants_lease";
/// How long a lease lasts unrenewed before a waiting connect may take the rewrite over.
const LEASE: Duration = Duration::from_secs(60);
const LEASE_RENEWAL: Duration = Duration::from_secs(15);
const LEASE_POLL: Duration = Duration::from_secs(1);

const ACCOUNT: &str = "account";
const ACCOUNT_IDENTITY: &str = "account_identity";
const ACCOUNT_TOKEN: &str = "account_token";
const ADMIN_AUDIT: &str = "admin_audit";
const API_KEY: &str = "api_key";
const BLOCK: &str = "block";
const COUNTER: &str = "counter";
const GACHA_RECORD: &str = "gacha_record";
const HOME: &str = "home";
const MULTI_BLOB: &str = "multi_blob";
const OFFLINE_OP: &str = "offline_op";
const OFFLINE_OP_DEAD: &str = "offline_op_dead";
const OFFLINE_OP_TRIMMED: &str = "offline_op_trimmed";
const OFFLINE_OP_TRIMMED_REQUEST: &str = "offline_op_trimmed_request";
const PLAYER: &str = "player";
const PLAYER_UID: &str = "player_uid";
const PLUGIN_KV: &str = "plugin_kv";
const SETTING: &str = "setting";

/// Steps run inside `and_run`: `Err` is the driver's to retry, `Ok(Err)` rolled back already.
type Steps<T> = mongodb::error::Result<Result<T, DataError>>;

pub struct MongoStore {
    client: Client,
    db: Database,
    topology: Topology,
}

/// What the server's `hello` says it is.
///
/// Only a standalone server has no transactions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Topology {
    ReplicaSet,
    Sharded,
    Standalone,
}

impl Topology {
    fn from_hello(hello: &Document) -> Self {
        if hello.contains_key("setName") {
            return Self::ReplicaSet;
        }
        match hello.get_str("msg") {
            Ok("isdbgrid") => Self::Sharded,
            _ => Self::Standalone,
        }
    }
}

impl MongoStore {
    pub(crate) async fn connect(config: &DatabaseConfig) -> Result<(Self, usize), DataError> {
        let mut options = ClientOptions::parse(&config.url).await?;
        options.max_pool_size = Some(config.pool_size(Backend::MongoDb));
        options.server_selection_timeout = Some(config.acquire_timeout);

        let name = options
            .default_database
            .clone()
            .ok_or(DataError::MongoNoDatabase)?;
        let client = Client::with_options(options)?;
        let db = client.database(&name);

        let hello = db.run_command(doc! { "hello": 1 }).await?;
        let topology = Topology::from_hello(&hello);
        if topology == Topology::Standalone {
            warn!(
                "mongodb is a standalone server, so offline op appends and player purges run \
                 without a transaction: racing appends for one uid can pass the queue limit or \
                 reissue a trimmed seq, and a purge racing a reactivate still deletes the player"
            );
        }

        let store = Self { client, db, topology };
        let lease = store.migrate_command_grants(UnixMillis::now()).await?;
        store.mark_generated_usernames().await?;
        store.claim_schema().await?;
        if let Some(holder) = lease {
            store.release_grants_lease(holder).await?;
        }
        for (table, index) in indexes() {
            store.table(table).create_index(index).await?;
        }

        Ok((store, 0))
    }

    /// Stamps `SCHEMA_VERSION`, never lowering it, so an older binary refuses a reshaped database.
    async fn claim_schema(&self) -> Result<(), DataError> {
        let schema = doc! { "_id": SCHEMA };
        let claim = doc! { "$max": { "version": SCHEMA_VERSION } };
        let before = self
            .table(COUNTER)
            .find_one_and_update(schema, claim)
            .upsert(true)
            .return_document(ReturnDocument::Before)
            .await?;
        let Some(before) = before else {
            return Ok(());
        };

        let stored = Fields::new(&before, COUNTER, SCHEMA).int("version")?;
        if stored > SCHEMA_VERSION {
            return Err(DataError::MongoSchemaTooNew { stored, known: SCHEMA_VERSION });
        }

        Ok(())
    }

    /// Rewrites the command grants before the stamp passes them, so a crash midway reruns it.
    ///
    /// One connect leases the rewrite; the rest wait for its stamp or take over a lapsed lease.
    async fn migrate_command_grants(&self, now: UnixMillis) -> Result<Option<ObjectId>, DataError> {
        let holder = ObjectId::new();
        while self.schema_version().await? < COMMAND_GRANTS_SCHEMA {
            if !self.lease_grants(holder).await? {
                tokio::time::sleep(LEASE_POLL).await;
                continue;
            }

            // The last holder may have stamped and released between our read and the lease.
            if self.schema_version().await? >= COMMAND_GRANTS_SCHEMA {
                self.release_grants_lease(holder).await?;
                return Ok(None);
            }

            self.rewrite_command_grants(holder, now).await?;
            return Ok(Some(holder));
        }

        Ok(None)
    }

    /// Each write is guarded by the value it read, so a write from an older binary is kept.
    async fn rewrite_command_grants(
        &self,
        holder: ObjectId,
        now: UnixMillis,
    ) -> Result<(), DataError> {
        let cursor = self
            .table(ACCOUNT)
            .find(doc! {})
            .projection(doc! { "_id": 1, "permissions": 1 })
            .await?;
        let accounts = collect(cursor).await?;
        let mut changed = 0;
        let mut renewed = Instant::now();
        for account in &accounts {
            if renewed.elapsed() >= LEASE_RENEWAL {
                self.renew_grants_lease(holder).await?;
                renewed = Instant::now();
            }

            let fields = Fields::new(account, ACCOUNT, "permissions");
            let id = fields.int("_id")?;
            let stored = fields.text("permissions")?;
            let Some(permissions) = migrated_grants(id, &stored) else {
                continue;
            };

            let update = stamped(doc! { "permissions": permissions }, now);
            let updated = self
                .table(ACCOUNT)
                .update_one(doc! { "_id": id, "permissions": stored }, update)
                .await?;
            match updated.modified_count {
                0 => warn_raced_grants(id),
                _ => changed += 1,
            }
        }

        // A lapsed lease means another connect is rewriting too, so this one mustn't stamp.
        self.renew_grants_lease(holder).await?;
        log_command_grants(changed, accounts.len());

        Ok(())
    }

    /// Migration 0015: a social sign-in's `<provider>-<10 of [a-z0-9]>` name isn't chosen.
    ///
    /// Only accounts without the field are touched, so a rerun after a crash changes nothing.
    async fn mark_generated_usernames(&self) -> Result<(), DataError> {
        if self.schema_version().await? >= USERNAME_CHOSEN_SCHEMA {
            return Ok(());
        }

        let identities = self.table(ACCOUNT_IDENTITY).find(doc! {}).await?;
        for identity in collect(identities).await? {
            let fields = Fields::new(&identity, ACCOUNT_IDENTITY, "?");
            let generated = format!("^{}-[a-z0-9]{{10}}$", fields.text("provider")?);
            let filter = doc! {
                "_id": fields.int("account_id")?,
                "username": { "$regex": generated },
                "username_chosen": { "$exists": false },
            };
            let unchosen = doc! { "$set": { "username_chosen": false } };
            self.table(ACCOUNT).update_one(filter, unchosen).await?;
        }

        Ok(())
    }

    async fn schema_version(&self) -> Result<i64, DataError> {
        let schema = self.table(COUNTER).find_one(doc! { "_id": SCHEMA }).await?;
        match &schema {
            Some(schema) => Fields::new(schema, COUNTER, SCHEMA).int("version"),
            None => Ok(0),
        }
    }

    /// Takes the rewrite's lease unless another connect holds it unlapsed.
    async fn lease_grants(&self, holder: ObjectId) -> Result<bool, DataError> {
        let now = stored_millis(UnixMillis::now());
        let lapsed = doc! { "_id": GRANTS_LEASE, "expires_at": { "$lt": now } };
        let lease = doc! { "$set": { "holder": holder, "expires_at": lease_end() } };
        match self
            .table(COUNTER)
            .update_one(lapsed, lease)
            .upsert(true)
            .await
        {
            Ok(_) => Ok(true),
            // A held lease matches no lapsed one, so the upsert inserts a second `_id`.
            Err(error) if is_duplicate(&error) => Ok(false),
            Err(error) => Err(error.into()),
        }
    }

    async fn renew_grants_lease(&self, holder: ObjectId) -> Result<(), DataError> {
        let held = doc! { "_id": GRANTS_LEASE, "holder": holder };
        let renewed = self
            .table(COUNTER)
            .update_one(held, doc! { "$set": { "expires_at": lease_end() } })
            .await?;
        match renewed.matched_count {
            0 => Err(DataError::MongoGrantLeaseLost),
            _ => Ok(()),
        }
    }

    async fn release_grants_lease(&self, holder: ObjectId) -> Result<(), DataError> {
        let held = doc! { "_id": GRANTS_LEASE, "holder": holder };
        self.table(COUNTER).delete_one(held).await?;

        Ok(())
    }

    pub async fn close(&self) {
        self.client.clone().shutdown().await;
    }

    fn table(&self, name: &str) -> Collection<Document> {
        self.db.collection(name)
    }

    async fn next_id(&self, table: &'static str) -> Result<i64, DataError> {
        let counter = self
            .table(COUNTER)
            .find_one_and_update(doc! { "_id": table }, doc! { "$inc": { "seq": 1_i64 } })
            .upsert(true)
            .return_document(ReturnDocument::After)
            .await?
            .expect("an upsert returning the new document always has one");
        Fields::new(&counter, COUNTER, table).int("seq")
    }

    pub async fn create_account(
        &self,
        new: &NewAccount,
        now: UnixMillis,
    ) -> Result<AccountRow, DataError> {
        let id = self.next_id(ACCOUNT).await?;
        let row = AccountRow {
            id: AccountId(read_u32(COUNTER, ACCOUNT, "seq", id)?),
            username: new.username.to_lowercase(),
            email: new.email.as_deref().map(str::to_lowercase),
            password_hash: new.password_hash.clone(),
            permissions: new.permissions.clone(),
            banned_until: None,
            ban_reason: None,
            deleted_at: None,
            purge_after: None,
            created_at: now,
            updated_at: now,
            password_changed_at: UnixMillis(0),
            country: String::new(),
            email_verified_at: None,
            username_chosen: new.username_chosen,
        };

        let mut account = account_fields(&row);
        account.insert("_id", id);
        account.insert("created_at", stored_millis(now));
        account.insert("banned_until", Bson::Null);
        account.insert("ban_reason", Bson::Null);
        account.insert("deleted_at", Bson::Null);
        account.insert("purge_after", Bson::Null);
        account.insert("email_verified_at", Bson::Null);
        account.insert("username_chosen", row.username_chosen);

        match self.table(ACCOUNT).insert_one(account).await {
            Ok(_) => Ok(row),
            Err(error) if is_duplicate(&error) => {
                Err(self.taken(None, row.username, row.email).await)
            }
            Err(error) => Err(error.into()),
        }
    }

    pub async fn account_by_id(&self, id: AccountId) -> Result<Option<AccountRow>, DataError> {
        let found = self
            .table(ACCOUNT)
            .find_one(doc! { "_id": i64::from(id.0) })
            .await?;
        found.as_ref().map(account_row).transpose()
    }

    pub async fn accounts_by_ids(&self, ids: &[AccountId]) -> Result<Vec<AccountRow>, DataError> {
        let ids: Vec<i64> = ids.iter().map(|id| i64::from(id.0)).collect();
        let cursor = self
            .table(ACCOUNT)
            .find(doc! { "_id": { "$in": ids } })
            .await?;
        collect(cursor).await?.iter().map(account_row).collect()
    }

    pub async fn account_by_username(&self, name: &str) -> Result<Option<AccountRow>, DataError> {
        let found = self
            .table(ACCOUNT)
            .find_one(doc! { "username": name.to_lowercase() })
            .await?;
        found.as_ref().map(account_row).transpose()
    }

    pub async fn account_by_email(&self, email: &str) -> Result<Option<AccountRow>, DataError> {
        let found = self
            .table(ACCOUNT)
            .find_one(doc! { "email": email.to_lowercase() })
            .await?;
        found.as_ref().map(account_row).transpose()
    }

    pub async fn update_account(&self, row: &AccountRow, now: UnixMillis) -> Result<(), DataError> {
        let mut lowered = row.clone();
        lowered.username = row.username.to_lowercase();
        lowered.email = row.email.as_deref().map(str::to_lowercase);

        let mut fields = account_fields(&lowered);
        fields.remove("updated_at");

        let filter = doc! { "_id": i64::from(row.id.0) };
        let update = stamped(fields, now);
        match self.table(ACCOUNT).update_one(filter, update).await {
            Ok(_) => Ok(()),
            Err(error) if is_duplicate(&error) => Err(self
                .taken(Some(row.id), lowered.username, lowered.email)
                .await),
            Err(error) => Err(error.into()),
        }
    }

    pub async fn set_account_permissions(
        &self,
        account: AccountId,
        permissions: &PermissionSet,
        now: UnixMillis,
    ) -> Result<Option<AccountRow>, DataError> {
        let update = stamped(doc! { "permissions": permissions.to_db_string() }, now);
        let updated = self
            .table(ACCOUNT)
            .find_one_and_update(doc! { "_id": i64::from(account.0) }, update)
            .return_document(ReturnDocument::After)
            .await?;

        updated.as_ref().map(account_row).transpose()
    }

    pub async fn set_account_country(
        &self,
        account: AccountId,
        country: &str,
        now: UnixMillis,
    ) -> Result<bool, DataError> {
        let update = stamped(doc! { "country": country }, now);
        let updated = self
            .table(ACCOUNT)
            .update_one(doc! { "_id": i64::from(account.0) }, update)
            .await?;

        Ok(updated.matched_count > 0)
    }

    /// Which name a failed write hit.
    ///
    /// The duplicate key error names only the index.
    async fn taken(
        &self,
        own: Option<AccountId>,
        username: String,
        email: Option<String>,
    ) -> DataError {
        // `names` also refuses a username that is another account's email.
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
        let set = doc! {
            "banned_until": until.map(stored_millis),
            "ban_reason": until.map(|_| reason),
        };
        let update = stamped(set, now);
        self.table(ACCOUNT)
            .update_one(doc! { "_id": i64::from(account.0) }, update)
            .await?;

        Ok(())
    }

    pub async fn mark_account_deleted(
        &self,
        account: AccountId,
        now: UnixMillis,
        purge_after: UnixMillis,
        stamp_at: UnixMillis,
    ) -> Result<(), DataError> {
        let filter = doc! { "_id": i64::from(account.0), "deleted_at": Bson::Null };
        let set = doc! {
            "deleted_at": stored_millis(now),
            "purge_after": stored_millis(purge_after),
        };
        self.table(ACCOUNT)
            .update_one(filter, stamped(set, stamp_at))
            .await?;

        Ok(())
    }

    pub async fn reactivate_account(
        &self,
        account: AccountId,
        now: UnixMillis,
    ) -> Result<bool, DataError> {
        let filter = doc! { "_id": i64::from(account.0), "deleted_at": { "$ne": Bson::Null } };
        let set = doc! { "deleted_at": Bson::Null, "purge_after": Bson::Null };
        let updated = self
            .table(ACCOUNT)
            .update_one(filter, stamped(set, now))
            .await?;

        Ok(updated.matched_count > 0)
    }

    pub async fn purge_due(&self, now: UnixMillis) -> Result<Vec<AccountId>, DataError> {
        let due = doc! { "purge_after": { "$lte": stored_millis(now) } };
        let ids = self.due_ids(ACCOUNT, due).await?;

        let mut purged = Vec::with_capacity(ids.len());
        for id in ids {
            // Account first, so a reactivation since the find keeps its tokens; strays expire.
            let filter = doc! { "_id": id, "purge_after": { "$lte": stored_millis(now) } };
            let deleted = self.table(ACCOUNT).delete_one(filter).await?;
            if deleted.deleted_count == 0 {
                continue;
            }

            self.table(ACCOUNT_TOKEN)
                .delete_many(doc! { "account_id": id })
                .await?;
            self.table(ACCOUNT_IDENTITY)
                .delete_many(doc! { "account_id": id })
                .await?;
            purged.push(AccountId(read_u32(ACCOUNT, id, "_id", id)?));
        }

        Ok(purged)
    }

    /// `_id`s matching `filter`, oldest `purge_after` first, ties by `_id`.
    async fn due_ids(&self, table: &'static str, filter: Document) -> Result<Vec<i64>, DataError> {
        let cursor = self
            .table(table)
            .find(filter)
            .sort(doc! { "purge_after": 1, "_id": 1 })
            .projection(doc! { "_id": 1 })
            .await?;
        let mut ids = Vec::new();
        for found in collect(cursor).await? {
            ids.push(Fields::new(&found, table, "due").int("_id")?);
        }

        Ok(ids)
    }

    pub async fn insert_token(&self, row: &TokenRow) -> Result<(), DataError> {
        let token = doc! {
            "_id": row.token_key.as_str(),
            "account_id": i64::from(row.account_id.0),
            "kind": i64::from(row.kind as u8),
            "created_at": stored_millis(row.created_at),
            "expires_at": stored_millis(row.expires_at),
            "detail": row.detail.as_deref(),
        };
        self.table(ACCOUNT_TOKEN).insert_one(token).await?;

        Ok(())
    }

    pub async fn token(&self, kind: TokenKind, key: &str) -> Result<Option<TokenRow>, DataError> {
        let filter = doc! { "_id": key, "kind": i64::from(kind as u8) };
        let found = self.table(ACCOUNT_TOKEN).find_one(filter).await?;
        found
            .as_ref()
            .map(|found| token_row(found, key))
            .transpose()
    }

    pub async fn take_token(
        &self,
        kind: TokenKind,
        key: &str,
    ) -> Result<Option<TokenRow>, DataError> {
        let filter = doc! { "_id": key, "kind": i64::from(kind as u8) };
        let found = self
            .table(ACCOUNT_TOKEN)
            .find_one_and_delete(filter)
            .await?;
        found
            .as_ref()
            .map(|found| token_row(found, key))
            .transpose()
    }

    pub async fn set_account_password(
        &self,
        account: AccountId,
        password_hash: &str,
        now: UnixMillis,
    ) -> Result<bool, DataError> {
        let set = doc! {
            "password_hash": password_hash,
            "password_changed_at": stored_millis(now),
        };
        let updated = self
            .table(ACCOUNT)
            .update_one(doc! { "_id": i64::from(account.0) }, stamped(set, now))
            .await?;

        Ok(updated.matched_count > 0)
    }

    /// `names` is rebuilt from the email read first, guarded so a racing email write retries.
    pub async fn set_account_username(
        &self,
        account: AccountId,
        username: &str,
        now: UnixMillis,
    ) -> Result<Option<AccountRow>, DataError> {
        let username = username.to_lowercase();
        for _ in 0..INSERT_ATTEMPTS {
            let Some(row) = self.account_by_id(account).await? else {
                return Ok(None);
            };

            let mut names = vec![username.clone()];
            if let Some(email) = row.email.as_ref().filter(|email| **email != username) {
                names.push(email.clone());
            }

            let filter = doc! { "_id": i64::from(account.0), "email": row.email.as_deref() };
            let set =
                doc! { "username": username.as_str(), "username_chosen": true, "names": names };
            match self
                .table(ACCOUNT)
                .find_one_and_update(filter, stamped(set, now))
                .return_document(ReturnDocument::After)
                .await
            {
                Ok(Some(updated)) => return account_row(&updated).map(Some),
                Ok(None) => {}
                Err(error) if is_duplicate(&error) => {
                    return Err(self.taken(Some(account), username, None).await);
                }
                Err(error) => return Err(error.into()),
            }
        }

        Ok(None)
    }

    /// `names` is rebuilt from the username read first, guarded so a racing rename retries.
    pub async fn set_account_email(
        &self,
        account: AccountId,
        email: Option<&str>,
        verified_at: Option<UnixMillis>,
        now: UnixMillis,
    ) -> Result<bool, DataError> {
        let email = email.map(str::to_lowercase);
        for _ in 0..INSERT_ATTEMPTS {
            let Some(row) = self.account_by_id(account).await? else {
                return Ok(false);
            };

            let mut names = vec![row.username.clone()];
            if let Some(email) = email.as_ref().filter(|email| **email != row.username) {
                names.push(email.clone());
            }

            let filter = doc! { "_id": i64::from(account.0), "username": row.username.as_str() };
            let set = doc! {
                "email": email.as_deref(),
                "email_verified_at": verified_at.map(stored_millis),
                "names": names,
            };
            match self
                .table(ACCOUNT)
                .update_one(filter, stamped(set, now))
                .await
            {
                Ok(updated) if updated.matched_count > 0 => return Ok(true),
                Ok(_) => {}
                Err(error) if is_duplicate(&error) => {
                    return Err(DataError::EmailTaken(email.unwrap_or_default()));
                }
                Err(error) => return Err(error.into()),
            }
        }

        Ok(false)
    }

    pub async fn insert_api_key(&self, row: &ApiKeyRow) -> Result<(), DataError> {
        let key = doc! {
            "_id": row.name.as_str(),
            "key_hash": row.key_hash.as_str(),
            "created_at": stored_millis(row.created_at),
            "created_by": row.created_by.as_str(),
        };
        match self.table(API_KEY).insert_one(key).await {
            Ok(_) => Ok(()),
            Err(error) if is_duplicate(&error) => Err(DataError::ApiKeyTaken(row.name.clone())),
            Err(error) => Err(error.into()),
        }
    }

    pub async fn api_key_by_hash(&self, key_hash: &str) -> Result<Option<ApiKeyRow>, DataError> {
        let found = self
            .table(API_KEY)
            .find_one(doc! { "key_hash": key_hash })
            .await?;
        found.as_ref().map(api_key_row).transpose()
    }

    pub async fn list_api_keys(&self) -> Result<Vec<ApiKeyRow>, DataError> {
        let cursor = self
            .table(API_KEY)
            .find(doc! {})
            .sort(doc! { "_id": 1 })
            .await?;
        collect(cursor).await?.iter().map(api_key_row).collect()
    }

    pub async fn delete_api_key(&self, name: &str) -> Result<bool, DataError> {
        let deleted = self.table(API_KEY).delete_one(doc! { "_id": name }).await?;
        Ok(deleted.deleted_count > 0)
    }

    pub async fn link_identity(&self, row: &IdentityRow) -> Result<(), DataError> {
        let identity = doc! {
            "provider": row.provider.as_str(),
            "subject": row.subject.as_str(),
            "account_id": i64::from(row.account_id.0),
            "created_at": stored_millis(row.created_at),
        };
        match self.table(ACCOUNT_IDENTITY).insert_one(identity).await {
            Ok(_) => Ok(()),
            Err(error) if is_duplicate(&error) => Err(DataError::IdentityTaken {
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
        let filter = doc! { "provider": provider, "subject": subject };
        let found = self.table(ACCOUNT_IDENTITY).find_one(filter).await?;
        found.as_ref().map(identity_row).transpose()
    }

    pub async fn identities(&self, account: AccountId) -> Result<Vec<IdentityRow>, DataError> {
        let cursor = self
            .table(ACCOUNT_IDENTITY)
            .find(doc! { "account_id": i64::from(account.0) })
            .sort(doc! { "created_at": 1, "provider": 1, "subject": 1 })
            .await?;
        collect(cursor).await?.iter().map(identity_row).collect()
    }

    pub async fn unlink_identity(
        &self,
        account: AccountId,
        provider: &str,
        subject: &str,
    ) -> Result<bool, DataError> {
        let filter = doc! {
            "account_id": i64::from(account.0),
            "provider": provider,
            "subject": subject,
        };
        let deleted = self.table(ACCOUNT_IDENTITY).delete_one(filter).await?;
        Ok(deleted.deleted_count > 0)
    }

    pub async fn delete_tokens(
        &self,
        account: AccountId,
        kind: TokenKind,
    ) -> Result<u64, DataError> {
        let filter = doc! { "account_id": i64::from(account.0), "kind": i64::from(kind as u8) };
        let deleted = self.table(ACCOUNT_TOKEN).delete_many(filter).await?;

        Ok(deleted.deleted_count)
    }

    pub async fn live_tokens(
        &self,
        account: AccountId,
        kind: TokenKind,
        now: UnixMillis,
    ) -> Result<Vec<TokenRow>, DataError> {
        let filter = doc! {
            "account_id": i64::from(account.0),
            "kind": i64::from(kind as u8),
            "expires_at": { "$gt": stored_millis(now) },
        };
        let cursor = self.table(ACCOUNT_TOKEN).find(filter).await?;
        let key = account.to_string();
        collect(cursor)
            .await?
            .iter()
            .map(|found| token_row(found, &key))
            .collect()
    }

    pub async fn delete_expired_tokens(&self, now: UnixMillis) -> Result<u64, DataError> {
        let filter = doc! { "expires_at": { "$lte": stored_millis(now) } };
        let deleted = self.table(ACCOUNT_TOKEN).delete_many(filter).await?;

        Ok(deleted.deleted_count)
    }

    /// Each matching account is its own guarded write, so a racing change keeps its value.
    pub async fn replace_account_permissions(
        &self,
        from: &str,
        to: &str,
        now: UnixMillis,
    ) -> Result<Vec<AccountRow>, DataError> {
        let cursor = self
            .table(ACCOUNT)
            .find(doc! { "permissions": from })
            .projection(doc! { "_id": 1 })
            .await?;
        let matching = collect(cursor).await?;

        let mut changed = Vec::with_capacity(matching.len());
        for found in &matching {
            let id = Fields::new(found, ACCOUNT, "permissions").int("_id")?;
            let update = stamped(doc! { "permissions": to }, now);
            let updated = self
                .table(ACCOUNT)
                .find_one_and_update(doc! { "_id": id, "permissions": from }, update)
                .return_document(ReturnDocument::After)
                .await?;
            if let Some(updated) = updated {
                changed.push(account_row(&updated)?);
            }
        }

        Ok(changed)
    }

    pub async fn list_settings(&self, prefix: &str) -> Result<Vec<SettingRow>, DataError> {
        let cursor = self
            .table(SETTING)
            .find(doc! {})
            .sort(doc! { "_id": 1 })
            .await?;

        let mut settings = Vec::new();
        for found in collect(cursor).await? {
            let fields = Fields::new(&found, SETTING, "list");
            let key = fields.text("_id")?;
            let value = fields.text("value")?;
            if !key.starts_with(prefix) || value.is_empty() {
                continue;
            }

            settings.push(SettingRow {
                value,
                updated_at: fields.millis("updated_at")?,
                updated_by: fields.text("updated_by")?,
                key,
            });
        }

        Ok(settings)
    }

    pub async fn put_setting(&self, row: &SettingRow) -> Result<UnixMillis, DataError> {
        let set = doc! { "value": row.value.as_str(), "updated_by": row.updated_by.as_str() };
        let update = stamped(set, row.updated_at);
        let stored = self
            .table(SETTING)
            .find_one_and_update(doc! { "_id": row.key.as_str() }, update)
            .upsert(true)
            .return_document(ReturnDocument::After)
            .await?
            .expect("an upsert returning the new document always has one");

        Fields::new(&stored, SETTING, &row.key).millis("updated_at")
    }

    pub async fn delete_setting(
        &self,
        key: &str,
        by: &str,
        now: UnixMillis,
    ) -> Result<Option<UnixMillis>, DataError> {
        let filter = doc! { "_id": key, "value": { "$ne": "" } };
        let update = stamped(doc! { "value": "", "updated_by": by }, now);
        let deleted = self
            .table(SETTING)
            .find_one_and_update(filter, update)
            .return_document(ReturnDocument::After)
            .await?;
        let Some(deleted) = deleted else {
            return Ok(None);
        };

        Fields::new(&deleted, SETTING, key)
            .millis("updated_at")
            .map(Some)
    }

    pub async fn append_audit(&self, row: &AuditRow) -> Result<u64, DataError> {
        let id = self.next_id(ADMIN_AUDIT).await?;
        let audit = doc! {
            "_id": id,
            "at": stored_millis(row.at),
            "caller": row.caller.as_str(),
            "op": row.op.as_str(),
            "region": row.region.as_str(),
            "target_uid": row.target_uid.map(|uid| i64::from(uid.0)),
            "outcome": row.outcome.as_str(),
            "line": row.line.as_str(),
            "canonical_line": row.canonical_line.as_str(),
        };
        self.table(ADMIN_AUDIT).insert_one(audit).await?;

        read_u64(COUNTER, ADMIN_AUDIT, "seq", id)
    }

    pub async fn list_audit(&self, filter: &AuditFilter) -> Result<Vec<AuditRow>, DataError> {
        let Some(limit) = page(filter.limit) else {
            return Ok(Vec::new());
        };

        let mut at = Document::new();
        if let Some(since) = filter.since {
            at.insert("$gte", stored_millis(since));
        }

        if let Some(until) = filter.until {
            at.insert("$lte", stored_millis(until));
        }

        let mut query = Document::new();
        if !at.is_empty() {
            query.insert("at", at);
        }

        if let Some(caller) = &filter.caller {
            query.insert("caller", caller.as_str());
        }

        if let Some(uid) = filter.target_uid {
            query.insert("target_uid", i64::from(uid.0));
        }

        let cursor = self
            .table(ADMIN_AUDIT)
            .find(query)
            .sort(doc! { "at": -1, "_id": -1 })
            .limit(limit)
            .await?;
        let mut audit = Vec::new();
        for found in collect(cursor).await? {
            let fields = Fields::new(&found, ADMIN_AUDIT, "list");
            audit.push(AuditRow {
                id: fields.u64("_id")?,
                at: fields.millis("at")?,
                caller: fields.text("caller")?,
                op: fields.text("op")?,
                region: fields.text("region")?,
                target_uid: fields.opt_u32("target_uid")?.map(Uid),
                outcome: fields.text("outcome")?,
                line: fields.opt_text("line")?.unwrap_or_default(),
                canonical_line: fields.opt_text("canonical_line")?.unwrap_or_default(),
            });
        }

        Ok(audit)
    }

    pub async fn delete_audit_before(&self, at: UnixMillis) -> Result<u64, DataError> {
        let filter = doc! { "at": { "$lt": stored_millis(at) } };
        let deleted = self.table(ADMIN_AUDIT).delete_many(filter).await?;

        Ok(deleted.deleted_count)
    }

    pub async fn uid_for_account(&self, account: AccountId) -> Result<Option<UidRow>, DataError> {
        let found = self
            .table(PLAYER_UID)
            .find_one(doc! { "account_id": i64::from(account.0) })
            .await?;
        found
            .map(|found| uid_row(&found, format!("for account {account}")))
            .transpose()
    }

    pub async fn uid_row(&self, uid: Uid) -> Result<Option<UidRow>, DataError> {
        let found = self
            .table(PLAYER_UID)
            .find_one(doc! { "_id": i64::from(uid.0) })
            .await?;
        found.map(|found| uid_row(&found, uid)).transpose()
    }

    pub async fn player_uid_exists(&self, uid: Uid) -> Result<bool, DataError> {
        Ok(self.uid_created_at(uid).await?.is_some())
    }

    pub async fn uid_created_at(&self, uid: Uid) -> Result<Option<UnixMillis>, DataError> {
        let found = self
            .table(PLAYER_UID)
            .find_one(doc! { "_id": i64::from(uid.0) })
            .projection(doc! { "created_at": 1 })
            .await?;
        found
            .map(|found| Fields::new(&found, PLAYER_UID, uid).millis("created_at"))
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

            // A database from before the counter starts it at 1, so the raise seeds it.
            let next = self.next_id(PLAYER_UID).await?;
            if next < i64::from(first.0) {
                self.raise_uid_seq(first).await?;
                continue;
            }

            let Ok(uid) = u32::try_from(next) else {
                return Err(DataError::UidRangeExhausted(first));
            };

            let row = doc! {
                "_id": next,
                "account_id": i64::from(account.0),
                "banned_until": Bson::Null,
                "ban_reason": Bson::Null,
                "deleted_at": Bson::Null,
                "purge_after": Bson::Null,
                "created_at": stored_millis(now),
            };

            match self.table(PLAYER_UID).insert_one(row).await {
                Ok(_) => return Ok(Uid(uid)),
                // Either another dbgate gave this account a uid, or an older one took this uid.
                Err(error) if is_duplicate(&error) => self.raise_uid_seq(first).await?,
                Err(error) => return Err(error.into()),
            }
        }

        Err(DataError::UidAllocationFailed(account))
    }

    /// Moves the uid counter up to the highest stored uid, or to just below `first`.
    async fn raise_uid_seq(&self, first: Uid) -> Result<(), DataError> {
        let top = self
            .table(PLAYER_UID)
            .find_one(doc! {})
            .sort(doc! { "_id": -1 })
            .projection(doc! { "_id": 1 })
            .await?;
        let top = match top {
            Some(top) => Fields::new(&top, PLAYER_UID, "top").int("_id")?,
            None => 0,
        };

        let target = top.max(i64::from(first.0) - 1);
        let raise = doc! { "$max": { "seq": target } };
        self.table(COUNTER)
            .update_one(doc! { "_id": PLAYER_UID }, raise)
            .upsert(true)
            .await?;

        Ok(())
    }

    pub async fn set_uid_ban(
        &self,
        uid: Uid,
        until: Option<UnixMillis>,
        reason: &str,
    ) -> Result<(), DataError> {
        let set = doc! {
            "banned_until": until.map(stored_millis),
            "ban_reason": until.map(|_| reason),
        };
        self.table(PLAYER_UID)
            .update_one(doc! { "_id": i64::from(uid.0) }, doc! { "$set": set })
            .await?;

        Ok(())
    }

    pub async fn mark_player_deleted(
        &self,
        uid: Uid,
        now: UnixMillis,
        purge_after: UnixMillis,
    ) -> Result<(), DataError> {
        let filter = doc! { "_id": i64::from(uid.0), "deleted_at": Bson::Null };
        let set = doc! {
            "deleted_at": stored_millis(now),
            "purge_after": stored_millis(purge_after),
        };
        self.table(PLAYER_UID)
            .update_one(filter, doc! { "$set": set })
            .await?;

        Ok(())
    }

    /// A purged player keeps `deleted_at` but loses `purge_after`, so it can't come back.
    pub async fn reactivate_player(&self, uid: Uid) -> Result<bool, DataError> {
        let filter = doc! { "_id": i64::from(uid.0), "purge_after": { "$ne": Bson::Null } };
        let set = doc! { "deleted_at": Bson::Null, "purge_after": Bson::Null };
        let updated = self
            .table(PLAYER_UID)
            .update_one(filter, doc! { "$set": set })
            .await?;

        Ok(updated.matched_count > 0)
    }

    pub async fn purge_due_players(&self, now: UnixMillis) -> Result<Vec<Uid>, DataError> {
        let due = doc! { "purge_after": { "$lte": stored_millis(now) } };
        let uids = self.due_ids(PLAYER_UID, due).await?;

        let mut purged = Vec::with_capacity(uids.len());
        for uid in uids {
            // Due rows come oldest first: one uid that always fails would block every later one.
            match self.purge_player(uid, now).await {
                Ok(true) => purged.push(Uid(read_u32(PLAYER_UID, uid, "_id", uid)?)),
                Ok(false) => {}
                Err(error) => warn!("purge of uid {uid} failed, retried next run: {error}"),
            }
        }

        Ok(purged)
    }

    async fn purge_player(&self, uid: i64, now: UnixMillis) -> Result<bool, DataError> {
        let mut session = self.client.start_session().await?;
        let now = stored_millis(now);
        if self.topology == Topology::Standalone {
            return self.purge_steps(&mut session, uid, now).await?;
        }

        session
            .start_transaction()
            .and_run((self, uid, now), |session, (store, uid, now)| {
                Box::pin(store.purge_steps(session, *uid, *now))
            })
            .await?
    }

    /// A reactivate or another instance's purge that got there first rolls every delete back,
    /// except on a standalone server.
    async fn purge_steps(&self, session: &mut ClientSession, uid: i64, now: i64) -> Steps<bool> {
        let top = self
            .table(OFFLINE_OP)
            .find_one(doc! { "uid": uid })
            .sort(doc! { "seq": -1 })
            .session(&mut *session)
            .await?;
        if let Some(top) = top {
            let top = match Fields::new(&top, OFFLINE_OP, uid).int("seq") {
                Ok(top) => top,
                Err(error) => return self.roll_back(session, Err(error)).await,
            };
            self.table(OFFLINE_OP_TRIMMED)
                .update_one(doc! { "_id": uid }, doc! { "$max": { "seq": top } })
                .upsert(true)
                .session(&mut *session)
                .await?;
        }

        let mark = self
            .table(OFFLINE_OP_TRIMMED)
            .find_one(doc! { "_id": uid })
            .session(&mut *session)
            .await?;
        if let Some(mark) = mark {
            let mark = match Fields::new(&mark, OFFLINE_OP_TRIMMED, uid).int("seq") {
                Ok(mark) => mark,
                Err(error) => return self.roll_back(session, Err(error)).await,
            };
            let live = doc! { "uid": uid, "seq": { "$lte": mark } };
            self.table(OFFLINE_OP)
                .delete_many(live)
                .session(&mut *session)
                .await?;
        }

        for table in [PLAYER, HOME] {
            self.table(table)
                .delete_many(doc! { "_id": uid })
                .session(&mut *session)
                .await?;
        }

        for table in [
            BLOCK,
            OFFLINE_OP_DEAD,
            OFFLINE_OP_TRIMMED_REQUEST,
            GACHA_RECORD,
        ] {
            self.table(table)
                .delete_many(doc! { "uid": uid })
                .session(&mut *session)
                .await?;
        }

        let filter = doc! { "_id": uid, "purge_after": { "$lte": now } };
        let finished = self
            .table(PLAYER_UID)
            .update_one(filter, doc! { "$set": { "purge_after": Bson::Null } })
            .session(&mut *session)
            .await?;
        if finished.matched_count == 0 {
            return self.roll_back(session, Ok(false)).await;
        }

        Ok(Ok(true))
    }

    /// `and_run` skips the commit of a transaction its steps aborted.
    ///
    /// A standalone server has none.
    async fn roll_back<T>(
        &self,
        session: &mut ClientSession,
        outcome: Result<T, DataError>,
    ) -> Steps<T> {
        if self.topology != Topology::Standalone {
            session.abort_transaction().await?;
        }
        Ok(outcome)
    }

    pub async fn load_player(&self, uid: Uid) -> Result<Option<PlayerRecord>, DataError> {
        let found = self
            .table(PLAYER)
            .find_one(doc! { "_id": i64::from(uid.0) })
            .await?;
        let Some(found) = found else {
            return Ok(None);
        };

        let fields = Fields::new(&found, PLAYER, uid);

        Ok(Some(PlayerRecord {
            uid: Uid(fields.u32("_id")?),
            data_version: DataVersion(fields.u32("data_version")?),
            summary: PlayerSummary {
                nickname: fields.text("nickname")?,
                level: fields.u32("level")?,
            },
            blob: SealedBlob::from_stored(fields.bytes("blob")?),
            updated_at: fields.millis("updated_at")?,
        }))
    }

    pub async fn player_finished_res_collections(&self, uid: Uid) -> Result<Vec<u32>, DataError> {
        let found = self
            .table(PLAYER)
            .find_one(doc! { "_id": i64::from(uid.0) })
            .projection(doc! { "finished_res_collections": 1 })
            .await?;
        let Some(found) = found else {
            return Ok(Vec::new());
        };

        Fields::new(&found, PLAYER, uid).ids("finished_res_collections")
    }

    pub async fn save_player(
        &self,
        write: &PlayerWrite,
        now: UnixMillis,
    ) -> Result<SaveOutcome, DataError> {
        let blob = blob_field(write.blob.as_bytes())?;
        let fields = doc! {
            "nickname": write.summary.nickname.as_str(),
            "level": i64::from(write.summary.level),
            "blob": blob,
            "updated_at": stored_millis(now),
            "finished_res_collections": write
                .finished_res_collections
                .iter()
                .map(|&id| i64::from(id))
                .collect::<Vec<_>>(),
        };
        let key = doc! { "_id": i64::from(write.uid.0) };

        self.save_versioned(PLAYER, key, write.data_version, fields, write.uid)
            .await
    }

    /// Update, else insert: a duplicate key means a row exists the filter refused.
    async fn save_versioned(
        &self,
        table: &'static str,
        key: Document,
        version: DataVersion,
        mut fields: Document,
        label: impl Display,
    ) -> Result<SaveOutcome, DataError> {
        let mut filter = key.clone();
        filter.insert("data_version", doc! { "$lte": i64::from(version.0) });
        fields.insert("data_version", i64::from(version.0));

        let update = doc! { "$set": fields };

        let mut lost = None;
        for _ in 0..INSERT_ATTEMPTS {
            let saved = self
                .table(table)
                .update_one(filter.clone(), update.clone())
                .upsert(true)
                .await;
            match saved {
                Ok(_) => return Ok(SaveOutcome::Written),
                Err(error) if is_duplicate(&error) => lost = Some(error),
                Err(error) => return Err(error.into()),
            }

            let stored = self
                .table(table)
                .find_one(key.clone())
                .projection(doc! { "data_version": 1 })
                .await?;
            if let Some(stored) = stored {
                let stored = DataVersion(Fields::new(&stored, table, &label).u32("data_version")?);
                if stored > version {
                    return Ok(SaveOutcome::Stale { stored });
                }
            }
        }

        Err(lost.expect("the loop ran at least once").into())
    }

    pub async fn load_blocks(&self, uid: Uid) -> Result<Vec<BlockRecord>, DataError> {
        let cursor = self
            .table(BLOCK)
            .find(doc! { "uid": i64::from(uid.0) })
            .sort(doc! { "block_id": 1 })
            .await?;
        collect(cursor)
            .await?
            .iter()
            .map(|found| block_record(found, uid))
            .collect()
    }

    pub async fn block_versions(&self, uid: Uid) -> Result<Vec<(BlockId, DataVersion)>, DataError> {
        let cursor = self
            .table(BLOCK)
            .find(doc! { "uid": i64::from(uid.0) })
            .projection(doc! { "block_id": 1, "data_version": 1 })
            .sort(doc! { "block_id": 1 })
            .await?;
        let mut versions = Vec::new();
        for found in collect(cursor).await? {
            let fields = Fields::new(&found, BLOCK, uid);
            let block_id = BlockId(fields.u32("block_id")?);
            versions.push((block_id, DataVersion(fields.u32("data_version")?)));
        }

        Ok(versions)
    }

    pub async fn load_blocks_after(
        &self,
        uid: Uid,
        after: BlockId,
        limit: u32,
    ) -> Result<Vec<BlockRecord>, DataError> {
        let Some(limit) = page(limit) else {
            return Ok(Vec::new());
        };

        let filter = doc! { "uid": i64::from(uid.0), "block_id": { "$gt": i64::from(after.0) } };
        let cursor = self
            .table(BLOCK)
            .find(filter)
            .sort(doc! { "block_id": 1 })
            .limit(limit)
            .await?;

        collect(cursor)
            .await?
            .iter()
            .map(|found| block_record(found, uid))
            .collect()
    }

    pub async fn save_blocks(
        &self,
        uid: Uid,
        writes: &[BlockWrite],
        now: UnixMillis,
    ) -> Result<Vec<(BlockId, SaveOutcome)>, DataError> {
        let mut outcomes = Vec::with_capacity(writes.len());
        for write in writes {
            let key = doc! { "uid": i64::from(uid.0), "block_id": i64::from(write.block_id.0) };
            let blob = blob_field(write.blob.as_bytes())?;
            let fields = doc! {
                "blob": blob,
                "updated_at": stored_millis(now),
            };

            let outcome = self
                .save_versioned(BLOCK, key, write.data_version, fields, uid)
                .await?;
            outcomes.push((write.block_id, outcome));
        }

        Ok(outcomes)
    }

    pub async fn delete_blocks(&self, uid: Uid, ids: &[BlockId]) -> Result<u64, DataError> {
        let mut deleted = 0;
        for id in ids {
            let block = doc! { "uid": i64::from(uid.0), "block_id": i64::from(id.0) };
            deleted += self.table(BLOCK).delete_one(block).await?.deleted_count;
        }

        Ok(deleted)
    }

    pub async fn load_home(&self, uid: Uid) -> Result<Option<HomeRecord>, DataError> {
        let found = self
            .table(HOME)
            .find_one(doc! { "_id": i64::from(uid.0) })
            .await?;
        let Some(found) = found else {
            return Ok(None);
        };

        let fields = Fields::new(&found, HOME, uid);

        Ok(Some(HomeRecord {
            uid: Uid(fields.u32("_id")?),
            data_version: DataVersion(fields.u32("data_version")?),
            blob: SealedBlob::from_stored(fields.bytes("blob")?),
        }))
    }

    pub async fn save_home(
        &self,
        write: &HomeWrite,
        now: UnixMillis,
    ) -> Result<SaveOutcome, DataError> {
        let blob = blob_field(write.blob.as_bytes())?;
        let fields = doc! {
            "blob": blob,
            "updated_at": stored_millis(now),
        };
        let key = doc! { "_id": i64::from(write.uid.0) };

        self.save_versioned(HOME, key, write.data_version, fields, write.uid)
            .await
    }

    pub async fn load_multi_blob(
        &self,
        key: MultiBlobKey,
    ) -> Result<Option<MultiBlobRecord>, DataError> {
        let found = self.table(MULTI_BLOB).find_one(multi_blob_key(key)).await?;
        found.as_ref().map(multi_blob_record).transpose()
    }

    pub async fn load_multi_blobs(
        &self,
        kind: u16,
        owner: u32,
        keys: &[u32],
    ) -> Result<Vec<MultiBlobRecord>, DataError> {
        let mut filter = doc! { "kind": i64::from(kind), "owner": i64::from(owner) };
        if !keys.is_empty() {
            let keys: Vec<i64> = keys.iter().copied().map(i64::from).collect();
            filter.insert("key", doc! { "$in": keys });
        }

        let cursor = self
            .table(MULTI_BLOB)
            .find(filter)
            .sort(doc! { "key": 1 })
            .await?;

        collect(cursor)
            .await?
            .iter()
            .map(multi_blob_record)
            .collect()
    }

    pub async fn update_multi_blob(
        &self,
        record: &MultiBlobRecord,
        expected: DataVersion,
        now: UnixMillis,
    ) -> Result<bool, DataError> {
        let mut filter = multi_blob_key(record.key);
        filter.insert("data_version", i64::from(expected.0));
        let update = doc! { "$set": {
            "data_version": i64::from(record.data_version.0),
            "blob": blob_field(&record.blob)?,
            "updated_at": stored_millis(now),
        } };

        let updated = self.table(MULTI_BLOB).update_one(filter, update).await?;
        Ok(updated.matched_count > 0)
    }

    pub async fn create_multi_blob(
        &self,
        record: &MultiBlobRecord,
        now: UnixMillis,
    ) -> Result<SaveOutcome, DataError> {
        let key = multi_blob_key(record.key);
        let mut row = key.clone();
        row.insert("data_version", i64::from(record.data_version.0));
        row.insert("blob", blob_field(&record.blob)?);
        row.insert("updated_at", stored_millis(now));

        let taken = match self.table(MULTI_BLOB).insert_one(row).await {
            Ok(_) => return Ok(SaveOutcome::Written),
            Err(error) if is_duplicate(&error) => error,
            Err(error) => return Err(error.into()),
        };

        let stored = self
            .table(MULTI_BLOB)
            .find_one(key)
            .projection(doc! { "data_version": 1 })
            .await?;
        let Some(stored) = stored else {
            return Err(taken.into());
        };

        let label = multi_blob_label(record.key);
        let stored = Fields::new(&stored, MULTI_BLOB, label).u32("data_version")?;
        Ok(SaveOutcome::Stale { stored: DataVersion(stored) })
    }

    pub async fn delete_multi_blob(
        &self,
        key: MultiBlobKey,
        version: DataVersion,
    ) -> Result<bool, DataError> {
        let mut filter = multi_blob_key(key);
        filter.insert("data_version", i64::from(version.0));
        let deleted = self.table(MULTI_BLOB).delete_one(filter).await?;
        Ok(deleted.deleted_count > 0)
    }

    pub async fn plugin_kv_get(
        &self,
        plugin: &str,
        key: &str,
    ) -> Result<Option<PluginKvRow>, DataError> {
        let filter = plugin_kv_filter(plugin, key, None);
        let found = self.table(PLUGIN_KV).find_one(filter).await?;
        found
            .as_ref()
            .map(|found| plugin_kv_row(found, plugin))
            .transpose()
    }

    /// Strings sort by their bytes, so the prefix's keys follow the first key at or past it.
    pub async fn plugin_kv_list(
        &self,
        plugin: &str,
        prefix: &str,
        max_bytes: usize,
    ) -> Result<Option<Vec<PluginKvRow>>, DataError> {
        let mut cursor = self
            .table(PLUGIN_KV)
            .find(doc! { "plugin": plugin, "key": { "$gte": prefix } })
            .sort(doc! { "key": 1 })
            .await?;

        let mut rows = ListBudget::new(max_bytes);
        while cursor.advance().await? {
            let row = plugin_kv_row(&cursor.deserialize_current()?, plugin)?;
            if !row.key.starts_with(prefix) {
                break;
            }
            if !rows.push(row) {
                return Ok(None);
            }
        }

        Ok(Some(rows.into_rows()))
    }

    pub async fn plugin_kv_rows(&self, plugin: &str) -> Result<u64, DataError> {
        let filter = doc! { "plugin": plugin };
        Ok(self.table(PLUGIN_KV).count_documents(filter).await?)
    }

    /// False when the row already exists.
    pub async fn plugin_kv_insert(
        &self,
        plugin: &str,
        key: &str,
        value: &[u8],
        version: u64,
    ) -> Result<bool, DataError> {
        let row = doc! {
            "plugin": plugin,
            "key": key,
            "value": binary(value),
            "version": stored_u64(version),
        };
        match self.table(PLUGIN_KV).insert_one(row).await {
            Ok(_) => Ok(true),
            Err(error) if is_duplicate(&error) => Ok(false),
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
        let update = doc! { "$set": { "value": binary(value) }, "$inc": { "version": 1_i64 } };
        let updated = self
            .table(PLUGIN_KV)
            .find_one_and_update(plugin_kv_filter(plugin, key, expected), update)
            .return_document(ReturnDocument::After)
            .await?;

        updated
            .as_ref()
            .map(|updated| Fields::new(updated, PLUGIN_KV, key).u64("version"))
            .transpose()
    }

    pub async fn plugin_kv_remove(
        &self,
        plugin: &str,
        key: &str,
        expected: Option<u64>,
    ) -> Result<Option<u64>, DataError> {
        let filter = plugin_kv_filter(plugin, key, expected);
        let removed = self.table(PLUGIN_KV).find_one_and_delete(filter).await?;
        removed
            .as_ref()
            .map(|removed| Fields::new(removed, PLUGIN_KV, key).u64("version"))
            .transpose()
    }

    pub async fn find_players_by_nickname(
        &self,
        nickname: &str,
        limit: u32,
    ) -> Result<Vec<(Uid, PlayerSummary)>, DataError> {
        let Some(limit) = page(limit) else {
            return Ok(Vec::new());
        };

        let cursor = self
            .table(PLAYER)
            .find(doc! { "nickname": nickname })
            .sort(doc! { "_id": 1 })
            .limit(limit)
            .projection(doc! { "nickname": 1, "level": 1 })
            .await?;

        let mut players = Vec::new();
        for found in collect(cursor).await? {
            let fields = Fields::new(&found, PLAYER, nickname);
            let summary = PlayerSummary {
                nickname: fields.text("nickname")?,
                level: fields.u32("level")?,
            };
            players.push((Uid(fields.u32("_id")?), summary));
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
        let op = doc! {
            "uid": i64::from(uid.0),
            "kind": i64::from(kind),
            "payload": binary(payload),
            "created_at": stored_millis(now),
        };

        let mut lost = None;
        for _ in 0..INSERT_ATTEMPTS {
            if let Some(seq) = self.queued_request(uid, request_bits).await? {
                return Ok((seq, false));
            }

            let mut session = self.client.start_session().await?;
            let appended = match self.topology {
                Topology::Standalone => {
                    self.append_steps(&mut session, uid, request_bits, &op)
                        .await
                }
                Topology::ReplicaSet | Topology::Sharded => {
                    session
                        .start_transaction()
                        .and_run(
                            (self, uid, request_bits, &op),
                            |session, (store, uid, request_bits, op)| {
                                Box::pin(store.append_steps(session, *uid, *request_bits, op))
                            },
                        )
                        .await
                }
            };

            match appended {
                Ok(Ok(Some(seq))) => {
                    return Ok((OfflineOpSeq(read_u64(OFFLINE_OP, uid, "seq", seq)?), true));
                }
                Ok(Ok(None)) => return Err(DataError::OfflineQueueFull(uid)),
                Ok(Err(error)) => return Err(error),
                // A racer queued this request id; the next pass finds it.
                Err(error) if is_duplicate(&error) => lost = Some(error),
                Err(error) => return Err(error.into()),
            }
        }

        Err(lost.expect("the loop ran at least once").into())
    }

    /// Writes the trim mark document first, so a racing append or trim mark makes one retry
    /// inside a transaction.
    ///
    /// A standalone server only retries a duplicate seq.
    async fn append_steps(
        &self,
        session: &mut ClientSession,
        uid: Uid,
        request_bits: Option<i64>,
        op: &Document,
    ) -> Steps<Option<i64>> {
        let uid_key = i64::from(uid.0);
        let claim = doc! { "$inc": { "appends": 1_i64 }, "$setOnInsert": { "seq": 0_i64 } };
        self.table(OFFLINE_OP_TRIMMED)
            .update_one(doc! { "_id": uid_key }, claim)
            .upsert(true)
            .session(&mut *session)
            .await?;

        let mark = self
            .table(OFFLINE_OP_TRIMMED)
            .find_one(doc! { "_id": uid_key })
            .session(&mut *session)
            .await?;
        let top = self
            .table(OFFLINE_OP)
            .find_one(doc! { "uid": uid_key })
            .sort(doc! { "seq": -1 })
            .projection(doc! { "seq": 1 })
            .session(&mut *session)
            .await?;
        let pending = self
            .table(OFFLINE_OP)
            .count_documents(doc! { "uid": uid_key })
            .session(&mut *session)
            .await?;

        let issued = match issued_seq(uid, mark.as_ref(), top.as_ref()) {
            Ok(issued) => issued,
            Err(error) => return self.roll_back(session, Err(error)).await,
        };

        if pending >= MAX_PENDING_OFFLINE_OPS as u64 {
            return self.roll_back(session, Ok(None)).await;
        }

        let mut op = op.clone();
        op.insert("seq", issued + 1);
        if let Some(request_bits) = request_bits {
            op.insert("request_id", request_bits);
        }

        self.table(OFFLINE_OP)
            .insert_one(op)
            .session(&mut *session)
            .await?;

        Ok(Ok(Some(issued + 1)))
    }

    /// Live first: a trim copies the op out before deleting it, so one of the two holds it.
    async fn queued_request(
        &self,
        uid: Uid,
        request_bits: Option<i64>,
    ) -> Result<Option<OfflineOpSeq>, DataError> {
        let Some(request_bits) = request_bits else {
            return Ok(None);
        };

        let filter = doc! { "uid": i64::from(uid.0), "request_id": request_bits };
        for table in [OFFLINE_OP, OFFLINE_OP_TRIMMED_REQUEST] {
            let found = self
                .table(table)
                .find_one(filter.clone())
                .projection(doc! { "seq": 1 })
                .await?;
            if let Some(found) = found {
                return Fields::new(&found, table, uid)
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
        let Some(limit) = page(limit) else {
            return Ok(Vec::new());
        };

        let filter = doc! { "uid": i64::from(uid.0), "seq": { "$gt": stored_u64(after.0) } };
        let cursor = self
            .table(OFFLINE_OP)
            .find(filter)
            .sort(doc! { "seq": 1 })
            .limit(limit)
            .await?;

        collect(cursor)
            .await?
            .iter()
            .map(|found| offline_op_row(&Fields::new(found, OFFLINE_OP, uid)))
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
        let issued = OfflineOpSeq(read_u64(
            OFFLINE_OP,
            uid,
            "seq",
            self.last_issued(uid).await?,
        )?);
        if upto > issued {
            return Err(DataError::TrimPastIssued { uid, upto, issued });
        }

        let mut parked = 0;
        for &(seq, reason) in dead {
            parked += u64::from(self.park_live(uid, seq, reason, now).await?);
        }

        let mark = doc! { "$max": { "seq": stored_u64(upto.0) } };
        self.table(OFFLINE_OP_TRIMMED)
            .update_one(doc! { "_id": uid_key }, mark)
            .upsert(true)
            .await?;

        // Kept before the delete, so a request id resent after its op ran stays a duplicate.
        let requested = doc! {
            "uid": uid_key,
            "seq": { "$lte": stored_u64(upto.0) },
            "request_id": { "$exists": true },
        };

        let cursor = self.table(OFFLINE_OP).find(requested).await?;
        for found in collect(cursor).await? {
            let fields = Fields::new(&found, OFFLINE_OP, uid);
            let kept = doc! {
                "uid": uid_key,
                "request_id": fields.int("request_id")?,
                "seq": fields.int("seq")?,
            };
            insert_once(&self.table(OFFLINE_OP_TRIMMED_REQUEST), kept).await?;
        }

        // A parked op's request id is its replay request, which must queue again.
        for &(seq, _) in dead {
            let forget = doc! { "uid": uid_key, "seq": stored_u64(seq.0) };
            self.table(OFFLINE_OP_TRIMMED_REQUEST)
                .delete_many(forget)
                .await?;
        }

        // Capped at the mark read here, so an op appended since keeps its seq and its row.
        let mark = self
            .table(OFFLINE_OP_TRIMMED)
            .find_one(doc! { "_id": uid_key })
            .await?;
        let Some(mark) = mark else {
            return Ok((0, parked));
        };

        let mark = Fields::new(&mark, OFFLINE_OP_TRIMMED, uid).int("seq")?;
        let cap = mark.min(stored_u64(upto.0));
        let removed = self
            .table(OFFLINE_OP)
            .delete_many(doc! { "uid": uid_key, "seq": { "$lte": cap } })
            .await?;

        Ok((removed.deleted_count, parked))
    }

    /// Top before mark: a trim raises the mark before deleting, so one of the reads sees its seq.
    async fn last_issued(&self, uid: Uid) -> Result<i64, DataError> {
        let uid_key = i64::from(uid.0);
        let top = self
            .table(OFFLINE_OP)
            .find_one(doc! { "uid": uid_key })
            .sort(doc! { "seq": -1 })
            .projection(doc! { "seq": 1 })
            .await?;
        let mark = self
            .table(OFFLINE_OP_TRIMMED)
            .find_one(doc! { "_id": uid_key })
            .await?;

        issued_seq(uid, mark.as_ref(), top.as_ref())
    }

    /// Copies a live op into `offline_op_dead`.
    ///
    /// False when it is gone or parked already.
    async fn park_live(
        &self,
        uid: Uid,
        seq: OfflineOpSeq,
        reason: &str,
        now: UnixMillis,
    ) -> Result<bool, DataError> {
        let live = doc! { "uid": i64::from(uid.0), "seq": stored_u64(seq.0) };
        let Some(found) = self.table(OFFLINE_OP).find_one(live).await? else {
            return Ok(false);
        };

        let fields = Fields::new(&found, OFFLINE_OP, uid);
        let replay = match fields.opt_int("request_id")? {
            Some(request_bits) => request_bits,
            None => stored_bits(random_replay_request()),
        };

        let op = offline_op_row(&fields)?;
        let parked = dead_op(uid, &op, reason, replay, now);

        insert_once(&self.table(OFFLINE_OP_DEAD), parked).await
    }

    pub async fn park_offline_op(&self, op: &DeadOfflineOpRow) -> Result<(), DataError> {
        let replay = stored_bits(op.replay_request);
        let parked = dead_op(op.uid, &op.op, &op.reason, replay, op.parked_at);
        insert_once(&self.table(OFFLINE_OP_DEAD), parked).await?;

        Ok(())
    }

    pub async fn dead_offline_ops(
        &self,
        uid: Option<Uid>,
        after: (Uid, OfflineOpSeq),
        limit: u32,
    ) -> Result<Vec<DeadOfflineOpRow>, DataError> {
        let Some(limit) = page(limit) else {
            return Ok(Vec::new());
        };

        let (after_uid, after_seq) = (i64::from(after.0.0), stored_u64(after.1.0));
        let mut filter = doc! {
            "$or": [
                { "uid": { "$gt": after_uid } },
                { "uid": after_uid, "seq": { "$gt": after_seq } },
            ],
        };

        if let Some(uid) = uid {
            filter.insert("uid", i64::from(uid.0));
        }

        let cursor = self
            .table(OFFLINE_OP_DEAD)
            .find(filter)
            .sort(doc! { "uid": 1, "seq": 1 })
            .limit(limit)
            .await?;
        let mut dead = Vec::new();
        for found in collect(cursor).await? {
            let fields = Fields::new(&found, OFFLINE_OP_DEAD, "list");
            let replay = fields.int("replay_request")? as u64;
            dead.push(DeadOfflineOpRow {
                uid: Uid(fields.u32("uid")?),
                op: offline_op_row(&fields)?,
                reason: fields.text("reason")?,
                replay_request: NonZeroU64::new(replay)
                    .ok_or_else(|| fields.corrupt("replay_request", 0))?,
                parked_at: fields.millis("parked_at")?,
            });
        }

        Ok(dead)
    }

    pub async fn delete_dead_offline_op(
        &self,
        uid: Uid,
        seq: OfflineOpSeq,
    ) -> Result<bool, DataError> {
        let parked = doc! { "uid": i64::from(uid.0), "seq": stored_u64(seq.0) };
        let deleted = self.table(OFFLINE_OP_DEAD).delete_one(parked).await?;

        Ok(deleted.deleted_count > 0)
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
        let wishes = self.table(GACHA_RECORD);
        let history = doc! { "uid": i64::from(uid.0), "gacha_type": i64::from(record.gacha_type) };

        let mut lost = None;
        for _ in 0..INSERT_ATTEMPTS {
            let top = wishes
                .find_one(history.clone())
                .sort(doc! { "seq": -1 })
                .projection(doc! { "seq": 1 })
                .await?;
            let seq = match top {
                Some(top) => Fields::new(&top, GACHA_RECORD, uid).int("seq")? + 1,
                None => 1,
            };

            let mut wish = history.clone();
            wish.insert("seq", seq);
            wish.insert("schedule_id", i64::from(record.schedule_id));
            wish.insert("item_id", i64::from(record.item_id.0));
            wish.insert("at", stored_millis(record.at));
            match wishes.insert_one(wish).await {
                Ok(_) => return Ok(()),
                Err(error) if is_duplicate(&error) => lost = Some(error),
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
        let Some(limit) = page(limit) else {
            return Ok(Vec::new());
        };

        let types: Vec<i64> = gacha_types
            .iter()
            .map(|&gacha_type| i64::from(gacha_type))
            .collect();
        let filter = doc! {
            "uid": i64::from(uid.0),
            "gacha_type": { "$in": types },
            "at": { "$gte": stored_millis(since) },
        };

        let cursor = self
            .table(GACHA_RECORD)
            .find(filter)
            .sort(doc! { "at": -1, "seq": -1 })
            .skip(u64::from(offset))
            .limit(limit)
            .await?;

        let mut records = Vec::new();
        for found in collect(cursor).await? {
            let fields = Fields::new(&found, GACHA_RECORD, uid);
            records.push(GachaRecordRow {
                gacha_type: fields.u32("gacha_type")?,
                seq: fields.u64("seq")?,
                schedule_id: fields.u32("schedule_id")?,
                item_id: ItemId(fields.u32("item_id")?),
                at: fields.millis("at")?,
            });
        }

        Ok(records)
    }
}

/// Reads typed fields, turning anything that doesn't fit its Rust type into `Corrupt`.
struct Fields<'d> {
    found: &'d Document,
    table: &'static str,
    key: String,
}

impl<'d> Fields<'d> {
    fn new(found: &'d Document, table: &'static str, key: impl Display) -> Self {
        Self { found, table, key: key.to_string() }
    }

    fn corrupt(&self, field: &'static str, detail: impl Display) -> DataError {
        DataError::Corrupt {
            table: self.table,
            key: self.key.clone(),
            column: field,
            detail: detail.to_string(),
        }
    }

    fn opt_int(&self, field: &'static str) -> Result<Option<i64>, DataError> {
        match self.found.get(field) {
            None | Some(Bson::Null) => Ok(None),
            Some(Bson::Int64(value)) => Ok(Some(*value)),
            Some(Bson::Int32(value)) => Ok(Some(i64::from(*value))),
            Some(other) => Err(self.corrupt(field, other)),
        }
    }

    fn int(&self, field: &'static str) -> Result<i64, DataError> {
        self.opt_int(field)?
            .ok_or_else(|| self.corrupt(field, "no value"))
    }

    fn u32(&self, field: &'static str) -> Result<u32, DataError> {
        let value = self.int(field)?;
        u32::try_from(value).map_err(|_| self.corrupt(field, value))
    }

    fn opt_u32(&self, field: &'static str) -> Result<Option<u32>, DataError> {
        self.opt_int(field)?
            .map(|value| u32::try_from(value).map_err(|_| self.corrupt(field, value)))
            .transpose()
    }

    fn u64(&self, field: &'static str) -> Result<u64, DataError> {
        let value = self.int(field)?;
        u64::try_from(value).map_err(|_| self.corrupt(field, value))
    }

    fn millis(&self, field: &'static str) -> Result<UnixMillis, DataError> {
        self.u64(field).map(UnixMillis)
    }

    fn opt_millis(&self, field: &'static str) -> Result<Option<UnixMillis>, DataError> {
        self.opt_int(field)?
            .map(|value| {
                u64::try_from(value)
                    .map(UnixMillis)
                    .map_err(|_| self.corrupt(field, value))
            })
            .transpose()
    }

    fn opt_bool(&self, field: &'static str) -> Result<Option<bool>, DataError> {
        match self.found.get(field) {
            None | Some(Bson::Null) => Ok(None),
            Some(Bson::Boolean(value)) => Ok(Some(*value)),
            Some(other) => Err(self.corrupt(field, other)),
        }
    }

    fn opt_text(&self, field: &'static str) -> Result<Option<String>, DataError> {
        match self.found.get(field) {
            None | Some(Bson::Null) => Ok(None),
            Some(Bson::String(value)) => Ok(Some(value.clone())),
            Some(other) => Err(self.corrupt(field, other)),
        }
    }

    fn text(&self, field: &'static str) -> Result<String, DataError> {
        self.opt_text(field)?
            .ok_or_else(|| self.corrupt(field, "no value"))
    }

    /// A missing field (a row saved before it existed) reads as no ids.
    fn ids(&self, field: &'static str) -> Result<Vec<u32>, DataError> {
        let ids = match self.found.get(field) {
            None | Some(Bson::Null) => return Ok(Vec::new()),
            Some(Bson::Array(ids)) => ids,
            Some(other) => return Err(self.corrupt(field, other)),
        };

        ids.iter()
            .map(|id| {
                let value = match id {
                    Bson::Int64(value) => *value,
                    Bson::Int32(value) => i64::from(*value),
                    other => return Err(self.corrupt(field, other)),
                };
                u32::try_from(value).map_err(|_| self.corrupt(field, value))
            })
            .collect()
    }

    fn bytes(&self, field: &'static str) -> Result<Vec<u8>, DataError> {
        match self.found.get(field) {
            Some(Bson::Binary(binary)) => Ok(binary.bytes.clone()),
            Some(other) => Err(self.corrupt(field, other)),
            None => Err(self.corrupt(field, "no value")),
        }
    }
}

fn indexes() -> [(&'static str, IndexModel); 19] {
    let request = IndexOptions::builder()
        .unique(true)
        .partial_filter_expression(doc! { "request_id": { "$exists": true } })
        .build();
    let request = IndexModel::builder()
        .keys(doc! { "uid": 1, "request_id": 1 })
        .options(request)
        .build();

    [
        (ACCOUNT, index(doc! { "names": 1 }, true)),
        (ACCOUNT, index(doc! { "username": 1 }, false)),
        (ACCOUNT, index(doc! { "email": 1 }, false)),
        (
            ACCOUNT_IDENTITY,
            index(doc! { "provider": 1, "subject": 1 }, true),
        ),
        (ACCOUNT_IDENTITY, index(doc! { "account_id": 1 }, false)),
        (
            ACCOUNT_TOKEN,
            index(doc! { "account_id": 1, "kind": 1 }, false),
        ),
        (ADMIN_AUDIT, index(doc! { "at": 1 }, false)),
        (API_KEY, index(doc! { "key_hash": 1 }, true)),
        (PLAYER_UID, index(doc! { "account_id": 1 }, true)),
        (PLAYER, index(doc! { "nickname": 1 }, false)),
        (BLOCK, index(doc! { "uid": 1, "block_id": 1 }, true)),
        (
            MULTI_BLOB,
            index(doc! { "kind": 1, "owner": 1, "key": 1 }, true),
        ),
        (OFFLINE_OP, index(doc! { "uid": 1, "seq": 1 }, true)),
        (OFFLINE_OP, request),
        (OFFLINE_OP_DEAD, index(doc! { "uid": 1, "seq": 1 }, true)),
        (
            OFFLINE_OP_TRIMMED_REQUEST,
            index(doc! { "uid": 1, "request_id": 1 }, true),
        ),
        (
            GACHA_RECORD,
            index(doc! { "uid": 1, "gacha_type": 1, "seq": 1 }, true),
        ),
        (
            GACHA_RECORD,
            index(doc! { "uid": 1, "gacha_type": 1, "at": 1 }, false),
        ),
        (PLUGIN_KV, index(doc! { "plugin": 1, "key": 1 }, true)),
    ]
}

fn index(keys: Document, unique: bool) -> IndexModel {
    let options = IndexOptions::builder().unique(unique).build();
    IndexModel::builder().keys(keys).options(options).build()
}

/// `None` for a zero limit, which MongoDB would read as no limit at all.
fn page(limit: u32) -> Option<i64> {
    (limit > 0).then(|| i64::from(limit))
}

async fn collect(mut cursor: Cursor<Document>) -> Result<Vec<Document>, DataError> {
    let mut found = Vec::new();
    while cursor.advance().await? {
        found.push(cursor.deserialize_current()?);
    }

    Ok(found)
}

/// Inserts unless a row with the same unique key exists.
///
/// True when this call wrote it.
async fn insert_once(table: &Collection<Document>, row: Document) -> Result<bool, DataError> {
    match table.insert_one(row).await {
        Ok(_) => Ok(true),
        Err(error) if is_duplicate(&error) => Ok(false),
        Err(error) => Err(error.into()),
    }
}

fn is_duplicate(error: &MongoError) -> bool {
    match error.kind.as_ref() {
        ErrorKind::Write(WriteFailure::WriteError(write)) => write.code == DUPLICATE_KEY,
        ErrorKind::Command(command) => command.code == DUPLICATE_KEY,
        _ => false,
    }
}

fn binary(bytes: &[u8]) -> Binary {
    Binary {
        subtype: BinarySubtype::Generic,
        bytes: bytes.to_vec(),
    }
}

/// Named here, since the server only says the document is over 16 MiB.
fn blob_field(bytes: &[u8]) -> Result<Binary, DataError> {
    if bytes.len() > MAX_BLOB_BYTES {
        return Err(DataError::MongoBlobTooLarge { size: bytes.len(), limit: MAX_BLOB_BYTES });
    }
    Ok(binary(bytes))
}

/// The larger of the trim mark and the live top seq, the pair SQL's append reads.
fn issued_seq(uid: Uid, mark: Option<&Document>, top: Option<&Document>) -> Result<i64, DataError> {
    let mark = match mark {
        Some(mark) => Fields::new(mark, OFFLINE_OP_TRIMMED, uid).int("seq")?,
        None => 0,
    };
    let top = match top {
        Some(top) => Fields::new(top, OFFLINE_OP, uid).int("seq")?,
        None => 0,
    };

    Ok(mark.max(top))
}

/// Every column `update_account` writes, plus `names`, the key of the one-account rule.
fn account_fields(row: &AccountRow) -> Document {
    let mut names = vec![row.username.clone()];
    if let Some(email) = row.email.as_ref().filter(|email| **email != row.username) {
        names.push(email.clone());
    }

    doc! {
        "username": row.username.as_str(),
        "email": row.email.as_deref(),
        "password_hash": row.password_hash.as_str(),
        "permissions": row.permissions.to_db_string(),
        "password_changed_at": stored_millis(row.password_changed_at),
        "country": row.country.as_str(),
        "updated_at": stored_millis(row.updated_at),
        "names": names,
    }
}

fn lease_end() -> i64 {
    stored_millis(UnixMillis::now().saturating_add(LEASE))
}

/// SQL's `stamp!` as a pipeline.
///
/// `$literal` stops a `$`-led value (a hash) reading as a path.
fn stamped(set: Document, now: UnixMillis) -> Vec<Document> {
    let mut set: Document = set
        .into_iter()
        .map(|(field, value)| (field, Bson::Document(doc! { "$literal": value })))
        .collect();
    // A missing `updated_at` (an upsert's insert) adds to null, which `$max` skips.
    set.insert(
        "updated_at",
        doc! { "$max": [{ "$add": ["$updated_at", 1] }, stored_millis(now)] },
    );

    vec![doc! { "$set": set }]
}

fn account_row(found: &Document) -> Result<AccountRow, DataError> {
    let id = Fields::new(found, ACCOUNT, "?").int("_id")?;
    let fields = Fields::new(found, ACCOUNT, id);
    let permissions = fields.text("permissions")?;

    Ok(AccountRow {
        id: AccountId(fields.u32("_id")?),
        username: fields.text("username")?,
        email: fields.opt_text("email")?,
        password_hash: fields.text("password_hash")?,
        permissions: PermissionSet::parse(&permissions)
            .map_err(|error| fields.corrupt("permissions", error))?,
        banned_until: fields.opt_millis("banned_until")?,
        ban_reason: fields.opt_text("ban_reason")?,
        deleted_at: fields.opt_millis("deleted_at")?,
        purge_after: fields.opt_millis("purge_after")?,
        created_at: fields.millis("created_at")?,
        updated_at: fields.millis("updated_at")?,
        password_changed_at: fields.millis("password_changed_at")?,
        country: fields.text("country")?,
        email_verified_at: fields.opt_millis("email_verified_at")?,
        // Accounts made before the field existed chose their name.
        username_chosen: fields.opt_bool("username_chosen")?.unwrap_or(true),
    })
}

fn token_row(found: &Document, key: &str) -> Result<TokenRow, DataError> {
    let fields = Fields::new(found, ACCOUNT_TOKEN, key);
    let kind = fields.int("kind")?;

    Ok(TokenRow {
        token_key: fields.text("_id")?,
        account_id: AccountId(fields.u32("account_id")?),
        kind: token_kind(kind).ok_or_else(|| fields.corrupt("kind", kind))?,
        created_at: fields.millis("created_at")?,
        expires_at: fields.millis("expires_at")?,
        detail: fields.opt_text("detail")?,
    })
}

fn api_key_row(found: &Document) -> Result<ApiKeyRow, DataError> {
    let name = Fields::new(found, API_KEY, "?").text("_id")?;
    let fields = Fields::new(found, API_KEY, &name);

    Ok(ApiKeyRow {
        key_hash: fields.text("key_hash")?,
        created_at: fields.millis("created_at")?,
        created_by: fields.text("created_by")?,
        name,
    })
}

fn identity_row(found: &Document) -> Result<IdentityRow, DataError> {
    let unnamed = Fields::new(found, ACCOUNT_IDENTITY, "?");
    let (provider, subject) = (unnamed.text("provider")?, unnamed.text("subject")?);
    let fields = Fields::new(found, ACCOUNT_IDENTITY, format!("{provider}/{subject}"));

    Ok(IdentityRow {
        account_id: AccountId(fields.u32("account_id")?),
        created_at: fields.millis("created_at")?,
        provider,
        subject,
    })
}

fn uid_row(found: &Document, key: impl Display) -> Result<UidRow, DataError> {
    let fields = Fields::new(found, PLAYER_UID, key);
    Ok(UidRow {
        uid: Uid(fields.u32("_id")?),
        account_id: AccountId(fields.u32("account_id")?),
        banned_until: fields.opt_millis("banned_until")?,
        ban_reason: fields.opt_text("ban_reason")?,
        deleted_at: fields.opt_millis("deleted_at")?,
        purge_after: fields.opt_millis("purge_after")?,
    })
}

fn block_record(found: &Document, uid: Uid) -> Result<BlockRecord, DataError> {
    let fields = Fields::new(found, BLOCK, uid);
    Ok(BlockRecord {
        block_id: BlockId(fields.u32("block_id")?),
        data_version: DataVersion(fields.u32("data_version")?),
        blob: SealedBlob::from_stored(fields.bytes("blob")?),
    })
}

fn multi_blob_key(key: MultiBlobKey) -> Document {
    doc! {
        "kind": i64::from(key.kind),
        "owner": i64::from(key.owner),
        "key": i64::from(key.key),
    }
}

/// One plugin's row, at `expected` when given.
fn plugin_kv_filter(plugin: &str, key: &str, expected: Option<u64>) -> Document {
    let mut filter = doc! { "plugin": plugin, "key": key };
    if let Some(version) = expected {
        filter.insert("version", stored_u64(version));
    }

    filter
}

fn plugin_kv_row(found: &Document, plugin: &str) -> Result<PluginKvRow, DataError> {
    let key = Fields::new(found, PLUGIN_KV, plugin).text("key")?;
    let fields = Fields::new(found, PLUGIN_KV, format!("{plugin}/{key}"));

    Ok(PluginKvRow {
        value: fields.bytes("value")?,
        version: fields.u64("version")?,
        key,
    })
}

fn multi_blob_label(key: MultiBlobKey) -> String {
    format!("{}/{}/{}", key.kind, key.owner, key.key)
}

fn multi_blob_record(found: &Document) -> Result<MultiBlobRecord, DataError> {
    let fields = Fields::new(found, MULTI_BLOB, "?");
    let (kind, owner, key) = (
        fields.int("kind")?,
        fields.int("owner")?,
        fields.int("key")?,
    );
    let fields = Fields::new(found, MULTI_BLOB, format!("{kind}/{owner}/{key}"));
    let key = MultiBlobKey {
        kind: u16::try_from(kind).map_err(|_| fields.corrupt("kind", kind))?,
        owner: fields.u32("owner")?,
        key: fields.u32("key")?,
    };

    Ok(MultiBlobRecord {
        key,
        data_version: DataVersion(fields.u32("data_version")?),
        blob: fields.bytes("blob")?,
    })
}

fn offline_op_row(fields: &Fields<'_>) -> Result<OfflineOpRow, DataError> {
    Ok(OfflineOpRow {
        seq: OfflineOpSeq(fields.u64("seq")?),
        kind: fields.u32("kind")?,
        payload: fields.bytes("payload")?,
        created_at: fields.millis("created_at")?,
    })
}

fn dead_op(uid: Uid, op: &OfflineOpRow, reason: &str, replay: i64, now: UnixMillis) -> Document {
    doc! {
        "uid": i64::from(uid.0),
        "seq": stored_u64(op.seq.0),
        "kind": i64::from(op.kind),
        "payload": binary(&op.payload),
        "reason": reason,
        "replay_request": replay,
        "created_at": stored_millis(op.created_at),
        "parked_at": stored_millis(now),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hello_naming_a_replica_set_is_a_replica_set() {
        let hello = doc! { "isWritablePrimary": true, "setName": "rs0" };
        assert_eq!(Topology::from_hello(&hello), Topology::ReplicaSet);
    }

    #[test]
    fn a_hello_from_mongos_is_sharded() {
        let hello = doc! { "isWritablePrimary": true, "msg": "isdbgrid" };
        assert_eq!(Topology::from_hello(&hello), Topology::Sharded);
    }

    #[test]
    fn a_hello_with_neither_is_a_standalone_server() {
        let hello = doc! { "isWritablePrimary": true, "msg": "something else" };
        assert_eq!(Topology::from_hello(&hello), Topology::Standalone);
    }
}
