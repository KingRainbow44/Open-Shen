use std::borrow::Cow;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use open_shen_data::{
    AccountRow, ApiKeyRow, AuditFilter, AuditRow, BAN_PERMANENT, DataError,
    PLUGIN_KV_MAX_LIST_BYTES, PLUGIN_KV_MAX_ROWS, PluginKvExpect, PluginKvRow, PluginKvWrite,
    PluginKvWritten, Store, check_plugin_kv,
};
use open_shen_protobuf::Message;
use open_shen_transport::admin::{AdminError, check_grant};
use open_shen_transport::catalogue::sdk;
use open_shen_transport::proto::get_account_req::Key;
use open_shen_transport::proto::{
    self, AccountChangedNotify, AccountIdReq, AccountInfo, AccountRsp, ApiKeyInfo, AppendAuditReq,
    AppendAuditRsp, AuditEntry, BanAccountReq, CreateAccountReq, CreateAccountRsp, CreateApiKeyReq,
    CreateApiKeyRsp, GetAccountReq, GetAccountRsp, GetAccountsReq, GetAccountsRsp, IssueAuthkeyReq,
    IssueAuthkeyRsp, ListApiKeysReq, ListApiKeysRsp, ListAuditReq, ListAuditRsp, ListSettingsReq,
    ListSettingsRsp, PluginKvChanged, PluginKvEntry, PluginKvOp, PluginKvReq, PluginKvResult,
    PluginKvRsp, PutSettingReq, PutSettingRsp, ReplacePermissionsReq, ReplacePermissionsRsp,
    RevokeApiKeyReq, RevokeApiKeyRsp, SetPermissionsReq, SetPermissionsRsp, Setting,
    SettingChangedNotify, VerifyAuthkeyReq, VerifyAuthkeyRsp, VerifyTokenReq, VerifyTokenRsp,
};
use open_shen_transport::{
    Broker, BrokerError, Context, Delivery, FailStatus, MAINTENANCE_PREFIX, OperatorClaim,
    OperatorTokenKind, QueueGroup, Region, Request, Rpc, Scope, Sender, Service, ServiceKind,
    TopicRoute, clock_key, maintenance_key,
};
use open_shen_types::{AccountId, PermissionNode, PermissionSet, Retcode, Uid, UnixMillis};
use tokio::sync::{Mutex, Semaphore, mpsc};
use tokio::task::JoinSet;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;
use tracing::{Instrument, debug, error, warn};

use crate::accounts::{
    AccountChange, AccountError, AccountKey, Accounts, BanUntil, CreateAccount, NewAccountSource,
    OperatorRefusal, signed_nodes,
};
use crate::api::auth::{ApiKeyError, ApiKeys};
use crate::audit::Audit;
use crate::settings::{SettingError, SettingKey, Settings};

const SUCC: i32 = Retcode::SUCC.0;
const FAIL: i32 = Retcode::FAIL.0;
/// A hub that went away never takes the queued changes, so shutdown stops waiting for it.
const DRAIN_FOR: Duration = Duration::from_secs(5);
/// How often sdk repeats its last account change number to the games.
const SEQUENCE_EVERY: Duration = Duration::from_secs(5);
/// `account.get_many` reads at once; each is up to 100 rows.
const RECHECK_IN_FLIGHT: usize = 4;
/// The store error stays in sdk's log, so a caller never sees a database detail.
const INTERNAL_TEXT: &str = "sdk internal error";

const GATE: &[ServiceKind] = &[ServiceKind::Gate];
const GAME: &[ServiceKind] = &[ServiceKind::Game];
const ADMIN: &[ServiceKind] = &[ServiceKind::Admin];
const GAME_OR_ADMIN: &[ServiceKind] = &[ServiceKind::Game, ServiceKind::Admin];
const GAME_OR_SDK: &[ServiceKind] = &[ServiceKind::Game, ServiceKind::Sdk];
const DISPATCH_GAME_MULTI_OR_ADMIN: &[ServiceKind] = &[
    ServiceKind::Dispatch,
    ServiceKind::Game,
    ServiceKind::Multi,
    ServiceKind::Admin,
];
/// The global roles that load server plugins.
const PLUGIN_HOSTS: &[ServiceKind] = &[ServiceKind::Sdk, ServiceKind::Dispatch];
/// Keep in sync with the account names in `infra-leaf.yml`.
const REGION_ACCOUNT_PREFIX: &str = "region_";

/// What the `G.sdk.*` handlers serve from.
#[derive(Clone)]
pub struct Sdk {
    pub accounts: Accounts,
    pub settings: Settings,
    pub audit: Audit,
    /// The `/api/v1` keys the admin API manages; kept even without `[sdk.frontend]`.
    pub keys: ApiKeys,
    /// Holds the global plugin key-value rows.
    pub store: Arc<Store>,
}

struct Shared {
    sdk: Sdk,
    broker: Broker,
    /// Held from a setting's commit to its publish, so publishes keep the commit order.
    setting_writes: Mutex<()>,
    /// The same for plugin key-value writes.
    plugin_kv_writes: Mutex<()>,
}

enum Failure {
    /// Logged, then answered with `INTERNAL_TEXT`.
    Internal(String),
    BadRequest(Cow<'static, str>),
}

type Reply<R> = Result<R, Failure>;

#[derive(Clone, Copy)]
struct Subject {
    operation: &'static str,
    callers: &'static [ServiceKind],
    /// In `sdk::REGION_RPCS`: a region's own NATS account may call it unsigned.
    region_rpc: bool,
    /// In `sdk::SIGNED_RPCS`: a region's own NATS account may call it with a signature.
    signed: bool,
}

/// A per-request check on top of the caller column; the flag marks a region's own NATS account.
type Allowed<Q> = fn(&Sender, bool, &Q) -> bool;

/// What a signer must hold for one request, `None` when sdk never serves it signed.
type Required<Q> = fn(&Q) -> Option<Needs>;

/// The nodes of `signed_nodes(operation)`, and the checks a request adds to them.
struct Needs {
    operation: &'static str,
    every_permission: bool,
    grant: Option<Grant>,
}

/// A set the signer grants, checked against the account's set before it.
struct Grant {
    granted: String,
    current: Current,
}

enum Current {
    Nothing,
    Account(AccountId),
    Set(String),
}

/// A signature that checked out, and whether its account may make the call.
struct Signer {
    account: AccountRow,
    refused: Option<String>,
}

#[derive(Debug, thiserror::Error)]
#[error("an sdk broker listener stopped before shutdown")]
pub struct ListenerEnded;

/// The reply retcode for a `G.sdk.*` rpc.
///
/// `None` is `FailStatus::Internal`.
pub fn retcode(error: &AccountError) -> Option<Retcode> {
    let code = match error {
        AccountError::Store(_) | AccountError::Hash(_) => return None,
        AccountError::TokenRejected => Retcode::TOKEN_ERROR,
        AccountError::UnknownAccount | AccountError::Deleted => Retcode::ACCOUNT_NOT_EXIST,
        AccountError::Banned { .. } => Retcode::ACCOUNT_FREEZE,
        _ => Retcode::FAIL,
    };
    Some(code)
}

/// Subscribes every `G.sdk.*` rpc.
///
/// The future serves until `shutdown` and the in-flight rpcs end.
pub async fn serve(
    broker: &Broker,
    services: Sdk,
    max_in_flight: usize,
    shutdown: CancellationToken,
) -> Result<impl Future<Output = Result<(), ListenerEnded>> + Send + 'static, BrokerError> {
    // Taken before any rpc is served, so no change goes unpublished.
    let changes = services.accounts.changes();
    let changes = changes.expect("serve is handed an `Accounts` whose changes nobody took");
    let publisher = Publisher::new(broker);
    let shared = Arc::new(Shared {
        sdk: services,
        broker: broker.clone(),
        setting_writes: Mutex::new(()),
        plugin_kv_writes: Mutex::new(()),
    });

    let mut listeners = Listeners {
        shared,
        shutdown: shutdown.clone(),
        tasks: JoinSet::new(),
        permits: Arc::new(Semaphore::new(max_in_flight)),
    };

    listeners.subscribe_rpcs(max_in_flight).await?;

    Ok(supervise(listeners.tasks, changes, publisher, shutdown))
}

struct Listeners {
    shared: Arc<Shared>,
    shutdown: CancellationToken,
    tasks: JoinSet<()>,
    /// Taken by each rpc `add` subscribes from here on.
    permits: Arc<Semaphore>,
}

