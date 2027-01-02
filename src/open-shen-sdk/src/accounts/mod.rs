mod login;
mod name;
mod password;
mod profile;
mod shared;
mod standing;
mod sweep;
mod token;

use std::fmt::Display;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::net::IpAddr;
use std::num::NonZeroU32;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use open_shen_crypto::{CryptoError, PasswordKey, hash_password, verify_password};
use open_shen_data::{AccountRow, DataError, NewAccount, Store, TokenKind, TokenRow};
use open_shen_transport::Region;
use open_shen_transport::kv::Kv;
use open_shen_types::{AccountId, PermissionSet, Uid, UnixMillis};
use tokio::sync::{OnceCell, mpsc};
use tokio::task;
use tracing::{debug, info};
use zeroize::Zeroizing;

pub use login::game_login::GAME_LOGIN_TTL;
pub use login::limiter::{LIMITS_BUCKET, LOGIN_WINDOW, LimitKey, LoginLimiter};
pub(crate) use login::operator::signed_nodes;
pub use login::operator::{NONCE_TTL, NONCES_BUCKET, OperatorRefusal};
pub use name::{Email, NameError, Username};
pub use password::{ClientPassword, PasswordError, PasswordPolicy};
pub(crate) use shared::address_key;
pub use shared::{Reserved, SHARED_TIMEOUT};
pub(crate) use standing::standing;
pub use standing::{BanUntil, Standing};
pub use sweep::{SWEEP_EVERY, run_sweep};
pub use token::authkey::{Authkey, AuthkeyOwner};
pub use token::one_time::OneTimeKind;
pub(crate) use token::sha256_hex;
pub use token::{IssuedToken, TokenHash, TokenSecret, TokenTtl};

use crate::accounts::shared::Windows;
use crate::config::{PasswordTransport, Registration, SdkConfig};

static THROTTLED: AtomicU32 = AtomicU32::new(0);
/// What an unknown account's password is checked against, so it takes as long as a known one.
static DECOY_HASH: OnceCell<String> = OnceCell::const_new();
/// The password a CN Android auto-created account carries; its login never checks it.
const SKIPPED_PASSWORD: &str = "12345678";

const REVOKED_ON_DELETE: [TokenKind; 9] = [
    TokenKind::Session,
    TokenKind::Combo,
    TokenKind::Authkey,
    TokenKind::WebSession,
    TokenKind::PasswordReset,
    TokenKind::EmailVerify,
    TokenKind::EmailChange,
    TokenKind::GameLogin,
    TokenKind::Operator,
];

/// Read once the write lock is held, so stamps follow commit order.
///
/// Never below the caller's.
fn stamp(now: UnixMillis) -> UnixMillis {
    now.max(UnixMillis::now())
}

/// Unbounded so a bulk replace loses no change.
type ChangeSender = mpsc::UnboundedSender<(AccountRow, AccountChange)>;

