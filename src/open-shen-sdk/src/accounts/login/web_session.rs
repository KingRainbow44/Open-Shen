use open_shen_data::{AccountRow, TokenKind};
use open_shen_types::{AccountId, UnixMillis};

use crate::accounts::{
    AccountError, AccountKey, Accounts, IssuedToken, TokenSecret, check_not_deleted,
};

impl Accounts {
    /// A website sign-in, apart from the game's session and combo tokens.
    pub async fn issue_web_session(
        &self,
        account: AccountId,
        now: UnixMillis,
    ) -> Result<IssuedToken, AccountError> {
        self.issue(account, TokenKind::WebSession, self.ttl.web_session, now)
            .await
    }

    /// The live web session's account.
    ///
    /// A banned account keeps its session, as in the game login.
    pub async fn web_session(
        &self,
        secret: &str,
        now: UnixMillis,
    ) -> Result<AccountRow, AccountError> {
        let token = self.live_token(TokenKind::WebSession, secret, now).await?;
        let row = self.get(AccountKey::Id(token.account_id)).await?;
        check_not_deleted(&row)?;

        Ok(row)
    }

    /// Ends one web session; an unknown one is already ended.
    pub async fn end_web_session(&self, secret: &TokenSecret) -> Result<(), AccountError> {
        let hash = secret.hash();
        self.store
            .take_token(TokenKind::WebSession, hash.as_str())
            .await?;

        Ok(())
    }

    /// Ends every web session of the account.
    pub async fn end_web_sessions(&self, account: AccountId) -> Result<u64, AccountError> {
        Ok(self
            .store
            .delete_tokens(account, TokenKind::WebSession)
            .await?)
    }
}
