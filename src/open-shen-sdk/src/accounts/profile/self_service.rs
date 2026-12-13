//! Account rename, delete and reactivate from the website.

use std::net::IpAddr;

use open_shen_data::{AccountRow, TokenKind};
use open_shen_types::{AccountId, UnixMillis};
use tracing::info;
use zeroize::Zeroizing;

use crate::accounts::{AccountError, Accounts, IssuedToken, Username};

impl Accounts {
    /// Gives the account a new name and marks it chosen.
    ///
    /// Sessions stay signed in: they name the account by id.
    pub async fn rename(
        &self,
        account: AccountId,
        username: &Username,
        now: UnixMillis,
    ) -> Result<AccountRow, AccountError> {
        let row = self
            .store
            .set_account_username(account, username.as_str(), now)
            .await?
            .ok_or(AccountError::UnknownAccount)?;
        info!("account {} changed its username", row.id);

        Ok(row)
    }

    /// A password account must confirm with `current_password`; a passwordless one needn't.
    pub async fn delete_web(
        &self,
        account: &AccountRow,
        current_password: Option<&str>,
        now: UnixMillis,
    ) -> Result<AccountRow, AccountError> {
        self.check_current_password(account, current_password, now)
            .await?;

        let row = self.delete(account.id, now).await?;
        info!("account {} asked for its deletion", row.id);

        Ok(row)
    }

    /// The account `identifier` names once its password checks, pending delete or not.
    ///
    /// Past the grace the account is `UnknownAccount`, like one that never existed.
    pub async fn check_web_password(
        &self,
        identifier: &str,
        password: &str,
        client: IpAddr,
        now: UnixMillis,
    ) -> Result<AccountRow, AccountError> {
        let address = self.reserve_address(client, now)?;
        let password = Zeroizing::new(password.to_owned());
        let Some(checked) = self.find(identifier).await? else {
            return Err(self
                .refuse_unknown(identifier, password, address, now)
                .await);
        };

        self.check_password(&checked, password, address, now)
            .await?;

        Ok(checked)
    }

    /// Signs in an account `check_web_password` passed, first cancelling a pending delete.
    pub async fn reactivate_web(
        &self,
        checked: AccountRow,
        now: UnixMillis,
    ) -> Result<(AccountRow, IssuedToken), AccountError> {
        let mut account = checked.clone();
        if account.deleted_at.is_some() {
            account = self.reactivate(account.id, now).await?;
            info!("account {} reactivated from the website", account.id);
        }

        let ttl = self.ttl.web_session;
        let session = self
            .issue_for_password(&checked, TokenKind::WebSession, ttl, now)
            .await?;

        Ok((account, session))
    }
}
