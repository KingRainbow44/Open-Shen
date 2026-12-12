//! Email verification and email change.

use open_shen_data::{AccountRow, TokenKind};
use open_shen_types::{AccountId, UnixMillis};
use tracing::debug;
use zeroize::Zeroizing;

use super::{
    AccountError, AccountKey, Accounts, Email, IssuedToken, LimitKey, OneTimeKind, stamp,
    throttled, verify,
};

impl Accounts {
    /// A token for the account's current address, which the frontend mails there.
    pub async fn issue_email_verification(
        &self,
        account: &AccountRow,
        now: UnixMillis,
    ) -> Result<(String, IssuedToken), AccountError> {
        let email = account.email.clone().ok_or(AccountError::NoEmail)?;
        if account.email_verified_at.is_some() {
            return Err(AccountError::EmailAlreadyVerified);
        }

        let issued = self
            .issue_one_time(account.id, OneTimeKind::EmailVerify, &email, now)
            .await?;

        Ok((email, issued))
    }

    /// Spends the token, which must name the address the account still has.
    pub async fn verify_email(
        &self,
        secret: &str,
        now: UnixMillis,
    ) -> Result<AccountId, AccountError> {
        let token = self
            .redeem_one_time(OneTimeKind::EmailVerify, secret, now)
            .await?;

        // Held so a concurrent change can't be overwritten with the old address.
        let _writing = self.writes.lock().await;
        let row = token_owner(self, token.account_id).await?;
        if row.email.is_none() || row.email != token.detail {
            return Err(AccountError::TokenRejected);
        }

        self.store
            .set_account_email(row.id, row.email.as_deref(), Some(now), stamp(now))
            .await?;
        debug!("account {} verified its email", row.id);

        Ok(row.id)
    }

    /// A token bound to `new_email`, which the frontend mails to that address.
    ///
    /// A password account must confirm its current password first.
    pub async fn issue_email_change(
        &self,
        account: &AccountRow,
        new_email: &str,
        current_password: Option<&str>,
        now: UnixMillis,
    ) -> Result<(String, IssuedToken), AccountError> {
        confirm_password(self, account, current_password, now).await?;

        let email = Email::parse(new_email)?;
        refuse_if_taken(self, account.id, email.as_str()).await?;

        let issued = self
            .issue_one_time(account.id, OneTimeKind::EmailChange, email.as_str(), now)
            .await?;

        Ok((email.as_str().to_owned(), issued))
    }

    /// Spends the token and moves the account to its address, verified.
    pub async fn change_email(
        &self,
        secret: &str,
        now: UnixMillis,
    ) -> Result<AccountId, AccountError> {
        let token = self
            .redeem_one_time(OneTimeKind::EmailChange, secret, now)
            .await?;
        let email = token.detail.ok_or(AccountError::TokenRejected)?;

        let _writing = self.writes.lock().await;
        let row = token_owner(self, token.account_id).await?;
        refuse_if_taken(self, row.id, &email).await?;

        let changed = self
            .store
            .set_account_email(row.id, Some(&email), Some(now), stamp(now))
            .await?;
        if !changed {
            return Err(AccountError::TokenRejected);
        }

        // A verify token names the old address, so it must not outlive the change.
        self.store
            .delete_tokens(row.id, TokenKind::EmailVerify)
            .await?;
        debug!("account {} changed its email", row.id);

        Ok(row.id)
    }
}

/// The account a redeemed token belongs to; gone or deleted spends it for nothing.
pub(super) async fn token_owner(
    accounts: &Accounts,
    account: AccountId,
) -> Result<AccountRow, AccountError> {
    match accounts.get(AccountKey::Id(account)).await {
        Ok(row) if row.deleted_at.is_none() => Ok(row),
        Ok(_) | Err(AccountError::UnknownAccount) => Err(AccountError::TokenRejected),
        Err(error) => Err(error),
    }
}

/// A passwordless account has nothing to confirm: its session is the proof.
async fn confirm_password(
    accounts: &Accounts,
    account: &AccountRow,
    current: Option<&str>,
    now: UnixMillis,
) -> Result<(), AccountError> {
    if account.password_hash.is_empty() {
        return Ok(());
    }

    let current = current.ok_or(AccountError::CurrentPasswordWrong)?;
    let key = LimitKey::Account(account.id);
    let reserved = accounts
        .limiter
        .reserve(key, now)
        .map_err(|retry_after_secs| {
            throttled(format_args!("to account {}", account.id), retry_after_secs)
        })?;

    let current = Zeroizing::new(current.to_owned());
    if !verify(current, account.password_hash.clone()).await? {
        reserved.keep();
        return Err(AccountError::CurrentPasswordWrong);
    }

    accounts.limiter.clear(key);

    Ok(())
}

/// `find` reads an `@` name from either column, so another account's username counts too.
async fn refuse_if_taken(
    accounts: &Accounts,
    account: AccountId,
    email: &str,
) -> Result<(), AccountError> {
    let by_email = accounts.store.account_by_email(email).await?;
    let by_username = accounts.store.account_by_username(email).await?;
    let held_by_another = [by_email, by_username]
        .into_iter()
        .flatten()
        .any(|row| row.id != account);
    if held_by_another {
        return Err(AccountError::EmailTaken);
    }

    Ok(())
}
