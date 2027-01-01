use std::net::IpAddr;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use open_shen_bootstrap::ConfigDoc;
use open_shen_data::{BAN_PERMANENT, DatabaseConfig, Store};
use open_shen_sdk::accounts::{
    AccountChange, AccountError, AccountKey, Accounts, BanUntil, ClientPassword, CreateAccount,
    Created, GAME_LOGIN_TTL, IssuedToken, LIMITS_BUCKET, LOGIN_WINDOW, NewAccountSource,
};
use open_shen_sdk::api::limit::{BUDGETS_BUCKET, BUDGETS_TTL};
use open_shen_sdk::broker::retcode;
use open_shen_sdk::load_config;
use open_shen_transport::kv::Kv;
use open_shen_transport::{
    Broker, BrokerConfig, Identity, InProcessBus, Region, Scope, ServerId, ServiceKind,
};
use open_shen_types::{AccountId, PermissionSet, Retcode, Uid, UnixMillis};

const NOW: UnixMillis = UnixMillis(1_000_000_000);
const PASSWORD: &str = "correct horse";
const DAY_MS: u64 = 24 * 60 * 60 * 1000;

static NEXT_DATABASE: AtomicU32 = AtomicU32::new(0);

fn client() -> IpAddr {
    "203.0.113.9".parse().unwrap()
}

fn plain(password: &str) -> ClientPassword<'_> {
    ClientPassword::Plain(password)
}

trait LoginPassword {
    async fn login_password(
        &self,
        identifier: &str,
        password: ClientPassword<'_>,
        client: IpAddr,
        now: UnixMillis,
    ) -> Result<open_shen_sdk::accounts::Login, AccountError>;
}

impl LoginPassword for Accounts {
    async fn login_password(
        &self,
        identifier: &str,
        password: ClientPassword<'_>,
        client: IpAddr,
        now: UnixMillis,
    ) -> Result<open_shen_sdk::accounts::Login, AccountError> {
        let admit_all = |_: String| std::future::ready(Ok(()));
        self.login_password_admitted(identifier, password, client, now, admit_all)
            .await
    }
}

async fn setup(sdk: &str) -> (Accounts, Arc<Store>) {
    let text = format!(
        "[sdk]\npassword_transport = \"rsa_or_plain\"\n{sdk}\n\
         [sdk.http]\nlisten = \"127.0.0.1:0\"\n[sdk.database]\nurl = \"sqlite::memory:\"\n\
         [broker]\nkind = \"in_process\"\n"
    );
    let config = load_config(&ConfigDoc::from_parts(&text, Vec::new()).unwrap()).unwrap();
    let store = Arc::new(Store::connect(&config.database).await.unwrap());
    (Accounts::new(store.clone(), &config, None), store)
}

async fn create(accounts: &Accounts, username: &str) -> AccountId {
    let new = CreateAccount {
        username,
        email: None,
        password: PASSWORD,
        permissions: None,
    };
    accounts
        .create(new, NewAccountSource::Admin, NOW)
        .await
        .unwrap()
        .id
}

async fn session(accounts: &Accounts, username: &str) -> String {
    let login = accounts
        .login_password(username, plain(PASSWORD), client(), NOW)
        .await
        .unwrap();
    login.session.secret.expose().to_owned()
}

async fn token_count(store: &Store) -> u64 {
    store
        .delete_expired_tokens(UnixMillis(u64::MAX))
        .await
        .unwrap()
}

#[tokio::test]
async fn password_login_with_auto_create_off_rejects_an_unknown_account() {
    let (accounts, store) = setup("").await;
    let result = accounts
        .login_password("nobody", plain(PASSWORD), client(), NOW)
        .await;
    assert!(matches!(result, Err(AccountError::UnknownAccount)));
    assert!(store.account_by_username("nobody").await.unwrap().is_none());
}

#[tokio::test]
async fn skipped_password_login_creates_the_account_with_the_placeholder_password() {
    let (accounts, _) = setup("auto_create = true").await;
    let admit = |_: String| std::future::ready(Ok(()));
    let first = accounts
        .login_skipped_password_admitted("Mizuki", client(), NOW, admit)
        .await
        .unwrap();
    assert_eq!(first.created, Created::AutoCreated);
    assert_eq!(first.account.username, "mizuki");

    let password = accounts
        .login_password("mizuki", plain("12345678"), client(), NOW)
        .await
        .unwrap();
    assert_eq!(password.account.id, first.account.id);

    let admit = |_: String| std::future::ready(Ok(()));
    let again = accounts
        .login_skipped_password_admitted("mizuki", client(), NOW, admit)
        .await
        .unwrap();
    assert_eq!(again.created, Created::Existing);
    assert_eq!(again.account.id, first.account.id);
}

#[tokio::test]
async fn skipped_password_login_with_auto_create_off_rejects_an_unknown_account() {
    let (accounts, store) = setup("").await;
    let admit = |_: String| std::future::ready(Ok(()));
    let result = accounts
        .login_skipped_password_admitted("nobody", client(), NOW, admit)
        .await;
    assert!(matches!(result, Err(AccountError::UnknownAccount)));
    assert!(store.account_by_username("nobody").await.unwrap().is_none());
}

#[tokio::test]
async fn unknown_accounts_count_against_the_address_limit() {
    let (accounts, _) = setup("login_failures_per_address = 2").await;
    for _ in 0..2 {
        let result = accounts
            .login_password("nobody", plain(PASSWORD), client(), NOW)
            .await;
        assert!(matches!(result, Err(AccountError::UnknownAccount)));
    }
    let result = accounts
        .login_password("nobody", plain(PASSWORD), client(), NOW)
        .await;
    assert!(matches!(result, Err(AccountError::Throttled { .. })));
}

