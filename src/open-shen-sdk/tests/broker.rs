use std::net::IpAddr;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use open_shen_bootstrap::ConfigDoc;
use open_shen_data::{NewAccount, SettingRow, Store};
use open_shen_protobuf::Message;
use open_shen_sdk::accounts::{
    AccountError, Accounts, ClientPassword, CreateAccount, Login, NewAccountSource,
};
use open_shen_sdk::api::auth::ApiKeys;
use open_shen_sdk::audit::Audit;
use open_shen_sdk::broker::{ListenerEnded, Sdk, serve};
use open_shen_sdk::load_config;
use open_shen_sdk::settings::Settings;
use open_shen_transport::catalogue::sdk;
use open_shen_transport::proto::get_account_req::Key;
use open_shen_transport::proto::{
    AccountChange, AccountIdReq, ApiKeyInfo, AppendAuditReq, AuditEntry, BanAccountReq,
    CreateAccountReq, CreateApiKeyReq, GetAccountReq, GetAccountsReq, IssueAuthkeyReq,
    ListApiKeysReq, ListAuditReq, ListSettingsReq, PluginKvOp, PluginKvReq, PluginKvResult,
    PutSettingReq, ReplacePermissionsReq, RevokeApiKeyReq, SetPermissionsReq, VerifyAuthkeyReq,
    VerifyTokenReq,
};
use open_shen_transport::{
    Broker, BrokerConfig, BrokerError, Context, Delivery, FailStatus, Identity, InProcessBus,
    Region, Rpc, Scope, ServerId, ServiceKind, Subscription, Topic,
};
use open_shen_types::{AccountId, PermissionSet, Retcode, UnixMillis};
use tokio::task::JoinSet;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

/// Auto-create asks the plugin check through `admit`; these tests have none.
trait LoginPassword {
    async fn login_password(
        &self,
        identifier: &str,
        password: ClientPassword<'_>,
        client: IpAddr,
        now: UnixMillis,
    ) -> Result<Login, AccountError>;
}

impl LoginPassword for Accounts {
    async fn login_password(
        &self,
        identifier: &str,
        password: ClientPassword<'_>,
        client: IpAddr,
        now: UnixMillis,
    ) -> Result<Login, AccountError> {
        let admit_all = |_: String| std::future::ready(Ok(()));
        self.login_password_admitted(identifier, password, client, now, admit_all)
            .await
    }
}

const PASSWORD: &str = "correct horse";
const WAIT: Duration = Duration::from_secs(5);
const ADMIN: ServiceKind = ServiceKind::Admin;
const DISPATCH: ServiceKind = ServiceKind::Dispatch;
const GAME: ServiceKind = ServiceKind::Game;
const GATE: ServiceKind = ServiceKind::Gate;

struct Harness {
    bus: InProcessBus,
    accounts: Accounts,
    store: Arc<Store>,
    keys: ApiKeys,
    shutdown: CancellationToken,
    served: JoinSet<Result<(), ListenerEnded>>,
}

fn broker(bus: &InProcessBus, scope: Scope, kind: ServiceKind) -> Broker {
    let identity = Identity::new(scope, kind, ServerId::new(1).unwrap()).unwrap();
    let config: BrokerConfig =
        toml::from_str("kind = \"in_process\"\nrequest_timeout_ms = 2000").unwrap();
    Broker::in_process(bus, identity, &config)
}

async fn harness() -> Harness {
    harness_with_keys(None).await
}

/// The sdk tests' own `website` key file.
fn key_file() -> &'static Path {
    Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/frontend.keys"
    ))
}

async fn harness_with_keys(key_file: Option<&Path>) -> Harness {
    let text = "[sdk]\npassword_transport = \"rsa_or_plain\"\ndefault_permissions = [\"player.*\"]\n\
                [sdk.http]\nlisten = \"127.0.0.1:0\"\n[sdk.database]\nurl = \"sqlite::memory:\"\n\
                [broker]\nkind = \"in_process\"\n";
    let config = load_config(&ConfigDoc::from_parts(text, Vec::new()).unwrap()).unwrap();
    let store = Arc::new(Store::connect(&config.database).await.unwrap());
    let accounts = Accounts::new(store.clone(), &config, None);
    let keys = ApiKeys::load(store.clone(), key_file).unwrap();
    let services = Sdk {
        accounts: accounts.clone(),
        settings: Settings::new(store.clone()),
        audit: Audit::new(store.clone(), 0),
        keys: keys.clone(),
        store: store.clone(),
    };
    let bus = InProcessBus::new();
    let server = broker(&bus, Scope::Global, ServiceKind::Sdk);
    let shutdown = CancellationToken::new();
    let mut served = JoinSet::new();
    let max_in_flight = config.max_requests_in_flight as usize;
    let serving = serve(&server, services, max_in_flight, shutdown.clone()).await;
    served.spawn(serving.unwrap());
    Harness { bus, accounts, store, keys, shutdown, served }
}

impl Harness {
    fn client(&self, kind: ServiceKind) -> Broker {
        let scope = match kind.is_global() {
            true => Scope::Global,
            false => Scope::Region(Region::new("dev").unwrap()),
        };
        broker(&self.bus, scope, kind)
    }

    async fn try_ask<Q: Message, R: Message>(
        &self,
        caller: ServiceKind,
        rpc: &Rpc<Q, R>,
        request: &Q,
    ) -> Result<R, BrokerError> {
        let client = self.client(caller);
        let route = client.route(rpc);
        client.request(&route, request, &Context::default()).await
    }

