//! `GetPlayerTokenReq`: sdk token check, dbgate uid lookup, the seed exchange and the key switch.

use std::sync::atomic::Ordering;
use std::time::Duration;

use metrics::counter;
use open_shen_crypto::{KeyId, ServerSeed, SessionSeed, session_pad};
use open_shen_i18n::Locale;
use open_shen_proto::Packet;
use open_shen_proto::game::{GetPlayerTokenReq, GetPlayerTokenRsp};
use open_shen_transport::catalogue::{dbgate, sdk};
use open_shen_transport::proto::{GetPlayerUidReq, VerifyTokenReq, VerifyTokenRsp};
use open_shen_transport::{BrokerError, Context};
use open_shen_types::{AccountId, ClientSeq, CloseReason, Retcode, Uid, UnixMillis};
use tokio::time::Instant;
use tracing::{Span, debug, info, warn};

use crate::metrics::TOKEN_REQUESTS;
use crate::routing::refuse::Refusal;
use crate::routing::{Issued, Phase, Routing, RoutingDeps, Step, no_game, refuse};
use crate::session::Flush;
use crate::session::cipher::OutboundKey;
use crate::session::outbound::Outbound;
use crate::throttle::Throttle;

/// The value the 7.x client computes `client_version_hash` with.
pub(crate) const CLIENT_VERSION_RANDOM_KEY: &str = "c25-314dd05b0b5f";
/// The country every token reply reports.
pub(crate) const COUNTRY_CODE: &str = "US";
/// The pause before sdk is asked again.
///
/// No responders fails at once.
pub(crate) const SDK_RETRY_INTERVAL: Duration = Duration::from_secs(1);
const MAX_ACCOUNT_UID: usize = 64;
const MAX_ACCOUNT_TOKEN: usize = 512;
const MAX_CLIENT_RAND_KEY: usize = 1024;

impl Routing {
    pub(super) fn on_token_request(
        &mut self,
        request: Box<GetPlayerTokenReq>,
        client_seq: ClientSeq,
        out: &mut Outbound<'_>,
    ) -> Option<CloseReason> {
        if let Some(issued) = &self.issued {
            let response = if request.account_token == issued.token {
                issued.response.clone()
            } else {
                debug!("token request with another token after the first, answered FAIL");
                Box::new(refusal_response(Retcode::FAIL.into()))
            };
            send_response(out, response, client_seq, OutboundKey::Current);
            return None;
        }

        if !matches!(self.phase, Phase::AwaitToken) {
            debug!("token request while the first is still being answered, dropped");
            return None;
        }

        let account = match check_request(&request) {
            Ok(account) => account,
            Err(retcode) => return self.refuse_token(retcode.into(), client_seq, out),
        };

        // Set before sdk is asked, so a ban committed during the check still finds the session.
        let _ = out.handle().account.set(account);
        self.locale = no_game::locale(request.lang);
        let (deps, context) = (self.deps.clone(), self.context.clone());
        let token = request.account_token.clone();
        self.pending = Some(Box::pin(async move {
            Step::Verified(verify_token(&deps, &context, account, &token).await)
        }));

        self.phase = Phase::Verifying { request, client_seq };

        None
    }

    pub(super) fn on_verified(
        &mut self,
        verified: Result<Verified, Refusal>,
        out: &mut Outbound<'_>,
    ) -> Option<CloseReason> {
        let Phase::Verifying { client_seq, .. } = self.phase else {
            return None;
        };

        let Verified { account, updated_at_ms } = match verified {
            Ok(verified) => verified,
            Err(refusal) => return self.refuse_token(refusal, client_seq, out),
        };

        out.handle()
            .account_updated_at
            .store(updated_at_ms, Ordering::Relaxed);

        let (deps, context, locale) = (self.deps.clone(), self.context.clone(), self.locale);
        self.pending = Some(Box::pin(async move {
            Step::UidFound(find_uid_with_game(&deps, &context, account, locale).await)
        }));

        None
    }

    pub(super) fn on_uid_found(
        &mut self,
        found: Result<FoundUid, Refusal>,
        out: &mut Outbound<'_>,
    ) -> Option<CloseReason> {
        if !matches!(self.phase, Phase::Verifying { .. }) {
            return None;
        }

        let Phase::Verifying { request, client_seq } =
            std::mem::replace(&mut self.phase, Phase::Rejected)
        else {
            unreachable!("checked just above");
        };

        let found = match found {
            Ok(found) => found,
            Err(refusal) => return self.refuse_token(refusal, client_seq, out),
        };

        let uid = found.uid;
        #[cfg(feature = "plugins")]
        if let Some(reason) = self.token_denied(out.handle(), uid) {
            let reason = open_shen_plugin_host::printable(&reason);
            info!(uid = uid.0, "a plugin refused the token request: {reason}");
            return self.refuse_token(Retcode::ACCOUNT_VEIRFY_ERROR.into(), client_seq, out);
        }

        let (response, seed) = match self.success_response(&request, found) {
            Ok(issued) => issued,
            Err(retcode) => return self.refuse_token(retcode.into(), client_seq, out),
        };

        let token = request.account_token.clone();
        send_response(out, response.clone(), client_seq, OutboundKey::Region);
        out.switch_to_session(session_pad(seed));
        let _ = out.handle().uid.set(uid);
        Span::current().record("uid", uid.0);
        self.context = self.context.with_uid(uid);
        self.issued = Some(Issued { token, response });
        self.phase = Phase::AwaitLogin;
        self.deadline = Some(Instant::now() + self.deps.login_deadline);

        None
    }

