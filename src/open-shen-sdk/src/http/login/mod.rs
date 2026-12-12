pub mod granter;
pub mod passport;
pub mod shield;

use std::net::IpAddr;

use crate::accounts::AccountError;
use crate::http::SdkState;

/// Asks `account.register` for the name a password login would auto-create.
#[cfg(feature = "plugins")]
async fn admit(state: &SdkState, name: String, client: IpAddr) -> Result<(), AccountError> {
    match crate::plugin::register_denied(&state.plugins, &name, client).await {
        Some(reason) => Err(AccountError::PluginRefused(reason)),
        None => Ok(()),
    }
}

#[cfg(not(feature = "plugins"))]
async fn admit(_state: &SdkState, _name: String, _client: IpAddr) -> Result<(), AccountError> {
    Ok(())
}