    async fn ask<Q: Message, R: Message>(
        &self,
        caller: ServiceKind,
        rpc: &Rpc<Q, R>,
        request: &Q,
    ) -> R {
        self.try_ask(caller, rpc, request).await.unwrap()
    }

    async fn watch<M: Message>(&self, topic: &Topic<M>) -> Subscription<M> {
        let client = self.client(ServiceKind::Gate);
        let route = client.topic(topic);
        client.subscribe(&route, Delivery::Fanout).await.unwrap()
    }

    async fn create(&self, username: &str) -> AccountId {
        let new = CreateAccount {
            username,
            email: None,
            password: PASSWORD,
            permissions: None,
        };
        let now = UnixMillis::now();
        let created = self.accounts.create(new, NewAccountSource::Admin, now);
        created.await.unwrap().id
    }

    /// A combo token issued at `at`, so a past `at` gives one already expired.
    async fn combo(&self, account: AccountId, username: &str, at: UnixMillis) -> String {
        let client: IpAddr = "203.0.113.9".parse().unwrap();
        let password = ClientPassword::Plain(PASSWORD);
        let now = UnixMillis::now();
        let login = self
            .accounts
            .login_password(username, password, client, now);
        let session = login.await.unwrap().session.secret;
        let combo = self.accounts.issue_combo(account, session.expose(), at);
        combo.await.unwrap().secret.expose().to_owned()
    }
}

async fn next<M: Message>(subscription: &mut Subscription<M>) -> M {
    let incoming = timeout(WAIT, subscription.next()).await.unwrap();
    incoming.unwrap().message
}

fn verify(account: AccountId, combo_token: &str) -> VerifyTokenReq {
    VerifyTokenReq {
        account_id: account.0,
        combo_token: combo_token.into(),
        ..VerifyTokenReq::default()
    }
}

fn account(id: AccountId) -> AccountIdReq {
    AccountIdReq { account_id: id.0, ..AccountIdReq::default() }
}

fn put(key: &str, value_json: &str) -> PutSettingReq {
    PutSettingReq {
        key: key.into(),
        value_json: value_json.into(),
        updated_by: "console 1".into(),
        ..PutSettingReq::default()
    }
}

fn entry(at_ms: u64, caller: &str, target_uid: u32) -> AppendAuditReq {
    let entry = AuditEntry {
        at_ms,
        caller: caller.into(),
        op: "ban".into(),
        region: "dev".into(),
        target_uid,
        outcome: "ok".into(),
        line: "/give mora".into(),
        canonical_line: "give @100000002 202".into(),
        ..AuditEntry::default()
    };
    AppendAuditReq { entry: Some(entry), ..AppendAuditReq::default() }
}

#[tokio::test]
async fn verify_token_over_the_broker_returns_the_account_with_its_permissions() {
    let sdk = harness().await;
    let id = sdk.create("lumine").await;
    let combo = sdk.combo(id, "lumine", UnixMillis::now()).await;
    let reply = sdk.ask(GATE, &sdk::TOKEN_VERIFY, &verify(id, &combo)).await;
    assert_eq!(reply.retcode, Retcode::SUCC.0);
    let account = reply.account.unwrap();
    assert_eq!(
        (account.account_id, account.username.as_str()),
        (id.0, "lumine")
    );
    assert_eq!(account.permissions, "player.*");
    assert_eq!((account.banned_until_ms, account.deleted_at_ms), (0, 0));
}

#[tokio::test]
async fn verify_token_with_an_expired_or_foreign_combo_answers_token_error() {
    let sdk = harness().await;
    let id = sdk.create("lumine").await;
    let other = sdk.create("aether").await;
    let expired = sdk.combo(id, "lumine", UnixMillis(1_000)).await;
    let reply = sdk
        .ask(GATE, &sdk::TOKEN_VERIFY, &verify(id, &expired))
        .await;
    assert_eq!(reply.retcode, Retcode::TOKEN_ERROR.0);
    assert!(reply.account.is_none());
    let live = sdk.combo(id, "lumine", UnixMillis::now()).await;
    let reply = sdk
        .ask(GATE, &sdk::TOKEN_VERIFY, &verify(other, &live))
        .await;
    assert_eq!(reply.retcode, Retcode::TOKEN_ERROR.0);
    let reply = sdk
        .ask(GATE, &sdk::TOKEN_VERIFY, &verify(id, "not a token"))
        .await;
    assert_eq!(reply.retcode, Retcode::TOKEN_ERROR.0);
}

#[tokio::test]
async fn get_account_by_username_returns_the_same_account_as_by_id() {
    let sdk = harness().await;
    let id = sdk.create("lumine").await;
    let by_id = GetAccountReq {
        key: Some(Key::AccountId(id.0)),
        ..GetAccountReq::default()
    };
    let by_name = GetAccountReq {
        key: Some(Key::Username("Lumine".into())),
        ..GetAccountReq::default()
    };
    let by_id = sdk.ask(GAME, &sdk::ACCOUNT_GET, &by_id).await;
    let by_name = sdk.ask(GAME, &sdk::ACCOUNT_GET, &by_name).await;
    assert_eq!(by_id.retcode, Retcode::SUCC.0);
    assert_eq!(by_id, by_name);
    let missing = GetAccountReq {
        key: Some(Key::AccountId(999)),
        ..GetAccountReq::default()
    };
    let missing = sdk.ask(GAME, &sdk::ACCOUNT_GET, &missing).await;
    assert_eq!(missing.retcode, Retcode::ACCOUNT_NOT_EXIST.0);
}

