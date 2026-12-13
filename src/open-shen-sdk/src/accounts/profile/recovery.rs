use open_shen_data::{AccountRow, TokenKind};
use open_shen_types::{AccountId, UnixMillis};
use tracing::{debug, info};
use zeroize::Zeroizing;

use super::email::token_owner;
use crate::accounts::{
    AccountError, Accounts, Email, IssuedToken, LimitKey, OneTimeKind, hash, stamp, throttled,
    verify,
};

/// A new password signs out whoever held one of these and cancels what they queued.
const ENDED_BY_A_NEW_PASSWORD: [TokenKind; 8] = [
    TokenKind::WebSession,
    TokenKind::Session,
    TokenKind::Combo,
    TokenKind::Authkey,
    TokenKind::PasswordReset,
    TokenKind::EmailChange,
    TokenKind::GameLogin,
    TokenKind::Operator,
];

impl Accounts {
    /// Asks a password account for its current password, through the account's login limit.
    ///
    /// A passwordless account passes without one.
    pub(crate) async fn check_current_password(
        &self,
        account: &AccountRow,
        current: Option<&str>,
        now: UnixMillis,
    ) -> Result<(), AccountError> {
        if account.password_hash.is_empty() {
            return Ok(());
        }

        let current = current.ok_or(AccountError::CurrentPasswordWrong)?;
        let key = LimitKey::Account(account.id);
        let target = format!("to account {}", account.id);
        let reserved = self
            .limiter
            .reserve(key, now)
            .map_err(|retry_after_secs| throttled(&target, retry_after_secs))?;

        let current = Zeroizing::new(current.to_owned());
        if !verify(current, account.password_hash.clone()).await? {
            reserved
                .keep()
                .await
                .map_err(|retry_after_secs| throttled(&target, retry_after_secs))?;
            debug!("wrong current password for account {}", account.id);
            return Err(AccountError::CurrentPasswordWrong);
        }

        reserved
            .clear()
            .await
            .map_err(|retry_after_secs| throttled(&target, retry_after_secs))
    }

    /// Ends every web and game sign-in, then signs this one in again.
    pub async fn change_password(
        &self,
        account: &AccountRow,
        current: Option<&str>,
        new: &str,
        now: UnixMillis,
    ) -> Result<IssuedToken, AccountError> {
        self.check_current_password(account, current, now).await?;
        self.policy.check(new)?;
        let password_hash = hash(Zeroizing::new(new.to_owned())).await?;
        self.replace_password(account.id, &password_hash, now)
            .await?;
        info!("account {} changed its password", account.id);

        self.issue_web_session(account.id, now).await
    }

    /// Looks the account up by its email column only.
    ///
    /// The token is `None` for a deleted account, like `login_web`.
    pub async fn issue_password_reset(
        &self,
        email: &str,
        now: UnixMillis,
    ) -> Result<(AccountRow, Option<IssuedToken>), AccountError> {
        let email = Email::parse(email)?;
        let account = self
            .store
            .account_by_email(email.as_str())
            .await?
            .ok_or(AccountError::UnknownAccount)?;
        if account.deleted_at.is_some() {
            return Ok((account, None));
        }

        let kind = OneTimeKind::PasswordReset;
        let token = self
            .issue_one_time(account.id, kind, email.as_str(), now)
            .await?;

        Ok((account, Some(token)))
    }

