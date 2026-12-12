use std::net::IpAddr;
use std::time::Duration;

use open_shen_data::{AccountRow, TokenKind};
use open_shen_types::{AccountId, UnixMillis};
use tracing::debug;

use super::{
    AccountError, AccountKey, Accounts, Created, IssuedToken, Login, TokenSecret, check_not_deleted,
};

pub const GAME_LOGIN_TTL: Duration = Duration::from_secs(120);

impl Accounts {
    /// A single-use ticket the website passes to the client's loopback callback.
    pub async fn issue_game_login(
        &self,
        account: &AccountRow,
        now: UnixMillis,
    ) -> Result<IssuedToken, AccountError> {
        self.check_email_verified(account)?;

        self.issue(account.id, TokenKind::GameLogin, GAME_LOGIN_TTL, now)
            .await
    }

    /// Spends the ticket and signs in its account as a password login would.
    ///
    /// A refused ticket counts as a failed login from the address.
    pub async fn login_ticket(
        &self,
        ticket: &str,
        client: IpAddr,
        now: UnixMillis,
    ) -> Result<Login, AccountError> {
        let address = self.reserve_address(client, now)?;

        let Some(owner) = self.take_game_login(ticket, now).await? else {
            address.keep();
            debug!("refused a game login ticket");
            return Err(AccountError::TokenRejected);
        };

        let account = self.get(AccountKey::Id(owner)).await?;
        check_not_deleted(&account)?;
        self.check_email_verified(&account)?;
        let session = self
            .issue(account.id, TokenKind::Session, self.ttl.session, now)
            .await?;

        debug!("account {} logged in with a game login ticket", account.id);

        Ok(Login { account, session, created: Created::Existing })
    }

    /// The ticket's account, `None` for one unknown, used or expired.
    async fn take_game_login(
        &self,
        ticket: &str,
        now: UnixMillis,
    ) -> Result<Option<AccountId>, AccountError> {
        let Some(secret) = TokenSecret::parse(ticket) else {
            return Ok(None);
        };

        let hash = secret.hash();
        let token = self
            .store
            .take_token(TokenKind::GameLogin, hash.as_str())
            .await?;

        Ok(token
            .filter(|token| token.expires_at > now)
            .map(|token| token.account_id))
    }
}