impl Listeners {
    /// Subscribes the logins first, then the rest under a second bound and rechecks under a third.
    async fn subscribe_rpcs(&mut self, max_in_flight: usize) -> Result<(), BrokerError> {
        self.add("token.verify", GATE, &sdk::TOKEN_VERIFY, verify_token)
            .await?;
        // The rest share a second bound, so writes queued on a lock cannot starve logins.
        self.permits = Arc::new(Semaphore::new(max_in_flight));
        self.add("account.get", GAME_OR_ADMIN, &sdk::ACCOUNT_GET, get_account)
            .await?;
        self.add_signed(
            "account.create",
            ADMIN,
            &sdk::ACCOUNT_CREATE,
            create_needs,
            create_account,
        )
        .await?;
        self.add_signed(
            "account.set_permissions",
            GAME_OR_ADMIN,
            &sdk::ACCOUNT_SET_PERMISSIONS,
            set_needs,
            set_permissions,
        )
        .await?;
        self.add_signed(
            "account.replace_permissions",
            GAME_OR_ADMIN,
            &sdk::ACCOUNT_REPLACE_PERMISSIONS,
            replace_needs,
            replace_permissions,
        )
        .await?;
        self.add_signed(
            "account.ban",
            ADMIN,
            &sdk::ACCOUNT_BAN,
            |_| Some(needs("account.ban")),
            ban,
        )
        .await?;
        self.add_signed(
            "account.unban",
            ADMIN,
            &sdk::ACCOUNT_UNBAN,
            |_| Some(needs("account.unban")),
            unban,
        )
        .await?;
        self.add_signed(
            "account.delete",
            ADMIN,
            &sdk::ACCOUNT_DELETE,
            |_| Some(needs("account.delete")),
            delete,
        )
        .await?;
        self.add_signed(
            "account.reactivate",
            ADMIN,
            &sdk::ACCOUNT_REACTIVATE,
            |_| Some(needs("account.reactivate")),
            reactivate,
        )
        .await?;
        self.add("authkey.issue", GAME, &sdk::AUTHKEY_ISSUE, issue_authkey)
            .await?;
        self.add(
            "authkey.verify",
            GAME_OR_SDK,
            &sdk::AUTHKEY_VERIFY,
            verify_authkey,
        )
        .await?;
        self.add(
            "setting.list",
            DISPATCH_GAME_MULTI_OR_ADMIN,
            &sdk::SETTING_LIST,
            list_settings,
        )
        .await?;
        self.add_checked(
            "setting.put",
            GAME_OR_ADMIN,
            &sdk::SETTING_PUT,
            may_put,
            maintenance_needs,
            put_setting,
        )
        .await?;
        self.add(
            "audit.append",
            GAME_OR_ADMIN,
            &sdk::AUDIT_APPEND,
            append_audit,
        )
        .await?;
        self.add("audit.list", ADMIN, &sdk::AUDIT_LIST, list_audit)
            .await?;
        self.add_signed(
            "api_key.create",
            ADMIN,
            &sdk::API_KEY_CREATE,
            api_key_create_needs,
            create_api_key,
        )
        .await?;
        self.add("plugin.kv", PLUGIN_HOSTS, &sdk::PLUGIN_KV, plugin_kv)
            .await?;
        self.add_signed(
            "api_key.list",
            ADMIN,
            &sdk::API_KEY_LIST,
            |_| Some(needs("api_key.list")),
            list_api_keys,
        )
        .await?;
        self.add_signed(
            "api_key.revoke",
            ADMIN,
            &sdk::API_KEY_REVOKE,
            |_| Some(needs("api_key.revoke")),
            revoke_api_key,
        )
        .await?;
        // A region's recheck storm waits here, never on the bound the login checks share.
        self.permits = Arc::new(Semaphore::new(RECHECK_IN_FLIGHT));
        self.add(
            "account.get_many",
            GAME,
            &sdk::ACCOUNT_GET_MANY,
            get_accounts,
        )
        .await?;

        Ok(())
    }

    async fn add<Q, R, F, Fut>(
        &mut self,
        operation: &'static str,
        callers: &'static [ServiceKind],
        rpc: &Rpc<Q, R>,
        handle: F,
    ) -> Result<(), BrokerError>
    where
        Q: Message + Send + 'static,
        R: Message + Send + Sync + 'static,
        F: Fn(Arc<Shared>, Q) -> Fut + Copy + Send + 'static,
        Fut: Future<Output = Reply<R>> + Send + 'static,
    {
        self.add_checked(operation, callers, rpc, any_request, never_signed, handle)
            .await
    }

    async fn add_signed<Q, R, F, Fut>(
        &mut self,
        operation: &'static str,
        callers: &'static [ServiceKind],
        rpc: &Rpc<Q, R>,
        required: Required<Q>,
        handle: F,
    ) -> Result<(), BrokerError>
    where
        Q: Message + Send + 'static,
        R: Message + Send + Sync + 'static,
        F: Fn(Arc<Shared>, Q) -> Fut + Copy + Send + 'static,
        Fut: Future<Output = Reply<R>> + Send + 'static,
    {
        self.add_checked(operation, callers, rpc, any_request, required, handle)
            .await
    }

    async fn add_checked<Q, R, F, Fut>(
        &mut self,
        operation: &'static str,
        callers: &'static [ServiceKind],
        rpc: &Rpc<Q, R>,
        allowed: Allowed<Q>,
        required: Required<Q>,
        handle: F,
    ) -> Result<(), BrokerError>
    where
        Q: Message + Send + 'static,
        R: Message + Send + Sync + 'static,
        F: Fn(Arc<Shared>, Q) -> Fut + Copy + Send + 'static,
        Fut: Future<Output = Reply<R>> + Send + 'static,
    {
        let broker = &self.shared.broker;
        let delivery = Delivery::Queue(QueueGroup::service(ServiceKind::Sdk));
        let service = broker.serve(&broker.route(rpc), delivery).await?;

        let (shared, shutdown) = (self.shared.clone(), self.shutdown.clone());
        let permits = self.permits.clone();
        let subject = Subject {
            operation,
            callers,
            region_rpc: sdk::REGION_RPCS.contains(&rpc.operation()),
            signed: sdk::SIGNED_RPCS.contains(&rpc.operation()),
        };
        let checks = Checks { allowed, required };
        let listened = listen(service, shared, permits, shutdown, subject, checks, handle);
        self.tasks.spawn(listened);

        Ok(())
    }
}

/// The per-request checks a listener runs on top of its caller column.
struct Checks<Q> {
    allowed: Allowed<Q>,
    required: Required<Q>,
}

impl<Q> Clone for Checks<Q> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<Q> Copy for Checks<Q> {}

fn any_request<Q>(_: &Sender, _: bool, _: &Q) -> bool {
    true
}

fn never_signed<Q>(_: &Q) -> Option<Needs> {
    None
}

fn needs(operation: &'static str) -> Needs {
    Needs { operation, every_permission: false, grant: None }
}

/// An empty set takes `default_permissions`, which the router doesn't check either.
fn create_needs(request: &CreateAccountReq) -> Option<Needs> {
    let grant = (!request.permissions.trim().is_empty()).then(|| Grant {
        granted: request.permissions.clone(),
        current: Current::Nothing,
    });

    Some(Needs { grant, ..needs("account.create") })
}

fn set_needs(request: &SetPermissionsReq) -> Option<Needs> {
    let grant = Grant {
        granted: request.permissions.clone(),
        current: Current::Account(AccountId(request.account_id)),
    };

    Some(Needs {
        grant: Some(grant),
        ..needs("account.set_permissions")
    })
}

fn replace_needs(request: &ReplacePermissionsReq) -> Option<Needs> {
    let grant = Grant {
        granted: request.to.clone(),
        current: Current::Set(request.from.clone()),
    };

    Some(Needs {
        grant: Some(grant),
        ..needs("account.replace_permissions")
    })
}

/// A key can reset any account's password, admins' included, so it takes every permission.
fn api_key_create_needs(_: &CreateApiKeyReq) -> Option<Needs> {
    Some(Needs { every_permission: true, ..needs("api_key.create") })
}

/// Only a region's maintenance window is ever written signed.
fn maintenance_needs(request: &PutSettingReq) -> Option<Needs> {
    let region = request.key.strip_prefix(MAINTENANCE_PREFIX)?;
    Region::new(region).ok()?;

    Some(needs("setting.put"))
}

/// What the signer lacks for `needs`, read against `current`, the set it would replace.
fn signer_refusal(held: &PermissionSet, needs: &Needs, current: &PermissionSet) -> Option<String> {
    let nodes = signed_nodes(needs.operation);
    let parsed = nodes.iter().map(|node| PermissionNode::parse(node));
    if !parsed.flatten().any(|node| held.allows(&node)) {
        return Some(format!("the signer holds none of {}", nodes.join(", ")));
    }

    if needs.every_permission && !held.covers(&PermissionSet::all()) {
        return Some("the signer does not hold every permission".to_owned());
    }

    let grant = needs.grant.as_ref()?;
    let granted = match PermissionSet::parse(&grant.granted) {
        Ok(granted) => granted,
        Err(error) => return Some(format!("the granted set does not parse: {error}")),
    };

    match check_grant(held, &granted, current) {
        Ok(()) => None,
        Err(AdminError::PermissionDenied(node)) => Some(format!("the signer does not hold {node}")),
        Err(other) => Some(other.to_string()),
    }
}

/// A game writes only its region's clock; a region's own account also its maintenance.
fn may_put(sender: &Sender, from_region: bool, request: &PutSettingReq) -> bool {
    match (sender.kind, &sender.scope) {
        (ServiceKind::Game, Scope::Region(region)) => request.key == clock_key(region),
        (ServiceKind::Game, _) => false,
        (_, Scope::Region(region)) if from_region => {
            request.key == clock_key(region) || request.key == maintenance_key(region)
        }
        _ => !from_region,
    }
}

/// Only a region's own account (`region_<name>`) gets in, for its own region.
///
/// Unsigned, it reaches `REGION_RPCS`.
/// Signed by a permitted operator, `SIGNED_RPCS` too.
fn account_refusal(
    account: &str,
    sender: &Sender,
    subject: Subject,
    signed: bool,
) -> Option<String> {
    if own_region(account, sender) && (subject.region_rpc || (signed && subject.signed)) {
        return None;
    }

    let (kind, operation) = (sender.kind.label(), subject.operation);
    Some(format!(
        "{kind} on NATS account '{account}' may not call {operation}"
    ))
}

