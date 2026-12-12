//! Account standing from sdk: the ban check at login and the ban and delete kicks.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use open_shen_ecs::prelude::PlayerIndex;
use open_shen_transport::Context;
use open_shen_transport::catalogue::sdk;
use open_shen_transport::proto::get_account_req::Key;
use open_shen_transport::proto::{
    AccountChange, AccountChangedNotify, AccountInfo, GetAccountReq, GetAccountRsp, GetAccountsReq,
};
use open_shen_types::{AccountId, CloseReason, PermissionSet, Retcode, Uid, UnixMillis};
use rand::RngExt;
use rand::rngs::StdRng;
use tokio::sync::watch;
use tokio::time::Instant;
use tracing::{Instrument, debug, warn};

use super::Grants;
use super::node::kick;
use crate::runtime::{RuntimeEnv, WorldCx};

pub(super) const ACCOUNT_TIMEOUT: Duration = Duration::from_secs(5);

/// The longest wait before a recheck, which spreads a region's games over sdk.
const RECHECK_JITTER_MS: u64 = 5_000;
/// Waits before asking again for a batch sdk didn't answer, doubling up to the cap.
const RETRY_FIRST_MS: u64 = 500;
const RETRY_CAP_MS: u64 = 30_000;
/// An sdk instance unheard for this long is forgotten; sdk repeats its sequence every 5 s.
const FORGET_SDK_AFTER: Duration = Duration::from_secs(600);

/// What sdk's `account.get` answers, with no account, for an account it refuses.
const SDK_REFUSALS: [Retcode; 2] = [Retcode::ACCOUNT_NOT_EXIST, Retcode::ACCOUNT_FREEZE];

/// Runs one recheck per bump of `triggers`; a bump during a run queues one more.
pub(super) async fn run_rechecks(
    env: RuntimeEnv,
    mut triggers: watch::Receiver<u64>,
    mut rng: StdRng,
) {
    let mut superseded = false;
    loop {
        if !superseded && triggers.changed().await.is_err() {
            return;
        }

        let wait = rng.random_range(0..RECHECK_JITTER_MS);
        tokio::time::sleep(Duration::from_millis(wait)).await;
        // The accounts read below cover every trigger up to here.
        triggers.borrow_and_update();

        let accounts = env.login.accounts();
        debug!("rechecking {} accounts with sdk", accounts.len());
        superseded = recheck(&env, accounts, &mut triggers, &mut rng).await;
    }
}

/// Applies sdk's newer rows in batches, retrying a failed one; true if a newer trigger cut it.
pub(super) async fn recheck(
    env: &RuntimeEnv,
    accounts: Vec<(AccountId, u64)>,
    triggers: &mut watch::Receiver<u64>,
    rng: &mut StdRng,
) -> bool {
    for batch in accounts.chunks(sdk::ACCOUNT_GET_MANY_MAX) {
        let mut ceiling = RETRY_FIRST_MS;
        while !recheck_batch(env, batch).await {
            let wait = Duration::from_millis(rng.random_range(ceiling / 2..=ceiling));
            tokio::select! {
                () = tokio::time::sleep(wait) => {}
                changed = triggers.changed() => return changed.is_ok(),
            }
            ceiling = (ceiling * 2).min(RETRY_CAP_MS);
        }
    }

    false
}

/// False when sdk didn't answer the batch.
async fn recheck_batch(env: &RuntimeEnv, batch: &[(AccountId, u64)]) -> bool {
    let request = GetAccountsReq {
        account_ids: batch.iter().map(|(account, _)| account.0).collect(),
        ..GetAccountsReq::default()
    };

    let route = env.broker.route(&sdk::ACCOUNT_GET_MANY);
    let context = Context::new_trace();
    let reply = env
        .broker
        .request_with_timeout(&route, &request, &context, ACCOUNT_TIMEOUT);

    match reply.await {
        Ok(rsp) if rsp.retcode == Retcode::SUCC.0 => {
            apply_recheck(env, batch, rsp.accounts);
            return true;
        }
        Ok(rsp) => warn!(
            "sdk answered {} to a recheck of {} accounts, retrying",
            rsp.retcode,
            batch.len()
        ),
        Err(error) => warn!(
            "{} accounts not rechecked with sdk, retrying: {error}",
            batch.len()
        ),
    }

    false
}

/// The last change sequence heard from each sdk instance, to spot a notify that never arrived.
#[derive(Default)]
pub(super) struct SdkSequences(HashMap<u64, (u64, Instant)>);