    /// The success response and the session seed.
    fn success_response(
        &self,
        request: &GetPlayerTokenReq,
        found: FoundUid,
    ) -> Result<(Box<GetPlayerTokenRsp>, SessionSeed), Retcode> {
        let server = ServerSeed::random();
        let mut response = Box::new(GetPlayerTokenRsp {
            retcode: Retcode::SUCC.0,
            uid: found.uid.0,
            account_uid: request.account_uid.clone(),
            token: request.account_token.clone(),
            key_id: request.key_id,
            client_ip_str: request.client_ip_str.clone(),
            platform_type: request.platform_type,
            channel_id: request.channel_id,
            sub_channel_id: request.sub_channel_id,
            country_code: COUNTRY_CODE.into(),
            client_version_random_key: CLIENT_VERSION_RANDOM_KEY.into(),
            finish_collection_id_list: found.finish_collection_id_list,
            ..GetPlayerTokenRsp::default()
        });

        let key = KeyId(request.key_id);
        if request.key_id == 0 || !self.deps.keys.has_key(key) {
            if request.key_id != 0 {
                warn!(
                    "unknown key id {}, the seed goes out in the clear",
                    request.key_id
                );
            }
            response.secret_key_seed = server.0;
            return Ok((response, SessionSeed::plain(server)));
        }

        let keys = &self.deps.keys;
        let rules = self.deps.seed_rules;
        let exchange = keys
            .exchange_seed(key, &request.client_rand_key, server, rules)
            .map_err(|error| {
                debug!("client_rand_key refused: {error}");
                Retcode::FAIL
            })?;

        response.server_rand_key = exchange.server_rand_key;
        response.sign = exchange.sign;

        Ok((response, exchange.session))
    }

    fn refuse_token(
        &mut self,
        refusal: Refusal,
        client_seq: ClientSeq,
        out: &mut Outbound<'_>,
    ) -> Option<CloseReason> {
        let response = Box::new(refusal_response(refusal));
        send_response(out, response, client_seq, OutboundKey::Region);
        self.phase = Phase::Rejected;
        self.deadline = Some(Instant::now() + self.deps.login_deadline);

        None
    }
}

fn refusal_response(refusal: Refusal) -> GetPlayerTokenRsp {
    GetPlayerTokenRsp {
        retcode: refusal.retcode.0,
        uid: refusal.uid,
        black_uid_end_time: refusal.black_uid_end_time,
        msg: refusal.msg,
        stop_server: refusal.stop_server,
        ..GetPlayerTokenRsp::default()
    }
}

fn send_response(
    out: &mut Outbound<'_>,
    response: Box<GetPlayerTokenRsp>,
    client_seq: ClientSeq,
    key: OutboundKey,
) {
    let retcode = Retcode(response.retcode);
    counter!(TOKEN_REQUESTS, "retcode" => refuse::retcode_label(retcode)).increment(1);
    let response = Packet::GetPlayerTokenRsp(response);
    if let Err(error) = out.send(&response, client_seq, Flush::Now, key) {
        debug!("token response not sent: {error}");
    }
}

/// Field lengths and the account id.
fn check_request(request: &GetPlayerTokenReq) -> Result<AccountId, Retcode> {
    let fits = |field: &str, max: usize| !field.is_empty() && field.len() <= max;
    if !fits(&request.account_uid, MAX_ACCOUNT_UID)
        || !fits(&request.account_token, MAX_ACCOUNT_TOKEN)
        || request.client_rand_key.chars().count() > MAX_CLIENT_RAND_KEY
    {
        return Err(Retcode::FAIL);
    }

    match request.account_uid.parse::<u32>() {
        Ok(account) if account != 0 && request.account_uid.bytes().all(|b| b.is_ascii_digit()) => {
            Ok(AccountId(account))
        }
        _ => Err(Retcode::FAIL),
    }
}

/// Ends a retry before KCP's idle close, which a client silently waiting on sdk hits first.
pub(crate) fn sdk_retry_window(token_deadline: Duration, idle_timeout: Duration) -> Duration {
    token_deadline.min(idle_timeout.saturating_sub(SDK_RETRY_INTERVAL))
}

/// The account sdk verified the combo token for, as of its row's last write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Verified {
    pub account: AccountId,
    pub updated_at_ms: u64,
}