/// Whether `account` is `region_<name>` for the region the sender names.
fn own_region(account: &str, sender: &Sender) -> bool {
    let pinned = account.strip_prefix(REGION_ACCOUNT_PREFIX);
    match (&sender.scope, pinned) {
        (Scope::Region(region), Some(name)) => region.as_str() == name,
        _ => false,
    }
}

/// One task per request, since a create hashes with Argon2 for tens of milliseconds.
async fn listen<Q, R, F, Fut>(
    mut service: Service<Q, R>,
    shared: Arc<Shared>,
    permits: Arc<Semaphore>,
    shutdown: CancellationToken,
    subject: Subject,
    checks: Checks<Q>,
    handle: F,
) where
    Q: Message + Send + 'static,
    R: Message + Send + Sync + 'static,
    F: Fn(Arc<Shared>, Q) -> Fut + Copy + Send + 'static,
    Fut: Future<Output = Reply<R>> + Send + 'static,
{
    let mut in_flight = JoinSet::new();
    loop {
        let request = tokio::select! {
            () = shutdown.cancelled() => break,
            Some(joined) = in_flight.join_next() => {
                log_request_panic(joined);
                continue;
            }
            request = service.next() => request,
        };

        let Some(request) = request else { break };

        let permit = permits.clone().acquire_owned().await;
        let permit = permit.expect("the in-flight semaphore is never closed");
        let (shared, span) = (shared.clone(), request.context.span());
        let answered = async move {
            answer(shared, subject, request, checks, handle).await;
            drop(permit);
        };

        in_flight.spawn(answered.instrument(span));
    }

    drop(service);
    while let Some(joined) = in_flight.join_next().await {
        log_request_panic(joined);
    }
}

fn log_request_panic(joined: Result<(), tokio::task::JoinError>) {
    if let Err(error) = joined {
        error!("an sdk request task failed: {error}");
    }
}

/// The signer of a signed request from a region's account, or why its signature didn't count.
async fn check_signer(
    shared: &Shared,
    subject: Subject,
    claim: &OperatorClaim,
    needs: Option<Needs>,
) -> Result<Signer, OperatorRefusal> {
    let account = shared
        .sdk
        .accounts
        .verify_operator(claim, UnixMillis::now())
        .await?;
    if let Some(refused) = combo_refusal(claim.kind, subject.operation) {
        return Ok(Signer { account, refused: Some(refused) });
    }

    let Some(needs) = needs else {
        let refused = format!("{} is never served signed", subject.operation);
        return Ok(Signer { account, refused: Some(refused) });
    };

    let current = match needs.grant.as_ref().map(|grant| &grant.current) {
        None | Some(Current::Nothing) => PermissionSet::empty(),
        Some(Current::Set(text)) => match PermissionSet::parse(text) {
            Ok(set) => set,
            Err(error) => {
                let refused = format!("the replaced set does not parse: {error}");
                return Ok(Signer { account, refused: Some(refused) });
            }
        },
        Some(Current::Account(id)) => match shared.sdk.accounts.get(AccountKey::Id(*id)).await {
            Ok(row) => row.permissions,
            Err(error @ (AccountError::Store(_) | AccountError::Hash(_))) => {
                log_internal(&format!("account {id}: {error}"));
                return Ok(Signer { account, refused: Some(INTERNAL_TEXT.to_owned()) });
            }
            Err(error) => {
                let refused = format!("account {id}: {error}");
                return Ok(Signer { account, refused: Some(refused) });
            }
        },
    };

    let refused = signer_refusal(&account.permissions, &needs, &current);

    Ok(Signer { account, refused })
}

/// A player's in-game login signs only what the in-game permission commands send.
fn combo_refusal(kind: OperatorTokenKind, operation: &str) -> Option<String> {
    let in_game = ["account.set_permissions", "account.replace_permissions"];
    if kind != OperatorTokenKind::Combo || in_game.contains(&operation) {
        return None;
    }

    Some(format!("a player's login does not sign {operation}"))
}

fn warn_bad_signature(operation: &str, refusal: &OperatorRefusal) {
    static FAILURES: AtomicU32 = AtomicU32::new(0);
    let count = FAILURES.fetch_add(1, Ordering::Relaxed) + 1;
    if count == 1 || count.is_power_of_two() {
        warn!("a signed {operation} did not verify ({count} so far): {refusal}");
    }
}

/// The audit row of a signature that checked out, served or refused.
///
/// The caller reads `account <id>`, so `audit list --caller` finds an operator's rows.
async fn audit_signed(
    shared: &Shared,
    signer: &AccountRow,
    sender: &Sender,
    op: &str,
    outcome: String,
) {
    let (kind, id) = (sender.kind.label(), sender.id.get());
    let row = AuditRow {
        id: 0,
        at: UnixMillis::now(),
        caller: format!("account {}", signer.id),
        op: op.to_owned(),
        region: sender.scope.as_str().to_owned(),
        target_uid: None,
        outcome,
        line: format!("signed by {}, relayed by {kind} {id}", signer.username),
        canonical_line: String::new(),
    };

    if let Err(error) = shared.sdk.audit.append(&row).await {
        warn!("the audit row of a signed {op} was not written: {error}");
    }
}

async fn answer<Q, R, F, Fut>(
    shared: Arc<Shared>,
    subject: Subject,
    mut request: Request<Q, R>,
    checks: Checks<Q>,
    handle: F,
) where
    R: Message + Sync,
    F: Fn(Arc<Shared>, Q) -> Fut,
    Fut: Future<Output = Reply<R>>,
{
    let operation = subject.operation;
    let account = request.nats_account.take();
    let claim = request.operator.take();
    let (message, sender, _, responder) = request.into_parts();
    let from_region = account.is_some();

    // Checked only on the sender's own region account, so a stray one spends no nonce.
    let checked = match (&account, &claim) {
        (Some(account), Some(claim)) if subject.signed && own_region(account, &sender) => {
            let needs = (checks.required)(&message);
            Some(check_signer(&shared, subject, claim, needs).await)
        }
        _ => None,
    };
    let (signer, bad_signature) = match checked {
        Some(Ok(signer)) => (Some(signer), None),
        Some(Err(OperatorRefusal::Internal(detail))) => {
            log_internal(&detail);
            (None, Some(INTERNAL_TEXT.to_owned()))
        }
        Some(Err(refusal)) => {
            warn_bad_signature(operation, &refusal);
            (None, Some(refusal.to_string()))
        }
        None => (None, None),
    };
    let granted = signer
        .as_ref()
        .is_some_and(|signer| signer.refused.is_none());

    let refused = account.and_then(|account| account_refusal(&account, &sender, subject, granted));
    let refused = refused.or_else(|| {
        let callers = subject.callers;
        let allowed = (checks.allowed)(&sender, from_region && !granted, &message);
        let permitted = callers.contains(&sender.kind) && allowed;
        (!permitted).then(|| format!("{} may not call {operation}", sender.kind.label()))
    });
    let refused = refused.map(|refusal| {
        let why = signer.as_ref().and_then(|signer| signer.refused.clone());
        match why.or(bad_signature) {
            Some(why) => format!("{refusal}: {why}"),
            None => refusal,
        }
    });

    if let Some(refusal) = refused {
        warn!("{operation} refused: {refusal}");
        if let Some(signer) = &signer {
            audit_signed(
                &shared,
                &signer.account,
                &sender,
                operation,
                refusal.clone(),
            )
            .await;
        }
        if let Err(error) = responder.fail(FailStatus::BadRequest, &refusal).await {
            debug!("sdk reply failed: {error}");
        }
        return;
    }

    let handled = handle(shared.clone(), message).await;
    let audited = signer.as_ref().filter(|_| granted || handled.is_err());
    if let Some(signer) = audited {
        let outcome = match &handled {
            Ok(_) => "served".to_owned(),
            Err(Failure::BadRequest(refusal)) => refusal.to_string(),
            Err(Failure::Internal(_)) => INTERNAL_TEXT.to_owned(),
        };
        audit_signed(&shared, &signer.account, &sender, operation, outcome).await;
    }

    let sent = match handled {
        Ok(reply) => responder.reply(&reply).await,
        Err(Failure::BadRequest(refusal)) => responder.fail(FailStatus::BadRequest, &refusal).await,
        Err(Failure::Internal(detail)) => {
            log_internal(&detail);
            responder.fail(FailStatus::Internal, INTERNAL_TEXT).await
        }
    };

    if let Err(error) = sent {
        debug!("sdk reply failed: {error}");
    }
}

fn log_internal(failure: &str) {
    static FAILURES: AtomicU32 = AtomicU32::new(0);
    let count = FAILURES.fetch_add(1, Ordering::Relaxed) + 1;
    if count == 1 || count.is_power_of_two() {
        error!("sdk request failed ({count} so far): {failure}");
    }
}

/// The retcode of a refused request, or `Err` for a store failure.
fn refusal(error: &AccountError) -> Reply<i32> {
    retcode(error)
        .map(|code| code.0)
        .ok_or_else(|| Failure::Internal(error.to_string()))
}

fn internal(error: DataError) -> Failure {
    Failure::Internal(error.to_string())
}