impl SdkSequences {
    /// True when `notify` shows its sdk sent a change this game never received.
    pub(super) fn missed(&mut self, notify: &AccountChangedNotify, now: Instant) -> bool {
        // An sdk older than the sequence sends no instance.
        if notify.sdk_instance == 0 {
            return false;
        }

        if !self.0.contains_key(&notify.sdk_instance) {
            self.0
                .retain(|_, (_, heard)| now.duration_since(*heard) < FORGET_SDK_AFTER);
        }

        // A change is numbered itself; a bare repeat carries the last number sent.
        let sent_before = match notify.account {
            Some(_) => notify.sequence.saturating_sub(1),
            None => notify.sequence,
        };
        let (last, heard) = self.0.entry(notify.sdk_instance).or_insert((0, now));
        let missed = sent_before > *last;
        *last = (*last).max(notify.sequence);
        *heard = now;

        missed
    }
}

/// An account sdk leaves out no longer exists and is kicked.
fn apply_recheck(env: &RuntimeEnv, batch: &[(AccountId, u64)], answered: Vec<AccountInfo>) {
    let mut answered: HashMap<u32, AccountInfo> = answered
        .into_iter()
        .map(|info| (info.account_id, info))
        .collect();

    for &(account, held) in batch {
        let Some(info) = answered.remove(&account.0) else {
            kick_account(env, account);
            continue;
        };

        if info.updated_at_ms > held {
            // `PERMISSIONS` replaces the set, and a banned or deleted row still kicks.
            let change = AccountChangedNotify {
                account: Some(info),
                change: AccountChange::PERMISSIONS,
                ..AccountChangedNotify::default()
            };
            on_account_changed(env, change);
        }
    }
}

/// sdk's own retcode for refusing `account`, else its permissions (none when sdk cannot say).
pub(super) async fn check(
    env: &RuntimeEnv,
    account: AccountId,
    context: &Context,
    updated_at: &AtomicU64,
) -> Result<PermissionSet, Retcode> {
    let request = GetAccountReq {
        key: Some(Key::AccountId(account.0)),
        ..GetAccountReq::default()
    };

    let broker = &env.broker;
    let route = broker.route(&sdk::ACCOUNT_GET);
    let reply = broker.request_with_timeout(&route, &request, context, ACCOUNT_TIMEOUT);

    match reply.await {
        Ok(GetAccountRsp { retcode, account: Some(info), .. }) if retcode == Retcode::SUCC.0 => {
            updated_at.fetch_max(info.updated_at_ms, Ordering::Relaxed);
            match refusal(&info, env.clock.real_now()) {
                Some(refused) => Err(refused),
                None => Ok(permissions(&info)),
            }
        }
        Ok(rsp) if SDK_REFUSALS.contains(&Retcode(rsp.retcode)) => Err(Retcode(rsp.retcode)),
        Ok(rsp) => {
            warn!(
                "sdk answered {} for account {account}, login goes on unchecked",
                rsp.retcode
            );
            Ok(PermissionSet::empty())
        }
        Err(error) => {
            warn!("account {account} not checked with sdk, login goes on: {error}");
            Ok(PermissionSet::empty())
        }
    }
}

/// An unparsable set grants nothing, and as sdk validates every write this is a corrupt row.
fn permissions(account: &AccountInfo) -> PermissionSet {
    PermissionSet::parse(&account.permissions).unwrap_or_else(|error| {
        warn!(
            "account {} has an unreadable permission set, granting none: {error}",
            account.account_id
        );
        PermissionSet::empty()
    })
}

/// sdk's own retcodes: `ACCOUNT_FREEZE` while banned, `ACCOUNT_NOT_EXIST` once deleted.
pub(super) fn refusal(account: &AccountInfo, now: UnixMillis) -> Option<Retcode> {
    if account.deleted_at_ms != 0 {
        return Some(Retcode::ACCOUNT_NOT_EXIST);
    }
    (account.banned_until_ms > now.0).then_some(Retcode::ACCOUNT_FREEZE)
}

/// What the client is answered for sdk's refusal, the same codes the gate answers.
pub(super) fn client_retcode(sdk: Retcode) -> Retcode {
    match sdk {
        Retcode::ACCOUNT_FREEZE => Retcode::BLACK_UID,
        _ => Retcode::ACCOUNT_VEIRFY_ERROR,
    }
}

