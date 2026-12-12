//! Account delete and reactivate from the website.

use std::net::IpAddr;

use open_shen_data::{AccountRow, TokenKind};
use open_shen_types::UnixMillis;
use tracing::info;
use zeroize::Zeroizing;

use super::{AccountError, Accounts, IssuedToken};

impl Accounts {
    /// A password account must confirm with `current_password`; a passwordless one needn't.
    pub async fn delete_web(
        &self,
        account: &AccountRow,
        current_password: Option<&str>,
        client: IpAddr,
        now: UnixMillis,
    ) -> Result<AccountRow, AccountError> {
        if !account.password_hash.is_empty() {
            let current = current_password.ok_or(AccountError::CurrentPasswordWrong)?;
            let address = self.reserve_address(client, now)?;
            let current = Zeroizing::new(current.to_owned());
            self.check_password(account, current, address, now)
                .await
                .map_err(|error| match error {
                    AccountError::WrongPassword => AccountError::CurrentPasswordWrong,
                    other => other,
                })?;
        }

        let row = self.delete(account.id, now).await?;
        info!("account {} asked for its deletion", row.id);

        Ok(row)
    }

    /// Signs in by password, first cancelling a pending delete.
    ///
    /// Past the grace the account is `UnknownAccount`, like one that never existed.
    pub async fn reactivate_web(
        &self,
        identifier: &str,
        password: &str,
        client: IpAddr,
        now: UnixMillis,
    ) -> Result<(AccountRow, IssuedToken), AccountError> {
        let address = self.reserve_address(client, now)?;
        let password = Zeroizing::new(password.to_owned());
        let Some(checked) = self.find(identifier).await? else {
            return Err(self
                .refuse_unknown(identifier, password, address, now)
                .await);
        };

        self.check_password(&checked, password, address, now)
            .await?;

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