async fn verify_token(shared: Arc<Shared>, request: VerifyTokenReq) -> Reply<VerifyTokenRsp> {
    let account = AccountId(request.account_id);
    let accounts = &shared.sdk.accounts;
    let verified = accounts.verify_combo(account, &request.combo_token, UnixMillis::now());
    let verified = verified.await;
    let (banned_until_ms, ban_reason) = match &verified {
        Err(AccountError::Banned { until, reason }) => (ban_until_ms(*until), reason.clone()),
        _ => (0, String::new()),
    };
    let (retcode, account) = account_reply(verified)?;

    Ok(VerifyTokenRsp {
        retcode,
        account,
        banned_until_ms,
        ban_reason,
        ..VerifyTokenRsp::default()
    })
}

fn ban_until_ms(until: BanUntil) -> u64 {
    match until {
        BanUntil::Permanent => u64::MAX,
        BanUntil::At(at) => at.0,
    }
}

async fn get_account(shared: Arc<Shared>, request: GetAccountReq) -> Reply<GetAccountRsp> {
    let key = match &request.key {
        Some(Key::AccountId(id)) => AccountKey::Id(AccountId(*id)),
        Some(Key::Username(username)) => AccountKey::Username(username),
        None => return Err(Failure::BadRequest("GetAccountReq carries no key".into())),
    };
    let (retcode, account) = account_reply(shared.sdk.accounts.get(key).await)?;

    Ok(GetAccountRsp { retcode, account, ..GetAccountRsp::default() })
}

async fn get_accounts(shared: Arc<Shared>, request: GetAccountsReq) -> Reply<GetAccountsRsp> {
    let asked = request.account_ids.len();
    if asked > sdk::ACCOUNT_GET_MANY_MAX {
        let reason = format!("GetAccountsReq carries {asked} ids, over its cap");
        return Err(Failure::BadRequest(reason.into()));
    }

    let ids: Vec<AccountId> = request.account_ids.into_iter().map(AccountId).collect();
    let rows = shared.sdk.accounts.get_many(&ids).await;
    let rows = rows.map_err(|error| Failure::Internal(error.to_string()))?;
    let now = UnixMillis::now();
    let accounts = rows.iter().map(|row| account_info(row, now)).collect();

    Ok(GetAccountsRsp {
        retcode: SUCC,
        accounts,
        ..GetAccountsRsp::default()
    })
}

async fn create_account(shared: Arc<Shared>, request: CreateAccountReq) -> Reply<CreateAccountRsp> {
    let failed = |reason: String| CreateAccountRsp {
        retcode: FAIL,
        reason,
        ..CreateAccountRsp::default()
    };

    let permissions = match request.permissions.as_str() {
        "" => None,
        text => match PermissionSet::parse(text) {
            Ok(set) => Some(set),
            Err(error) => return Ok(failed(error.to_string())),
        },
    };

    let new = CreateAccount {
        username: &request.username,
        email: Some(request.email.as_str()).filter(|email| !email.is_empty()),
        password: &request.password,
        permissions,
    };

    let accounts = &shared.sdk.accounts;
    match accounts
        .create(new, NewAccountSource::Admin, UnixMillis::now())
        .await
    {
        Ok(row) => Ok(CreateAccountRsp {
            retcode: SUCC,
            account: Some(account_info(&row, UnixMillis::now())),
            ..CreateAccountRsp::default()
        }),
        Err(error) => Ok(CreateAccountRsp {
            retcode: refusal(&error)?,
            reason: error.to_string(),
            ..CreateAccountRsp::default()
        }),
    }
}

async fn set_permissions(
    shared: Arc<Shared>,
    request: SetPermissionsReq,
) -> Reply<SetPermissionsRsp> {
    let Ok(set) = PermissionSet::parse(&request.permissions) else {
        return Ok(SetPermissionsRsp { retcode: FAIL, ..SetPermissionsRsp::default() });
    };

    let account = AccountId(request.account_id);
    let changed = shared
        .sdk
        .accounts
        .set_permissions(account, set, UnixMillis::now());
    let (retcode, account) = account_reply(changed.await)?;

    Ok(SetPermissionsRsp { retcode, account, ..SetPermissionsRsp::default() })
}

async fn replace_permissions(
    shared: Arc<Shared>,
    request: ReplacePermissionsReq,
) -> Reply<ReplacePermissionsRsp> {
    let (Ok(from), Ok(to)) = (
        PermissionSet::parse(&request.from),
        PermissionSet::parse(&request.to),
    ) else {
        return Ok(ReplacePermissionsRsp { retcode: FAIL, ..ReplacePermissionsRsp::default() });
    };

    let accounts = &shared.sdk.accounts;
    let replaced = accounts.replace_permissions(&from, &to, UnixMillis::now());
    let (retcode, changed) = match replaced.await {
        Ok(changed) => (SUCC, changed),
        Err(error) => (refusal(&error)?, 0),
    };

    Ok(ReplacePermissionsRsp {
        retcode,
        changed,
        ..ReplacePermissionsRsp::default()
    })
}

async fn ban(shared: Arc<Shared>, request: BanAccountReq) -> Reply<AccountRsp> {
    let until = match request.until_ms {
        0 => BanUntil::Permanent,
        at => BanUntil::At(UnixMillis(at)),
    };

    let account = AccountId(request.account_id);
    let accounts = &shared.sdk.accounts;
    let banned = accounts.ban(account, until, &request.reason, UnixMillis::now());

    account_rsp(banned.await)
}

async fn unban(shared: Arc<Shared>, request: AccountIdReq) -> Reply<AccountRsp> {
    let account = AccountId(request.account_id);
    account_rsp(shared.sdk.accounts.unban(account, UnixMillis::now()).await)
}

async fn delete(shared: Arc<Shared>, request: AccountIdReq) -> Reply<AccountRsp> {
    let account = AccountId(request.account_id);
    account_rsp(shared.sdk.accounts.delete(account, UnixMillis::now()).await)
}

async fn reactivate(shared: Arc<Shared>, request: AccountIdReq) -> Reply<AccountRsp> {
    let account = AccountId(request.account_id);
    account_rsp(
        shared
            .sdk
            .accounts
            .reactivate(account, UnixMillis::now())
            .await,
    )
}

async fn issue_authkey(shared: Arc<Shared>, request: IssueAuthkeyReq) -> Reply<IssueAuthkeyRsp> {
    let Ok(region) = Region::new(&request.region) else {
        return Ok(IssueAuthkeyRsp { retcode: FAIL, ..IssueAuthkeyRsp::default() });
    };

    let (account, uid) = (AccountId(request.account_id), Uid(request.uid));
    let accounts = &shared.sdk.accounts;
    let issued = accounts.issue_authkey(account, uid, &region, UnixMillis::now());
    match issued.await {
        Ok((authkey, expires_at)) => Ok(IssueAuthkeyRsp {
            retcode: SUCC,
            authkey: authkey.expose().to_owned(),
            expires_at_ms: expires_at.0,
            ..IssueAuthkeyRsp::default()
        }),
        Err(error) => Ok(IssueAuthkeyRsp {
            retcode: refusal(&error)?,
            ..IssueAuthkeyRsp::default()
        }),
    }
}

async fn verify_authkey(shared: Arc<Shared>, request: VerifyAuthkeyReq) -> Reply<VerifyAuthkeyRsp> {
    let accounts = &shared.sdk.accounts;
    match accounts
        .verify_authkey(&request.authkey, UnixMillis::now())
        .await
    {
        Ok(owner) => Ok(VerifyAuthkeyRsp {
            retcode: SUCC,
            account_id: owner.account.0,
            uid: owner.uid.0,
            region: owner.region.as_str().to_owned(),
            ..VerifyAuthkeyRsp::default()
        }),
        Err(error) => Ok(VerifyAuthkeyRsp {
            retcode: refusal(&error)?,
            ..VerifyAuthkeyRsp::default()
        }),
    }
}

async fn list_settings(shared: Arc<Shared>, request: ListSettingsReq) -> Reply<ListSettingsRsp> {
    let rows = shared.sdk.settings.list(&request.prefix).await;
    let settings = rows.map_err(internal)?.into_iter().map(|row| Setting {
        key: row.key,
        value_json: row.value,
        updated_at_ms: row.updated_at.0,
        updated_by: row.updated_by,
        ..Setting::default()
    });

    Ok(ListSettingsRsp {
        retcode: SUCC,
        settings: settings.collect(),
        ..ListSettingsRsp::default()
    })
}

/// Publishes `G.sdk.setting.changed` after every put, and every delete that removed a setting.
async fn put_setting(shared: Arc<Shared>, request: PutSettingReq) -> Reply<PutSettingRsp> {
    let reply = |retcode| PutSettingRsp { retcode, ..PutSettingRsp::default() };
    let Some(key) = SettingKey::parse(&request.key) else {
        return Ok(reply(FAIL));
    };

    let settings = &shared.sdk.settings;
    let _writing = shared.setting_writes.lock().await;
    let now = UnixMillis::now();
    let stamp = if request.value_json.is_empty() {
        let deleted = settings.delete(&key, &request.updated_by, now).await;
        let Some(stamp) = deleted.map_err(internal)? else {
            return Ok(reply(SUCC));
        };
        stamp
    } else {
        let put = settings.put(&key, &request.value_json, &request.updated_by, now);
        match put.await {
            Ok(row) => row.updated_at,
            Err(SettingError::Store(error)) => return Err(internal(error)),
            Err(SettingError::NotJson(_) | SettingError::TooLarge(_)) => return Ok(reply(FAIL)),
        }
    };

    let setting = Setting {
        key: request.key,
        value_json: request.value_json,
        updated_at_ms: stamp.0,
        updated_by: request.updated_by,
        ..Setting::default()
    };

    let notify = SettingChangedNotify {
        setting: Some(setting),
        ..SettingChangedNotify::default()
    };

    let route = shared.broker.topic(&sdk::SETTING_CHANGED);
    if let Err(error) = shared
        .broker
        .publish(&route, &notify, &Context::default())
        .await
    {
        warn!("setting change not published: {error}");
    }

    Ok(reply(SUCC))
}