#[tokio::test]
async fn get_many_answers_each_known_account_and_leaves_out_unknown_ids() {
    let sdk = harness().await;
    let lumine = sdk.create("lumine").await;
    let aether = sdk.create("aether").await;
    let request = GetAccountsReq {
        account_ids: vec![lumine.0, 999, aether.0],
        ..GetAccountsReq::default()
    };

    let reply = sdk.ask(GAME, &sdk::ACCOUNT_GET_MANY, &request).await;

    assert_eq!(reply.retcode, Retcode::SUCC.0);
    let mut answered: Vec<u32> = reply.accounts.iter().map(|info| info.account_id).collect();
    let mut expected = vec![lumine.0, aether.0];
    answered.sort_unstable();
    expected.sort_unstable();
    assert_eq!(answered, expected);
}

#[tokio::test]
async fn get_many_past_its_cap_answers_bad_request() {
    let sdk = harness().await;
    let too_many = GetAccountsReq {
        account_ids: (1..=101).collect(),
        ..GetAccountsReq::default()
    };

    let reply = sdk.try_ask(GAME, &sdk::ACCOUNT_GET_MANY, &too_many).await;

    assert_eq!(remote_status(reply), FailStatus::BadRequest);
}

#[tokio::test]
async fn get_account_without_a_key_answers_bad_request() {
    let sdk = harness().await;
    let no_key = GetAccountReq::default();
    let no_key = sdk.try_ask(GAME, &sdk::ACCOUNT_GET, &no_key).await;
    assert_eq!(remote_status(no_key), FailStatus::BadRequest);
}

#[tokio::test]
async fn an_rpc_from_a_kind_outside_its_caller_column_is_refused_with_bad_request() {
    let sdk = harness().await;
    let id = sdk.create("lumine").await;
    let ban = BanAccountReq {
        account_id: id.0,
        reason: "cheating".into(),
        ..BanAccountReq::default()
    };
    let refused = sdk.try_ask(GAME, &sdk::ACCOUNT_BAN, &ban).await;
    let Err(BrokerError::Remote { status, error, .. }) = refused else {
        panic!("a game banned an account");
    };
    assert_eq!(
        (status, error.as_str()),
        (FailStatus::BadRequest, "game may not call account.ban")
    );

    let row = sdk.store.account_by_id(id).await.unwrap().unwrap();
    assert_eq!(row.banned_until, None);

    let verify = sdk
        .try_ask(GAME, &sdk::TOKEN_VERIFY, &verify(id, "x"))
        .await;
    assert_eq!(remote_status(verify), FailStatus::BadRequest);

    let append = sdk
        .try_ask(GATE, &sdk::AUDIT_APPEND, &entry(0, "gate 1", 0))
        .await;
    assert_eq!(remote_status(append), FailStatus::BadRequest);
}

#[tokio::test]
async fn create_account_answers_fail_with_the_reason_for_a_taken_name() {
    let sdk = harness().await;
    let request = CreateAccountReq {
        username: "lumine".into(),
        email: "lumine@example.com".into(),
        password: PASSWORD.into(),
        permissions: "command.*".into(),
        ..CreateAccountReq::default()
    };
    let created = sdk.ask(ADMIN, &sdk::ACCOUNT_CREATE, &request).await;
    assert_eq!(created.retcode, Retcode::SUCC.0);
    assert_eq!(created.account.unwrap().permissions, "command.*");
    let taken = sdk.ask(ADMIN, &sdk::ACCOUNT_CREATE, &request).await;
    assert_eq!(taken.retcode, Retcode::FAIL.0);
    assert_eq!(taken.reason, "username is taken");
    let defaults = CreateAccountReq {
        username: "aether".into(),
        password: PASSWORD.into(),
        ..CreateAccountReq::default()
    };
    let defaults = sdk.ask(ADMIN, &sdk::ACCOUNT_CREATE, &defaults).await;
    assert_eq!(defaults.account.unwrap().permissions, "player.*");
}

#[tokio::test]
async fn banning_an_online_account_publishes_account_changed_with_banned() {
    let sdk = harness().await;
    let id = sdk.create("lumine").await;
    let combo = sdk.combo(id, "lumine", UnixMillis::now()).await;
    let mut changes = sdk.watch(&sdk::ACCOUNT_CHANGED).await;

    let request = BanAccountReq {
        account_id: id.0,
        until_ms: 0,
        reason: "cheating".into(),
        ..BanAccountReq::default()
    };
    let banned = sdk.ask(ADMIN, &sdk::ACCOUNT_BAN, &request).await;
    assert_eq!(banned.retcode, Retcode::SUCC.0);

    let changed = next(&mut changes).await;
    assert_eq!(changed.change, AccountChange::BANNED);
    let info = changed.account.unwrap();
    assert_eq!(info.account_id, id.0);
    assert_eq!(info.banned_until_ms, u64::MAX);
    assert_eq!(info.ban_reason, "cheating");

    let refused = sdk.ask(GATE, &sdk::TOKEN_VERIFY, &verify(id, &combo)).await;
    assert_eq!(refused.retcode, Retcode::ACCOUNT_FREEZE.0);
    assert_eq!(
        (refused.banned_until_ms, refused.ban_reason.as_str()),
        (u64::MAX, "cheating")
    );

    let unbanned = sdk.ask(ADMIN, &sdk::ACCOUNT_UNBAN, &account(id)).await;
    assert_eq!(unbanned.account.unwrap().banned_until_ms, 0);
}