/// A ban or delete, or a change whose row is either, kicks.
///
/// A permissions change replaces the set.
pub(super) fn on_account_changed(env: &RuntimeEnv, change: AccountChangedNotify) {
    let updated_at = change.account.as_ref().map(|info| info.updated_at_ms);
    // An sdk older than the stamp sends 0, so its notify is applied unchecked.
    let updated_at = updated_at.filter(|&stamp| stamp != 0);

    if let Some(account) = closed_account(&change, env.clock.real_now()) {
        kick_players(env, account, env.login.uids_of(account, updated_at));
    }

    if change.change == AccountChange::PERMISSIONS
        && let Some(info) = &change.account
    {
        let account = AccountId(info.account_id);
        let set = permissions(info);
        let updated = env.login.set_permissions(account, &set, updated_at);
        debug!(
            "account {account} permissions changed for {} online players",
            updated.len()
        );
        for uid in updated {
            refresh_grants(env, uid);
        }
    }
}

/// Copies `uid`'s locator permissions into its world's `Grants`.
///
/// Reads the locator when it runs, so out-of-order refreshes end on the newest set.
fn refresh_grants(env: &RuntimeEnv, uid: Uid) {
    let Some(world) = env.login.locator.world_of(uid) else {
        return;
    };

    let refresh = move |cx: &mut WorldCx<'_>| {
        let player = cx.world.resource::<PlayerIndex>().get(uid);
        let online = cx.env().login.locator.get(uid);
        if let (Some(player), Some(online)) = (player, online) {
            cx.world
                .entity_mut(player)
                .insert(Grants(online.permissions));
        }
    };

    let refreshing = async move {
        if let Err(error) = world.run(refresh).await {
            debug!("permissions of {} not copied to its world: {error}", uid.0);
        }
    };

    env.login.spawn(refreshing.in_current_span());
}

/// Kicks every login attempt and present player of `account` with `ServerKick`.
pub(super) fn kick_account(env: &RuntimeEnv, account: AccountId) {
    kick_players(env, account, env.login.uids_of(account, None));
}

fn kick_players(env: &RuntimeEnv, account: AccountId, uids: Vec<Uid>) {
    debug!("account {account} closed, kicking {} players", uids.len());
    for uid in uids {
        kick(env, uid, CloseReason::ServerKick);
    }
}

