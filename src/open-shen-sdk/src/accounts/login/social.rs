//! Sign-in identities from outside providers.

use open_shen_data::{AccountRow, DataError, IdentityRow, NewAccount};
use open_shen_types::{AccountId, UnixMillis};
use rand::RngExt;
use rand::distr::Alphanumeric;
use rand::rand_core::UnwrapErr;
use rand::rngs::SysRng;
use tracing::info;

use crate::accounts::{AccountError, AccountKey, Accounts, Created, stamp};

const MAX_PROVIDER: usize = 64;
const MAX_SUBJECT: usize = 255;
const MAX_USERNAME: usize = 64;
const USERNAME_SUFFIX_LEN: usize = 10;
const USERNAME_ATTEMPTS: usize = 3;

impl Accounts {
    /// The pair's linked account, deleted or not, or a new passwordless one `admit` lets in.
    ///
    /// `admit` is asked with the new account's name before it is created.
    pub async fn social_account<Admitted: Future<Output = Result<(), AccountError>>>(
        &self,
        provider: &str,
        subject: &str,
        now: UnixMillis,
        admit: impl Fn(String) -> Admitted,
    ) -> Result<(AccountRow, Created), AccountError> {
        check_identity(provider, subject)?;
        if let Some(linked) = self.store.identity(provider, subject).await? {
            match self.get(AccountKey::Id(linked.account_id)).await {
                Ok(account) => return Ok((account, Created::Existing)),
                // Purged without its link: the pair is free again.
                Err(AccountError::UnknownAccount) => {
                    self.store
                        .unlink_identity(linked.account_id, provider, subject)
                        .await?;
                }
                Err(error) => return Err(error),
            }
        }

        let account = self.create_passwordless(provider, now, admit).await?;
        let link = IdentityRow {
            provider: provider.to_owned(),
            subject: subject.to_owned(),
            account_id: account.id,
            created_at: now,
        };
        match self.store.link_identity(&link).await {
            Ok(()) => {
                info!("account {} created by a {provider} sign-in", account.id);
                Ok((account, Created::AutoCreated))
            }
            Err(DataError::IdentityTaken { .. }) => {
                self.lose_link_race(account.id, link, now).await
            }
            Err(error) => Err(error.into()),
        }
    }

    /// Linking a pair this account already holds answers its existing link.
    pub async fn link_identity(
        &self,
        account: AccountId,
        provider: &str,
        subject: &str,
        now: UnixMillis,
    ) -> Result<IdentityRow, AccountError> {
        check_identity(provider, subject)?;
        let link = IdentityRow {
            provider: provider.to_owned(),
            subject: subject.to_owned(),
            account_id: account,
            created_at: now,
        };
        match self.store.link_identity(&link).await {
            Ok(()) => Ok(link),
            Err(DataError::IdentityTaken { .. }) => {
                let held = self.store.identity(provider, subject).await?;
                held.filter(|held| held.account_id == account)
                    .ok_or(AccountError::IdentityTaken)
            }
            Err(error) => Err(error.into()),
        }
    }

    /// Oldest link first.
    pub async fn identities(&self, account: AccountId) -> Result<Vec<IdentityRow>, AccountError> {
        Ok(self.store.identities(account).await?)
    }

    /// Refuses the only identity of an account without a password.
    pub async fn unlink_identity(
        &self,
        account: AccountId,
        provider: &str,
        subject: &str,
    ) -> Result<(), AccountError> {
        // Two sdks racing two unlinks can still leave an account with neither.
        let _writing = self.writes.lock().await;
        let identities = self.store.identities(account).await?;
        let held = identities
            .iter()
            .any(|identity| identity.provider == provider && identity.subject == subject);
        if !held {
            return Err(AccountError::UnknownIdentity);
        }

        let row = self.get(AccountKey::Id(account)).await?;
        if row.password_hash.is_empty() && identities.len() == 1 {
            return Err(AccountError::LastSignInMethod);
        }

        if !self
            .store
            .unlink_identity(account, provider, subject)
            .await?
        {
            return Err(AccountError::UnknownIdentity);
        }

        Ok(())
    }

    async fn create_passwordless<Admitted: Future<Output = Result<(), AccountError>>>(
        &self,
        provider: &str,
        now: UnixMillis,
        admit: impl Fn(String) -> Admitted,
    ) -> Result<AccountRow, AccountError> {
        let mut attempt = 1;
        loop {
            let username = social_username(provider);
            admit(username.clone()).await?;
            let new = NewAccount {
                username,
                email: None,
                password_hash: String::new(),
                permissions: self.defaults.clone(),
                username_chosen: false,
            };
            match self.store.create_account(&new, now).await {
                Err(DataError::UsernameTaken(_)) if attempt < USERNAME_ATTEMPTS => attempt += 1,
                created => return Ok(created?),
            }
        }
    }

    /// Another sign-in linked the pair first: ours goes to the next purge, theirs signs in.
    async fn lose_link_race(
        &self,
        ours: AccountId,
        link: IdentityRow,
        now: UnixMillis,
    ) -> Result<(AccountRow, Created), AccountError> {
        self.store
            .mark_account_deleted(ours, now, now, stamp(now))
            .await?;

        let winner = self.store.identity(&link.provider, &link.subject).await?;
        let winner = winner.ok_or(AccountError::IdentityTaken)?;
        let account = self.get(AccountKey::Id(winner.account_id)).await?;

        Ok((account, Created::Existing))
    }
}

/// Provider `[a-z0-9_-]{1,64}`, subject 1 to 255 bytes without control characters.
fn check_identity(provider: &str, subject: &str) -> Result<(), AccountError> {
    let allowed =
        |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"_-".contains(&byte);
    if provider.is_empty() || provider.len() > MAX_PROVIDER || !provider.bytes().all(allowed) {
        return Err(AccountError::InvalidIdentity(
            "providers are 1 to 64 characters of a-z, 0-9, _ and -".into(),
        ));
    }

    if subject.is_empty() || subject.len() > MAX_SUBJECT || subject.chars().any(char::is_control) {
        return Err(AccountError::InvalidIdentity(
            "subjects are 1 to 255 bytes without control characters".into(),
        ));
    }

    Ok(())
}

/// `<provider>-<10 of [a-z0-9]>`, the provider cut so the name fits in 64 bytes.
fn social_username(provider: &str) -> String {
    let kept = provider.len().min(MAX_USERNAME - USERNAME_SUFFIX_LEN - 1);
    let suffix: String = UnwrapErr(SysRng)
        .sample_iter(Alphanumeric)
        .take(USERNAME_SUFFIX_LEN)
        .map(|byte| char::from(byte).to_ascii_lowercase())
        .collect();

    format!("{}-{suffix}", &provider[..kept])
}