#[tokio::test]
async fn a_banned_accounts_combo_learns_the_ban_end_and_reason_and_a_guess_does_not() {
    let sdk = harness().await;
    let id = sdk.create("lumine").await;
    let combo = sdk.combo(id, "lumine", UnixMillis::now()).await;
    let until_ms = UnixMillis::now().0 + 60_000;

    let ban = BanAccountReq {
        account_id: id.0,
        until_ms,
        reason: "botting".into(),
        ..BanAccountReq::default()
    };
    let banned = sdk.ask(ADMIN, &sdk::ACCOUNT_BAN, &ban).await;
    assert_eq!(banned.retcode, Retcode::SUCC.0);

    let verified = sdk.ask(GATE, &sdk::TOKEN_VERIFY, &verify(id, &combo)).await;
    assert_eq!(verified.retcode, Retcode::ACCOUNT_FREEZE.0);
    assert_eq!(verified.account, None);
    assert_eq!(
        (verified.banned_until_ms, verified.ban_reason.as_str()),
        (until_ms, "botting")
    );

    for guess in ["x", "A0A0A0A0A0A0A0A0A0A0A0A0A0A0A0A0"] {
        let guessed = sdk.ask(GATE, &sdk::TOKEN_VERIFY, &verify(id, guess)).await;
        assert_eq!(guessed.retcode, Retcode::TOKEN_ERROR.0, "{guess}");
        assert_eq!(
            (guessed.banned_until_ms, guessed.ban_reason.as_str()),
            (0, ""),
            "{guess}"
        );
    }

    sdk.ask(ADMIN, &sdk::ACCOUNT_UNBAN, &account(id)).await;
    let unbanned = sdk.ask(GATE, &sdk::TOKEN_VERIFY, &verify(id, &combo)).await;
    assert_eq!(unbanned.retcode, Retcode::SUCC.0);
}

#[tokio::test]
async fn a_ban_whose_end_has_passed_answers_fail_with_its_reason() {
    let sdk = harness().await;
    let id = sdk.create("lumine").await;
    let request = BanAccountReq {
        account_id: id.0,
        until_ms: 1_000,
        reason: "cheating".into(),
        ..BanAccountReq::default()
    };
    let reply = sdk.ask(ADMIN, &sdk::ACCOUNT_BAN, &request).await;
    assert_eq!(reply.retcode, Retcode::FAIL.0);
    assert_eq!(reply.reason, "the ban's end has already passed");
    let missing = BanAccountReq {
        account_id: 999,
        until_ms: UnixMillis::now().0 + 60_000,
        ..request
    };
    let missing = sdk.ask(ADMIN, &sdk::ACCOUNT_BAN, &missing).await;
    assert_eq!(missing.retcode, Retcode::ACCOUNT_NOT_EXIST.0);
    assert_eq!(missing.reason, "");
}

#[tokio::test]
async fn a_deleted_account_is_refused_and_reactivation_restores_it() {
    let sdk = harness().await;
    let id = sdk.create("lumine").await;
    let mut changes = sdk.watch(&sdk::ACCOUNT_CHANGED).await;
    let deleted = sdk.ask(ADMIN, &sdk::ACCOUNT_DELETE, &account(id)).await;
    assert_eq!(deleted.retcode, Retcode::SUCC.0);
    assert_ne!(deleted.account.unwrap().deleted_at_ms, 0);
    assert_eq!(next(&mut changes).await.change, AccountChange::DELETED);
    let verified = sdk.ask(GATE, &sdk::TOKEN_VERIFY, &verify(id, "")).await;
    assert_eq!(verified.retcode, Retcode::TOKEN_ERROR.0);
    let client: IpAddr = [203, 0, 113, 9].into();
    let password = ClientPassword::Plain(PASSWORD);
    let now = UnixMillis::now();
    let login = sdk.accounts.login_password("lumine", password, client, now);
    assert!(login.await.is_err());
    let restored = sdk.ask(ADMIN, &sdk::ACCOUNT_REACTIVATE, &account(id)).await;
    assert_eq!(restored.retcode, Retcode::SUCC.0);
    assert_eq!(restored.account.unwrap().deleted_at_ms, 0);
}

#[tokio::test]
async fn setting_permissions_publishes_account_changed() {
    let sdk = harness().await;
    let id = sdk.create("lumine").await;
    let mut changes = sdk.watch(&sdk::ACCOUNT_CHANGED).await;
    let request = SetPermissionsReq {
        account_id: id.0,
        permissions: "command.*".into(),
        ..SetPermissionsReq::default()
    };
    let reply = sdk.ask(GAME, &sdk::ACCOUNT_SET_PERMISSIONS, &request).await;
    assert_eq!(reply.retcode, Retcode::SUCC.0);
    let changed = next(&mut changes).await;
    assert_eq!(changed.change, AccountChange::PERMISSIONS);
    assert_eq!(changed.account.unwrap().permissions, "command.*");
    let bad = SetPermissionsReq { permissions: "Not A Node".into(), ..request };
    let bad = sdk.ask(ADMIN, &sdk::ACCOUNT_SET_PERMISSIONS, &bad).await;
    assert_eq!(bad.retcode, Retcode::FAIL.0);
}