#[derive(Clone)]
pub struct Accounts {
    store: Arc<Store>,
    key: Option<Arc<PasswordKey>>,
    policy: PasswordPolicy,
    transport: PasswordTransport,
    registration_open: bool,
    auto_create: bool,
    defaults: PermissionSet,
    ttl: TokenTtl,
    require_email_verification: bool,
    delete_grace: Duration,
    limiter: Arc<LoginLimiter>,
    budgets: Windows,
    /// `None` refuses every operator signature, since a replay could go unseen.
    nonces: Option<Kv>,
    changed: Arc<Mutex<Option<ChangeSender>>>,
    /// Held from an account write to its queued change, so the queue keeps this sdk's commit order.
    writes: Arc<tokio::sync::Mutex<()>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountChange {
    Permissions,
    Banned,
    Deleted,
}

#[derive(Clone, Copy, Debug)]
pub enum AccountKey<'a> {
    Id(AccountId),
    Username(&'a str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Created {
    Existing,
    AutoCreated,
}

pub struct Login {
    pub account: AccountRow,
    pub session: IssuedToken,
    pub created: Created,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewAccountSource {
    AutoCreate,
    Registration,
    Admin,
}

pub struct CreateAccount<'a> {
    pub username: &'a str,
    pub email: Option<&'a str>,
    pub password: &'a str,
    /// `None` takes `sdk.default_permissions`.
    pub permissions: Option<PermissionSet>,
}

#[derive(Debug, thiserror::Error)]
pub enum AccountError {
    #[error("name: {0}")]
    Name(#[from] NameError),
    #[error("password: {0}")]
    Password(#[from] PasswordError),
    #[error("no such account")]
    UnknownAccount,
    #[error("wrong password")]
    WrongPassword,
    #[error("too many failed logins, retry in {retry_after_secs} s")]
    Throttled { retry_after_secs: u64 },
    #[error("token is unknown, expired or belongs to another account")]
    TokenRejected,
    #[error("account is banned until {until:?}")]
    Banned { until: BanUntil, reason: String },
    #[error("account is deleted")]
    Deleted,
    #[error("the ban's end has already passed")]
    BanEndPassed,
    #[error("registration is closed")]
    RegistrationClosed,
    #[error("username is taken")]
    UsernameTaken,
    #[error("email is taken")]
    EmailTaken,
    #[error("the email address is not verified")]
    EmailUnverified,
    #[error("an email address is required")]
    EmailRequired,
    #[error("the account has no email address")]
    NoEmail,
    #[error("the email address is already verified")]
    EmailAlreadyVerified,
    #[error("the current password is wrong")]
    CurrentPasswordWrong,
    #[error("identity: {0}")]
    InvalidIdentity(String),
    #[error("the identity is linked to another account")]
    IdentityTaken,
    #[error("no such identity on this account")]
    UnknownIdentity,
    #[error("the account's last way to sign in")]
    LastSignInMethod,
    #[error("a server plugin refused: {0}")]
    PluginRefused(String),
    #[error("hash: {0}")]
    Hash(#[from] CryptoError),
    #[error("storage: {0}")]
    Store(DataError),
}

impl From<DataError> for AccountError {
    fn from(error: DataError) -> Self {
        match error {
            DataError::UsernameTaken(_) => Self::UsernameTaken,
            DataError::EmailTaken(_) => Self::EmailTaken,
            DataError::IdentityTaken { .. } => Self::IdentityTaken,
            other => Self::Store(other),
        }
    }
}

impl Accounts {
    /// `config` must have passed `load_config`.
    ///
    /// `key` must be `Some` under the rsa transport.
    pub fn new(store: Arc<Store>, config: &SdkConfig, key: Option<Arc<PasswordKey>>) -> Self {
        let defaults = config
            .default_permission_set()
            .expect("sdk.default_permissions checked by load_config");
        let frontend = config.frontend.clone().unwrap_or_default();
        Self {
            store,
            key,
            policy: PasswordPolicy::DEFAULT,
            transport: config.password_transport,
            registration_open: config.registration == Registration::Open,
            auto_create: config.auto_create,
            defaults,
            ttl: TokenTtl {
                session: Duration::from_secs(config.session_token_ttl_secs),
                combo: Duration::from_secs(config.combo_token_ttl_secs),
                authkey: Duration::from_secs(config.authkey_ttl_secs),
                web_session: Duration::from_secs(frontend.web_session_ttl_secs),
                password_reset: Duration::from_secs(frontend.password_reset_ttl_secs),
                email_verify: Duration::from_secs(frontend.email_verification_ttl_secs),
                email_change: Duration::from_secs(frontend.email_change_ttl_secs),
                operator: Duration::from_secs(config.operator_token_ttl_secs),
            },
            require_email_verification: frontend.require_email_verification,
            delete_grace: Duration::from_secs(config.delete_grace_secs),
            limiter: Arc::new(LoginLimiter::new(
                NonZeroU32::new(config.login_failures_per_account)
                    .expect("sdk.login_failures_per_account checked by load_config"),
                NonZeroU32::new(config.login_failures_per_address)
                    .expect("sdk.login_failures_per_address checked by load_config"),
            )),
            budgets: Windows::new(None),
            nonces: None,
            changed: Arc::default(),
            writes: Arc::default(),
        }
    }

    /// Counts failed logins in `limits` as well, so every sdk sharing it enforces one limit.
    pub fn with_shared_limits(mut self, limits: Kv) -> Self {
        self.limiter = Arc::new(self.limiter.sharing(limits));
        self
    }

    /// Counts the web budgets in `budgets` as well, so every sdk sharing it enforces one budget.
    pub fn with_shared_budgets(mut self, budgets: Kv) -> Self {
        self.budgets = Windows::new(Some(budgets));
        self
    }

    /// Counts an attempt against `key`'s budget, refused with `Err(retry_after_secs)` once spent.
    pub async fn spend_budget(
        &self,
        key: String,
        attempts: NonZeroU32,
        window: Duration,
    ) -> Result<(), u64> {
        let limit = attempts.get() as usize;
        let reserved = self
            .budgets
            .reserve(key, limit, window, UnixMillis::now())?;

        reserved.keep().await
    }

    pub(crate) fn registration_open(&self) -> bool {
        self.registration_open
    }

    /// `[sdk.frontend] require_email_verification`.
    pub fn requires_email_verification(&self) -> bool {
        self.require_email_verification
    }

    /// Whether the patched client encrypts ma-passport fields, which carry no `is_crypto` flag.
    pub(crate) fn has_password_key(&self) -> bool {
        self.key.is_some()
    }

    /// `login_password` reveals the password itself.
    ///
    /// This is for the other encrypted fields.
    pub(crate) fn reveal(
        &self,
        sent: ClientPassword<'_>,
    ) -> Result<Zeroizing<String>, AccountError> {
        Ok(password::reveal(sent, self.key.as_deref(), self.transport)?)
    }

    /// The changes `G.sdk.account.changed` carries.
    ///
    /// Only the first call gets them.
    pub fn changes(&self) -> Option<mpsc::UnboundedReceiver<(AccountRow, AccountChange)>> {
        let mut changed = self.changed.lock().expect("no panic holds the change lock");
        if changed.is_some() {
            return None;
        }

        let (sender, receiver) = mpsc::unbounded_channel();
        *changed = Some(sender);

        Some(receiver)
    }

    /// `admit` gets the raw identifier, as the register page's check does; a refusal is a failure.
    pub async fn login_password_admitted<Admitted: Future<Output = Result<(), AccountError>>>(
        &self,
        identifier: &str,
        password: ClientPassword<'_>,
        client: IpAddr,
        now: UnixMillis,
        admit: impl FnOnce(String) -> Admitted,
    ) -> Result<Login, AccountError> {
        let address = self.reserve_address(client, now)?;

        let password = password::reveal(password, self.key.as_deref(), self.transport)?;
        let (account, created) = match self.find(identifier).await? {
            Some(account) => (account, Created::Existing),
            None if !self.auto_create => {
                return Err(self
                    .refuse_unknown(identifier, password, address, now)
                    .await);
            }
            None => {
                Username::parse(identifier)?;
                self.policy.check(&password)?;
                if let Err(refused) = admit(identifier.to_owned()).await {
                    keep_address(address, client).await?;
                    return Err(refused);
                }
                self.auto_create(identifier, &password, now).await?
            }
        };

        if created == Created::Existing {
            self.check_password(&account, password, address, now)
                .await?;
        }
        self.finish_password_login(account, created, "with a password", now)
            .await
    }

    /// Signs in a CN Android client, whose password the server cannot decrypt.
    ///
    /// An unknown name follows `sdk.auto_create` and is stored with a placeholder password.
    pub async fn login_skipped_password_admitted<
        Admitted: Future<Output = Result<(), AccountError>>,
    >(
        &self,
        identifier: &str,
        client: IpAddr,
        now: UnixMillis,
        admit: impl FnOnce(String) -> Admitted,
    ) -> Result<Login, AccountError> {
        let address = self.reserve_address(client, now)?;
        let (account, created) = match self.find(identifier).await? {
            Some(account) => (account, Created::Existing),
            None if !self.auto_create => {
                keep_address(address, client).await?;
                return Err(AccountError::UnknownAccount);
            }
            None => {
                Username::parse(identifier)?;
                if let Err(refused) = admit(identifier.to_owned()).await {
                    keep_address(address, client).await?;
                    return Err(refused);
                }
                self.auto_create(identifier, SKIPPED_PASSWORD, now).await?
            }
        };

        self.finish_password_login(account, created, "without a password check", now)
            .await
    }

    async fn finish_password_login(
        &self,
        account: AccountRow,
        created: Created,
        method: &str,
        now: UnixMillis,
    ) -> Result<Login, AccountError> {
        check_not_deleted(&account)?;
        self.check_email_verified(&account)?;
        let session = self
            .issue_for_password(&account, TokenKind::Session, self.ttl.session, now)
            .await?;

        debug!("account {} logged in {method}", account.id);

        Ok(Login { account, session, created })
    }

    pub async fn login_session(
        &self,
        account: AccountId,
        session: &str,
        now: UnixMillis,
    ) -> Result<AccountRow, AccountError> {
        let token = self.live_token(TokenKind::Session, session, now).await?;
        if token.account_id != account {
            return Err(AccountError::TokenRejected);
        }

        let row = self.get(AccountKey::Id(account)).await?;
        check_not_deleted(&row)?;

        Ok(row)
    }

    /// The live session token's account, for a verify whose `mid` is not an account id.
    pub async fn session_owner(
        &self,
        session: &str,
        now: UnixMillis,
    ) -> Result<AccountId, AccountError> {
        let token = self.live_token(TokenKind::Session, session, now).await?;
        Ok(token.account_id)
    }

    /// Leaves the account's other combos live: a kicked device logs in again with its own.
    pub async fn issue_combo(
        &self,
        account: AccountId,
        session: &str,
        now: UnixMillis,
    ) -> Result<IssuedToken, AccountError> {
        let row = self.login_session(account, session, now).await?;
        // A session from before the switch, or before an email change, must not reach the gate.
        self.check_email_verified(&row)?;

        self.issue(account, TokenKind::Combo, self.ttl.combo, now)
            .await
    }

    /// Leaves the token in place: the client presents the same one again on reconnect.
    pub async fn verify_combo(
        &self,
        account: AccountId,
        combo: &str,
        now: UnixMillis,
    ) -> Result<AccountRow, AccountError> {
        let token = self.live_token(TokenKind::Combo, combo, now).await?;
        if token.account_id != account {
            return Err(AccountError::TokenRejected);
        }

        let row = self.get(AccountKey::Id(account)).await?;
        check_active(&row, now)?;
        self.check_email_verified(&row)?;

        Ok(row)
    }

    pub async fn create(
        &self,
        new: CreateAccount<'_>,
        source: NewAccountSource,
        now: UnixMillis,
    ) -> Result<AccountRow, AccountError> {
        if source == NewAccountSource::Registration && !self.registration_open {
            return Err(AccountError::RegistrationClosed);
        }

        let username = Username::parse(new.username)?;
        let email = new.email.map(Email::parse).transpose()?;

        // `find` reads an `@` name from either column, so it may name only one account.
        if let Some(email) = &email
            && self
                .store
                .account_by_username(email.as_str())
                .await?
                .is_some()
        {
            return Err(AccountError::EmailTaken);
        }

        if username.as_str().contains('@')
            && self
                .store
                .account_by_email(username.as_str())
                .await?
                .is_some()
        {
            return Err(AccountError::UsernameTaken);
        }

        self.policy.check(new.password)?;
        let password_hash = hash(Zeroizing::new(new.password.to_owned())).await?;
        let account = NewAccount {
            username: username.as_str().to_owned(),
            email: email.map(|email| email.as_str().to_owned()),
            password_hash,
            permissions: new.permissions.unwrap_or_else(|| self.defaults.clone()),
            username_chosen: true,
        };

        let row = self.store.create_account(&account, now).await?;
        info!("account {} created by {source:?}", row.id);

        Ok(row)
    }

    pub async fn get(&self, key: AccountKey<'_>) -> Result<AccountRow, AccountError> {
        let row = match key {
            AccountKey::Id(id) => self.store.account_by_id(id).await?,
            AccountKey::Username(name) => self.store.account_by_username(name).await?,
        };
        row.ok_or(AccountError::UnknownAccount)
    }

    /// The rows of `ids` that exist, in one read; an unknown id is left out.
    pub async fn get_many(&self, ids: &[AccountId]) -> Result<Vec<AccountRow>, AccountError> {
        Ok(self.store.accounts_by_ids(ids).await?)
    }

    pub async fn set_permissions(
        &self,
        account: AccountId,
        set: PermissionSet,
        now: UnixMillis,
    ) -> Result<AccountRow, AccountError> {
        let _writing = self.writes.lock().await;
        let row = self
            .store
            .set_account_permissions(account, &set, stamp(now))
            .await?
            .ok_or(AccountError::UnknownAccount)?;
        self.notify(&row, AccountChange::Permissions, now);

        Ok(row)
    }

    /// Gives `to` to every account whose stored set equals `from`, and returns how many changed.
    pub async fn replace_permissions(
        &self,
        from: &PermissionSet,
        to: &PermissionSet,
        now: UnixMillis,
    ) -> Result<u32, AccountError> {
        let _writing = self.writes.lock().await;
        let rows = self
            .store
            .replace_account_permissions(&from.to_db_string(), &to.to_db_string(), stamp(now))
            .await?;

        for row in &rows {
            self.notify(row, AccountChange::Permissions, now);
        }

        Ok(rows.len().try_into().unwrap_or(u32::MAX))
    }

    pub async fn set_country(
        &self,
        account: AccountId,
        country: &str,
        now: UnixMillis,
    ) -> Result<(), AccountError> {
        if !self
            .store
            .set_account_country(account, country, now)
            .await?
        {
            return Err(AccountError::UnknownAccount);
        }

        Ok(())
    }

    /// An `At` end already past is `BanEndPassed`, leaving any standing ban as it was.
    pub async fn ban(
        &self,
        account: AccountId,
        until: BanUntil,
        reason: &str,
        now: UnixMillis,
    ) -> Result<AccountRow, AccountError> {
        if let BanUntil::At(at) = until
            && at <= now
        {
            return Err(AccountError::BanEndPassed);
        }

        let _writing = self.writes.lock().await;
        self.get(AccountKey::Id(account)).await?;
        self.store
            .set_account_ban(account, Some(until.stored()), reason, stamp(now))
            .await?;

        // Logins and combo tokens survive a ban; the gate refuses the combo instead.
        let revoked = self.store.delete_tokens(account, TokenKind::Authkey).await;
        let row = self.get(AccountKey::Id(account)).await?;

        // The ban is written, so games must still kick even when revoking failed.
        self.notify(&row, AccountChange::Banned, now);
        revoked?;

        Ok(row)
    }

    /// Publishes nothing: no game has to act on an unban.
    pub async fn unban(
        &self,
        account: AccountId,
        now: UnixMillis,
    ) -> Result<AccountRow, AccountError> {
        let _writing = self.writes.lock().await;
        self.get(AccountKey::Id(account)).await?;
        self.store
            .set_account_ban(account, None, "", stamp(now))
            .await?;

        self.get(AccountKey::Id(account)).await
    }

    /// Player data stays until the purge.
    ///
    /// A repeat delete keeps the first grace.
    pub async fn delete(
        &self,
        account: AccountId,
        now: UnixMillis,
    ) -> Result<AccountRow, AccountError> {
        let _writing = self.writes.lock().await;
        let row = self.get(AccountKey::Id(account)).await?;
        if row.deleted_at.is_some() {
            return Ok(row);
        }

        let purge_after = now.saturating_add(self.delete_grace);
        self.store
            .mark_account_deleted(account, now, purge_after, stamp(now))
            .await?;

        let revoked = self.revoke_tokens(account).await;
        let row = self.get(AccountKey::Id(account)).await?;
        self.notify(&row, AccountChange::Deleted, now);

        revoked.map(|()| row)
    }

    /// Past the grace the account is as good as purged, even before the sweep reaches it.
    pub async fn reactivate(
        &self,
        account: AccountId,
        now: UnixMillis,
    ) -> Result<AccountRow, AccountError> {
        let _writing = self.writes.lock().await;
        let row = self.get(AccountKey::Id(account)).await?;
        if row
            .purge_after
            .is_some_and(|purge_after| purge_after <= now)
        {
            return Err(AccountError::UnknownAccount);
        }

        self.store.reactivate_account(account, stamp(now)).await?;

        self.get(AccountKey::Id(account)).await
    }

    /// Older authkeys stay valid, since several regions may each hold one.
    pub async fn issue_authkey(
        &self,
        account: AccountId,
        uid: Uid,
        region: &Region,
        now: UnixMillis,
    ) -> Result<(Authkey, UnixMillis), AccountError> {
        let row = self.get(AccountKey::Id(account)).await?;
        check_active(&row, now)?;
        let authkey = Authkey::generate(region, uid);
        let expires_at = now.saturating_add(self.ttl.authkey);
        let token = TokenRow {
            token_key: authkey.hash(),
            account_id: account,
            kind: TokenKind::Authkey,
            created_at: now,
            expires_at,
            detail: None,
        };

        self.insert_token(&token, now).await?;

        Ok((authkey, expires_at))
    }

    pub async fn verify_authkey(
        &self,
        authkey: &str,
        now: UnixMillis,
    ) -> Result<AuthkeyOwner, AccountError> {
        let authkey = Authkey::parse(authkey).ok_or(AccountError::TokenRejected)?;
        let token = self
            .store
            .token(TokenKind::Authkey, &authkey.hash())
            .await?
            .filter(|token| token.expires_at > now)
            .ok_or(AccountError::TokenRejected)?;

        let row = self.get(AccountKey::Id(token.account_id)).await?;
        check_active(&row, now)?;

        Ok(AuthkeyOwner {
            account: row.id,
            uid: authkey.uid(),
            region: authkey.region().clone(),
        })
    }

    /// An `@` identifier tries the email first, then the username.
    async fn find(&self, identifier: &str) -> Result<Option<AccountRow>, AccountError> {
        if identifier.contains('@')
            && let Some(row) = self.store.account_by_email(identifier).await?
        {
            return Ok(Some(row));
        }

        Ok(self.store.account_by_username(identifier).await?)
    }

    async fn auto_create(
        &self,
        identifier: &str,
        password: &str,
        now: UnixMillis,
    ) -> Result<(AccountRow, Created), AccountError> {
        let new = CreateAccount {
            username: identifier,
            email: None,
            password,
            permissions: None,
        };
        match self.create(new, NewAccountSource::AutoCreate, now).await {
            Ok(row) => {
                info!("auto-created account {}", row.id);
                Ok((row, Created::AutoCreated))
            }
            // A concurrent login created it first; the password check decides from here.
            Err(AccountError::UsernameTaken) => {
                let row = self.find(identifier).await?;
                Ok((row.ok_or(AccountError::UnknownAccount)?, Created::Existing))
            }
            Err(error) => Err(error),
        }
    }

    /// Runs before the standing check, so a wrong guess learns nothing about a delete.
    async fn check_password(
        &self,
        account: &AccountRow,
        password: Zeroizing<String>,
        address: Reserved,
        now: UnixMillis,
    ) -> Result<(), AccountError> {
        let target = format!("to account {}", account.id);
        let key = LimitKey::Account(account.id);
        let reserved = self
            .limiter
            .reserve(key, now)
            .map_err(|retry_after_secs| throttled(&target, retry_after_secs))?;

        // An empty hash is a passwordless account, which no password opens.
        let hash = account.password_hash.clone();
        let right = !hash.is_empty() && verify(password, hash).await?;

        // The KV's verdicts come in only now, so a refused guess learns nothing of the password.
        let (account_settled, address_settled) = if right {
            tokio::join!(reserved.clear(), address.release())
        } else {
            tokio::join!(reserved.keep(), address.keep())
        };
        account_settled.map_err(|retry_after_secs| throttled(&target, retry_after_secs))?;
        address_settled
            .map_err(|retry_after_secs| throttled("from its address", retry_after_secs))?;
        if !right {
            debug!("wrong password for account {}", account.id);
            return Err(AccountError::WrongPassword);
        }

        Ok(())
    }

    /// A failure counted against the address up front; `keep` it when the attempt fails.
    pub(crate) fn reserve_address(
        &self,
        client: IpAddr,
        now: UnixMillis,
    ) -> Result<Reserved, AccountError> {
        self.limiter
            .reserve(LimitKey::Address(client), now)
            .map_err(|retry_after_secs| throttled(format_args!("from {client}"), retry_after_secs))
    }

    /// `reserve_address` for a token no one guesses, so a valid one never waits on the KV.
    pub(crate) fn reserve_address_deferred(
        &self,
        client: IpAddr,
        now: UnixMillis,
    ) -> Result<Reserved, AccountError> {
        self.limiter
            .reserve_deferred(LimitKey::Address(client), now)
            .map_err(|retry_after_secs| throttled(format_args!("from {client}"), retry_after_secs))
    }

    /// Costs what a wrong password for a real account costs: a limit of its own and an argon2 run.
    async fn refuse_unknown(
        &self,
        identifier: &str,
        password: Zeroizing<String>,
        address: Reserved,
        now: UnixMillis,
    ) -> AccountError {
        let mut hasher = DefaultHasher::new();
        identifier.hash(&mut hasher);
        let key = LimitKey::Unknown(hasher.finish());
        let reserved = match self.limiter.reserve(key, now) {
            Ok(reserved) => reserved,
            Err(retry_after_secs) => return throttled("to an unknown account", retry_after_secs),
        };

        let decoy = DECOY_HASH
            .get_or_try_init(|| hash(Zeroizing::new("decoy".to_owned())))
            .await;
        let checked = match decoy {
            Ok(decoy) => verify(password, decoy.clone()).await,
            Err(error) => Err(error),
        };
        if let Err(error) = checked {
            return error.into();
        }

        let (unknown_settled, address_settled) = tokio::join!(reserved.keep(), address.keep());
        if let Err(retry_after_secs) = unknown_settled.and(address_settled) {
            return throttled("to an unknown account", retry_after_secs);
        }
        debug!("login to an unknown account");

        AccountError::UnknownAccount
    }

    /// An account without an email has no verified one either, so it is refused too.
    fn check_email_verified(&self, row: &AccountRow) -> Result<(), AccountError> {
        if self.require_email_verification
            && (row.email.is_none() || row.email_verified_at.is_none())
        {
            return Err(AccountError::EmailUnverified);
        }

        Ok(())
    }

    async fn live_token(
        &self,
        kind: TokenKind,
        secret: &str,
        now: UnixMillis,
    ) -> Result<TokenRow, AccountError> {
        let secret = TokenSecret::parse(secret).ok_or(AccountError::TokenRejected)?;
        let token = self.store.token(kind, secret.hash().as_str()).await?;

        token
            .filter(|token| token.expires_at > now)
            .ok_or(AccountError::TokenRejected)
    }

    /// Issues a sign-in for a password checked against `account`.
    ///
    /// A password change that slipped in after the check already ran its revoke, so this one goes.
    async fn issue_for_password(
        &self,
        account: &AccountRow,
        kind: TokenKind,
        ttl: Duration,
        now: UnixMillis,
    ) -> Result<IssuedToken, AccountError> {
        let issued = self.issue(account.id, kind, ttl, now).await?;
        let row = self.get(AccountKey::Id(account.id)).await?;
        if row.password_hash != account.password_hash {
            self.store
                .take_token(kind, issued.secret.hash().as_str())
                .await?;
            debug!(
                "account {} changed its password during a sign-in",
                account.id
            );
            return Err(AccountError::WrongPassword);
        }

        Ok(issued)
    }

    async fn issue(
        &self,
        account: AccountId,
        kind: TokenKind,
        ttl: Duration,
        now: UnixMillis,
    ) -> Result<IssuedToken, AccountError> {
        let secret = TokenSecret::generate();
        let expires_at = now.saturating_add(ttl);
        let token = TokenRow {
            token_key: secret.hash().as_str().to_owned(),
            account_id: account,
            kind,
            created_at: now,
            expires_at,
            detail: None,
        };

        self.insert_token(&token, now).await?;

        Ok(IssuedToken { secret, expires_at })
    }

    /// Re-checks standing after the insert, so a delete or ban that revoked first cannot miss it.
    async fn insert_token(&self, token: &TokenRow, now: UnixMillis) -> Result<(), AccountError> {
        self.store.insert_token(token).await?;
        let row = self.get(AccountKey::Id(token.account_id)).await?;
        let admitted = match token.kind {
            TokenKind::Authkey => check_active(&row, now),
            TokenKind::Session
            | TokenKind::Combo
            | TokenKind::WebSession
            | TokenKind::PasswordReset
            | TokenKind::EmailVerify
            | TokenKind::EmailChange
            | TokenKind::GameLogin
            | TokenKind::Operator => check_not_deleted(&row),
        };

        if let Err(refused) = admitted {
            self.store.delete_tokens(row.id, token.kind).await?;
            return Err(refused);
        }

        Ok(())
    }

    async fn revoke_tokens(&self, account: AccountId) -> Result<(), AccountError> {
        for kind in REVOKED_ON_DELETE {
            self.store.delete_tokens(account, kind).await?;
        }

        Ok(())
    }

    fn notify(&self, row: &AccountRow, change: AccountChange, now: UnixMillis) {
        if !standing::still_shows(row, change, now) {
            debug!("account {} {change:?} undone before it was queued", row.id);
            return;
        }

        let changed = self.changed.lock().expect("no panic holds the change lock");
        // None or Err only means nobody publishes changes, which leaves nothing to tell.
        if let Some(sender) = changed.as_ref() {
            let _ = sender.send((row.clone(), change));
        }
    }
}

/// A failure from the address, or the refusal the KV gave it instead.
pub(crate) async fn keep_address(address: Reserved, client: IpAddr) -> Result<(), AccountError> {
    address
        .keep()
        .await
        .map_err(|retry_after_secs| throttled(format_args!("from {client}"), retry_after_secs))
}

fn throttled(target: impl Display, retry_after_secs: u64) -> AccountError {
    let count = THROTTLED.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
    if count == 1 || count.is_power_of_two() {
        info!("throttled a login {target} ({count} so far)");
    }

    AccountError::Throttled { retry_after_secs }
}

/// A banned account still logs in.
///
/// The gate refuses its combo at the game server connection.
fn check_not_deleted(row: &AccountRow) -> Result<(), AccountError> {
    match row.deleted_at {
        Some(_) => Err(AccountError::Deleted),
        None => Ok(()),
    }
}

fn check_active(row: &AccountRow, now: UnixMillis) -> Result<(), AccountError> {
    match standing::standing(row, now) {
        Standing::Active => Ok(()),
        Standing::Banned { until, reason } => Err(AccountError::Banned { until, reason }),
        Standing::Deleted { .. } => Err(AccountError::Deleted),
    }
}

/// Argon2 takes tens of milliseconds of CPU, so it runs off the async workers.
async fn hash(password: Zeroizing<String>) -> Result<String, CryptoError> {
    task::spawn_blocking(move || hash_password(&password))
        .await
        .expect("argon2 hashing does not panic")
}

async fn verify(password: Zeroizing<String>, phc: String) -> Result<bool, CryptoError> {
    task::spawn_blocking(move || verify_password(&password, &phc))
        .await
        .expect("argon2 verification does not panic")
}