    /// Checks the policy and hashes first, so a refused password or a timeout leaves the token.
    ///
    /// A token mailed to an address the account no longer holds is refused.
    pub async fn reset_password(
        &self,
        token: &str,
        new: &str,
        now: UnixMillis,
    ) -> Result<AccountId, AccountError> {
        self.policy.check(new)?;
        self.live_token(TokenKind::PasswordReset, token, now)
            .await?;
        let password_hash = hash(Zeroizing::new(new.to_owned())).await?;
        let token = self
            .redeem_one_time(OneTimeKind::PasswordReset, token, now)
            .await?;

        // Held so a concurrent email change can't be overwritten with the old address.
        let _writing = self.writes.lock().await;
        let account = token_owner(self, token.account_id).await?;
        let email = token
            .detail
            .as_deref()
            .filter(|&bound| account.email.as_deref() == Some(bound))
            .ok_or(AccountError::TokenRejected)?;

        self.replace_password(account.id, &password_hash, now)
            .await
            .map_err(|error| match error {
                AccountError::UnknownAccount => AccountError::TokenRejected,
                other => other,
            })?;

        // The mail reached the player, so the address is proven too.
        if account.email_verified_at.is_none() {
            self.store
                .set_account_email(account.id, Some(email), Some(now), stamp(now))
                .await?;
        }

        self.limiter.clear(LimitKey::Account(account.id));
        info!("account {} reset its password", account.id);

        Ok(account.id)
    }

    async fn replace_password(
        &self,
        account: AccountId,
        password_hash: &str,
        now: UnixMillis,
    ) -> Result<(), AccountError> {
        if !self
            .store
            .set_account_password(account, password_hash, now)
            .await?
        {
            return Err(AccountError::UnknownAccount);
        }

        for kind in ENDED_BY_A_NEW_PASSWORD {
            self.store.delete_tokens(account, kind).await?;
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_bootstrap::ConfigDoc;
    use open_shen_data::Store;

    use super::*;
    use crate::accounts::{AccountKey, CreateAccount, NewAccountSource};

    const EMAIL: &str = "lumine@teyvat.com";

    async fn accounts() -> (Accounts, AccountId) {
        let text = "[sdk]\npassword_transport = \"rsa_or_plain\"\n[sdk.http]\n\
                    listen = \"127.0.0.1:0\"\n[sdk.database]\nurl = \"sqlite::memory:\"\n\
                    [broker]\nkind = \"in_process\"\n";
        let config = crate::load_config(&ConfigDoc::from_parts(text, Vec::new()).unwrap()).unwrap();
        let store = Arc::new(Store::connect(&config.database).await.unwrap());
        let accounts = Accounts::new(store, &config, None);
        let new = CreateAccount {
            username: "lumine",
            email: Some(EMAIL),
            password: "correct horse",
            permissions: None,
        };
        let id = accounts
            .create(new, NewAccountSource::Admin, UnixMillis(1))
            .await
            .unwrap()
            .id;

        (accounts, id)
    }

    #[tokio::test]
    async fn a_sign_in_checked_against_a_replaced_password_gets_no_session() {
        let (accounts, id) = accounts().await;
        let now = UnixMillis(1_000_000);
        let checked = accounts.get(AccountKey::Id(id)).await.unwrap();
        let changed =
            accounts.change_password(&checked, Some("correct horse"), "battery staple", now);
        changed.await.unwrap();

        let ttl = accounts.ttl.web_session;
        let issued = accounts.issue_for_password(&checked, TokenKind::WebSession, ttl, now);
        assert!(matches!(issued.await, Err(AccountError::WrongPassword)));
        assert_eq!(accounts.end_web_sessions(id).await.unwrap(), 1);
    }

    #[tokio::test]
    async fn a_reset_token_works_until_its_expiry_and_not_at_it() {
        let (accounts, id) = accounts().await;
        let now = UnixMillis(1_000_000);

        let live = accounts
            .issue_password_reset(EMAIL, now)
            .await
            .unwrap()
            .1
            .unwrap();
        let last_moment = UnixMillis(live.expires_at.0 - 1);
        let reset = accounts.reset_password(live.secret.expose(), "battery staple", last_moment);
        assert_eq!(reset.await.unwrap(), id);

        let late = accounts
            .issue_password_reset(EMAIL, now)
            .await
            .unwrap()
            .1
            .unwrap();
        let reset = accounts.reset_password(late.secret.expose(), "another one", late.expires_at);
        assert!(matches!(reset.await, Err(AccountError::TokenRejected)));
    }
}