/// sdk's combo token check, asked again while sdk is unreached, `FAIL` when the window ends.
async fn verify_token(
    deps: &RoutingDeps,
    context: &Context,
    account: AccountId,
    token: &str,
) -> Result<Verified, Refusal> {
    static FAILED: Throttle = Throttle::new();
    static GAVE_UP: Throttle = Throttle::new();
    let request = VerifyTokenReq {
        account_id: account.0,
        combo_token: token.into(),
        ..VerifyTokenReq::default()
    };

    let route = deps.broker.route(&sdk::TOKEN_VERIFY);
    let until_reached = async {
        loop {
            match deps.broker.request(&route, &request, context).await {
                Ok(response) => return verified_account(response, account),
                Err(error) => {
                    broker_failed(&FAILED, &error);
                    if let Some(refused) = refuse::sdk_failure(&error) {
                        return Err(refused.into());
                    }
                }
            }
            tokio::time::sleep(SDK_RETRY_INTERVAL).await;
        }
    };

    let deadline = Instant::now() + deps.sdk_retry_window;
    let verified = tokio::time::timeout_at(deadline, until_reached).await;

    verified.unwrap_or_else(|_| {
        if let Some(count) = GAVE_UP.hit() {
            warn!(
                "sdk unreached for account {account} until the retry window ended ({count} so far)"
            );
        }
        Err(Retcode::FAIL.into())
    })
}

/// The account sdk verified, or the retcode the client is answered.
fn verified_account(response: VerifyTokenRsp, account: AccountId) -> Result<Verified, Refusal> {
    static REFUSED: Throttle = Throttle::new();
    let retcode = Retcode(response.retcode);
    if !retcode.is_success() {
        if let Some(count) = REFUSED.hit() {
            info!("sdk refused account {account}: {retcode:?} ({count} so far)");
        }
        return Err(refuse::sdk_refusal(&response, UnixMillis::now()));
    }

    match &response.account {
        Some(verified) if verified.account_id == account.0 => {
            Ok(Verified { account, updated_at_ms: verified.updated_at_ms })
        }
        _ => {
            warn!("sdk verified account {account} but answered for another or none");
            Err(refuse::sdk_refusal(&response, UnixMillis::now()))
        }
    }
}

/// dbgate's uid for an account, with what its player row hands the token reply.
#[derive(Debug)]
pub(crate) struct FoundUid {
    pub uid: Uid,
    pub finish_collection_id_list: Vec<u32>,
}

/// Asks for the uid and for a live game at once, so a ready region waits for neither twice.
async fn find_uid_with_game(
    deps: &RoutingDeps,
    context: &Context,
    account: AccountId,
    locale: Locale,
) -> Result<FoundUid, Refusal> {
    let uid = find_uid(deps, context, account);
    let game = no_game::wait_for_game(deps, context, locale);
    let (found, ()) = tokio::try_join!(uid, game)?;

    Ok(found)
}

async fn find_uid(
    deps: &RoutingDeps,
    context: &Context,
    account: AccountId,
) -> Result<FoundUid, Refusal> {
    static FAILED: Throttle = Throttle::new();
    let request = GetPlayerUidReq {
        account_id: account.0,
        ..GetPlayerUidReq::default()
    };

    let route = deps.broker.route(&dbgate::PLAYER_UID);
    let response = match deps.broker.request(&route, &request, context).await {
        Ok(response) => response,
        Err(error) => {
            broker_failed(&FAILED, &error);
            return Err(Retcode::FAIL.into());
        }
    };

    let retcode = Retcode(response.retcode);
    if !retcode.is_success() {
        info!("dbgate refused account {account}: {retcode:?}");
        return Err(refuse::uid_refusal(&response, UnixMillis::now()));
    }

    match response.uid {
        0 => Err(Retcode::FAIL.into()),
        uid => Ok(FoundUid {
            uid: Uid(uid),
            finish_collection_id_list: response.finish_collection_id_list,
        }),
    }
}

