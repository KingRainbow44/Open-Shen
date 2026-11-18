//! Account standing from sdk: the ban check at login and the ban and delete kicks.

use std::time::Duration;

use open_shen_transport::Context;
use open_shen_transport::catalogue::sdk;
use open_shen_transport::proto::get_account_req::Key;
use open_shen_transport::proto::{
    AccountChange, AccountChangedNotify, AccountInfo, GetAccountReq, GetAccountRsp,
};
use open_shen_types::{AccountId, CloseReason, Retcode, UnixMillis};
use tracing::{debug, warn};

use super::node::kick;
use crate::runtime::RuntimeEnv;

pub(super) const ACCOUNT_TIMEOUT: Duration = Duration::from_secs(5);

/// What sdk's `account.get` answers, with no account, for an account it refuses.
const SDK_REFUSALS: [Retcode; 2] = [Retcode::ACCOUNT_NOT_EXIST, Retcode::ACCOUNT_FREEZE];

/// sdk's own retcode for refusing `account`; `None` logs in, also when sdk cannot say.
pub(super) async fn check(env: &RuntimeEnv, account: AccountId) -> Option<Retcode> {
    let request = GetAccountReq {
        key: Some(Key::AccountId(account.0)),
        ..GetAccountReq::default()
    };
    let broker = &env.broker;
    let route = broker.route(&sdk::ACCOUNT_GET);
    let context = Context::new_trace();
    let reply = broker.request_with_timeout(&route, &request, &context, ACCOUNT_TIMEOUT);
    match reply.await {
        Ok(GetAccountRsp {
            retcode,
            account: Some(info),
            ..
        }) if retcode == Retcode::SUCC.0 => refusal(&info, env.clock.now()),
        Ok(rsp) if SDK_REFUSALS.contains(&Retcode(rsp.retcode)) => Some(Retcode(rsp.retcode)),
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

/// A ban or delete kicks every login attempt and present player of the account.
pub(super) fn on_account_changed(env: &RuntimeEnv, change: AccountChangedNotify) {
    if let Some(account) = closed_account(&change) {
        kick_account(env, account);
    }
}

/// Kicks every login attempt and present player of `account` with `ServerKick`.
pub(super) fn kick_account(env: &RuntimeEnv, account: AccountId) {
    let uids = env.login.uids_of(account);
    debug!("account {account} closed, kicking {} players", uids.len());
    for uid in uids {
        kick(env, uid, CloseReason::ServerKick);
    }
}

/// The account a `BANNED` or `DELETED` change closes.
fn closed_account(change: &AccountChangedNotify) -> Option<AccountId> {
    let closes = [AccountChange::BANNED, AccountChange::DELETED].contains(&change.change);
    let account = change.account.as_ref()?;
    closes.then_some(AccountId(account.account_id))
}

#[cfg(test)]
mod tests {
    use open_shen_transport::proto::LoadPlayerRsp;
    use open_shen_types::Uid;

    use super::*;
    use crate::config::LoginSaveConfig;
    use crate::runtime::testing::{Harness, login_registry, until};

    const NOW: UnixMillis = UnixMillis(1_000_000);

    fn account(banned_until_ms: u64, deleted_at_ms: u64) -> AccountInfo {
        AccountInfo {
            account_id: 10001,
            banned_until_ms,
            deleted_at_ms,
            ..AccountInfo::default()
        }
    }

    fn change(account_id: u32, change: AccountChange) -> AccountChangedNotify {
        AccountChangedNotify {
            account: Some(AccountInfo {
                account_id,
                ..AccountInfo::default()
            }),
            change,
            ..AccountChangedNotify::default()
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

    #[test]
    fn only_bans_and_deletes_close_an_account() {
        let closed = |kind| closed_account(&change(7, kind));
        assert_eq!(closed(AccountChange::BANNED), Some(AccountId(7)));
        assert_eq!(closed(AccountChange::DELETED), Some(AccountId(7)));
        assert_eq!(closed(AccountChange::PERMISSIONS), None);
        assert_eq!(closed(AccountChange::NONE), None);
        let unnamed = AccountChangedNotify {
            change: AccountChange::BANNED,
            ..AccountChangedNotify::default()
        };
        assert_eq!(closed_account(&unnamed), None);
    }

    #[tokio::test(start_paused = true)]
    async fn an_account_ban_notify_kicks_every_online_uid_of_the_account() {
        let mut harness = Harness::new(login_registry(), LoginSaveConfig::default()).await;
        harness.log_in_new(7, 10001).await;
        harness.log_in_new(8, 10002).await;
        on_account_changed(&harness.env, change(10001, AccountChange::BANNED));
        assert_eq!(harness.gate.closed(7).await, CloseReason::ServerKick);
        until(|| harness.env.login.locator.get(Uid(10001)).is_none()).await;
        assert!(harness.env.login.locator.get(Uid(10002)).is_some());
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn an_account_ban_notify_cancels_a_login_in_progress() {
        let mut harness = Harness::new(login_registry(), LoginSaveConfig::default()).await;
        harness.gate.open_login(7, 10001, 7);
        until(|| harness.env.sessions.route(harness.gate.key(7)).is_some()).await;
        on_account_changed(&harness.env, change(10001, AccountChange::DELETED));
        assert_eq!(harness.gate.closed(7).await, CloseReason::ServerKick);
        let abort = harness.node.next_abort().await;
        assert_eq!((abort.uid, abort.login_epoch), (10001, 7));
    }

    #[tokio::test(start_paused = true)]
    async fn an_account_ban_notify_makes_a_committed_login_leave_as_it_enters() {
        let mut harness = Harness::new(login_registry(), LoginSaveConfig::default()).await;
        harness.start_login(7, 10001);
        harness.node.commit().await;
        let load = harness.dbgate.next_load().await;
        on_account_changed(&harness.env, change(10001, AccountChange::BANNED));
        load.reply(&LoadPlayerRsp::default()).await.unwrap();
        assert_eq!(harness.gate.closed(7).await, CloseReason::ServerKick);
        until(|| harness.env.login.locator.get(Uid(10001)).is_none()).await;
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_permissions_change_kicks_no_one() {
        let mut harness = Harness::new(login_registry(), LoginSaveConfig::default()).await;
        harness.log_in_new(7, 10001).await;
        on_account_changed(&harness.env, change(10001, AccountChange::PERMISSIONS));
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert!(harness.env.login.locator.get(Uid(10001)).is_some());
        assert!(harness.env.sessions.route(harness.gate.key(7)).is_some());
        harness.shutdown().await;
    }
}