/// Publishes `G.sdk.plugin.kv` after every write that went ahead.
async fn plugin_kv(shared: Arc<Shared>, request: PluginKvReq) -> Reply<PluginKvRsp> {
    check_plugin_kv(&request.plugin, &request.key, request.value.as_deref())
        .map_err(|refused| Failure::BadRequest(refused.to_string().into()))?;

    let store = &shared.sdk.store;
    let (plugin, key) = (request.plugin.as_str(), request.key.as_str());
    let entries = |rows: Vec<PluginKvRow>| PluginKvRsp {
        entries: rows.into_iter().map(plugin_kv_entry).collect(),
        ..PluginKvRsp::default()
    };
    let expected = match request.op {
        PluginKvOp::GET => {
            let row = store.plugin_kv_get(plugin, key).await.map_err(internal)?;
            return Ok(entries(row.into_iter().collect()));
        }
        PluginKvOp::LIST => {
            let listed = store.plugin_kv_list(plugin, key, PLUGIN_KV_MAX_LIST_BYTES);
            let Some(rows) = listed.await.map_err(internal)? else {
                return Ok(plugin_kv_result(PluginKvResult::TOO_LARGE));
            };
            return Ok(entries(rows));
        }
        PluginKvOp::PUT if request.value.is_none() => {
            return Err(Failure::BadRequest(
                "plugin key-value put without a value".into(),
            ));
        }
        PluginKvOp::PUT | PluginKvOp::DELETE => PluginKvExpect::Any,
        PluginKvOp::CAS => request
            .expected
            .map_or(PluginKvExpect::Absent, PluginKvExpect::At),
        PluginKvOp(_) => return Err(Failure::BadRequest("unknown plugin key-value op".into())),
    };

    let value = match request.op {
        PluginKvOp::DELETE => None,
        _ => request.value,
    };
    let write = PluginKvWrite {
        plugin,
        key,
        expected,
        value: value.as_deref(),
        max_rows: PLUGIN_KV_MAX_ROWS,
        now: UnixMillis::now(),
    };
    let _writing = shared.plugin_kv_writes.lock().await;
    let version = match store.plugin_kv_write(&write).await.map_err(internal)? {
        PluginKvWritten::Stored(version) | PluginKvWritten::Removed(version) => version,
        PluginKvWritten::Lost => return Ok(plugin_kv_result(PluginKvResult::LOST)),
        PluginKvWritten::Full => return Ok(plugin_kv_result(PluginKvResult::FULL)),
    };

    let changed = PluginKvChanged {
        plugin: request.plugin,
        key: request.key,
        value,
        version,
        ..PluginKvChanged::default()
    };
    let route = shared.broker.topic(&sdk::PLUGIN_KV_CHANGED);
    if let Err(error) = shared
        .broker
        .publish(&route, &changed, &Context::default())
        .await
    {
        warn!("plugin key-value change not fanned out: {error}");
    }

    Ok(plugin_kv_result(PluginKvResult::OK))
}

fn plugin_kv_result(result: PluginKvResult) -> PluginKvRsp {
    PluginKvRsp { result, ..PluginKvRsp::default() }
}

fn plugin_kv_entry(row: PluginKvRow) -> PluginKvEntry {
    PluginKvEntry {
        key: row.key,
        value: row.value,
        version: row.version,
        ..PluginKvEntry::default()
    }
}

/// An `at_ms` of 0 or past sdk's clock is stamped now.
///
/// The caller is stored as the router sent it.
async fn append_audit(shared: Arc<Shared>, request: AppendAuditReq) -> Reply<AppendAuditRsp> {
    let Some(entry) = request.entry else {
        return Err(Failure::BadRequest(
            "AppendAuditReq carries no entry".into(),
        ));
    };

    let now = UnixMillis::now();
    let at = match UnixMillis(entry.at_ms) {
        at if at.0 == 0 || at > now => now,
        at => at,
    };

    let row = AuditRow {
        id: 0,
        at,
        caller: entry.caller,
        op: entry.op,
        region: entry.region,
        target_uid: Some(Uid(entry.target_uid)).filter(|uid| uid.0 != 0),
        outcome: entry.outcome,
        line: entry.line,
        canonical_line: entry.canonical_line,
    };

    shared.sdk.audit.append(&row).await.map_err(internal)?;

    Ok(AppendAuditRsp { retcode: SUCC, ..AppendAuditRsp::default() })
}

async fn list_audit(shared: Arc<Shared>, request: ListAuditReq) -> Reply<ListAuditRsp> {
    let filter = AuditFilter {
        since: Some(UnixMillis(request.since_ms)).filter(|at| at.0 != 0),
        until: Some(UnixMillis(request.until_ms)).filter(|at| at.0 != 0),
        caller: Some(request.caller).filter(|caller| !caller.is_empty()),
        target_uid: Some(Uid(request.target_uid)).filter(|uid| uid.0 != 0),
        limit: request.limit,
    };
    let rows = shared.sdk.audit.list(filter).await.map_err(internal)?;
    let entries = rows.into_iter().map(|row| AuditEntry {
        id: row.id,
        at_ms: row.at.0,
        caller: row.caller,
        op: row.op,
        region: row.region,
        target_uid: row.target_uid.map_or(0, |uid| uid.0),
        outcome: row.outcome,
        line: row.line,
        canonical_line: row.canonical_line,
        ..AuditEntry::default()
    });

    Ok(ListAuditRsp {
        retcode: SUCC,
        entries: entries.collect(),
        ..ListAuditRsp::default()
    })
}

/// The key goes in this reply only, sdk keeps its hash.
async fn create_api_key(shared: Arc<Shared>, request: CreateApiKeyReq) -> Reply<CreateApiKeyRsp> {
    let keys = &shared.sdk.keys;
    let created = keys.create(&request.name, &request.created_by, UnixMillis::now());
    let reason = match created.await {
        Ok(issued) => {
            return Ok(CreateApiKeyRsp {
                retcode: SUCC,
                info: Some(api_key_info(issued.row)),
                key: issued.key.as_str().to_owned(),
                ..CreateApiKeyRsp::default()
            });
        }
        Err(ApiKeyError::InvalidName) => {
            "API key names are 1 to 64 characters of a-z, 0-9, _ and -.".to_owned()
        }
        Err(ApiKeyError::NameTaken(name)) => format!("An API key named {name} already exists."),
        Err(ApiKeyError::Store(error)) => return Err(internal(error)),
    };

    Ok(CreateApiKeyRsp {
        retcode: FAIL,
        reason,
        ..CreateApiKeyRsp::default()
    })
}

async fn list_api_keys(shared: Arc<Shared>, _: ListApiKeysReq) -> Reply<ListApiKeysRsp> {
    let rows = shared.sdk.keys.list().await.map_err(internal)?;

    Ok(ListApiKeysRsp {
        retcode: SUCC,
        keys: rows.into_iter().map(api_key_info).collect(),
        ..ListApiKeysRsp::default()
    })
}

async fn revoke_api_key(shared: Arc<Shared>, request: RevokeApiKeyReq) -> Reply<RevokeApiKeyRsp> {
    let revoked = shared.sdk.keys.revoke(&request.name).await;

    Ok(RevokeApiKeyRsp {
        retcode: SUCC,
        revoked: revoked.map_err(internal)?,
        ..RevokeApiKeyRsp::default()
    })
}

/// Everything but the hash.
fn api_key_info(row: ApiKeyRow) -> ApiKeyInfo {
    ApiKeyInfo {
        name: row.name,
        created_at_ms: row.created_at.0,
        created_by: row.created_by,
        ..ApiKeyInfo::default()
    }
}

/// `SUCC` with the account, or the refusal's retcode without one.
fn account_reply(result: Result<AccountRow, AccountError>) -> Reply<(i32, Option<AccountInfo>)> {
    match result {
        Ok(row) => Ok((SUCC, Some(account_info(&row, UnixMillis::now())))),
        Err(error) => Ok((refusal(&error)?, None)),
    }
}

/// The ban, unban, delete and reactivate reply.
///
/// Only a `FAIL` carries its reason.
fn account_rsp(result: Result<AccountRow, AccountError>) -> Reply<AccountRsp> {
    let reason = match &result {
        Err(error) if retcode(error) == Some(Retcode::FAIL) => error.to_string(),
        _ => String::new(),
    };
    let (retcode, account) = account_reply(result)?;

    Ok(AccountRsp { retcode, account, reason, ..AccountRsp::default() })
}