/// Logs through the caller's throttle, one per subject, so one dead service hides no other.
pub(super) fn broker_failed(failed: &Throttle, error: &BrokerError) {
    if let Some(count) = failed.hit() {
        warn!("broker request failed ({count} so far): {error}");
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicUsize;

    use open_shen_proto::game::GetPlayerTokenRsp;
    use open_shen_proto::{Message, Packet};
    use open_shen_transport::catalogue::{dbgate, node, sdk};
    use open_shen_transport::proto::{
        AccountInfo, GetPlayerUidReq, GetPlayerUidRsp, ListServersReq, ListServersRsp,
        LoginBeginRsp, LoginOutcome, ServerInfo, ServerStatus, VerifyTokenReq, VerifyTokenRsp,
    };
    use open_shen_transport::{
        Broker, Delivery, FailStatus, InProcessBus, QueueGroup, Route, ServerId, ServiceKind,
    };
    use tokio::sync::oneshot;
    use tokio::task::JoinHandle;

    use super::*;
    use crate::routing::Step;
    use crate::routing::testing::{
        GATE, Harness, Pad, Sent, answer, broker, deps, login, sdk_broker,
    };
    use crate::session::Flush;
    use crate::session::cipher::OutboundKey;

    const UID: u32 = 10_001;
    const BAN_END_MS: u64 = 1_763_300_000_000;

    fn request(token: &str) -> Packet {
        Packet::GetPlayerTokenReq(Box::new(GetPlayerTokenReq {
            account_uid: "7".into(),
            account_token: token.into(),
            client_ip_str: "10.1.2.3".into(),
            platform_type: 3,
            channel_id: 1,
            sub_channel_id: 2,
            ..GetPlayerTokenReq::default()
        }))
    }

    async fn dbgate(bus: &InProcessBus, retcode: Retcode) -> JoinHandle<()> {
        let dbgate = broker(bus, ServiceKind::Dbgate, GATE);
        let route = dbgate.route(&dbgate::PLAYER_UID);
        answer(&dbgate, route, move |request: GetPlayerUidReq| {
            assert_eq!(request.account_id, 7);
            let banned = retcode == Retcode::BLACK_UID;
            GetPlayerUidRsp {
                retcode: retcode.0,
                uid: if retcode.is_success() || banned {
                    UID
                } else {
                    0
                },
                banned_until_ms: if banned { BAN_END_MS } else { 0 },
                ban_reason: if banned { "spam" } else { "" }.into(),
                finish_collection_id_list: vec![3001, 3002],
                ..GetPlayerUidRsp::default()
            }
        })
        .await
    }

    /// Node listing one live game from its `from`th answer on, none before.
    async fn node_listing_a_game(bus: &InProcessBus, from: usize) -> JoinHandle<()> {
        let node = broker(bus, ServiceKind::Node, ServerId::new(9).unwrap());
        let route = node.route(&node::SERVER_LIST);
        let asked = AtomicUsize::new(0);
        answer(&node, route, move |request: ListServersReq| {
            assert_eq!(request.kind, ServiceKind::Game as u32);
            let game = ServerInfo {
                kind: request.kind,
                server_id: 1,
                status: ServerStatus::LIVE,
                ..ServerInfo::default()
            };
            let listed = asked.fetch_add(1, Ordering::Relaxed) + 1 >= from;
            ListServersRsp {
                servers: if listed { vec![game] } else { Vec::new() },
                ..ListServersRsp::default()
            }
        })
        .await
    }

    /// sdk answering every token check with `retcode` for `account`.
    async fn sdk(bus: &InProcessBus, retcode: Retcode, account: u32) -> JoinHandle<()> {
        let sdk = sdk_broker(bus);
        let route = sdk.route(&sdk::TOKEN_VERIFY);
        answer(&sdk, route, move |request: VerifyTokenReq| {
            assert_eq!(
                (request.account_id, request.combo_token.as_str()),
                (7, "combo")
            );
            let account = retcode
                .is_success()
                .then(|| AccountInfo { account_id: account, ..AccountInfo::default() });
            let banned = retcode == Retcode::ACCOUNT_FREEZE;
            VerifyTokenRsp {
                retcode: retcode.0,
                account,
                banned_until_ms: if banned { u64::MAX } else { 0 },
                ban_reason: if banned { "cheating" } else { "" }.into(),
                ..VerifyTokenRsp::default()
            }
        })
        .await
    }

    /// Runs a request through a verified account and dbgate's answer.
    async fn token_flow(harness: &mut Harness, packet: Packet) -> Option<CloseReason> {
        assert_eq!(harness.client(packet, ClientSeq(4)), None);
        harness.routing.pending = None;
        let verified = Verified { account: AccountId(7), updated_at_ms: 0 };
        assert_eq!(harness.step_with(Step::Verified(Ok(verified))), None);
        harness.step().await
    }

    #[test]
    fn a_verified_account_carries_its_row_s_updated_at() {
        let response = VerifyTokenRsp {
            retcode: Retcode::SUCC.0,
            account: Some(AccountInfo {
                account_id: 7,
                updated_at_ms: 30,
                ..AccountInfo::default()
            }),
            ..VerifyTokenRsp::default()
        };

        let verified = verified_account(response, AccountId(7)).ok();

        let expected = Verified { account: AccountId(7), updated_at_ms: 30 };
        assert_eq!(verified, Some(expected));
    }

    fn only_response(packets: Vec<(Packet, ClientSeq)>) -> (Box<GetPlayerTokenRsp>, ClientSeq) {
        let [(Packet::GetPlayerTokenRsp(response), client_seq)] = <[_; 1]>::try_from(packets)
            .unwrap_or_else(|packets| panic!("expected one response, got {packets:?}"))
        else {
            panic!("not a GetPlayerTokenRsp");
        };
        (response, client_seq)
    }

    async fn refusal(harness: &mut Harness) -> Retcode {
        Retcode(refused_response(harness).await.retcode)
    }

    /// The refusal, with no close queued behind it.
    async fn refused_response(harness: &mut Harness) -> Box<GetPlayerTokenRsp> {
        let sent = harness.sent().await;
        let [Sent::Packet(Packet::GetPlayerTokenRsp(response), _)] =
            <[_; 1]>::try_from(sent).unwrap_or_else(|sent| panic!("{sent:?}"))
        else {
            panic!("expected the refusal alone");
        };
        assert!(matches!(harness.routing.phase, Phase::Rejected));
        response
    }

    /// A session through sdk's token check and dbgate's uid, both stubbed on the bus.
    async fn verified_session(bus: &InProcessBus) -> Harness {
        let (deps, _events) = deps(bus);
        let _sdk = sdk(bus, Retcode::SUCC, 7).await;
        let _dbgate = dbgate(bus, Retcode::SUCC).await;
        let _node = node_listing_a_game(bus, 1).await;
        let mut harness = Harness::new(&deps);
        assert_eq!(harness.client(request("combo"), ClientSeq(4)), None);
        assert_eq!(harness.step().await, None);
        assert_eq!(harness.step().await, None);
        harness
    }

    /// The refusal a session gets when sdk answers its token check with `retcode`.
    async fn sdk_refused(retcode: Retcode, account: u32) -> Box<GetPlayerTokenRsp> {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let _sdk = sdk(&bus, retcode, account).await;
        let mut harness = Harness::new(&deps);
        assert_eq!(harness.client(request("combo"), ClientSeq(4)), None);
        assert_eq!(harness.step().await, None);
        assert!(!harness.has_pending());
        refused_response(&mut harness).await
    }

    #[tokio::test]
    async fn valid_token_gets_a_response_with_the_uid_and_switches_to_the_session_pad() {
        let bus = InProcessBus::new();
        let mut harness = verified_session(&bus).await;
        let (response, client_seq) = only_response(harness.packets().await);
        assert_eq!(client_seq, ClientSeq(4));
        assert_eq!(response.retcode, 0);
        assert_eq!(response.uid, UID);
        assert_eq!(
            (response.account_uid.as_str(), response.token.as_str()),
            ("7", "combo")
        );
        assert_eq!(response.client_ip_str, "10.1.2.3");
        assert_eq!(
            (
                response.platform_type,
                response.channel_id,
                response.sub_channel_id
            ),
            (3, 1, 2)
        );
        assert_ne!(response.secret_key_seed, 0);
        assert_eq!(harness.handle().uid.get(), Some(&Uid(UID)));
        assert_eq!(harness.handle().account.get(), Some(&AccountId(7)));
        assert!(harness.routing.deadline().is_some());

        let ping = Packet::PingRsp(Box::default());
        let mut out = Outbound::new(&mut harness.core);
        out.send(&ping, ClientSeq(5), Flush::Now, OutboundKey::Current)
            .unwrap();
        let packets = harness.packets().await;
        assert!(matches!(packets[..], [(Packet::PingRsp(_), ClientSeq(5))]));
        assert_eq!(harness.pads, [Pad::Region, Pad::Session]);
    }

    #[tokio::test]
    async fn token_response_carries_country_code_and_the_client_version_random_key() {
        let bus = InProcessBus::new();
        let mut harness = verified_session(&bus).await;
        let (response, _) = only_response(harness.packets().await);
        assert_eq!(response.country_code, "US");
        assert_eq!(response.client_version_random_key, "c25-314dd05b0b5f");
    }

    #[tokio::test]
    async fn token_response_carries_the_finished_collections_dbgate_answered() {
        let bus = InProcessBus::new();
        let mut harness = verified_session(&bus).await;

        let (response, _) = only_response(harness.packets().await);

        assert_eq!(response.finish_collection_id_list, [3001, 3002]);
    }

    #[tokio::test]
    async fn banned_account_is_refused_with_black_uid_its_end_time_and_reason() {
        let fifty_years = 50 * 31_557_600;
        let before = UnixMillis::now().as_secs() + fifty_years;
        let refused = sdk_refused(Retcode::ACCOUNT_FREEZE, 7).await;
        let after = UnixMillis::now().as_secs() + fifty_years;
        assert_eq!(
            (Retcode(refused.retcode), refused.uid),
            (Retcode::BLACK_UID, 0)
        );
        assert_eq!(refused.msg, "cheating");
        let end = u64::from(refused.black_uid_end_time);
        assert!(
            (before..=after).contains(&end),
            "{end} outside {before}..={after}"
        );
        assert!(end > i32::MAX.unsigned_abs().into());
    }

    #[tokio::test]
    async fn deleted_account_is_refused_with_account_verify_error() {
        let refused = sdk_refused(Retcode::ACCOUNT_NOT_EXIST, 7).await;
        assert_eq!(Retcode(refused.retcode), Retcode::ACCOUNT_VEIRFY_ERROR);
    }

    #[tokio::test]
    async fn a_verified_answer_for_another_account_is_refused() {
        let refused = sdk_refused(Retcode::SUCC, 8).await;
        assert_eq!(Retcode(refused.retcode), Retcode::ACCOUNT_VEIRFY_ERROR);
    }

    #[tokio::test(start_paused = true)]
    async fn unreachable_sdk_is_refused_with_fail_when_the_retry_window_ends() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let mut harness = Harness::new(&deps);
        let asked = Instant::now();
        assert_eq!(harness.client(request("combo"), ClientSeq(4)), None);
        let step = harness.routing.next_step().await;
        let waited = asked.elapsed();
        assert!(
            waited >= deps.sdk_retry_window && waited < deps.sdk_retry_window + SDK_RETRY_INTERVAL,
            "{waited:?}"
        );
        assert_eq!(harness.step_with(step), None);
        assert_eq!(refusal(&mut harness).await, Retcode::FAIL);
    }

    #[tokio::test(start_paused = true)]
    async fn an_sdk_reached_before_the_deadline_is_asked_again_and_verifies() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let _dbgate = dbgate(&bus, Retcode::SUCC).await;
        let _node = node_listing_a_game(&bus, 1).await;
        let late = bus.clone();
        let late_sdk = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(3)).await;
            sdk(&late, Retcode::SUCC, 7).await.await
        });
        let mut harness = Harness::new(&deps);
        let asked = Instant::now();
        assert_eq!(harness.client(request("combo"), ClientSeq(4)), None);
        let step = harness.routing.next_step().await;
        assert!(asked.elapsed() >= Duration::from_secs(3));
        assert!(asked.elapsed() < deps.sdk_retry_window);
        assert_eq!(harness.step_with(step), None);
        let step = harness.routing.next_step().await;
        assert_eq!(harness.step_with(step), None);
        let (response, _) = only_response(harness.packets().await);
        assert_eq!((response.retcode, response.uid), (0, UID));
        late_sdk.abort();
    }

    #[test]
    fn the_sdk_retry_window_ends_a_retry_before_the_kcp_idle_close() {
        let secs = Duration::from_secs;
        assert_eq!(sdk_retry_window(secs(30), secs(30)), secs(29));
        assert_eq!(sdk_retry_window(secs(30), secs(5)), secs(4));
        assert_eq!(sdk_retry_window(secs(10), secs(30)), secs(10));
        assert_eq!(sdk_retry_window(secs(30), secs(1)), Duration::ZERO);
    }

    #[tokio::test]
    async fn an_sdk_failure_is_refused_with_account_verify_error() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let sdk = sdk_broker(&bus);
        let route = sdk.route(&sdk::TOKEN_VERIFY);
        let delivery = Delivery::Queue(QueueGroup::service(ServiceKind::Sdk));
        let mut service = sdk.serve(&route, delivery).await.unwrap();
        let _sdk = tokio::spawn(async move {
            while let Some(request) = service.next().await {
                let _ = request.fail(FailStatus::Internal, "internal error").await;
            }
        });
        let mut harness = Harness::new(&deps);
        assert_eq!(harness.client(request("combo"), ClientSeq(4)), None);
        assert_eq!(harness.step().await, None);
        let retcode = refusal(&mut harness).await;
        assert_eq!(retcode, Retcode::ACCOUNT_VEIRFY_ERROR);
    }

    #[cfg(feature = "plugins")]
    #[tokio::test]
    async fn a_plugin_refusing_the_address_gets_account_verify_error_and_no_uid() {
        use std::sync::Arc;

        use crate::plugin::testing::{Fixtures, TOKEN_CHECK};

        let fixtures = Fixtures::new("token-routing").add(
            "address_guard",
            "address_guard",
            &[TOKEN_CHECK],
            "10.1.2.3",
        );
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let deps = Arc::into_inner(deps).unwrap().with_plugins(fixtures.load());
        let _sdk = sdk(&bus, Retcode::SUCC, 7).await;
        let _dbgate = dbgate(&bus, Retcode::SUCC).await;
        let _node = node_listing_a_game(&bus, 1).await;
        let mut harness = Harness::new(&Arc::new(deps));

        assert_eq!(harness.client(request("combo"), ClientSeq(4)), None);
        assert_eq!(harness.step().await, None);
        assert_eq!(harness.step().await, None);

        assert_eq!(refusal(&mut harness).await, Retcode::ACCOUNT_VEIRFY_ERROR);
        assert_eq!(harness.handle().uid.get(), None);
    }

    #[tokio::test]
    async fn an_account_ban_reaches_a_session_while_sdk_verifies_its_token() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let mut harness = Harness::new(&deps);
        assert_eq!(harness.client(request("combo"), ClientSeq(4)), None);
        assert!(matches!(harness.routing.phase, Phase::Verifying { .. }));
        assert_eq!(harness.handle().account.get(), Some(&AccountId(7)));
        let kicked = harness.routing.on_account_kick();
        assert_eq!(kicked, Some(CloseReason::ServerKick));
    }

    #[tokio::test]
    async fn banned_uid_is_refused_with_black_uid_its_uid_end_time_and_reason() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let _dbgate = dbgate(&bus, Retcode::BLACK_UID).await;
        let mut harness = Harness::new(&deps);
        assert_eq!(token_flow(&mut harness, request("combo")).await, None);
        let response = refused_response(&mut harness).await;
        assert_eq!(
            (Retcode(response.retcode), response.uid),
            (Retcode::BLACK_UID, UID)
        );
        assert_eq!(
            (response.black_uid_end_time, response.msg.as_str()),
            (1_763_300_000, "spam")
        );
        assert_eq!(harness.handle().uid.get(), None);
    }

    #[tokio::test]
    async fn deleted_player_is_refused_with_account_verify_error() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let _dbgate = dbgate(&bus, Retcode::ACCOUNT_NOT_EXIST).await;
        let mut harness = Harness::new(&deps);
        assert_eq!(token_flow(&mut harness, request("combo")).await, None);
        let retcode = refusal(&mut harness).await;
        assert_eq!(retcode, Retcode::ACCOUNT_VEIRFY_ERROR);
    }

    #[tokio::test]
    async fn unreachable_dbgate_is_refused_with_fail() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let mut harness = Harness::new(&deps);
        assert_eq!(token_flow(&mut harness, request("combo")).await, None);
        let retcode = refusal(&mut harness).await;
        assert_eq!(retcode, Retcode::FAIL);
    }

    #[tokio::test]
    async fn unknown_key_id_falls_back_to_a_plain_seed() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let _dbgate = dbgate(&bus, Retcode::SUCC).await;
        let _node = node_listing_a_game(&bus, 1).await;
        let mut harness = Harness::new(&deps);
        let Packet::GetPlayerTokenReq(mut unknown) = request("combo") else {
            unreachable!();
        };
        unknown.key_id = 99;
        unknown.client_rand_key = "anything".into();
        let packet = Packet::GetPlayerTokenReq(unknown);
        assert_eq!(token_flow(&mut harness, packet).await, None);
        let (response, _) = only_response(harness.packets().await);
        assert_eq!(response.retcode, 0);
        assert_ne!(response.secret_key_seed, 0);
        assert!(response.server_rand_key.is_empty() && response.sign.is_empty());
        assert_eq!(response.key_id, 99);
    }

    #[tokio::test]
    async fn undecryptable_client_rand_key_is_refused_with_fail() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let _dbgate = dbgate(&bus, Retcode::SUCC).await;
        let _node = node_listing_a_game(&bus, 1).await;
        let mut harness = Harness::new(&deps);
        let Packet::GetPlayerTokenReq(mut known) = request("combo") else {
            unreachable!();
        };
        known.key_id = 2;
        known.client_rand_key = "not base64 at all!".into();
        let packet = Packet::GetPlayerTokenReq(known);
        assert_eq!(token_flow(&mut harness, packet).await, None);
        let retcode = refusal(&mut harness).await;
        assert_eq!(retcode, Retcode::FAIL);
        assert_eq!(harness.handle().uid.get(), None);
    }

    #[tokio::test]
    async fn second_token_request_with_the_same_token_gets_the_success_again() {
        let bus = InProcessBus::new();
        let mut harness = verified_session(&bus).await;
        let (first, _) = only_response(harness.packets().await);
        assert_eq!(harness.client(request("combo"), ClientSeq(9)), None);
        assert!(!harness.has_pending());
        let (again, client_seq) = only_response(harness.packets().await);
        assert_eq!(client_seq, ClientSeq(9));
        assert_eq!(again, first);
    }

    #[tokio::test]
    async fn a_repeated_success_carries_the_cached_seed_under_the_session_pad() {
        let bus = InProcessBus::new();
        let mut harness = verified_session(&bus).await;
        let (first, _) = only_response(harness.packets().await);
        assert_eq!(harness.client(request("combo"), ClientSeq(9)), None);
        let (again, _) = only_response(harness.packets().await);
        assert_eq!(again.secret_key_seed, first.secret_key_seed);
        assert_eq!(harness.pads, [Pad::Region, Pad::Session]);
    }

    #[tokio::test]
    async fn second_token_request_with_another_token_is_refused_with_fail() {
        let bus = InProcessBus::new();
        let mut harness = verified_session(&bus).await;
        let _ = harness.packets().await;
        assert_eq!(harness.client(request("other"), ClientSeq(9)), None);
        let (response, _) = only_response(harness.packets().await);
        assert_eq!(response.retcode, Retcode::FAIL.0);
        assert_eq!(response.uid, 0);
    }

    #[tokio::test(start_paused = true)]
    async fn a_token_request_without_a_live_game_gets_the_stop_dialog_and_no_uid() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let _dbgate = dbgate(&bus, Retcode::SUCC).await;
        let _node = node_listing_a_game(&bus, usize::MAX).await;
        let mut harness = Harness::new(&deps);
        let asked = Instant::now();

        assert_eq!(token_flow(&mut harness, request("combo")).await, None);

        assert!(asked.elapsed() <= Duration::from_secs(6));
        assert_eq!(harness.handle().uid.get(), None);
        let refused = refused_response(&mut harness).await;
        assert_eq!(Retcode(refused.retcode), Retcode::STOP_SERVER);
        assert!(refused.stop_server.is_some());
    }

    #[tokio::test(start_paused = true)]
    async fn a_token_request_waits_out_a_game_about_to_register() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let _dbgate = dbgate(&bus, Retcode::SUCC).await;
        let _node = node_listing_a_game(&bus, 3).await;
        let mut harness = Harness::new(&deps);

        assert_eq!(token_flow(&mut harness, request("combo")).await, None);

        let (response, _) = only_response(harness.packets().await);
        assert_eq!((response.retcode, response.uid), (0, UID));
    }

    #[tokio::test(start_paused = true)]
    async fn an_unreachable_node_gets_the_stop_dialog() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let _dbgate = dbgate(&bus, Retcode::SUCC).await;
        let mut harness = Harness::new(&deps);

        assert_eq!(token_flow(&mut harness, request("combo")).await, None);

        assert_eq!(refusal(&mut harness).await, Retcode::STOP_SERVER);
    }

    #[tokio::test(start_paused = true)]
    async fn a_banned_uid_gets_its_ban_at_once_without_a_live_game() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let _dbgate = dbgate(&bus, Retcode::BLACK_UID).await;
        let mut harness = Harness::new(&deps);
        let asked = Instant::now();

        assert_eq!(token_flow(&mut harness, request("combo")).await, None);

        assert_eq!(refusal(&mut harness).await, Retcode::BLACK_UID);
        assert!(asked.elapsed() < Duration::from_secs(1));
    }

    #[tokio::test]
    async fn a_second_request_while_verifying_is_dropped() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let mut harness = Harness::new(&deps);
        assert_eq!(harness.client(request("combo"), ClientSeq(4)), None);
        assert_eq!(harness.client(request("combo"), ClientSeq(5)), None);
        assert!(harness.sent().await.is_empty());
    }

    #[tokio::test]
    async fn oversized_token_fields_are_refused() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);

        let cases: [fn(&mut GetPlayerTokenReq); 6] = [
            |request| request.account_uid = String::new(),
            |request| request.account_uid = "1".repeat(65),
            |request| request.account_token = String::new(),
            |request| request.account_token = "t".repeat(513),
            |request| request.client_rand_key = "k".repeat(1025),
            |request| request.account_uid = "seven".into(),
        ];

        for change in cases {
            let mut harness = Harness::new(&deps);
            let Packet::GetPlayerTokenReq(mut bad) = request("combo") else {
                unreachable!();
            };

            change(&mut bad);
            assert_eq!(
                harness.client(Packet::GetPlayerTokenReq(bad), ClientSeq(1)),
                None
            );

            assert!(!harness.has_pending());
            let retcode = refusal(&mut harness).await;
            assert_eq!(retcode, Retcode::FAIL);
        }
    }

    #[tokio::test]
    async fn zero_account_uid_is_refused() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let mut harness = Harness::new(&deps);
        let Packet::GetPlayerTokenReq(mut zero) = request("combo") else {
            unreachable!();
        };
        zero.account_uid = "0".into();
        assert_eq!(
            harness.client(Packet::GetPlayerTokenReq(zero), ClientSeq(1)),
            None
        );
        let retcode = refusal(&mut harness).await;
        assert_eq!(retcode, Retcode::FAIL);
    }

    #[tokio::test]
    async fn a_refused_session_stays_open_until_the_login_deadline() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let mut harness = Harness::new(&deps);
        let before = Instant::now();
        assert_eq!(harness.client(request(""), ClientSeq(1)), None);
        assert_eq!(refusal(&mut harness).await, Retcode::FAIL);

        let deadline = harness
            .routing
            .deadline()
            .expect("a refused session has a deadline");
        assert!(deadline >= before + deps.login_deadline);
        assert!(deadline <= Instant::now() + deps.login_deadline);
        assert_eq!(
            harness.routing.on_deadline(),
            Some(CloseReason::LoginUnfinished)
        );
    }

    #[tokio::test]
    async fn a_token_request_after_a_refusal_is_dropped() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let mut harness = Harness::new(&deps);
        assert_eq!(harness.client(request(""), ClientSeq(1)), None);
        let _ = harness.sent().await;
        assert_eq!(harness.client(request("combo"), ClientSeq(2)), None);
        assert!(harness.sent().await.is_empty());
    }

    /// Answers the first request on `route` with `reply` and hands back the context it carried.
    async fn answer_once<Q, R>(
        broker: &Broker,
        route: Route<Q, R>,
        reply: R,
    ) -> oneshot::Receiver<Context>
    where
        Q: Message + Send + 'static,
        R: Message + Send + Sync + 'static,
    {
        let mut service = broker.serve(&route, Delivery::Fanout).await.unwrap();
        let (seen, context) = oneshot::channel();
        tokio::spawn(async move {
            let request = service.next().await.unwrap();
            let _ = seen.send(request.context.clone());
            let _ = request.reply(&reply).await;
        });
        context
    }

    #[tokio::test]
    async fn the_token_check_and_the_login_go_out_on_one_trace() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let sdk = sdk_broker(&bus);
        let verified = VerifyTokenRsp {
            account: Some(AccountInfo { account_id: 7, ..AccountInfo::default() }),
            ..VerifyTokenRsp::default()
        };
        let checked = answer_once(&sdk, sdk.route(&sdk::TOKEN_VERIFY), verified).await;
        let _dbgate = dbgate(&bus, Retcode::SUCC).await;
        let _node = node_listing_a_game(&bus, 1).await;
        let node = broker(&bus, ServiceKind::Node, ServerId::new(9).unwrap());
        let refused = LoginBeginRsp {
            outcome: LoginOutcome::NO_GAME_SERVER,
            ..LoginBeginRsp::default()
        };
        let begun = answer_once(&node, node.route(&node::LOGIN_BEGIN), refused).await;
        let mut harness = Harness::new(&deps);

        assert_eq!(harness.client(request("combo"), ClientSeq(4)), None);
        assert_eq!(harness.step().await, None);
        assert_eq!(harness.step().await, None);
        assert_eq!(harness.client(login("combo"), ClientSeq(5)), None);
        assert_eq!(harness.step().await, None);

        let (checked, begun) = (checked.await.unwrap(), begun.await.unwrap());
        assert!(checked.trace.is_some());
        assert_eq!((begun.trace, begun.uid), (checked.trace, Some(Uid(UID))));
    }
}
