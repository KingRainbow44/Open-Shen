//! Account standing from sdk: the ban check at login.

use std::time::Duration;

use open_shen_transport::catalogue::sdk;
use open_shen_transport::proto::get_account_req::Key;
use open_shen_transport::proto::{AccountInfo, GetAccountReq};
use open_shen_transport::{Broker, Context};
use open_shen_types::{AccountId, Retcode, UnixMillis};
use tracing::warn;

pub(super) const ACCOUNT_TIMEOUT: Duration = Duration::from_secs(5);

/// sdk's account, or `None` when sdk cannot say; the login then goes on unchecked.
pub(super) async fn fetch(broker: &Broker, account: AccountId) -> Option<AccountInfo> {
    let request = GetAccountReq {
        key: Some(Key::AccountId(account.0)),
        ..GetAccountReq::default()
    };
    let route = broker.route(&sdk::ACCOUNT_GET);
    let context = Context::new_trace();
    let reply = broker.request_with_timeout(&route, &request, &context, ACCOUNT_TIMEOUT);
    match reply.await {
        Ok(rsp) if rsp.retcode == Retcode::SUCC.0 && rsp.account.is_some() => rsp.account,
        Ok(rsp) => {
            warn!(
                "sdk answered {} for account {account}, login goes on unchecked",
                rsp.retcode
            );
            None
        }
        Err(error) => {
            warn!("account {account} not checked with sdk, login goes on: {error}");
            None
        }
    }
}

/// sdk's own retcodes: `ACCOUNT_FREEZE` while banned, `ACCOUNT_NOT_EXIST` once deleted.
pub(super) fn refusal(account: &AccountInfo, now: UnixMillis) -> Option<Retcode> {
    if account.deleted_at_ms != 0 {
        return Some(Retcode::ACCOUNT_NOT_EXIST);
    }
    (account.banned_until_ms > now.0).then_some(Retcode::ACCOUNT_FREEZE)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: UnixMillis = UnixMillis(1_000_000);

    fn account(banned_until_ms: u64, deleted_at_ms: u64) -> AccountInfo {
        AccountInfo {
            account_id: 10001,
            banned_until_ms,
            deleted_at_ms,
            ..AccountInfo::default()
        }
    }

    #[test]
    fn an_account_in_good_standing_is_not_refused() {
        assert_eq!(refusal(&account(0, 0), NOW), None);
    }

    #[test]
    fn an_active_ban_is_refused_with_account_freeze() {
        let banned = Some(Retcode::ACCOUNT_FREEZE);
        assert_eq!(refusal(&account(NOW.0 + 1, 0), NOW), banned);
        assert_eq!(refusal(&account(u64::MAX, 0), NOW), banned);
    }

    #[test]
    fn a_ban_that_ended_is_not_refused() {
        assert_eq!(refusal(&account(NOW.0, 0), NOW), None);
    }

    #[test]
    fn a_deleted_account_is_refused_with_account_not_exist() {
        let deleted = Some(Retcode::ACCOUNT_NOT_EXIST);
        assert_eq!(refusal(&account(0, 5), NOW), deleted);
        assert_eq!(refusal(&account(u64::MAX, 5), NOW), deleted);
    }
}