/// Publishes until the listeners end, then what they queued.
///
/// One ending early cancels `shutdown`.
async fn supervise(
    mut listeners: JoinSet<()>,
    mut changes: mpsc::UnboundedReceiver<(AccountRow, AccountChange)>,
    mut publisher: Publisher,
    shutdown: CancellationToken,
) -> Result<(), ListenerEnded> {
    let mut ended = Ok(());
    let mut repeat = tokio::time::interval(SEQUENCE_EVERY);
    loop {
        tokio::select! {
            // Listeners first, so a change queued as the last one ends is left to the drain.
            biased;
            joined = listeners.join_next() => {
                let Some(joined) = joined else { break };
                if let Err(error) = joined {
                    error!("an sdk broker listener failed: {error}");
                }
                if !shutdown.is_cancelled() {
                    error!("an sdk broker listener stopped before shutdown, stopping sdk");
                    shutdown.cancel();
                    ended = Err(ListenerEnded);
                }
            }
            Some(changed) = changes.recv() => publisher.publish(changed).await,
            _ = repeat.tick() => publisher.repeat_sequence().await,
        }
    }

    let drain = async {
        while let Ok(changed) = changes.try_recv() {
            publisher.publish(changed).await;
        }
    };

    if timeout(DRAIN_FOR, drain).await.is_err() {
        let lost = changes.len() + 1;
        warn!("{lost} account changes not published within {DRAIN_FOR:?} of shutdown");
    }

    ended
}

/// Numbers each change it publishes, so a game that misses one sees the gap.
struct Publisher {
    broker: Broker,
    route: TopicRoute<AccountChangedNotify>,
    /// Counted even when a publish fails, which is the gap a game rechecks on.
    sequence: u64,
}

impl Publisher {
    fn new(broker: &Broker) -> Self {
        Self {
            broker: broker.clone(),
            route: broker.topic(&sdk::ACCOUNT_CHANGED),
            sequence: 0,
        }
    }

    /// A notify with no account carrying the last sequence, for a game that missed the end.
    async fn repeat_sequence(&self) {
        let notify = self.numbered(AccountChangedNotify::default());
        let context = Context::default();
        let published = self.broker.publish(&self.route, &notify, &context);
        if let Err(error) = published.await {
            debug!(
                "account change sequence {} not repeated: {error}",
                self.sequence
            );
        }
    }

    fn numbered(&self, notify: AccountChangedNotify) -> AccountChangedNotify {
        AccountChangedNotify {
            sdk_instance: self.broker.identity().incarnation.get(),
            sequence: self.sequence,
            ..notify
        }
    }

    async fn publish(&mut self, (row, change): (AccountRow, AccountChange)) {
        self.sequence += 1;
        let notify = AccountChangedNotify {
            account: Some(account_info(&row, UnixMillis::now())),
            change: match change {
                AccountChange::Permissions => proto::AccountChange::PERMISSIONS,
                AccountChange::Banned => proto::AccountChange::BANNED,
                AccountChange::Deleted => proto::AccountChange::DELETED,
            },
            ..AccountChangedNotify::default()
        };
        let notify = self.numbered(notify);

        let context = Context::default();
        let published = self.broker.publish(&self.route, &notify, &context);
        if let Err(error) = published.await {
            warn!("account {} change not published: {error}", row.id);
        }
    }
}

