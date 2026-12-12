//! Website sign-in by password and registration.

use std::net::IpAddr;

use open_shen_data::{AccountRow, TokenKind};
use open_shen_types::UnixMillis;
use tracing::debug;
use zeroize::Zeroizing;

use super::{
    AccountError, Accounts, CreateAccount, IssuedToken, LimitKey, NewAccountSource, throttled,
};

impl Accounts {
    /// Creates a password account the way the built-in page does and signs it in.
    pub async fn register_web(
        &self,
        new: CreateAccount<'_>,
        now: UnixMillis,
    ) -> Result<(AccountRow, IssuedToken), AccountError> {
        if self.require_email_verification && new.email.is_none() {
            return Err(AccountError::EmailRequired);
        }

        let account = self
            .create(new, NewAccountSource::Registration, now)
            .await?;
        let session = self.issue_web_session(account.id, now).await?;

        Ok((account, session))
    }

    /// Signs in by plain password and never auto-creates.
    ///
    /// The session is `None` for a deleted account, said only after the right password.
    pub async fn login_web(
        &self,
        identifier: &str,
        password: &str,
        client: IpAddr,
        now: UnixMillis,
    ) -> Result<(AccountRow, Option<IssuedToken>), AccountError> {
        let address = self
            .limiter
            .reserve(LimitKey::Address(client), now)
            .map_err(|retry_after_secs| {
                throttled(format_args!("from {client}"), retry_after_secs)
            })?;

        let password = Zeroizing::new(password.to_owned());
        let Some(account) = self.find(identifier).await? else {
            return Err(self
                .refuse_unknown(identifier, password, address, now)
                .await);
        };

        self.check_password(&account, password, address, now)
            .await?;
        if account.deleted_at.is_some() {
            return Ok((account, None));
        }

        let ttl = self.ttl.web_session;
        let session = self
            .issue_for_password(&account, TokenKind::WebSession, ttl, now)
            .await?;
        debug!("account {} signed in to the website", account.id);

        Ok((account, Some(session)))
    }
}