#[tokio::test]
async fn replace_permissions_changes_only_accounts_holding_the_old_set() {
    let sdk = harness().await;
    let moved = sdk.create("lumine").await;
    let kept = sdk.create("aether").await;

    let request = SetPermissionsReq {
        account_id: kept.0,
        permissions: "command.*".into(),
        ..SetPermissionsReq::default()
    };
    sdk.ask(ADMIN, &sdk::ACCOUNT_SET_PERMISSIONS, &request)
        .await;

    let replace = ReplacePermissionsReq {
        from: "player.*".into(),
        to: "player.*,command.give".into(),
        ..ReplacePermissionsReq::default()
    };
    let reply = sdk
        .ask(GAME, &sdk::ACCOUNT_REPLACE_PERMISSIONS, &replace)
        .await;
    assert_eq!((reply.retcode, reply.changed), (Retcode::SUCC.0, 1));

    let moved = sdk.store.account_by_id(moved).await.unwrap().unwrap();
    assert!(moved.permissions.to_db_string().contains("command.give"));

    let bad = ReplacePermissionsReq { to: "Not A Node".into(), ..replace };
    let bad = sdk
        .ask(ADMIN, &sdk::ACCOUNT_REPLACE_PERMISSIONS, &bad)
        .await;
    assert_eq!((bad.retcode, bad.changed), (Retcode::FAIL.0, 0));
}

#[tokio::test]
async fn an_issued_authkey_verifies_to_its_account_uid_and_region() {
    let sdk = harness().await;
    let id = sdk.create("lumine").await;
    let issue = IssueAuthkeyReq {
        account_id: id.0,
        uid: 100_000_001,
        region: "dev".into(),
        ..IssueAuthkeyReq::default()
    };
    let issued = sdk.ask(GAME, &sdk::AUTHKEY_ISSUE, &issue).await;
    assert_eq!(issued.retcode, Retcode::SUCC.0);
    assert!(issued.expires_at_ms > UnixMillis::now().0);

    let request = VerifyAuthkeyReq {
        authkey: issued.authkey,
        ..VerifyAuthkeyReq::default()
    };
    let owner = sdk.ask(GAME, &sdk::AUTHKEY_VERIFY, &request).await;
    assert_eq!(owner.retcode, Retcode::SUCC.0);
    assert_eq!((owner.account_id, owner.uid), (id.0, 100_000_001));
    assert_eq!(owner.region, "dev");

    let forged = VerifyAuthkeyReq {
        authkey: "dev.100000001.not-an-authkey".into(),
        ..VerifyAuthkeyReq::default()
    };
    let forged = sdk.ask(GAME, &sdk::AUTHKEY_VERIFY, &forged).await;
    assert_eq!(forged.retcode, Retcode::TOKEN_ERROR.0);

    let global = IssueAuthkeyReq { region: "global".into(), ..issue };
    let global = sdk.ask(GAME, &sdk::AUTHKEY_ISSUE, &global).await;
    assert_eq!(global.retcode, Retcode::FAIL.0);
}

#[tokio::test]
async fn a_setting_put_is_listed_by_prefix_and_published_as_changed() {
    let sdk = harness().await;
    let mut changes = sdk.watch(&sdk::SETTING_CHANGED).await;
    let window = r#"{"begin":1763300000,"end":1763303600}"#;

    for request in [put("maintenance/dev", window), put("other", "1")] {
        let reply = sdk.ask(ADMIN, &sdk::SETTING_PUT, &request).await;
        assert_eq!(reply.retcode, Retcode::SUCC.0);
    }

    let changed = next(&mut changes).await.setting.unwrap();
    assert_eq!(
        (changed.key.as_str(), changed.value_json.as_str()),
        ("maintenance/dev", window)
    );
    assert_eq!(changed.updated_by, "console 1");

    let list = ListSettingsReq {
        prefix: "maintenance/".into(),
        ..ListSettingsReq::default()
    };
    let listed = sdk.ask(DISPATCH, &sdk::SETTING_LIST, &list).await;
    assert_eq!(listed.retcode, Retcode::SUCC.0);
    assert_eq!(listed.settings.len(), 1);
    assert_eq!(listed.settings[0], changed);

    let every = sdk
        .ask(DISPATCH, &sdk::SETTING_LIST, &ListSettingsReq::default())
        .await;
    assert_eq!(every.settings.len(), 2);
}

#[tokio::test]
async fn a_setting_change_carries_the_row_s_stamp_past_a_later_stamped_write() {
    let sdk = harness().await;
    let later = UnixMillis(4_000_000_000_000);
    let ahead = SettingRow {
        key: "maintenance/dev".into(),
        value: "{}".into(),
        updated_at: later,
        updated_by: "console 2".into(),
    };
    sdk.store.put_setting(&ahead).await.unwrap();
    let mut changes = sdk.watch(&sdk::SETTING_CHANGED).await;

    let window = r#"{"begin":1763300000,"end":1763303600}"#;
    sdk.ask(ADMIN, &sdk::SETTING_PUT, &put("maintenance/dev", window))
        .await;
    let put_stamp = next(&mut changes).await.setting.unwrap().updated_at_ms;
    let list = ListSettingsReq::default();
    let listed = sdk.ask(DISPATCH, &sdk::SETTING_LIST, &list).await;
    sdk.ask(ADMIN, &sdk::SETTING_PUT, &put("maintenance/dev", ""))
        .await;
    let delete_stamp = next(&mut changes).await.setting.unwrap().updated_at_ms;

    assert!(put_stamp > later.0);
    assert_eq!(listed.settings[0].updated_at_ms, put_stamp);
    assert!(delete_stamp > put_stamp);
}