fn account_info(row: &AccountRow, now: UnixMillis) -> AccountInfo {
    let banned_until_ms = match row.banned_until {
        Some(BAN_PERMANENT) => u64::MAX,
        Some(at) if at > now => at.0,
        _ => 0,
    };
    let ban_reason = match banned_until_ms {
        0 => String::new(),
        _ => row.ban_reason.clone().unwrap_or_default(),
    };

    AccountInfo {
        account_id: row.id.0,
        username: row.username.clone(),
        permissions: row.permissions.to_db_string(),
        created_at_ms: row.created_at.0,
        banned_until_ms,
        ban_reason,
        deleted_at_ms: row.deleted_at.map_or(0, |at| at.0),
        updated_at_ms: row.updated_at.0,
        ..AccountInfo::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_bootstrap::ConfigDoc;
    use open_shen_crypto::CryptoError;
    use open_shen_data::{AccountRow, NewAccount, Store};
    use open_shen_transport::hub::serve_hub;
    use open_shen_transport::kv::Kv;
    use open_shen_transport::{
        BackendConfig, BrokerConfig, Identity, InProcessBus, Incarnation, OperatorKey,
        OperatorTokenKind, Scope, ServerId,
    };
    use open_shen_types::{AccountId, PermissionSet, UnixMillis};

    use super::*;
    use crate::accounts::{NONCE_TTL, NONCES_BUCKET};

    const WAIT: Duration = Duration::from_secs(5);

    fn row(banned_until: Option<UnixMillis>) -> AccountRow {
        AccountRow {
            id: AccountId(7),
            username: "lumine".into(),
            email: Some("lumine@example.com".into()),
            password_hash: "$argon2id$".into(),
            permissions: PermissionSet::parse("player.*,-player.ban").unwrap(),
            banned_until,
            ban_reason: banned_until.map(|_| "cheating".into()),
            deleted_at: None,
            purge_after: None,
            created_at: UnixMillis(5),
            updated_at: UnixMillis(6),
            password_changed_at: UnixMillis(0),
            country: String::new(),
            email_verified_at: None,
            username_chosen: true,
        }
    }

    #[test]
    fn account_info_carries_the_row_s_last_write() {
        let info = account_info(&row(None), UnixMillis(500));
        assert_eq!(info.updated_at_ms, 6);
    }

    #[test]
    fn account_info_sends_no_ban_as_0_and_a_permanent_one_as_u64_max() {
        let now = UnixMillis(500);
        let open = account_info(&row(None), now);
        assert_eq!((open.banned_until_ms, open.ban_reason.as_str()), (0, ""));
        assert_eq!(open.permissions, row(None).permissions.to_db_string());
        assert_eq!((open.account_id, open.created_at_ms), (7, 5));
        let timed = account_info(&row(Some(UnixMillis(1_000))), now);
        assert_eq!(timed.banned_until_ms, 1_000);
        let permanent = account_info(&row(Some(BAN_PERMANENT)), now);
        assert_eq!(permanent.banned_until_ms, u64::MAX);
        assert_eq!(permanent.ban_reason, "cheating");
    }

    #[test]
    fn account_info_sends_an_expired_ban_as_not_banned() {
        let expired = account_info(&row(Some(UnixMillis(1_000))), UnixMillis(1_000));
        assert_eq!(
            (expired.banned_until_ms, expired.ban_reason.as_str()),
            (0, "")
        );
    }

    fn sender(kind: ServiceKind, region: &str) -> Sender {
        Sender {
            scope: Scope::Region(Region::new(region).unwrap()),
            kind,
            id: ServerId::new(1).unwrap(),
            incarnation: Incarnation::random(),
        }
    }

    fn subject(operation: &'static str) -> Subject {
        Subject {
            operation,
            callers: ADMIN,
            region_rpc: sdk::REGION_RPCS.contains(&operation),
            signed: sdk::SIGNED_RPCS.contains(&operation),
        }
    }

    #[test]
    fn a_region_account_may_make_the_region_rpcs_for_its_own_region() {
        let admin = sender(ServiceKind::Admin, "eu");
        for operation in sdk::REGION_RPCS {
            assert_eq!(
                account_refusal("region_eu", &admin, subject(operation), false),
                None
            );
        }
    }

    #[test]
    fn a_region_account_is_refused_the_admin_grade_rpcs() {
        let admin = sender(ServiceKind::Admin, "eu");
        for operation in [
            "account.create",
            "account.set_permissions",
            "account.replace_permissions",
            "account.ban",
            "account.unban",
            "account.delete",
            "account.reactivate",
            "authkey.verify",
            "api_key.create",
            "api_key.list",
            "api_key.revoke",
            "plugin.kv",
        ] {
            assert_eq!(
                account_refusal("region_eu", &admin, subject(operation), false).unwrap(),
                format!("admin on NATS account 'region_eu' may not call {operation}")
            );
        }
    }

    #[test]
    fn a_region_account_is_refused_when_its_sender_names_another_region() {
        let game = sender(ServiceKind::Game, "na");
        let refused = account_refusal("region_eu", &game, subject("account.get"), false);
        assert_eq!(
            refused.unwrap(),
            "game on NATS account 'region_eu' may not call account.get"
        );
    }

    #[test]
    fn an_account_not_named_for_a_region_is_refused_everything() {
        let gate = sender(ServiceKind::Gate, "eu");
        for account in ["", "eu", "infra", "region_"] {
            let refused = account_refusal(account, &gate, subject("token.verify"), false);
            assert!(refused.is_some(), "{account}");
        }
    }

    #[test]
    fn a_granted_signature_opens_the_signed_rpcs_to_a_region_account() {
        let admin = sender(ServiceKind::Admin, "eu");
        for operation in sdk::SIGNED_RPCS {
            let refused = account_refusal("region_eu", &admin, subject(operation), true);
            assert_eq!(refused, None, "{operation}");
        }

        for operation in ["authkey.verify", "plugin.kv"] {
            let refused = account_refusal("region_eu", &admin, subject(operation), true);
            assert!(refused.is_some(), "{operation}");
        }
        let elsewhere = sender(ServiceKind::Admin, "na");
        let refused = account_refusal("region_eu", &elsewhere, subject("account.ban"), true);
        assert!(refused.is_some());
    }

    fn set(text: &str) -> PermissionSet {
        PermissionSet::parse(text).unwrap()
    }

    #[test]
    fn each_signed_operation_needs_its_nodes() {
        let empty = PermissionSet::empty();
        let cases = [
            (
                "account.create",
                "admin.account.create",
                "admin.account.ban",
            ),
            ("account.ban", "admin.account.ban", "admin.account.delete"),
            ("account.unban", "admin.account.ban", "admin.account.delete"),
            (
                "account.delete",
                "admin.account.delete",
                "admin.account.ban",
            ),
            (
                "account.reactivate",
                "admin.account.delete",
                "admin.account.ban",
            ),
            ("api_key.list", "admin.api_key.read", "admin.api_key.revoke"),
            (
                "api_key.revoke",
                "admin.api_key.revoke",
                "admin.api_key.read",
            ),
            ("setting.put", "admin.region.maintenance", "command.time"),
            (
                "account.set_permissions",
                "admin.account.permissions.set",
                "admin.account.permissions.replace",
            ),
            (
                "account.replace_permissions",
                "admin.account.permissions",
                "admin.account.create",
            ),
        ];

        for (operation, held, other) in cases {
            assert_eq!(
                signer_refusal(&set(held), &needs(operation), &empty),
                None,
                "{operation}"
            );
            let refused = signer_refusal(&set(other), &needs(operation), &empty).unwrap();
            assert!(
                refused.starts_with("the signer holds none of"),
                "{operation}: {refused}"
            );
        }
    }

    #[test]
    fn the_grant_guard_runs_against_the_stored_sets() {
        let moderator = set("admin.account.permissions,command.*");
        let request = SetPermissionsReq {
            account_id: 9,
            permissions: "command.give".to_owned(),
            ..SetPermissionsReq::default()
        };
        let needs = set_needs(&request).unwrap();

        assert_eq!(signer_refusal(&moderator, &needs, &set("command.tp")), None);
        let above = signer_refusal(&moderator, &needs, &set("*")).unwrap();
        assert_eq!(above, "the signer does not hold *");

        let raise = SetPermissionsReq { permissions: "admin.*".to_owned(), ..request };
        let raised = signer_refusal(
            &moderator,
            &set_needs(&raise).unwrap(),
            &PermissionSet::empty(),
        );
        assert_eq!(raised.unwrap(), "the signer does not hold admin.*");

        let create = CreateAccountReq {
            permissions: "*".to_owned(),
            ..CreateAccountReq::default()
        };
        let creator = set("admin.account.create,command.*");
        let refused = signer_refusal(
            &creator,
            &create_needs(&create).unwrap(),
            &PermissionSet::empty(),
        );
        assert_eq!(refused.unwrap(), "the signer does not hold *");
        let defaults = create_needs(&CreateAccountReq::default()).unwrap();
        assert_eq!(
            signer_refusal(&creator, &defaults, &PermissionSet::empty()),
            None
        );
    }

    #[test]
    fn a_players_login_signs_only_the_in_game_permission_commands() {
        let combo = OperatorTokenKind::Combo;

        assert_eq!(combo_refusal(combo, "account.set_permissions"), None);
        assert_eq!(combo_refusal(combo, "account.replace_permissions"), None);
        for operation in [
            "account.ban",
            "account.create",
            "api_key.create",
            "setting.put",
        ] {
            let refused = combo_refusal(combo, operation).unwrap();
            assert_eq!(
                refused,
                format!("a player's login does not sign {operation}")
            );
        }
        for operation in sdk::SIGNED_RPCS {
            assert_eq!(combo_refusal(OperatorTokenKind::Operator, operation), None);
        }
    }

    #[test]
    fn api_key_create_needs_a_signer_holding_every_permission() {
        let needs = api_key_create_needs(&CreateApiKeyReq::default()).unwrap();
        let empty = PermissionSet::empty();

        assert_eq!(signer_refusal(&set("*"), &needs, &empty), None);
        let refused = signer_refusal(&set("admin.*"), &needs, &empty).unwrap();
        assert_eq!(refused, "the signer does not hold every permission");
    }

    #[test]
    fn only_a_maintenance_window_is_ever_put_signed() {
        let put = |key: &str| PutSettingReq { key: key.to_owned(), ..PutSettingReq::default() };

        assert!(maintenance_needs(&put("maintenance/na")).is_some());
        assert!(maintenance_needs(&put("clock/na")).is_none());
        assert!(maintenance_needs(&put("maintenance/na/x")).is_none());
        assert!(maintenance_needs(&put("gacha/banner")).is_none());
    }

    #[test]
    fn a_region_account_puts_only_its_own_clock_and_maintenance() {
        let put = |key: &str| PutSettingReq { key: key.to_owned(), ..PutSettingReq::default() };
        let admin = sender(ServiceKind::Admin, "eu");
        assert!(may_put(&admin, true, &put("clock/eu")));
        assert!(may_put(&admin, true, &put("maintenance/eu")));
        assert!(!may_put(&admin, true, &put("clock/na")));
        assert!(!may_put(&admin, true, &put("gacha/banner")));
        assert!(may_put(&admin, false, &put("gacha/banner")));

        let game = sender(ServiceKind::Game, "eu");
        assert!(may_put(&game, true, &put("clock/eu")));
        assert!(!may_put(&game, true, &put("maintenance/eu")));
    }

    #[test]
    fn a_hash_failure_answers_internal() {
        let failed = AccountError::Hash(CryptoError::KeyName("argon2".into()));
        assert_eq!(retcode(&failed), None);
    }

    fn broker(bus: &InProcessBus, scope: Scope, kind: ServiceKind) -> Broker {
        let identity = Identity::new(scope, kind, ServerId::new(1).unwrap()).unwrap();
        let config: BrokerConfig = toml::from_str("kind = \"in_process\"").unwrap();
        Broker::in_process(bus, identity, &config)
    }

    /// An sdk on `bus` with operator `alice` (`admin.account.ban`) signed in, and her token.
    async fn signed_in(bus: &InProcessBus) -> (Arc<Shared>, AccountRow, String) {
        let text = "[sdk]\npassword_transport = \"rsa_or_plain\"\n[sdk.http]\n\
                    listen = \"127.0.0.1:0\"\n[sdk.database]\nurl = \"sqlite::memory:\"\n\
                    [broker]\nkind = \"in_process\"\n";
        let config = crate::load_config(&ConfigDoc::from_parts(text, Vec::new()).unwrap()).unwrap();
        let store = Arc::new(Store::connect(&config.database).await.unwrap());
        let server = broker(bus, Scope::Global, ServiceKind::Sdk);
        let nonces = Kv::open(&server, NONCES_BUCKET, Some(NONCE_TTL))
            .await
            .unwrap();
        let accounts = Accounts::new(store.clone(), &config, None).with_operator_nonces(nonces);
        let new = CreateAccount {
            username: "alice",
            email: None,
            password: "correct horse",
            permissions: Some(set("admin.account.ban")),
        };
        accounts
            .create(new, NewAccountSource::Admin, UnixMillis(1))
            .await
            .unwrap();
        let client = "127.0.0.1".parse().unwrap();
        let login = accounts.login_operator("alice", "correct horse", client, UnixMillis::now());
        let (row, token) = login.await.unwrap();
        let services = Sdk {
            accounts,
            settings: Settings::new(store.clone()),
            audit: Audit::new(store.clone(), 0),
            keys: ApiKeys::load(store.clone(), None).unwrap(),
            store,
        };
        let shared = Arc::new(Shared {
            sdk: services,
            broker: server,
            setting_writes: Mutex::new(()),
            plugin_kv_writes: Mutex::new(()),
        });

        (shared, row, token.secret.expose().to_owned())
    }

    fn signed_claim(
        account: AccountId,
        token: &str,
        subject: &str,
        at: UnixMillis,
    ) -> OperatorClaim {
        let key = OperatorKey::from_token(account, OperatorTokenKind::Operator, token);
        let body = [0x08, 0x07];
        let proof = key.sign(subject, "eu", &body, at, rand::random());

        OperatorClaim::new(subject, "eu", &proof, &body).unwrap()
    }

    #[tokio::test]
    async fn a_valid_signature_names_its_account_and_a_bad_expired_or_replayed_one_none() {
        let (shared, row, token) = signed_in(&InProcessBus::new()).await;
        let now = UnixMillis::now();
        let check = |claim: OperatorClaim| {
            let shared = shared.clone();
            let needs = Some(needs("account.ban"));
            async move { check_signer(&shared, subject("account.ban"), &claim, needs).await }
        };

        let valid = signed_claim(row.id, &token, "global.sdk.account.ban", now);
        let signer = check(valid.clone()).await.unwrap();
        assert_eq!((signer.account.id, signer.refused), (row.id, None));
        let replayed = check(valid).await;
        assert!(matches!(replayed, Err(OperatorRefusal::Replayed)));

        let forged = signed_claim(row.id, &token.to_lowercase(), "global.sdk.account.ban", now);
        assert!(matches!(
            check(forged).await,
            Err(OperatorRefusal::BadSignature(_))
        ));
        let old = UnixMillis(now.0 - 61_000);
        let expired = signed_claim(row.id, &token, "global.sdk.account.ban", old);
        assert!(matches!(check(expired).await, Err(OperatorRefusal::Skew)));
    }

    #[tokio::test]
    async fn a_signed_call_is_audited_as_its_account_with_the_relaying_region() {
        let (shared, row, _) = signed_in(&InProcessBus::new()).await;
        let admin = sender(ServiceKind::Admin, "eu");

        audit_signed(&shared, &row, &admin, "account.ban", "served".to_owned()).await;
        let filter = AuditFilter {
            since: None,
            until: None,
            caller: Some(format!("account {}", row.id)),
            target_uid: None,
            limit: 10,
        };
        let rows = shared.sdk.audit.list(filter).await.unwrap();

        assert_eq!(rows.len(), 1);
        assert_eq!(
            (rows[0].op.as_str(), rows[0].region.as_str()),
            ("account.ban", "eu")
        );
        assert_eq!(rows[0].line, "signed by alice, relayed by admin 1");
        assert_eq!(rows[0].outcome, "served");
    }

    #[tokio::test]
    async fn a_valid_signature_without_the_node_is_refused_with_the_reason() {
        let (shared, row, token) = signed_in(&InProcessBus::new()).await;
        let claim = signed_claim(
            row.id,
            &token,
            "global.sdk.account.delete",
            UnixMillis::now(),
        );

        let needs = Some(needs("account.delete"));
        let signer = check_signer(&shared, subject("account.delete"), &claim, needs).await;
        let refused = signer.unwrap().refused.unwrap();
        assert_eq!(refused, "the signer holds none of admin.account.delete");
    }

    #[tokio::test]
    async fn a_write_holding_the_shared_bound_leaves_room_for_account_get_many() {
        let text = "[sdk]\npassword_transport = \"rsa_or_plain\"\n[sdk.http]\n\
                    listen = \"127.0.0.1:0\"\n[sdk.database]\nurl = \"sqlite::memory:\"\n\
                    [broker]\nkind = \"in_process\"\n";
        let config = crate::load_config(&ConfigDoc::from_parts(text, Vec::new()).unwrap()).unwrap();
        let store = Arc::new(Store::connect(&config.database).await.unwrap());
        let services = Sdk {
            accounts: Accounts::new(store.clone(), &config, None),
            settings: Settings::new(store.clone()),
            audit: Audit::new(store.clone(), 0),
            keys: ApiKeys::load(store.clone(), None).unwrap(),
            store,
        };
        let bus = InProcessBus::new();
        let server = broker(&bus, Scope::Global, ServiceKind::Sdk);
        let shared = Arc::new(Shared {
            sdk: services,
            broker: server,
            setting_writes: Mutex::new(()),
            plugin_kv_writes: Mutex::new(()),
        });
        let shutdown = CancellationToken::new();
        let mut listeners = Listeners {
            shared: shared.clone(),
            shutdown: shutdown.clone(),
            tasks: JoinSet::new(),
            permits: Arc::new(Semaphore::new(1)),
        };
        listeners.subscribe_rpcs(1).await.unwrap();
        let dev = Scope::Region(Region::new("dev").unwrap());
        let game = broker(&bus, dev, ServiceKind::Game);
        let writing = shared.setting_writes.lock().await;

        let put = PutSettingReq {
            key: "clock/dev".into(),
            ..PutSettingReq::default()
        };
        let (put_game, put_route) = (game.clone(), game.route(&sdk::SETTING_PUT));
        let held = tokio::spawn(async move {
            let context = Context::new_trace();
            let _ = put_game
                .request_with_timeout(&put_route, &put, &context, WAIT)
                .await;
        });
        tokio::time::sleep(Duration::from_millis(50)).await;
        let context = Context::new_trace();
        let get = GetAccountReq {
            key: Some(Key::AccountId(1)),
            ..GetAccountReq::default()
        };
        let get_route = game.route(&sdk::ACCOUNT_GET);
        let short = Duration::from_millis(100);
        let get = game.request_with_timeout(&get_route, &get, &context, short);
        let many = GetAccountsReq { account_ids: vec![1], ..GetAccountsReq::default() };
        let many_route = game.route(&sdk::ACCOUNT_GET_MANY);
        let many = game.request_with_timeout(&many_route, &many, &context, WAIT);

        assert!(get.await.is_err(), "the write holds the one shared permit");
        assert_eq!(many.await.unwrap().retcode, SUCC);
        drop(writing);
        held.await.unwrap();
        shutdown.cancel();
    }

    #[tokio::test]
    async fn changes_queued_when_the_listeners_end_are_published_with_their_committed_rows() {
        let text = "[sdk]\npassword_transport = \"rsa_or_plain\"\n[sdk.http]\n\
                    listen = \"127.0.0.1:0\"\n[sdk.database]\nurl = \"sqlite::memory:\"\n\
                    [broker]\nkind = \"in_process\"\n";
        let config = crate::load_config(&ConfigDoc::from_parts(text, Vec::new()).unwrap()).unwrap();
        let store = Arc::new(Store::connect(&config.database).await.unwrap());
        let accounts = Accounts::new(store.clone(), &config, None);
        let new = NewAccount {
            username: "lumine".into(),
            email: None,
            password_hash: "$argon2id$".into(),
            permissions: PermissionSet::empty(),
            username_chosen: true,
        };
        let id = store.create_account(&new, UnixMillis(5)).await.unwrap().id;
        let changes = accounts.changes().unwrap();
        let set = |text| PermissionSet::parse(text).unwrap();
        let now = UnixMillis::now();
        let changed = accounts.set_permissions(id, set("player.*"), now);
        changed.await.unwrap();
        let command = set("command.*");
        let committed = store.set_account_permissions(id, &command, now);
        committed.await.unwrap();
        let banned = accounts.ban(id, BanUntil::Permanent, "cheating", now);
        banned.await.unwrap();
        accounts.unban(id, now).await.unwrap();

        let bus = InProcessBus::new();
        let server = broker(&bus, Scope::Global, ServiceKind::Sdk);
        let dev = Scope::Region(Region::new("dev").unwrap());
        let client = broker(&bus, dev, ServiceKind::Game);
        let route = client.topic(&sdk::ACCOUNT_CHANGED);
        let mut published = client.subscribe(&route, Delivery::Fanout).await.unwrap();
        let shutdown = CancellationToken::new();
        shutdown.cancel();
        let publisher = Publisher::new(&server);
        let supervised = supervise(JoinSet::new(), changes, publisher, shutdown);
        timeout(WAIT, supervised).await.unwrap().unwrap();
        let mut next = async || {
            timeout(WAIT, published.next())
                .await
                .unwrap()
                .unwrap()
                .message
        };
        let permissions = next().await;
        assert_eq!(permissions.change, proto::AccountChange::PERMISSIONS);
        assert_eq!(permissions.account.unwrap().permissions, "player.*");
        let banned = next().await;
        assert_eq!(banned.change, proto::AccountChange::BANNED);
        assert_eq!(banned.account.unwrap().banned_until_ms, u64::MAX);
    }

    #[tokio::test(start_paused = true)]
    async fn each_change_takes_the_next_number_and_the_last_is_repeated_every_5_s() {
        let bus = InProcessBus::new();
        let server = broker(&bus, Scope::Global, ServiceKind::Sdk);
        let instance = server.identity().incarnation.get();
        let dev = Scope::Region(Region::new("dev").unwrap());
        let client = broker(&bus, dev, ServiceKind::Game);
        let route = client.topic(&sdk::ACCOUNT_CHANGED);
        let mut published = client.subscribe(&route, Delivery::Fanout).await.unwrap();
        let (sender, changes) = mpsc::unbounded_channel();
        let mut listeners = JoinSet::new();
        listeners.spawn(std::future::pending());
        let publisher = Publisher::new(&server);
        let shutdown = CancellationToken::new();
        let supervised = tokio::spawn(supervise(listeners, changes, publisher, shutdown));
        let mut next = async || {
            let notify = timeout(WAIT, published.next())
                .await
                .unwrap()
                .unwrap()
                .message;
            assert_eq!(notify.sdk_instance, instance);
            (notify.sequence, notify.account.is_some())
        };

        assert_eq!(next().await, (0, false));
        for _ in 0..2 {
            sender
                .send((row(None), AccountChange::Permissions))
                .unwrap();
        }
        assert_eq!(next().await, (1, true));
        assert_eq!(next().await, (2, true));
        tokio::time::sleep(SEQUENCE_EVERY).await;
        assert_eq!(next().await, (2, false));

        supervised.abort();
    }

    #[tokio::test]
    async fn the_shutdown_drain_gives_up_on_a_hub_that_went_away() {
        let name = format!("open-shen-sdk-drain-{}.sock", std::process::id());
        let path = std::env::temp_dir().join(name);

        let text = format!(
            "kind = \"hub\"\n[hub]\naddress = \"unix:{}\"\nserve = true",
            path.display()
        );
        let config: BrokerConfig = toml::from_str(&text).unwrap();
        let BackendConfig::Hub { hub } = &config.backend else {
            unreachable!("built as a hub config");
        };

        let running = serve_hub(hub, CancellationToken::new()).await.unwrap();
        let identity = Identity::new(Scope::Global, ServiceKind::Sdk, ServerId::new(1).unwrap());
        let server = Broker::connect(&config, identity.unwrap()).await.unwrap();
        running.stop().await;

        let (sender, changes) = mpsc::unbounded_channel();
        // Past the hub client's command buffer, so a publish has to wait for a hub.
        for _ in 0..3 * 2048 {
            sender
                .send((row(None), AccountChange::Permissions))
                .unwrap();
        }

        tokio::time::pause();
        let shutdown = CancellationToken::new();
        shutdown.cancel();

        let supervised = supervise(JoinSet::new(), changes, Publisher::new(&server), shutdown);
        let ended = timeout(Duration::from_secs(60), supervised).await;
        ended.expect("the drain waited for the hub").unwrap();
    }
}