#[tokio::test]
async fn repeated_wrong_passwords_throttle_the_account_before_the_password_is_checked() {
    let (accounts, _) = setup("").await;
    create(&accounts, "lumine").await;
    for attempt in 0..5 {
        let address: IpAddr = format!("198.51.100.{attempt}").parse().unwrap();
        let result = accounts
            .login_password("lumine", plain("wrong password"), address, NOW)
            .await;
        assert!(matches!(result, Err(AccountError::WrongPassword)));
    }
    let result = accounts
        .login_password("lumine", plain(PASSWORD), client(), NOW)
        .await;
    assert!(matches!(
        result,
        Err(AccountError::Throttled { retry_after_secs: 900 })
    ));
    let later = NOW.saturating_add(open_shen_sdk::accounts::LOGIN_WINDOW);
    let login = accounts
        .login_password("lumine", plain(PASSWORD), client(), later)
        .await;
    assert!(login.is_ok());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn parallel_wrong_passwords_cannot_outrun_the_account_limit() {
    let (accounts, _) = setup("").await;
    create(&accounts, "lumine").await;
    let mut attempts = tokio::task::JoinSet::new();
    for host in 0..40u8 {
        let accounts = accounts.clone();
        let address = IpAddr::from([198, 51, 100, host]);
        attempts.spawn(async move {
            accounts
                .login_password("lumine", plain("wrong password"), address, NOW)
                .await
        });
    }
    let mut checked = 0;
    while let Some(result) = attempts.join_next().await {
        match result.unwrap() {
            Err(AccountError::WrongPassword) => checked += 1,
            Err(AccountError::Throttled { .. }) => {}
            other => panic!("expected a refusal, got {:?}", other.err()),
        }
    }
    assert!(checked <= 5, "{checked} wrong passwords were checked");
}

#[tokio::test]
async fn wrong_passwords_split_over_two_sdks_throttle_the_account_on_both() {
    let (first, store) = setup("login_failures_per_account = 2").await;
    let text = "[sdk]\npassword_transport = \"rsa_or_plain\"\nlogin_failures_per_account = 2\n\
                [sdk.http]\nlisten = \"127.0.0.1:0\"\n\
                [sdk.database]\nurl = \"sqlite::memory:\"\n[broker]\nkind = \"in_process\"\n";
    let config = load_config(&ConfigDoc::from_parts(text, Vec::new()).unwrap()).unwrap();
    let second = Accounts::new(store, &config, None);
    let bus = InProcessBus::new();
    let first = first.with_shared_limits(limits(&bus, 1).await);
    let second = second.with_shared_limits(limits(&bus, 2).await);
    create(&first, "lumine").await;

    for accounts in [&first, &second] {
        let result = accounts
            .login_password("lumine", plain("wrong password"), client(), NOW)
            .await;
        assert!(matches!(result, Err(AccountError::WrongPassword)));
    }

    for accounts in [&first, &second] {
        let result = accounts
            .login_password("lumine", plain(PASSWORD), client(), NOW)
            .await;
        assert!(matches!(result, Err(AccountError::Throttled { .. })));
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn parallel_wrong_passwords_over_two_sdks_cannot_outrun_one_account_limit() {
    let (first, store) = setup("").await;
    let second = Accounts::new(store, &config(""), None);
    let bus = InProcessBus::new();
    let first = first.with_shared_limits(limits(&bus, 1).await);
    let second = second.with_shared_limits(limits(&bus, 2).await);
    create(&first, "lumine").await;

    let mut attempts = tokio::task::JoinSet::new();
    for host in 0..40u8 {
        let accounts = if host % 2 == 0 {
            first.clone()
        } else {
            second.clone()
        };
        let address = IpAddr::from([198, 51, 100, host]);
        attempts.spawn(async move {
            accounts
                .login_password("lumine", plain("wrong password"), address, NOW)
                .await
        });
    }
    let mut checked = 0;
    while let Some(result) = attempts.join_next().await {
        match result.unwrap() {
            Err(AccountError::WrongPassword) => checked += 1,
            Err(AccountError::Throttled { .. }) => {}
            other => panic!("expected a refusal, got {:?}", other.err()),
        }
    }

    assert!(checked <= 5, "{checked} wrong passwords were checked");
}

#[tokio::test]
async fn two_sdks_sharing_a_budget_bucket_spend_one_budget() {
    let (first, store) = setup("").await;
    let second = Accounts::new(store, &config(""), None);
    let bus = InProcessBus::new();
    let first = first.with_shared_budgets(budgets(&bus, 1).await);
    let second = second.with_shared_budgets(budgets(&bus, 2).await);
    let attempts = NonZeroU32::new(3).unwrap();
    let window = Duration::from_secs(60 * 60);

    for accounts in [&first, &second, &first] {
        let spent = accounts.spend_budget("api.redeem.0a000001".into(), attempts, window);
        assert_eq!(spent.await, Ok(()));
    }

    let spent = second.spend_budget("api.redeem.0a000001".into(), attempts, window);
    assert_eq!(spent.await, Err(3600));
}

fn config(sdk: &str) -> open_shen_sdk::config::SdkConfig {
    let text = format!(
        "[sdk]\npassword_transport = \"rsa_or_plain\"\n{sdk}\n\
         [sdk.http]\nlisten = \"127.0.0.1:0\"\n[sdk.database]\nurl = \"sqlite::memory:\"\n\
         [broker]\nkind = \"in_process\"\n"
    );

    load_config(&ConfigDoc::from_parts(&text, Vec::new()).unwrap()).unwrap()
}

/// sdk `server`'s broker on `bus`.
fn broker(bus: &InProcessBus, server: u32) -> Broker {
    let server = ServerId::new(server).unwrap();
    let identity = Identity::new(Scope::Global, ServiceKind::Sdk, server).unwrap();
    let config: BrokerConfig = toml::from_str("kind = \"in_process\"").unwrap();

    Broker::in_process(bus, identity, &config)
}

async fn limits(bus: &InProcessBus, server: u32) -> Kv {
    Kv::open(&broker(bus, server), LIMITS_BUCKET, Some(LOGIN_WINDOW))
        .await
        .unwrap()
}

async fn budgets(bus: &InProcessBus, server: u32) -> Kv {
    Kv::open(&broker(bus, server), BUDGETS_BUCKET, Some(BUDGETS_TTL))
        .await
        .unwrap()
}

#[tokio::test]
async fn password_login_with_auto_create_on_creates_the_account_once() {
    let (accounts, _) = setup("auto_create = true\ndefault_permissions = [\"player.*\"]").await;
    let first = accounts
        .login_password("Paimon@Teyvat.com", plain(PASSWORD), client(), NOW)
        .await
        .unwrap();
    assert_eq!(first.created, Created::AutoCreated);
    assert_eq!(first.account.username, "paimon@teyvat.com");
    assert_eq!(first.account.permissions.to_db_string(), "player.*");
    let second = accounts
        .login_password("paimon@teyvat.com", plain(PASSWORD), client(), NOW)
        .await
        .unwrap();
    assert_eq!(second.created, Created::Existing);
    assert_eq!(second.account.id, first.account.id);
    let wrong = accounts
        .login_password(
            "paimon@teyvat.com",
            plain("not the password"),
            client(),
            NOW,
        )
        .await;
    assert!(matches!(wrong, Err(AccountError::WrongPassword)));
}

#[tokio::test]
async fn an_auto_create_admit_refuses_creates_no_account() {
    let (accounts, store) = setup("auto_create = true").await;
    let asked = std::sync::Mutex::new(Vec::new());
    let admit = |name: String| {
        asked.lock().unwrap().push(name);
        std::future::ready(Err(AccountError::PluginRefused("no".to_owned())))
    };

    let result = accounts
        .login_password_admitted("Newcomer", plain(PASSWORD), client(), NOW, admit)
        .await;

    assert!(matches!(result, Err(AccountError::PluginRefused(reason)) if reason == "no"));
    assert_eq!(*asked.lock().unwrap(), ["Newcomer"]);
    let row = store.account_by_username("newcomer").await.unwrap();
    assert!(row.is_none());
}

#[tokio::test]
async fn refused_auto_creates_are_counted_against_the_address() {
    let (accounts, _) = setup("auto_create = true").await;
    let asked = std::sync::atomic::AtomicU32::new(0);
    let admit = |_: String| {
        asked.fetch_add(1, Ordering::Relaxed);
        std::future::ready(Err(AccountError::PluginRefused("no".to_owned())))
    };

    let mut last = None;
    for attempt in 0..21 {
        let name = format!("newcomer{attempt}");
        last = Some(
            accounts
                .login_password_admitted(&name, plain(PASSWORD), client(), NOW, &admit)
                .await,
        );
    }

    assert!(matches!(
        last,
        Some(Err(AccountError::Throttled { retry_after_secs: 900 }))
    ));
    assert_eq!(asked.load(Ordering::Relaxed), 20);
}

#[tokio::test]
async fn names_and_passwords_that_can_never_create_do_not_reach_admit() {
    let (accounts, _) = setup("auto_create = true").await;
    let asked = std::sync::atomic::AtomicU32::new(0);
    let admit = |_: String| {
        asked.fetch_add(1, Ordering::Relaxed);
        std::future::ready(Ok(()))
    };

    let name = accounts
        .login_password_admitted("a b", plain(PASSWORD), client(), NOW, &admit)
        .await;
    let short = accounts
        .login_password_admitted("newcomer", plain("short"), client(), NOW, &admit)
        .await;

    assert!(matches!(name, Err(AccountError::Name(_))));
    assert!(matches!(short, Err(AccountError::Password(_))));
    assert_eq!(asked.load(Ordering::Relaxed), 0);
}

#[tokio::test]
async fn admit_is_asked_only_when_auto_create_makes_an_account() {
    let (accounts, _) = setup("auto_create = true").await;
    create(&accounts, "lumine").await;
    let asked = std::sync::Mutex::new(Vec::new());
    let admit = |name: String| {
        asked.lock().unwrap().push(name);
        std::future::ready(Ok(()))
    };

    let existing = accounts
        .login_password_admitted("lumine", plain(PASSWORD), client(), NOW, &admit)
        .await
        .unwrap();
    let made = accounts
        .login_password_admitted("aether", plain(PASSWORD), client(), NOW, &admit)
        .await
        .unwrap();

    assert_eq!(existing.created, Created::Existing);
    assert_eq!(made.created, Created::AutoCreated);
    assert_eq!(*asked.lock().unwrap(), ["aether"]);
}

#[tokio::test]
async fn auto_create_applies_the_password_policy() {
    let (accounts, store) = setup("auto_create = true").await;
    let result = accounts
        .login_password("newcomer", plain("short"), client(), NOW)
        .await;
    assert!(matches!(result, Err(AccountError::Password(_))));
    assert!(
        store
            .account_by_username("newcomer")
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn two_concurrent_auto_creates_of_one_name_yield_one_account() {
    let (accounts, _) = setup("auto_create = true").await;
    let (first, second) = tokio::join!(
        accounts.login_password("aether", plain(PASSWORD), client(), NOW),
        accounts.login_password("aether", plain(PASSWORD), client(), NOW),
    );
    let (first, second) = (first.unwrap(), second.unwrap());
    assert_eq!(first.account.id, second.account.id);
    let created = [first.created, second.created];
    assert!(created.contains(&Created::AutoCreated) && created.contains(&Created::Existing));
}

#[tokio::test]
async fn a_wrong_password_is_rejected_and_issues_no_token() {
    let (accounts, store) = setup("").await;
    create(&accounts, "lumine").await;
    let result = accounts
        .login_password("lumine", plain("wrong password"), client(), NOW)
        .await;
    assert!(matches!(result, Err(AccountError::WrongPassword)));
    assert_eq!(token_count(&store).await, 0);
    session(&accounts, "lumine").await;
    assert_eq!(token_count(&store).await, 1);
}

#[tokio::test]
async fn a_session_token_logs_in_until_it_expires() {
    let (accounts, _) = setup("session_token_ttl_secs = 60").await;
    let id = create(&accounts, "lumine").await;
    let token = session(&accounts, "lumine").await;
    let row = accounts.login_session(id, &token, NOW).await.unwrap();
    assert_eq!(row.id, id);
    let almost = UnixMillis(NOW.0 + 59_999);
    assert!(accounts.login_session(id, &token, almost).await.is_ok());
    let expired = UnixMillis(NOW.0 + 60_000);
    let result = accounts.login_session(id, &token, expired).await;
    assert!(matches!(result, Err(AccountError::TokenRejected)));
    let junk = accounts.login_session(id, "not-a-token", NOW).await;
    assert!(matches!(junk, Err(AccountError::TokenRejected)));
}

#[tokio::test]
async fn session_owner_finds_the_account_of_a_live_session_token() {
    let (accounts, _) = setup("").await;
    let id = create(&accounts, "lumine").await;
    let token = session(&accounts, "lumine").await;
    assert_eq!(accounts.session_owner(&token, NOW).await.unwrap(), id);
    let unknown = "Abc123Abc123Abc123Abc123Abc123Ab";
    let result = accounts.session_owner(unknown, NOW).await;
    assert!(matches!(result, Err(AccountError::TokenRejected)));
}

#[tokio::test]
async fn another_devices_combo_login_leaves_this_devices_combo_live() {
    let (accounts, _) = setup("").await;
    let id = create(&accounts, "lumine").await;
    let kicked = session(&accounts, "lumine").await;
    let other = session(&accounts, "lumine").await;
    let first = accounts.issue_combo(id, &kicked, NOW).await.unwrap();
    let first = first.secret.expose().to_owned();
    assert!(accounts.verify_combo(id, &first, NOW).await.is_ok());

    let second = accounts.issue_combo(id, &other, NOW).await.unwrap();
    assert_eq!(accounts.verify_combo(id, &first, NOW).await.unwrap().id, id);
    let second = second.secret.expose();
    assert_eq!(accounts.verify_combo(id, second, NOW).await.unwrap().id, id);
}

#[tokio::test]
async fn a_combo_token_of_another_account_is_rejected() {
    let (accounts, _) = setup("").await;
    let lumine = create(&accounts, "lumine").await;
    let aether = create(&accounts, "aether").await;
    let token = session(&accounts, "lumine").await;
    let refused = accounts.issue_combo(aether, &token, NOW).await;
    assert!(matches!(refused, Err(AccountError::TokenRejected)));
    let combo = accounts.issue_combo(lumine, &token, NOW).await.unwrap();
    let result = accounts
        .verify_combo(aether, combo.secret.expose(), NOW)
        .await;
    assert!(matches!(result, Err(AccountError::TokenRejected)));
}

#[tokio::test]
async fn verify_token_with_an_expired_combo_answers_token_error() {
    let (accounts, _) = setup("combo_token_ttl_secs = 60").await;
    let id = create(&accounts, "lumine").await;
    let token = session(&accounts, "lumine").await;
    let combo = accounts.issue_combo(id, &token, NOW).await.unwrap();
    let later = UnixMillis(NOW.0 + 60_000);
    let error = accounts
        .verify_combo(id, combo.secret.expose(), later)
        .await
        .unwrap_err();
    assert!(matches!(error, AccountError::TokenRejected));
    assert_eq!(retcode(&error), Some(Retcode::TOKEN_ERROR));
}

#[tokio::test]
async fn get_account_by_username_returns_the_same_account_as_by_id() {
    let (accounts, _) = setup("").await;
    let id = create(&accounts, "lumine").await;
    let by_id = accounts.get(AccountKey::Id(id)).await.unwrap();
    let by_name = accounts.get(AccountKey::Username("Lumine")).await.unwrap();
    assert_eq!(by_id, by_name);
    let missing = accounts.get(AccountKey::Id(AccountId(999))).await;
    assert!(matches!(missing, Err(AccountError::UnknownAccount)));
}

#[tokio::test]
async fn a_banned_account_logs_in_with_a_password_a_session_and_a_combo_login() {
    let (accounts, _) = setup("").await;
    let id = create(&accounts, "lumine").await;
    let until = UnixMillis(NOW.0 + DAY_MS);
    accounts
        .ban(id, BanUntil::At(until), "cheating", NOW)
        .await
        .unwrap();
    let login = accounts
        .login_password("lumine", plain(PASSWORD), client(), NOW)
        .await
        .unwrap();
    let token = login.session.secret.expose();
    assert_eq!(accounts.login_session(id, token, NOW).await.unwrap().id, id);
    let combo = accounts.issue_combo(id, token, NOW).await.unwrap();
    let verified = accounts.verify_combo(id, combo.secret.expose(), NOW).await;
    assert!(matches!(
        verified,
        Err(AccountError::Banned { until: BanUntil::At(at), reason }) if at == until && reason == "cheating"
    ));
    let wrong = accounts
        .login_password("lumine", plain("wrong password"), client(), NOW)
        .await;
    assert!(matches!(wrong, Err(AccountError::WrongPassword)));
}

#[tokio::test]
async fn banning_keeps_the_session_and_combo_tokens() {
    let (accounts, _) = setup("").await;
    let id = create(&accounts, "lumine").await;
    let token = session(&accounts, "lumine").await;
    let combo = accounts.issue_combo(id, &token, NOW).await.unwrap();
    accounts
        .ban(id, BanUntil::Permanent, "", NOW)
        .await
        .unwrap();
    assert!(accounts.login_session(id, &token, NOW).await.is_ok());
    accounts.unban(id, NOW).await.unwrap();
    let verify = accounts.verify_combo(id, combo.secret.expose(), NOW).await;
    assert_eq!(verify.unwrap().id, id);
}

#[tokio::test]
async fn a_ban_whose_end_has_passed_is_refused_and_leaves_the_standing_ban() {
    let (accounts, _) = setup("").await;
    let id = create(&accounts, "lumine").await;
    let token = session(&accounts, "lumine").await;
    let mut changes = accounts.changes().unwrap();
    let refused = accounts.ban(id, BanUntil::At(NOW), "cheating", NOW).await;
    assert!(matches!(refused, Err(AccountError::BanEndPassed)));
    assert!(changes.try_recv().is_err());
    assert!(accounts.login_session(id, &token, NOW).await.is_ok());
    accounts
        .ban(id, BanUntil::Permanent, "cheating", NOW)
        .await
        .unwrap();
    let past = UnixMillis(NOW.0 - 1);
    let refused = accounts.ban(id, BanUntil::At(past), "", NOW).await;
    assert!(matches!(refused, Err(AccountError::BanEndPassed)));
    let row = accounts.get(AccountKey::Id(id)).await.unwrap();
    assert_eq!(row.banned_until, Some(BAN_PERMANENT));
    assert_eq!(row.ban_reason.as_deref(), Some("cheating"));
}

#[tokio::test]
async fn a_login_racing_a_delete_leaves_no_token_behind() {
    let (accounts, store) = setup("").await;
    let id = create(&accounts, "lumine").await;
    let (login, deleted) = tokio::join!(
        accounts.login_password("lumine", plain(PASSWORD), client(), NOW),
        accounts.delete(id, NOW),
    );
    deleted.unwrap();
    assert!(matches!(login, Ok(_) | Err(AccountError::Deleted)));
    assert_eq!(token_count(&store).await, 0);
}

#[tokio::test]
async fn an_authkey_racing_a_ban_leaves_the_session_and_combo_but_no_authkey() {
    let (accounts, store) = setup("").await;
    let id = create(&accounts, "lumine").await;
    let token = session(&accounts, "lumine").await;
    let combo = accounts.issue_combo(id, &token, NOW).await.unwrap();
    let region = Region::new("dev").unwrap();
    let (issued, banned) = tokio::join!(
        accounts.issue_authkey(id, Uid(100000001), &region, NOW),
        accounts.ban(id, BanUntil::Permanent, "", NOW),
    );
    banned.unwrap();
    assert!(matches!(issued, Ok(_) | Err(AccountError::Banned { .. })));
    assert!(accounts.login_session(id, &token, NOW).await.is_ok());
    let verified = accounts.verify_combo(id, combo.secret.expose(), NOW).await;
    assert!(matches!(verified, Err(AccountError::Banned { .. })));
    assert_eq!(token_count(&store).await, 2);
}

#[tokio::test]
async fn banning_and_deleting_revoke_authkeys() {
    let (accounts, _) = setup("").await;
    let id = create(&accounts, "lumine").await;
    let region = Region::new("dev").unwrap();
    let (before_ban, _) = accounts
        .issue_authkey(id, Uid(100000001), &region, NOW)
        .await
        .unwrap();
    accounts
        .ban(id, BanUntil::Permanent, "", NOW)
        .await
        .unwrap();
    accounts.unban(id, NOW).await.unwrap();
    let result = accounts.verify_authkey(before_ban.expose(), NOW).await;
    assert!(matches!(result, Err(AccountError::TokenRejected)));
    let (before_delete, _) = accounts
        .issue_authkey(id, Uid(100000001), &region, NOW)
        .await
        .unwrap();
    accounts.delete(id, NOW).await.unwrap();
    accounts.reactivate(id, NOW).await.unwrap();
    let result = accounts.verify_authkey(before_delete.expose(), NOW).await;
    assert!(matches!(result, Err(AccountError::TokenRejected)));
}

#[tokio::test]
async fn a_banned_account_is_refused_at_verify_token_with_account_freeze() {
    let (accounts, _) = setup("").await;
    let id = create(&accounts, "lumine").await;
    let token = session(&accounts, "lumine").await;
    let combo = accounts.issue_combo(id, &token, NOW).await.unwrap();
    accounts
        .ban(id, BanUntil::Permanent, "cheating", NOW)
        .await
        .unwrap();
    let error = accounts
        .verify_combo(id, combo.secret.expose(), NOW)
        .await
        .unwrap_err();
    assert!(matches!(
        &error,
        AccountError::Banned {
            until: BanUntil::Permanent,
            reason,
        } if reason == "cheating"
    ));
    assert_eq!(retcode(&error), Some(Retcode::ACCOUNT_FREEZE));
}

#[tokio::test]
async fn a_bad_combo_answers_token_error_whatever_the_accounts_standing() {
    let (accounts, _) = setup("").await;
    let id = create(&accounts, "lumine").await;
    let token = session(&accounts, "lumine").await;
    let combo = accounts.issue_combo(id, &token, NOW).await.unwrap();
    let combo = combo.secret.expose().to_owned();
    accounts
        .ban(id, BanUntil::Permanent, "cheating", NOW)
        .await
        .unwrap();
    for guess in ["", "A0A0A0A0A0A0A0A0A0A0A0A0A0A0A0A0"] {
        let error = accounts.verify_combo(id, guess, NOW).await.unwrap_err();
        assert!(matches!(error, AccountError::TokenRejected), "{guess}");
    }
    accounts.unban(id, NOW).await.unwrap();
    accounts.delete(id, NOW).await.unwrap();
    let error = accounts.verify_combo(id, &combo, NOW).await.unwrap_err();
    assert_eq!(retcode(&error), Some(Retcode::TOKEN_ERROR));
    let unknown = accounts.verify_combo(AccountId(999), &combo, NOW).await;
    assert!(matches!(unknown, Err(AccountError::TokenRejected)));
}

#[tokio::test]
async fn banning_an_account_sends_account_changed_with_banned() {
    let (accounts, _) = setup("").await;
    let id = create(&accounts, "lumine").await;
    let mut changes = accounts.changes().unwrap();
    accounts
        .ban(id, BanUntil::Permanent, "cheating", NOW)
        .await
        .unwrap();
    let (row, change) = changes.try_recv().unwrap();
    assert_eq!((row.id, change), (id, AccountChange::Banned));
    assert_eq!(row.ban_reason.as_deref(), Some("cheating"));
    accounts.unban(id, NOW).await.unwrap();
    assert!(changes.try_recv().is_err());
}

#[tokio::test]
async fn a_deleted_account_is_refused_and_reactivation_restores_it() {
    let (accounts, _) = setup("delete_grace_secs = 60").await;
    let id = create(&accounts, "lumine").await;
    let mut changes = accounts.changes().unwrap();
    let deleted = accounts.delete(id, NOW).await.unwrap();
    assert_eq!(deleted.purge_after, Some(UnixMillis(NOW.0 + 60_000)));
    assert_eq!(changes.try_recv().unwrap().1, AccountChange::Deleted);
    let result = accounts
        .login_password("lumine", plain(PASSWORD), client(), NOW)
        .await;
    assert!(matches!(result, Err(AccountError::Deleted)));
    assert_eq!(
        retcode(&AccountError::Deleted),
        Some(Retcode::ACCOUNT_NOT_EXIST)
    );
    let restored = accounts.reactivate(id, NOW).await.unwrap();
    assert_eq!((restored.deleted_at, restored.purge_after), (None, None));
    let login = accounts
        .login_password("lumine", plain(PASSWORD), client(), NOW)
        .await;
    assert!(login.is_ok());
}

#[tokio::test]
async fn reactivating_a_purged_account_is_unknown_account() {
    let (accounts, store) = setup("delete_grace_secs = 60").await;
    let id = create(&accounts, "lumine").await;
    accounts.delete(id, NOW).await.unwrap();
    store.purge_due(UnixMillis(NOW.0 + 60_000)).await.unwrap();
    let result = accounts.reactivate(id, NOW).await;
    assert!(matches!(result, Err(AccountError::UnknownAccount)));
}

#[tokio::test]
async fn reactivating_after_the_grace_is_unknown_account() {
    let (accounts, store) = setup("delete_grace_secs = 60").await;
    let id = create(&accounts, "lumine").await;
    accounts.delete(id, NOW).await.unwrap();
    let result = accounts.reactivate(id, UnixMillis(NOW.0 + 60_000)).await;
    assert!(matches!(result, Err(AccountError::UnknownAccount)));
    let row = store.account_by_id(id).await.unwrap().unwrap();
    assert_eq!(row.deleted_at, Some(NOW));
}

#[tokio::test]
async fn deleting_a_deleted_account_keeps_its_purge_time_and_sends_nothing() {
    let (accounts, _) = setup("delete_grace_secs = 60").await;
    let id = create(&accounts, "lumine").await;
    let first = accounts.delete(id, NOW).await.unwrap();
    let mut changes = accounts.changes().unwrap();
    let again = accounts
        .delete(id, UnixMillis(NOW.0 + 30_000))
        .await
        .unwrap();
    assert_eq!(
        (again.deleted_at, again.purge_after),
        (first.deleted_at, first.purge_after)
    );
    assert!(changes.try_recv().is_err());
}

#[tokio::test]
async fn an_issued_authkey_verifies_to_its_account_uid_and_region() {
    let (accounts, _) = setup("").await;
    let id = create(&accounts, "lumine").await;
    let region = Region::new("dev").unwrap();
    let (authkey, expires_at) = accounts
        .issue_authkey(id, Uid(100000001), &region, NOW)
        .await
        .unwrap();
    assert_eq!(expires_at, UnixMillis(NOW.0 + DAY_MS));
    let owner = accounts
        .verify_authkey(authkey.expose(), NOW)
        .await
        .unwrap();
    assert_eq!(
        (owner.account, owner.uid, owner.region),
        (id, Uid(100000001), region)
    );
    let forged = authkey.expose().replacen("100000001", "100000002", 1);
    let result = accounts.verify_authkey(&forged, NOW).await;
    assert!(matches!(result, Err(AccountError::TokenRejected)));
}

#[tokio::test]
async fn an_expired_authkey_answers_token_error() {
    let (accounts, _) = setup("authkey_ttl_secs = 60").await;
    let id = create(&accounts, "lumine").await;
    let region = Region::new("dev").unwrap();
    let (authkey, _) = accounts
        .issue_authkey(id, Uid(100000001), &region, NOW)
        .await
        .unwrap();
    let later = UnixMillis(NOW.0 + 60_000);
    let error = accounts
        .verify_authkey(authkey.expose(), later)
        .await
        .unwrap_err();
    assert_eq!(retcode(&error), Some(Retcode::TOKEN_ERROR));
}

#[tokio::test]
async fn a_banned_account_is_refused_an_authkey() {
    let (accounts, _) = setup("").await;
    let id = create(&accounts, "lumine").await;
    let region = Region::new("dev").unwrap();
    accounts
        .ban(id, BanUntil::Permanent, "", NOW)
        .await
        .unwrap();
    let result = accounts.issue_authkey(id, Uid(1), &region, NOW).await;
    assert!(matches!(result, Err(AccountError::Banned { .. })));
}

#[tokio::test]
async fn setting_permissions_sends_account_changed() {
    let (accounts, _) = setup("").await;
    let id = create(&accounts, "lumine").await;
    let mut changes = accounts.changes().unwrap();
    let set = PermissionSet::parse("command.*,-command.ban").unwrap();
    let row = accounts
        .set_permissions(id, set.clone(), NOW)
        .await
        .unwrap();
    assert_eq!(row.permissions, set);
    let (sent, change) = changes.try_recv().unwrap();
    assert_eq!(
        (sent.permissions, change),
        (set, AccountChange::Permissions)
    );
}

#[tokio::test]
async fn replace_permissions_changes_only_accounts_holding_the_old_set() {
    let (accounts, _) = setup("default_permissions = [\"player.*\"]").await;
    let first = create(&accounts, "lumine").await;
    let second = create(&accounts, "aether").await;
    let other = create(&accounts, "paimon").await;

    let custom = PermissionSet::parse("command.*").unwrap();
    accounts
        .set_permissions(other, custom.clone(), NOW)
        .await
        .unwrap();

    let mut changes = accounts.changes().unwrap();
    let from = PermissionSet::parse("player.*").unwrap();
    let to = PermissionSet::parse("player.*,command.help").unwrap();
    assert_eq!(
        accounts.replace_permissions(&from, &to, NOW).await.unwrap(),
        2
    );

    let mut changed = vec![
        changes.try_recv().unwrap().0.id,
        changes.try_recv().unwrap().0.id,
    ];
    changed.sort();
    assert_eq!(changed, vec![first, second]);

    let untouched = accounts.get(AccountKey::Id(other)).await.unwrap();
    assert_eq!(untouched.permissions, custom);
}

#[tokio::test]
async fn a_second_changes_call_gets_none_and_leaves_the_first_receiver_fed() {
    let (accounts, _) = setup("").await;
    let id = create(&accounts, "lumine").await;
    let mut changes = accounts.changes().unwrap();
    assert!(accounts.changes().is_none());
    let set = PermissionSet::parse("command.*").unwrap();
    accounts.set_permissions(id, set, NOW).await.unwrap();
    assert_eq!(changes.try_recv().unwrap().0.id, id);
}

#[tokio::test]
async fn set_country_stores_the_country() {
    let (accounts, _) = setup("").await;
    let id = create(&accounts, "lumine").await;
    accounts.set_country(id, "DE", NOW).await.unwrap();
    assert_eq!(
        accounts.get(AccountKey::Id(id)).await.unwrap().country,
        "DE"
    );
}

#[tokio::test]
async fn a_ban_written_after_a_later_stamped_write_carries_a_newer_stamp() {
    let (accounts, _) = setup("").await;
    let id = create(&accounts, "lumine").await;
    let later = UnixMillis(4_000_000_000_000);
    accounts.set_country(id, "DE", later).await.unwrap();

    let banned = accounts.ban(id, BanUntil::Permanent, "cheating", NOW).await;

    assert!(banned.unwrap().updated_at > later);
}

#[tokio::test]
async fn an_account_write_is_stamped_by_the_clock_once_it_holds_the_lock() {
    let (accounts, _) = setup("").await;
    let id = create(&accounts, "lumine").await;
    let before = UnixMillis::now();

    let banned = accounts.ban(id, BanUntil::Permanent, "cheating", NOW).await;

    assert!(banned.unwrap().updated_at >= before);
}

#[tokio::test]
async fn registration_creates_are_refused_while_registration_is_closed() {
    let (accounts, _) = setup("").await;
    let new = CreateAccount {
        username: "lumine",
        email: Some("lumine@teyvat.com"),
        password: PASSWORD,
        permissions: None,
    };
    let result = accounts
        .create(new, NewAccountSource::Registration, NOW)
        .await;
    assert!(matches!(result, Err(AccountError::RegistrationClosed)));
}

#[tokio::test]
async fn a_taken_username_or_email_is_reported_as_taken() {
    let (accounts, _) = setup("").await;
    let new = |username, email| CreateAccount {
        username,
        email,
        password: PASSWORD,
        permissions: None,
    };
    let source = NewAccountSource::Admin;
    let first = new("lumine", Some("lumine@teyvat.com"));
    accounts.create(first, source, NOW).await.unwrap();
    let username = accounts.create(new("LUMINE", None), source, NOW).await;
    assert!(matches!(username, Err(AccountError::UsernameTaken)));
    let email = new("aether", Some("Lumine@Teyvat.com"));
    let email = accounts.create(email, source, NOW).await;
    assert!(matches!(email, Err(AccountError::EmailTaken)));
    let bad = accounts.create(new("a b", None), source, NOW).await;
    assert!(matches!(bad, Err(AccountError::Name(_))));
    assert_eq!(retcode(&AccountError::UsernameTaken), Some(Retcode::FAIL));
}

#[tokio::test]
async fn an_email_shaped_name_cannot_name_two_accounts() {
    let (accounts, _) = setup("").await;
    let new = |username, email| CreateAccount {
        username,
        email,
        password: PASSWORD,
        permissions: None,
    };
    let admin = NewAccountSource::Admin;

    create(&accounts, "Lumine@Teyvat.com").await;
    let shadow = new("mallory", Some("lumine@teyvat.com"));
    let shadow = accounts.create(shadow, admin, NOW).await;
    assert!(matches!(shadow, Err(AccountError::EmailTaken)));

    accounts
        .create(new("aether", Some("aether@teyvat.com")), admin, NOW)
        .await
        .unwrap();

    let squat = accounts
        .create(new("Aether@Teyvat.com", None), admin, NOW)
        .await;
    assert!(matches!(squat, Err(AccountError::UsernameTaken)));

    let login = accounts
        .login_password("lumine@teyvat.com", plain(PASSWORD), client(), NOW)
        .await;
    assert!(login.is_ok());
}

fn migrations_up_to(last: &str) -> PathBuf {
    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/open-shen-data/migrations/sqlite");
    let dir = scratch("migrations");
    std::fs::create_dir_all(&dir).unwrap();
    for entry in std::fs::read_dir(source).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap().to_owned();
        if name.as_str() <= last {
            std::fs::copy(&path, dir.join(name)).unwrap();
        }
    }
    dir
}

fn scratch(what: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "open-shen-sdk-{what}-{}-{}",
        std::process::id(),
        NEXT_DATABASE.fetch_add(1, Ordering::Relaxed)
    ))
}

/// A SQLite file holding the migrations up to `last`, as an older server left it.
async fn older_database(last: &str, seed: &'static str) -> (String, PathBuf, PathBuf) {
    let file = scratch("db");
    let url = format!("sqlite://{}?mode=rwc", file.display());
    let dir = migrations_up_to(last);
    let pool = sqlx::SqlitePool::connect(&url).await.unwrap();
    sqlx::migrate::Migrator::new(dir.as_path())
        .await
        .unwrap()
        .run(&pool)
        .await
        .unwrap();
    sqlx::raw_sql(seed).execute(&pool).await.unwrap();
    pool.close().await;
    (url, file, dir)
}

async fn open(url: &str) -> Store {
    let config = DatabaseConfig { url: url.into(), ..DatabaseConfig::default() };
    Store::connect(&config).await.unwrap()
}

#[tokio::test]
async fn migration_0002_adds_its_columns_to_an_existing_database() {
    let seed = "INSERT INTO account (username, password_hash, permissions, created_at, updated_at) \
                VALUES ('lumine', 'x', '', 1, 1)";
    let (url, file, dir) = older_database("0001_initial.sql", seed).await;
    let store = open(&url).await;
    let row = store.account_by_username("lumine").await.unwrap().unwrap();
    assert_eq!(
        (row.password_changed_at, row.country.as_str()),
        (UnixMillis(0), "")
    );
    store.close().await;
    std::fs::remove_file(file).unwrap();
    std::fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn migration_0007_adds_the_setting_and_audit_tables() {
    let (url, file, dir) = older_database("0006_offline_op_dead.sql", "SELECT 1").await;
    let store = open(&url).await;

    let row = open_shen_data::SettingRow {
        key: "maintenance/dev".into(),
        value: "{}".into(),
        updated_at: NOW,
        updated_by: "console 1".into(),
    };
    store.put_setting(&row).await.unwrap();
    assert_eq!(
        store.list_settings("maintenance/").await.unwrap(),
        vec![row]
    );

    let audit = open_shen_data::AuditRow {
        id: 0,
        at: NOW,
        caller: "console 1".into(),
        op: "ban".into(),
        region: "dev".into(),
        target_uid: None,
        outcome: "ok".into(),
        line: String::new(),
        canonical_line: String::new(),
    };
    assert!(store.append_audit(&audit).await.unwrap() > 0);

    store.close().await;
    std::fs::remove_file(file).unwrap();
    std::fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn the_purge_removes_accounts_past_the_grace_period() {
    let (accounts, store) = setup("delete_grace_secs = 60").await;
    let deleted = create(&accounts, "lumine").await;
    let kept = create(&accounts, "aether").await;
    accounts.delete(deleted, NOW).await.unwrap();
    accounts.sweep(UnixMillis(NOW.0 + 59_999)).await.unwrap();
    assert!(store.account_by_id(deleted).await.unwrap().is_some());
    accounts.sweep(UnixMillis(NOW.0 + 60_000)).await.unwrap();
    assert!(store.account_by_id(deleted).await.unwrap().is_none());
    assert!(store.account_by_id(kept).await.unwrap().is_some());
}

#[tokio::test]
async fn the_sweep_deletes_only_expired_tokens() {
    let (accounts, store) = setup("session_token_ttl_secs = 60").await;
    let id = create(&accounts, "lumine").await;
    let early = session(&accounts, "lumine").await;
    let later = UnixMillis(NOW.0 + 30_000);
    let late = accounts
        .login_password("lumine", plain(PASSWORD), client(), later)
        .await
        .unwrap();
    accounts.sweep(UnixMillis(NOW.0 + 60_000)).await.unwrap();
    let swept = accounts.login_session(id, &early, NOW).await;
    assert!(matches!(swept, Err(AccountError::TokenRejected)));
    let late = late.session.secret.expose();
    assert!(accounts.login_session(id, late, later).await.is_ok());
    assert_eq!(token_count(&store).await, 1);
}

#[tokio::test]
async fn the_sweep_prunes_the_login_limiter() {
    let (accounts, _) = setup("login_failures_per_address = 1").await;
    let unknown = accounts
        .login_password("nobody", plain(PASSWORD), client(), NOW)
        .await;
    assert!(matches!(unknown, Err(AccountError::UnknownAccount)));
    let window = open_shen_sdk::accounts::LOGIN_WINDOW;
    accounts.sweep(NOW.saturating_add(window)).await.unwrap();
    let after = accounts
        .login_password("nobody", plain(PASSWORD), client(), NOW)
        .await;
    assert!(matches!(after, Err(AccountError::UnknownAccount)));
}

const VERIFYING: &str = "[sdk.frontend]\nfrontend_url = \"https://account.example.com\"\n\
                         require_email_verification = true";

/// `lumine`, with an email whose verification is `verified_at`.
async fn create_with_email(
    accounts: &Accounts,
    store: &Store,
    verified_at: Option<UnixMillis>,
) -> AccountId {
    let new = CreateAccount {
        username: "lumine",
        email: Some("lumine@example.com"),
        password: PASSWORD,
        permissions: None,
    };
    let id = accounts
        .create(new, NewAccountSource::Admin, NOW)
        .await
        .unwrap()
        .id;
    store
        .set_account_email(id, Some("lumine@example.com"), verified_at, NOW)
        .await
        .unwrap();

    id
}

#[tokio::test]
async fn an_unverified_email_refuses_the_password_login_once_the_password_is_right() {
    let (accounts, store) = setup(VERIFYING).await;
    create_with_email(&accounts, &store, None).await;
    let wrong = accounts
        .login_password("lumine", plain("wrong password"), client(), NOW)
        .await;
    assert!(matches!(wrong, Err(AccountError::WrongPassword)));
    let login = accounts
        .login_password("lumine", plain(PASSWORD), client(), NOW)
        .await;
    assert!(matches!(login, Err(AccountError::EmailUnverified)));
    assert_eq!(token_count(&store).await, 0);
}

#[tokio::test]
async fn an_unverified_email_refuses_the_combo_of_an_earlier_session() {
    let (accounts, store) = setup(VERIFYING).await;
    let id = create_with_email(&accounts, &store, Some(NOW)).await;
    let session = session(&accounts, "lumine").await;
    store
        .set_account_email(id, Some("lumine@example.com"), None, NOW)
        .await
        .unwrap();
    let combo = accounts.issue_combo(id, &session, NOW).await;
    assert!(matches!(combo, Err(AccountError::EmailUnverified)));
}

#[tokio::test]
async fn an_unverified_email_logs_in_while_verification_is_off() {
    let (accounts, store) = setup("").await;
    let id = create_with_email(&accounts, &store, None).await;
    let session = session(&accounts, "lumine").await;
    assert!(accounts.issue_combo(id, &session, NOW).await.is_ok());
}

#[tokio::test]
async fn an_account_without_an_email_is_refused_while_verification_is_on() {
    let (accounts, _) = setup(VERIFYING).await;
    create(&accounts, "lumine").await;
    let login = accounts
        .login_password("lumine", plain(PASSWORD), client(), NOW)
        .await;
    assert!(matches!(login, Err(AccountError::EmailUnverified)));
}

#[tokio::test]
async fn a_combo_issued_before_the_email_lost_its_verification_is_refused_at_verify_token() {
    let (accounts, store) = setup(VERIFYING).await;
    let id = create_with_email(&accounts, &store, Some(NOW)).await;
    let session = session(&accounts, "lumine").await;
    let combo = accounts.issue_combo(id, &session, NOW).await.unwrap();
    store
        .set_account_email(id, Some("lumine@example.com"), None, NOW)
        .await
        .unwrap();

    let verified = accounts.verify_combo(id, combo.secret.expose(), NOW).await;
    assert!(matches!(verified, Err(AccountError::EmailUnverified)));
}

#[tokio::test]
async fn a_verified_email_logs_in_while_verification_is_on() {
    let (accounts, store) = setup(VERIFYING).await;
    let id = create_with_email(&accounts, &store, Some(NOW)).await;
    let session = session(&accounts, "lumine").await;
    assert!(accounts.issue_combo(id, &session, NOW).await.is_ok());
}

async fn ticket(accounts: &Accounts, account: AccountId) -> IssuedToken {
    let row = accounts.get(AccountKey::Id(account)).await.unwrap();
    accounts.issue_game_login(&row, NOW).await.unwrap()
}

#[tokio::test]
async fn a_game_login_ticket_signs_its_account_in_once() {
    let (accounts, _) = setup("").await;
    let id = create(&accounts, "kirara").await;
    let ticket = ticket(&accounts, id).await;
    assert_eq!(ticket.expires_at, NOW.saturating_add(GAME_LOGIN_TTL));

    let login = accounts
        .login_ticket(ticket.secret.expose(), client(), NOW)
        .await
        .unwrap();
    assert_eq!((login.account.id, login.created), (id, Created::Existing));
    let session = login.session.secret.expose();
    accounts.login_session(id, session, NOW).await.unwrap();

    let again = accounts
        .login_ticket(ticket.secret.expose(), client(), NOW)
        .await;
    assert!(matches!(again, Err(AccountError::TokenRejected)));
}

#[tokio::test]
async fn a_game_login_ticket_works_until_its_expiry_and_not_at_it() {
    let (accounts, _) = setup("").await;
    let id = create(&accounts, "kirara").await;

    let live = ticket(&accounts, id).await;
    let last_moment = UnixMillis(live.expires_at.0 - 1);
    let login = accounts.login_ticket(live.secret.expose(), client(), last_moment);
    assert_eq!(login.await.unwrap().account.id, id);

    let late = ticket(&accounts, id).await;
    let login = accounts.login_ticket(late.secret.expose(), client(), late.expires_at);
    assert!(matches!(login.await, Err(AccountError::TokenRejected)));
}

#[tokio::test]
async fn refused_game_login_tickets_count_against_the_address_limit() {
    let (accounts, _) = setup("login_failures_per_address = 2").await;
    let id = create(&accounts, "kirara").await;
    let guess = "A".repeat(32);
    for _ in 0..2 {
        let login = accounts.login_ticket(&guess, client(), NOW).await;
        assert!(matches!(login, Err(AccountError::TokenRejected)));
    }

    let ticket = ticket(&accounts, id).await;
    let login = accounts.login_ticket(ticket.secret.expose(), client(), NOW);
    assert!(matches!(login.await, Err(AccountError::Throttled { .. })));
}

#[tokio::test]
async fn a_delete_ends_the_accounts_game_login_tickets() {
    let (accounts, _) = setup("").await;
    let id = create(&accounts, "kirara").await;
    let ticket = ticket(&accounts, id).await;
    accounts.delete(id, NOW).await.unwrap();

    let login = accounts.login_ticket(ticket.secret.expose(), client(), NOW);
    assert!(matches!(login.await, Err(AccountError::TokenRejected)));
}

#[tokio::test]
async fn an_unverified_email_gets_no_game_login_while_verification_is_required() {
    let verifying = "[sdk.frontend]\nfrontend_url = \"https://account.example.com\"\n\
                     require_email_verification = true";
    let (accounts, store) = setup(verifying).await;
    let id = create(&accounts, "kirara").await;
    let row = accounts.get(AccountKey::Id(id)).await.unwrap();
    let refused = accounts.issue_game_login(&row, NOW).await;
    assert!(matches!(refused, Err(AccountError::EmailUnverified)));

    let email = Some("kirara@inazuma.com");
    store
        .set_account_email(id, email, Some(NOW), NOW)
        .await
        .unwrap();
    let ticket = ticket(&accounts, id).await;
    store.set_account_email(id, email, None, NOW).await.unwrap();
    let login = accounts.login_ticket(ticket.secret.expose(), client(), NOW);
    assert!(matches!(login.await, Err(AccountError::EmailUnverified)));
}

#[tokio::test]
async fn a_new_password_ends_a_live_game_login_ticket() {
    let (accounts, _) = setup("").await;
    let id = create(&accounts, "kirara").await;
    let ticket = ticket(&accounts, id).await;
    let row = accounts.get(AccountKey::Id(id)).await.unwrap();
    let changed = accounts.change_password(&row, Some(PASSWORD), "battery staple", NOW);
    changed.await.unwrap();

    let login = accounts.login_ticket(ticket.secret.expose(), client(), NOW);
    assert!(matches!(login.await, Err(AccountError::TokenRejected)));
}

#[tokio::test]
async fn a_game_login_ticket_minted_racing_a_new_password_is_refused() {
    let (accounts, store) = setup("").await;
    let id = create(&accounts, "kirara").await;
    let minting = accounts.get(AccountKey::Id(id)).await.unwrap();
    let changed = accounts.change_password(&minting, Some(PASSWORD), "battery staple", NOW);
    changed.await.unwrap();

    let refused = accounts.issue_game_login(&minting, NOW).await;
    assert!(matches!(refused, Err(AccountError::WrongPassword)));
    assert_eq!(token_count(&store).await, 1);
}