fn plugin_kv(plugin: &str, op: PluginKvOp, key: &str, value: Option<&[u8]>) -> PluginKvReq {
    PluginKvReq {
        plugin: plugin.into(),
        op,
        key: key.into(),
        value: value.map(<[u8]>::to_vec),
        ..PluginKvReq::default()
    }
}

#[tokio::test]
async fn a_global_plugin_kv_put_is_kept_per_plugin_and_published_as_changed() {
    let sdk = harness().await;
    let mut changes = sdk.watch(&sdk::PLUGIN_KV_CHANGED).await;

    let put = plugin_kv("region_list", PluginKvOp::PUT, "hidden/os_euro", Some(b"1"));
    let written = sdk.ask(DISPATCH, &sdk::PLUGIN_KV, &put).await;
    let changed = next(&mut changes).await;
    let list = plugin_kv("region_list", PluginKvOp::LIST, "hidden/", None);
    let listed = sdk.ask(ServiceKind::Sdk, &sdk::PLUGIN_KV, &list).await;
    let other = plugin_kv("other", PluginKvOp::GET, "hidden/os_euro", None);
    let unseen = sdk.ask(DISPATCH, &sdk::PLUGIN_KV, &other).await;

    assert_eq!(written.result, PluginKvResult::OK);
    assert_eq!(
        (changed.plugin.as_str(), changed.key.as_str()),
        ("region_list", "hidden/os_euro")
    );
    assert_eq!(changed.value.as_deref(), Some(&b"1"[..]));
    assert_eq!(listed.entries.len(), 1);
    assert_eq!(listed.entries[0].value, b"1");
    assert_eq!(listed.entries[0].version, changed.version);
    assert!(unseen.entries.is_empty());
}

#[tokio::test]
async fn a_regional_role_may_not_call_the_global_plugin_kv() {
    let sdk = harness().await;

    let get = plugin_kv("region_list", PluginKvOp::GET, "k", None);
    let refused = sdk.try_ask(GAME, &sdk::PLUGIN_KV, &get).await;

    assert!(matches!(
        refused,
        Err(BrokerError::Remote { status: FailStatus::BadRequest, .. })
    ));
}