/// The account a `BANNED` or `DELETED` closes, or any change whose row sdk would refuse.
fn closed_account(change: &AccountChangedNotify, now: UnixMillis) -> Option<AccountId> {
    let account = change.account.as_ref()?;
    let closes = [AccountChange::BANNED, AccountChange::DELETED].contains(&change.change)
        || refusal(account, now).is_some();

    closes.then_some(AccountId(account.account_id))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use open_shen_transport::proto::{
        CommitOutcome, GetAccountsRsp, LoadPlayerRsp, LoginCommitRsp,
    };
    use rand::SeedableRng;
    use tokio_util::sync::CancellationToken;

    use super::*;
    use crate::config::LoginSaveConfig;
    use crate::login::node::start_presence_with;
    use crate::login::start_presence;
    use crate::runtime::testing::{Harness, Sdk, Sent, login_registry, until, within};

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
            account: Some(AccountInfo { account_id, ..AccountInfo::default() }),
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
    fn a_ban_answers_black_uid_and_a_delete_account_verify_error() {
        let answers = [
            (Retcode::ACCOUNT_FREEZE, Retcode::BLACK_UID),
            (Retcode::ACCOUNT_NOT_EXIST, Retcode::ACCOUNT_VEIRFY_ERROR),
        ];
        for (sdk, client) in answers {
            assert_eq!(client_retcode(sdk), client, "{sdk:?}");
        }
    }

    #[test]
    fn only_bans_and_deletes_close_an_account() {
        let closed = |kind| closed_account(&change(7, kind), NOW);
        assert_eq!(closed(AccountChange::BANNED), Some(AccountId(7)));
        assert_eq!(closed(AccountChange::DELETED), Some(AccountId(7)));
        assert_eq!(closed(AccountChange::PERMISSIONS), None);
        assert_eq!(closed(AccountChange::NONE), None);
        let unnamed = AccountChangedNotify {
            change: AccountChange::BANNED,
            ..AccountChangedNotify::default()
        };

        assert_eq!(closed_account(&unnamed, NOW), None);
    }

    /// Logs in a new player `uid` of `account` with sdk showing it in good standing.
    async fn log_in(harness: &mut Harness, sdk: &mut Sdk, session: u32, uid: u32, account: u32) {
        harness.start_account_login(session, uid, account);
        sdk.answer(good_standing(account)).await;
        harness.node.commit().await;
        harness.answer_load(None, 0).await;
        assert_eq!(harness.gate.login_rsp(session).await.0.retcode, 0);
    }

    fn good_standing(account_id: u32) -> AccountInfo {
        AccountInfo { account_id, ..AccountInfo::default() }
    }

    async fn harness() -> Harness {
        Harness::new(login_registry(), LoginSaveConfig::default()).await
    }

    fn held(harness: &Harness, uid: u32) -> PermissionSet {
        harness.env.login.locator.get(Uid(uid)).unwrap().permissions
    }

    #[tokio::test(start_paused = true)]
    async fn a_login_holds_the_permissions_sdk_answered() {
        let mut harness = harness().await;
        let mut sdk = harness.sdk().await;
        harness.start_account_login(7, 10001, 500);
        let granted = AccountInfo {
            permissions: "command.*,-command.give.others".to_owned(),
            ..good_standing(500)
        };

        sdk.answer(granted).await;
        harness.node.commit().await;
        harness.answer_load(None, 0).await;
        assert_eq!(harness.gate.login_rsp(7).await.0.retcode, 0);

        let expected = PermissionSet::parse("command.*,-command.give.others").unwrap();
        assert_eq!(held(&harness, 10001), expected);
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_permissions_notify_while_a_login_loads_reaches_its_entry() {
        let mut harness = harness().await;
        let mut sdk = harness.sdk().await;
        harness.start_account_login(7, 10001, 500);
        sdk.answer(good_standing(500)).await;
        harness.node.commit().await;
        let mut granted = change(500, AccountChange::PERMISSIONS);
        granted.account.as_mut().unwrap().permissions = "command.give".to_owned();

        on_account_changed(&harness.env, granted);
        harness.answer_load(None, 0).await;

        assert_eq!(harness.gate.login_rsp(7).await.0.retcode, 0);
        let give = PermissionSet::parse("command.give").unwrap();
        assert_eq!(held(&harness, 10001), give);
        assert_eq!(world_grants(&harness, 10001).await, Some(give));
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_permissions_notify_replaces_the_set_of_every_online_uid_of_the_account() {
        let mut harness = harness().await;
        let mut sdk = harness.sdk().await;
        log_in(&mut harness, &mut sdk, 7, 10001, 500).await;
        log_in(&mut harness, &mut sdk, 8, 10002, 500).await;
        log_in(&mut harness, &mut sdk, 9, 10003, 501).await;
        let mut granted = change(500, AccountChange::PERMISSIONS);
        granted.account.as_mut().unwrap().permissions = "command.give".to_owned();

        on_account_changed(&harness.env, granted);

        let give = PermissionSet::parse("command.give").unwrap();
        assert_eq!(held(&harness, 10001), give);
        assert_eq!(held(&harness, 10002), give);
        assert_eq!(held(&harness, 10003), PermissionSet::empty());
        harness.shutdown().await;
    }

    async fn world_grants(harness: &Harness, uid: u32) -> Option<PermissionSet> {
        let read = move |cx: &mut WorldCx<'_>| {
            let player = cx.world.resource::<PlayerIndex>().get(Uid(uid))?;
            cx.world
                .get::<Grants>(player)
                .map(|grants| grants.0.clone())
        };

        harness.world(uid).run(read).await.unwrap()
    }

    #[tokio::test(start_paused = true)]
    async fn the_world_holds_the_permissions_of_the_login_and_of_each_notify() {
        let mut harness = harness().await;
        let mut sdk = harness.sdk().await;
        harness.start_account_login(7, 10001, 500);
        let granted = AccountInfo {
            permissions: "command.*".to_owned(),
            ..good_standing(500)
        };

        sdk.answer(granted).await;
        harness.node.commit().await;
        harness.answer_load(None, 0).await;
        assert_eq!(harness.gate.login_rsp(7).await.0.retcode, 0);
        let commands = PermissionSet::parse("command.*").unwrap();
        assert_eq!(world_grants(&harness, 10001).await, Some(commands));

        let mut tester = change(500, AccountChange::PERMISSIONS);
        tester.account.as_mut().unwrap().permissions = "testing.widget.ignore_cd".to_owned();
        on_account_changed(&harness.env, tester);
        tokio::task::yield_now().await;

        let ignore_cd = PermissionSet::parse("testing.widget.ignore_cd").unwrap();
        assert_eq!(world_grants(&harness, 10001).await, Some(ignore_cd));
        harness.shutdown().await;
    }

    fn stamped(account_id: u32, kind: AccountChange, updated_at_ms: u64) -> AccountChangedNotify {
        let mut notify = change(account_id, kind);
        let info = notify.account.as_mut().unwrap();
        info.permissions = "command.give".to_owned();
        info.updated_at_ms = updated_at_ms;

        notify
    }

    #[tokio::test(start_paused = true)]
    async fn an_account_notify_older_than_what_the_login_read_is_dropped() {
        let mut harness = harness().await;
        let mut sdk = harness.sdk().await;
        harness.start_account_login(7, 10001, 500);
        sdk.answer(AccountInfo { updated_at_ms: 20, ..good_standing(500) })
            .await;
        harness.node.commit().await;
        harness.answer_load(None, 0).await;
        assert_eq!(harness.gate.login_rsp(7).await.0.retcode, 0);

        on_account_changed(&harness.env, stamped(500, AccountChange::BANNED, 10));
        on_account_changed(&harness.env, stamped(500, AccountChange::PERMISSIONS, 10));
        assert_eq!(held(&harness, 10001), PermissionSet::empty());
        on_account_changed(&harness.env, stamped(500, AccountChange::PERMISSIONS, 20));

        let give = PermissionSet::parse("command.give").unwrap();
        assert_eq!(held(&harness, 10001), give);
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert!(harness.env.login.locator.get(Uid(10001)).is_some());
        harness.shutdown().await;
    }

    /// Logs `account` in as uid 10001 on session 7, sdk answering with `updated_at_ms`.
    async fn log_in_read_at(
        harness: &mut Harness,
        sdk: &mut Sdk,
        account: u32,
        updated_at_ms: u64,
    ) {
        harness.start_account_login(7, 10001, account);
        sdk.answer(AccountInfo { updated_at_ms, ..good_standing(account) })
            .await;
        harness.node.commit().await;
        harness.answer_load(None, 0).await;
        assert_eq!(harness.gate.login_rsp(7).await.0.retcode, 0);
    }

    #[tokio::test(start_paused = true)]
    async fn a_permissions_notify_showing_a_ban_kicks_though_the_older_ban_is_dropped() {
        let mut harness = harness().await;
        let mut sdk = harness.sdk().await;
        log_in_read_at(&mut harness, &mut sdk, 500, 5).await;
        let mut banned_row = stamped(500, AccountChange::PERMISSIONS, 20);
        banned_row.account.as_mut().unwrap().banned_until_ms = u64::MAX;

        on_account_changed(&harness.env, banned_row);
        on_account_changed(&harness.env, stamped(500, AccountChange::BANNED, 10));

        assert_eq!(harness.gate.closed(7).await, CloseReason::ServerKick);
        until(|| harness.env.login.locator.get(Uid(10001)).is_none()).await;
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn an_unstamped_notify_applies_over_a_login_that_read_a_stamp() {
        let mut harness = harness().await;
        let mut sdk = harness.sdk().await;
        log_in_read_at(&mut harness, &mut sdk, 500, 20).await;

        on_account_changed(&harness.env, stamped(500, AccountChange::PERMISSIONS, 0));
        let give = PermissionSet::parse("command.give").unwrap();
        assert_eq!(held(&harness, 10001), give);
        on_account_changed(&harness.env, stamped(500, AccountChange::BANNED, 0));

        assert_eq!(harness.gate.closed(7).await, CloseReason::ServerKick);
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_ban_made_while_sdk_was_cut_off_kicks_once_sdk_is_back() {
        let mut harness = harness().await;
        let mut sdk = harness.sdk().await;
        let heartbeat = Duration::from_secs(1);
        let endpoint = "mem".to_owned();
        let presence = start_presence(&harness.env, endpoint, heartbeat, CancellationToken::new());
        let presence = presence.await.unwrap();
        log_in_read_at(&mut harness, &mut sdk, 500, 5).await;
        let banned = AccountInfo {
            banned_until_ms: u64::MAX,
            updated_at_ms: 10,
            ..good_standing(500)
        };

        harness.sdk_back().await;
        assert_eq!(sdk.answer_batch(vec![banned]).await, [500]);

        assert_eq!(harness.gate.closed(7).await, CloseReason::ServerKick);
        until(|| harness.env.login.locator.get(Uid(10001)).is_none()).await;
        presence.stop().await;
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_recheck_leaves_an_account_no_newer_than_its_login_alone() {
        let mut harness = harness().await;
        let mut sdk = harness.sdk().await;
        log_in_read_at(&mut harness, &mut sdk, 500, 20).await;
        let same_stamp = AccountInfo {
            permissions: "command.give".to_owned(),
            updated_at_ms: 20,
            ..good_standing(500)
        };

        let env = harness.env.clone();
        let rechecking =
            tokio::spawn(async move { recheck_once(&env, env.login.accounts()).await });
        sdk.answer_batch(vec![same_stamp]).await;
        rechecking.await.unwrap();

        assert_eq!(held(&harness, 10001), PermissionSet::empty());
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert!(harness.env.sessions.route(harness.gate.key(7)).is_some());
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_recheck_kicks_an_account_sdk_no_longer_has() {
        let mut harness = harness().await;
        let mut sdk = harness.sdk().await;
        log_in_read_at(&mut harness, &mut sdk, 500, 20).await;

        let env = harness.env.clone();
        let rechecking =
            tokio::spawn(async move { recheck_once(&env, env.login.accounts()).await });
        sdk.answer_batch(Vec::new()).await;
        rechecking.await.unwrap();

        assert_eq!(harness.gate.closed(7).await, CloseReason::ServerKick);
        harness.shutdown().await;
    }

    fn seeded() -> StdRng {
        StdRng::seed_from_u64(7)
    }

    /// One recheck with no newer trigger to cut its retries short.
    async fn recheck_once(env: &RuntimeEnv, accounts: Vec<(AccountId, u64)>) -> bool {
        let (_bumps, mut triggers) = watch::channel(0);
        recheck(env, accounts, &mut triggers, &mut seeded()).await
    }

    fn banned(account_id: u32, updated_at_ms: u64) -> AccountInfo {
        AccountInfo {
            banned_until_ms: u64::MAX,
            updated_at_ms,
            ..good_standing(account_id)
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_recheck_gives_a_newer_permission_set_to_the_online_player() {
        let mut harness = harness().await;
        let mut sdk = harness.sdk().await;
        log_in_read_at(&mut harness, &mut sdk, 500, 5).await;
        let granted = AccountInfo {
            permissions: "command.give".to_owned(),
            updated_at_ms: 10,
            ..good_standing(500)
        };

        let env = harness.env.clone();
        let rechecking =
            tokio::spawn(async move { recheck_once(&env, env.login.accounts()).await });
        sdk.answer_batch(vec![granted]).await;
        rechecking.await.unwrap();

        let give = PermissionSet::parse("command.give").unwrap();
        assert_eq!(held(&harness, 10001), give);
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_failed_recheck_batch_is_asked_again_until_sdk_answers() {
        let mut harness = harness().await;
        let mut sdk = harness.sdk().await;
        log_in_read_at(&mut harness, &mut sdk, 500, 5).await;

        let env = harness.env.clone();
        let rechecking =
            tokio::spawn(async move { recheck_once(&env, env.login.accounts()).await });
        assert_eq!(sdk.fail_batch().await, [500]);
        assert_eq!(sdk.fail_batch().await, [500]);
        assert_eq!(sdk.answer_batch(vec![banned(500, 10)]).await, [500]);

        assert!(!rechecking.await.unwrap());
        assert_eq!(harness.gate.closed(7).await, CloseReason::ServerKick);
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_newer_trigger_ends_the_retries_of_a_failed_batch() {
        let mut harness = harness().await;
        let mut sdk = harness.sdk().await;
        log_in_read_at(&mut harness, &mut sdk, 500, 5).await;
        let (bumps, mut triggers) = watch::channel(0);

        let env = harness.env.clone();
        let accounts = env.login.accounts();
        let rechecking =
            tokio::spawn(
                async move { recheck(&env, accounts, &mut triggers, &mut seeded()).await },
            );
        sdk.fail_batch().await;
        bumps.send_modify(|bumps| *bumps += 1);

        assert!(within(rechecking).await.unwrap());
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_trigger_during_a_recheck_runs_one_more_after_it_rather_than_a_restart() {
        let mut harness = harness().await;
        let mut sdk = harness.sdk().await;
        log_in_read_at(&mut harness, &mut sdk, 500, 5).await;
        let (bumps, triggers) = watch::channel(0);
        let running = tokio::spawn(run_rechecks(harness.env.clone(), triggers, seeded()));
        let bump = || bumps.send_modify(|bumps| *bumps += 1);

        bump();
        let first = sdk.next_batch().await;
        bump();
        bump();
        let granted = AccountInfo {
            permissions: "command.give".to_owned(),
            updated_at_ms: 10,
            ..good_standing(500)
        };
        let granted_again = granted.clone();
        let reply = GetAccountsRsp {
            retcode: Retcode::SUCC.0,
            accounts: vec![granted],
            ..GetAccountsRsp::default()
        };
        first.reply(&reply).await.unwrap();

        assert_eq!(sdk.answer_batch(vec![granted_again]).await, [500]);
        let give = PermissionSet::parse("command.give").unwrap();
        assert_eq!(held(&harness, 10001), give);
        assert!(sdk.batch_within(Duration::from_secs(60)).await.is_none());
        running.abort();
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_lost_account_change_sets_off_a_recheck() {
        let mut harness = harness().await;
        let mut sdk = harness.sdk().await;
        let endpoint = "mem".to_owned();
        let heartbeat = Duration::from_secs(1);
        let presence = start_presence(&harness.env, endpoint, heartbeat, CancellationToken::new());
        let presence = presence.await.unwrap();
        log_in_read_at(&mut harness, &mut sdk, 500, 5).await;
        let change_of = |account_id, sequence| AccountChangedNotify {
            sdk_instance: 9,
            sequence,
            ..stamped(account_id, AccountChange::PERMISSIONS, 1)
        };

        sdk.publish(change_of(600, 1)).await;
        assert!(sdk.batch_within(Duration::from_secs(60)).await.is_none());
        sdk.publish(change_of(600, 3)).await;

        assert_eq!(sdk.answer_batch(vec![banned(500, 10)]).await, [500]);
        assert_eq!(harness.gate.closed(7).await, CloseReason::ServerKick);
        presence.stop().await;
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_broker_reconnect_sets_off_a_recheck() {
        let mut harness = harness().await;
        let mut sdk = harness.sdk().await;
        let (reconnected, reconnects) = watch::channel(0);
        let endpoint = "mem".to_owned();
        let heartbeat = Duration::from_secs(1);
        let stop = CancellationToken::new();
        let presence = start_presence_with(&harness.env, endpoint, heartbeat, stop, reconnects);
        let presence = presence.await.unwrap();
        log_in_read_at(&mut harness, &mut sdk, 500, 5).await;

        reconnected.send_replace(1);

        assert_eq!(sdk.answer_batch(vec![banned(500, 10)]).await, [500]);
        assert_eq!(harness.gate.closed(7).await, CloseReason::ServerKick);
        presence.stop().await;
        harness.shutdown().await;
    }

    fn numbered(instance: u64, sequence: u64, change: bool) -> AccountChangedNotify {
        AccountChangedNotify {
            account: change.then(|| good_standing(500)),
            sdk_instance: instance,
            sequence,
            ..AccountChangedNotify::default()
        }
    }

    #[test]
    fn a_gap_in_one_sdk_s_changes_is_missed_and_a_repeat_or_reorder_is_not() {
        let now = Instant::now();
        let mut sequences = SdkSequences::default();
        let mut missed = |instance, sequence, change| {
            sequences.missed(&numbered(instance, sequence, change), now)
        };

        assert!(!missed(1, 1, true));
        assert!(!missed(1, 2, true));
        assert!(!missed(1, 2, false));
        assert!(missed(1, 4, true));
        assert!(!missed(1, 3, true));
        assert!(missed(1, 5, false));
        assert!(!missed(1, 5, false));
        assert!(!missed(2, 1, true));
        assert!(!missed(0, 90, true));
    }

    #[test]
    fn the_first_word_from_an_sdk_is_missed_only_when_it_already_sent_changes() {
        let now = Instant::now();
        let mut sequences = SdkSequences::default();

        assert!(!sequences.missed(&numbered(1, 0, false), now));
        assert!(sequences.missed(&numbered(2, 7, false), now));
        assert!(sequences.missed(&numbered(3, 2, true), now));
    }

    #[test]
    fn an_sdk_unheard_for_ten_minutes_is_forgotten() {
        let start = Instant::now();
        let mut sequences = SdkSequences::default();
        sequences.missed(&numbered(1, 3, false), start);

        let later = start + FORGET_SDK_AFTER;
        sequences.missed(&numbered(2, 0, false), later);

        assert!(sequences.missed(&numbered(1, 3, false), later));
    }

    #[tokio::test(start_paused = true)]
    async fn a_recheck_asks_sdk_in_batches_no_longer_than_its_cap() {
        let harness = harness().await;
        let mut sdk = harness.sdk().await;
        let accounts = (1..=150).map(|id| (AccountId(id), 0)).collect();

        let env = harness.env.clone();
        let rechecking = tokio::spawn(async move { recheck_once(&env, accounts).await });
        let mut sizes = Vec::new();
        for _ in 0..2 {
            let ids = sdk.answer_batch(Vec::new()).await;
            sizes.push(ids.len());
        }
        rechecking.await.unwrap();

        assert_eq!(sizes, [100, 50]);
        harness.shutdown().await;
    }

    #[test]
    fn an_unreadable_permission_set_grants_nothing() {
        let corrupt = AccountInfo {
            permissions: "Command..Give".to_owned(),
            ..good_standing(500)
        };
        assert_eq!(permissions(&corrupt), PermissionSet::empty());
    }

    #[tokio::test(start_paused = true)]
    async fn an_account_ban_notify_kicks_every_online_uid_of_the_account() {
        let mut harness = harness().await;
        let mut sdk = harness.sdk().await;
        log_in(&mut harness, &mut sdk, 7, 10001, 500).await;
        log_in(&mut harness, &mut sdk, 8, 10002, 500).await;
        log_in(&mut harness, &mut sdk, 9, 10003, 501).await;
        on_account_changed(&harness.env, change(500, AccountChange::BANNED));
        let mut closed = BTreeMap::new();
        while closed.len() < 2 {
            if let Sent::Closed(session, reason) = harness.gate.next_sent().await {
                closed.insert(session, reason);
            }
        }

        let kicked = BTreeMap::from([(7, CloseReason::ServerKick), (8, CloseReason::ServerKick)]);
        assert_eq!(closed, kicked);
        let locator = &harness.env.login.locator;
        until(|| locator.get(Uid(10001)).is_none() && locator.get(Uid(10002)).is_none()).await;
        assert!(locator.get(Uid(10003)).is_some());
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn an_account_ban_notify_cancels_a_login_waiting_for_its_request() {
        let mut harness = harness().await;
        harness.gate.open_login(7, 10001, 7);
        until(|| harness.env.sessions.route(harness.gate.key(7)).is_some()).await;
        on_account_changed(&harness.env, change(10001, AccountChange::DELETED));
        assert_eq!(harness.gate.closed(7).await, CloseReason::ServerKick);
        let abort = harness.node.next_abort().await;
        assert_eq!((abort.uid, abort.login_epoch), (10001, 7));
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn an_account_ban_notify_cancels_a_login_waiting_for_sdk() {
        let mut harness = harness().await;
        let mut sdk = harness.sdk().await;
        harness.start_login(7, 10001);
        let (_asked, _) = sdk.next().await;
        on_account_changed(&harness.env, change(10001, AccountChange::BANNED));
        assert_eq!(harness.gate.closed(7).await, CloseReason::ServerKick);
        let abort = harness.node.next_abort().await;
        assert_eq!((abort.uid, abort.login_epoch), (10001, 7));
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn an_account_ban_notify_cancels_a_login_waiting_for_the_uid_lock() {
        let mut harness = harness().await;
        let mut sdk = harness.sdk().await;
        harness.start_login(7, 10001);
        sdk.answer(good_standing(10001)).await;
        let commit = harness.node.next_commit().await;
        harness.start_login(8, 10001);
        sdk.answer(good_standing(10001)).await;
        tokio::time::sleep(Duration::from_millis(10)).await;
        on_account_changed(&harness.env, change(10001, AccountChange::BANNED));
        assert_eq!(harness.gate.closed(8).await, CloseReason::ServerKick);
        let abort = harness.node.next_abort().await;
        assert_eq!((abort.uid, abort.login_epoch), (10001, 8));
        let reply = LoginCommitRsp {
            outcome: CommitOutcome::COMMITTED,
            current_epoch: 7,
            ..LoginCommitRsp::default()
        };

        commit.reply(&reply).await.unwrap();
        harness.answer_load(None, 0).await;
        assert_eq!(harness.gate.closed(7).await, CloseReason::ServerKick);
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn an_account_ban_notify_makes_a_committed_login_leave_as_it_enters() {
        let mut harness = harness().await;
        let mut sdk = harness.sdk().await;
        harness.start_login(7, 10001);
        sdk.answer(good_standing(10001)).await;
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
        let mut harness = harness().await;
        let mut sdk = harness.sdk().await;
        log_in(&mut harness, &mut sdk, 7, 10001, 10001).await;
        on_account_changed(&harness.env, change(10001, AccountChange::PERMISSIONS));
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert!(harness.env.login.locator.get(Uid(10001)).is_some());
        assert!(harness.env.sessions.route(harness.gate.key(7)).is_some());
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_ban_sdk_publishes_reaches_the_presence_feed_and_kicks() {
        let mut harness = harness().await;
        let mut sdk = harness.sdk().await;
        let heartbeat = Duration::from_secs(1);
        let endpoint = "mem".to_owned();
        let presence = start_presence(&harness.env, endpoint, heartbeat, CancellationToken::new());
        let presence = presence.await.unwrap();
        log_in(&mut harness, &mut sdk, 7, 10001, 10001).await;
        sdk.publish(change(10001, AccountChange::BANNED)).await;
        assert_eq!(harness.gate.closed(7).await, CloseReason::ServerKick);
        until(|| harness.env.login.locator.get(Uid(10001)).is_none()).await;
        presence.stop().await;
        harness.shutdown().await;
    }
}
