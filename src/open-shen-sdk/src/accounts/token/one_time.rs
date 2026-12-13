use std::time::Duration;

use open_shen_data::{TokenKind, TokenRow};
use open_shen_types::{AccountId, UnixMillis};

use crate::accounts::{AccountError, Accounts, IssuedToken, TokenSecret};

/// A single-use token the frontend mails to the player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OneTimeKind {
    PasswordReset,
    EmailVerify,
    EmailChange,
}

impl OneTimeKind {
    const fn token_kind(self) -> TokenKind {
        match self {
            Self::PasswordReset => TokenKind::PasswordReset,
            Self::EmailVerify => TokenKind::EmailVerify,
            Self::EmailChange => TokenKind::EmailChange,
        }
    }
}

impl Accounts {
    /// Replaces the account's earlier token of this kind.
    ///
    /// `email` is the address the token is bound to, checked again on redeem.
    pub async fn issue_one_time(
        &self,
        account: AccountId,
        kind: OneTimeKind,
        email: &str,
        now: UnixMillis,
    ) -> Result<IssuedToken, AccountError> {
        // Held so two issues racing can't both delete before either inserts.
        let _writing = self.writes.lock().await;
        self.store.delete_tokens(account, kind.token_kind()).await?;

        let secret = TokenSecret::generate();
        let expires_at = now.saturating_add(self.one_time_ttl(kind));
        let token = TokenRow {
            token_key: secret.hash().as_str().to_owned(),
            account_id: account,
            kind: kind.token_kind(),
            created_at: now,
            expires_at,
            detail: Some(email.to_owned()),
        };

        self.insert_token(&token, now).await?;

        Ok(IssuedToken { secret, expires_at })
    }

    /// Spends the token, even an expired one, so a token never works twice.
    pub async fn redeem_one_time(
        &self,
        kind: OneTimeKind,
        secret: &str,
        now: UnixMillis,
    ) -> Result<TokenRow, AccountError> {
        let secret = TokenSecret::parse(secret).ok_or(AccountError::TokenRejected)?;
        let hash = secret.hash();
        let token = self
            .store
            .take_token(kind.token_kind(), hash.as_str())
            .await?;

        token
            .filter(|token| token.expires_at > now)
            .ok_or(AccountError::TokenRejected)
    }

    fn one_time_ttl(&self, kind: OneTimeKind) -> Duration {
        match kind {
            OneTimeKind::PasswordReset => self.ttl.password_reset,
            OneTimeKind::EmailVerify => self.ttl.email_verify,
            OneTimeKind::EmailChange => self.ttl.email_change,
        }
    }
}