#[tokio::test]
async fn a_game_puts_only_its_own_region_s_clock_and_multi_lists_it() {
    let sdk = harness().await;

    let own = sdk
        .ask(
            GAME,
            &sdk::SETTING_PUT,
            &put("clock/dev", r#"{"offset_ms":1000}"#),
        )
        .await;
    let other = sdk
        .try_ask(
            GAME,
            &sdk::SETTING_PUT,
            &put("clock/eu", r#"{"offset_ms":1000}"#),
        )
        .await;
    let window = sdk
        .try_ask(GAME, &sdk::SETTING_PUT, &put("maintenance/dev", "{}"))
        .await;
    let clock = ListSettingsReq {
        prefix: "clock/".into(),
        ..ListSettingsReq::default()
    };
    let listed = sdk
        .ask(ServiceKind::Multi, &sdk::SETTING_LIST, &clock)
        .await;

    assert_eq!(own.retcode, Retcode::SUCC.0);
    assert_eq!(remote_status(other), FailStatus::BadRequest);
    assert_eq!(remote_status(window), FailStatus::BadRequest);
    let keys: Vec<&str> = listed
        .settings
        .iter()
        .map(|setting| setting.key.as_str())
        .collect();
    assert_eq!(keys, ["clock/dev"]);
}

#[tokio::test]
async fn an_empty_setting_value_deletes_it() {
    let sdk = harness().await;
    sdk.ask(ADMIN, &sdk::SETTING_PUT, &put("maintenance/dev", "{}"))
        .await;
    let mut changes = sdk.watch(&sdk::SETTING_CHANGED).await;
    let reply = sdk
        .ask(ADMIN, &sdk::SETTING_PUT, &put("maintenance/dev", ""))
        .await;
    assert_eq!(reply.retcode, Retcode::SUCC.0);
    let changed = next(&mut changes).await.setting.unwrap();
    assert_eq!(
        (changed.key.as_str(), changed.value_json.as_str()),
        ("maintenance/dev", "")
    );
    let listed = sdk
        .ask(DISPATCH, &sdk::SETTING_LIST, &ListSettingsReq::default())
        .await;
    assert!(listed.settings.is_empty());
}

#[tokio::test]
async fn a_setting_with_a_bad_key_or_value_answers_fail() {
    let sdk = harness().await;
    for request in [
        put("Maintenance/dev", "{}"),
        put("maintenance/dev", "{not json"),
        put("maintenance/dev", &format!("\"{}\"", "a".repeat(16 * 1024))),
    ] {
        let reply = sdk.ask(ADMIN, &sdk::SETTING_PUT, &request).await;
        assert_eq!(reply.retcode, Retcode::FAIL.0, "{}", request.key);
    }
    let listed = sdk
        .ask(DISPATCH, &sdk::SETTING_LIST, &ListSettingsReq::default())
        .await;
    assert!(listed.settings.is_empty());
}

#[tokio::test]
async fn audit_entries_list_newest_first_with_the_filters_applied() {
    let sdk = harness().await;
    for request in [
        entry(1_000, "console 1", 0),
        entry(2_000, "player 100000001", 100_000_002),
        entry(3_000, "console 1", 100_000_002),
        entry(4_000, "console 1", 0),
    ] {
        let reply = sdk.ask(GAME, &sdk::AUDIT_APPEND, &request).await;
        assert_eq!(reply.retcode, Retcode::SUCC.0);
    }

    let at = |reply: &open_shen_transport::proto::ListAuditRsp| -> Vec<u64> {
        reply.entries.iter().map(|entry| entry.at_ms).collect()
    };
    let every = sdk
        .ask(ADMIN, &sdk::AUDIT_LIST, &ListAuditReq::default())
        .await;
    assert_eq!(at(&every), [4_000, 3_000, 2_000, 1_000]);
    assert_eq!(every.entries[3].target_uid, 0);
    assert_ne!(every.entries[0].id, 0);
    assert_eq!(
        (
            every.entries[0].line.as_str(),
            every.entries[0].canonical_line.as_str()
        ),
        ("/give mora", "give @100000002 202")
    );

    let filtered = ListAuditReq {
        since_ms: 2_000,
        until_ms: 3_000,
        caller: "console 1".into(),
        target_uid: 100_000_002,
        ..ListAuditReq::default()
    };
    let filtered = sdk.ask(ADMIN, &sdk::AUDIT_LIST, &filtered).await;
    assert_eq!(at(&filtered), [3_000]);

    let limited = ListAuditReq { limit: 2, ..ListAuditReq::default() };
    let limited = sdk.ask(ADMIN, &sdk::AUDIT_LIST, &limited).await;
    assert_eq!(at(&limited), [4_000, 3_000]);
}

#[tokio::test]
async fn a_store_failure_answers_internal_without_the_store_error() {
    let sdk = harness().await;
    sdk.store.close().await;
    let request = verify(AccountId(1), &"a".repeat(32));
    match sdk.try_ask(GATE, &sdk::TOKEN_VERIFY, &request).await {
        Err(BrokerError::Remote { status, error, .. }) => {
            assert_eq!(status, FailStatus::Internal);
            assert_eq!(error, "sdk internal error");
        }
        Err(other) => panic!("expected an internal failure, got {other}"),
        Ok(reply) => panic!(
            "expected an internal failure, got retcode {}",
            reply.retcode
        ),
    }
}

#[tokio::test]
async fn a_bulk_replace_over_1024_accounts_publishes_every_change() {
    let sdk = harness().await;
    let count = 1_100;
    for index in 0..count {
        let new = NewAccount {
            username: format!("traveler{index}"),
            email: None,
            password_hash: "$argon2id$".into(),
            permissions: PermissionSet::parse("player.*").unwrap(),
            username_chosen: true,
        };
        sdk.store
            .create_account(&new, UnixMillis::now())
            .await
            .unwrap();
    }

    let mut changes = sdk.watch(&sdk::ACCOUNT_CHANGED).await;
    let replace = ReplacePermissionsReq {
        from: "player.*".into(),
        to: "command.*".into(),
        ..ReplacePermissionsReq::default()
    };

    let reply = sdk
        .ask(ADMIN, &sdk::ACCOUNT_REPLACE_PERMISSIONS, &replace)
        .await;
    assert_eq!(reply.changed, count);

    for _ in 0..count {
        let changed = next(&mut changes).await;
        assert_eq!(changed.change, AccountChange::PERMISSIONS);
        assert_eq!(changed.account.unwrap().permissions, "command.*");
    }
}

#[tokio::test]
async fn a_banned_account_is_refused_an_authkey_with_account_freeze() {
    let sdk = harness().await;
    let id = sdk.create("lumine").await;
    let ban = BanAccountReq {
        account_id: id.0,
        until_ms: 0,
        reason: "cheating".into(),
        ..BanAccountReq::default()
    };
    sdk.ask(ADMIN, &sdk::ACCOUNT_BAN, &ban).await;
    let issue = IssueAuthkeyReq {
        account_id: id.0,
        uid: 100_000_001,
        region: "dev".into(),
        ..IssueAuthkeyReq::default()
    };
    let refused = sdk.ask(GAME, &sdk::AUTHKEY_ISSUE, &issue).await;
    assert_eq!(refused.retcode, Retcode::ACCOUNT_FREEZE.0);
    assert!(refused.authkey.is_empty());
}

#[tokio::test]
async fn deleting_a_missing_setting_publishes_nothing() {
    let sdk = harness().await;
    let mut changes = sdk.watch(&sdk::SETTING_CHANGED).await;
    let reply = sdk
        .ask(ADMIN, &sdk::SETTING_PUT, &put("maintenance/dev", ""))
        .await;
    assert_eq!(reply.retcode, Retcode::SUCC.0);
    sdk.ask(ADMIN, &sdk::SETTING_PUT, &put("other", "1")).await;
    assert_eq!(next(&mut changes).await.setting.unwrap().key, "other");
}

#[tokio::test]
async fn an_audit_append_without_an_entry_answers_bad_request() {
    let sdk = harness().await;
    let empty = AppendAuditReq::default();
    let empty = sdk.try_ask(GAME, &sdk::AUDIT_APPEND, &empty).await;
    assert_eq!(remote_status(empty), FailStatus::BadRequest);
    let listed = sdk
        .ask(ADMIN, &sdk::AUDIT_LIST, &ListAuditReq::default())
        .await;
    assert!(listed.entries.is_empty());
}

#[tokio::test]
async fn an_audit_entry_at_0_or_in_the_future_is_stamped_with_sdks_clock() {
    let sdk = harness().await;
    let before = UnixMillis::now().0;
    let future = before + 24 * 60 * 60 * 1000;
    for at_ms in [0, future] {
        sdk.ask(GAME, &sdk::AUDIT_APPEND, &entry(at_ms, "console 1", 0))
            .await;
    }
    let after = UnixMillis::now().0;
    let listed = sdk
        .ask(ADMIN, &sdk::AUDIT_LIST, &ListAuditReq::default())
        .await;
    assert_eq!(listed.entries.len(), 2);
    for entry in listed.entries {
        assert!((before..=after).contains(&entry.at_ms), "{}", entry.at_ms);
    }
}

fn create_key(name: &str) -> CreateApiKeyReq {
    CreateApiKeyReq {
        name: name.into(),
        created_by: "ops".into(),
        ..CreateApiKeyReq::default()
    }
}

fn revoke_key(name: &str) -> RevokeApiKeyReq {
    RevokeApiKeyReq { name: name.into(), ..RevokeApiKeyReq::default() }
}

#[tokio::test]
async fn a_created_api_key_verifies_until_it_is_revoked() {
    let sdk = harness().await;
    let created = sdk
        .ask(ADMIN, &sdk::API_KEY_CREATE, &create_key("site"))
        .await;
    assert_eq!(created.retcode, Retcode::SUCC.0);
    let info = created.info.unwrap();
    assert_eq!(
        (info.name.as_str(), info.created_by.as_str()),
        ("site", "ops")
    );
    assert!(created.key.starts_with("osk_"), "{}", created.key);
    assert_eq!(sdk.keys.verify(&created.key).await.unwrap().name, "site");

    let revoked = sdk
        .ask(ADMIN, &sdk::API_KEY_REVOKE, &revoke_key("site"))
        .await;
    assert!(revoked.revoked);
    assert!(sdk.keys.verify(&created.key).await.is_err());

    let again = sdk
        .ask(ADMIN, &sdk::API_KEY_REVOKE, &revoke_key("site"))
        .await;
    assert_eq!((again.retcode, again.revoked), (Retcode::SUCC.0, false));
}

#[tokio::test]
async fn the_api_key_list_never_carries_a_key_or_its_hash() {
    let sdk = harness().await;
    let created = sdk
        .ask(ADMIN, &sdk::API_KEY_CREATE, &create_key("site"))
        .await;
    let listed = sdk
        .ask(ADMIN, &sdk::API_KEY_LIST, &ListApiKeysReq::default())
        .await;

    let expected = ApiKeyInfo {
        name: "site".into(),
        created_at_ms: created.info.unwrap().created_at_ms,
        created_by: "ops".into(),
        ..ApiKeyInfo::default()
    };
    assert_eq!(listed.keys, [expected]);
    let stored = sdk.store.list_api_keys().await.unwrap();
    let shown = format!("{listed:?}");
    assert!(!shown.contains(&created.key));
    assert!(!shown.contains(&stored[0].key_hash));
}

#[tokio::test]
async fn a_taken_or_bad_api_key_name_answers_fail_with_its_reason() {
    let sdk = harness_with_keys(Some(key_file())).await;
    sdk.ask(ADMIN, &sdk::API_KEY_CREATE, &create_key("site"))
        .await;

    let cases = [
        ("site", "An API key named site already exists."),
        ("website", "An API key named website already exists."),
        (
            "Not A Name",
            "API key names are 1 to 64 characters of a-z, 0-9, _ and -.",
        ),
    ];
    for (name, reason) in cases {
        let refused = sdk
            .ask(ADMIN, &sdk::API_KEY_CREATE, &create_key(name))
            .await;
        assert_eq!(refused.retcode, Retcode::FAIL.0, "{name}");
        assert_eq!(refused.reason, reason);
        assert!(refused.key.is_empty() && refused.info.is_none());
    }

    assert_eq!(sdk.store.list_api_keys().await.unwrap().len(), 1);
}

#[tokio::test]
async fn only_admin_may_create_list_or_revoke_api_keys() {
    let sdk = harness().await;
    let created = sdk
        .try_ask(GAME, &sdk::API_KEY_CREATE, &create_key("site"))
        .await;
    let listed = sdk
        .try_ask(GATE, &sdk::API_KEY_LIST, &ListApiKeysReq::default())
        .await;
    let revoked = sdk
        .try_ask(DISPATCH, &sdk::API_KEY_REVOKE, &revoke_key("site"))
        .await;

    assert_eq!(remote_status(created), FailStatus::BadRequest);
    assert_eq!(remote_status(listed), FailStatus::BadRequest);
    assert_eq!(remote_status(revoked), FailStatus::BadRequest);
    assert!(sdk.store.list_api_keys().await.unwrap().is_empty());
}

#[tokio::test]
async fn serving_ends_cleanly_once_shutdown_is_cancelled() {
    let mut sdk = harness().await;
    sdk.shutdown.cancel();
    let served = timeout(WAIT, sdk.served.join_next()).await.unwrap();
    served.unwrap().unwrap().unwrap();
}

fn remote_status<R>(answer: Result<R, BrokerError>) -> FailStatus {
    match answer {
        Err(BrokerError::Remote { status, .. }) => status,
        Err(other) => panic!("expected a remote failure, got {other}"),
        Ok(_) => panic!("expected a remote failure, got a reply"),
    }
}
