//! `PlayerLoginReq`: node's arbitration, the tunnel open batch and parking until it goes out.

use std::net::IpAddr;

use metrics::counter;
use open_shen_proto::Packet;
use open_shen_proto::game::{GetPlayerTokenRsp, PlayerLoginReq, PlayerLoginRsp};
use open_shen_transport::catalogue::node;
use open_shen_transport::proto::{
    LoginAbortNotify, LoginBeginReq, LoginBeginRsp, LoginOutcome, TransferTarget,
    TunnelSessionOpen, login_begin_req,
};
use open_shen_transport::tunnel::{OutFrame, OutboundBatch, SessionId, TunnelError, TunnelTx};
use open_shen_transport::{BrokerError, Context, OperatorKey, OperatorTokenKind, ServerId};
use open_shen_types::{ClientSeq, CloseReason, Retcode, Uid, UnixMillis};
use tokio::time::Instant;
use tracing::{debug, warn};

use crate::metrics::{LOGINS, TRANSFERS};
use crate::routing::refuse::Refusal;
use crate::routing::token::broker_failed;
use crate::routing::{
    CachedLogin, Grant, Phase, Routing, RoutingDeps, Step, forward, logged_in_uid, no_game, refuse,
    router, transfer,
};
use crate::session::Flush;
use crate::session::cipher::OutboundKey;
use crate::session::inbound::ClientHead;
use crate::session::outbound::Outbound;
use crate::session::table::SessionHandle;
use crate::throttle::Throttle;

/// Packets held between `PlayerLoginReq` and the open batch.
///
/// One more closes the session.
pub(crate) const MAX_PARKED: usize = 64;

impl Routing {
    pub(super) fn on_login_request(
        &mut self,
        mut request: Box<PlayerLoginReq>,
        client_seq: ClientSeq,
        out: &mut Outbound<'_>,
    ) -> Option<CloseReason> {
        match &self.phase {
            Phase::AwaitLogin => {}
            Phase::LoggingIn | Phase::Opening { transfer: None, .. } | Phase::Routed { .. } => {
                count_login("repeat_login");
                send_login_refusal(out, Retcode::REPEAT_LOGIN.into(), client_seq);
                return None;
            }
            _ => {
                debug!("PlayerLoginReq before a token or during a transfer, dropped");
                return None;
            }
        }

        let Some(issued) = self
            .issued
            .as_ref()
            .filter(|issued| issued.token == request.token && request.target_uid == 0)
        else {
            count_login("token_mismatch");
            send_login_refusal(out, Retcode::FAIL.into(), client_seq);
            return None;
        };

        overwrite_session_fields(&mut request, &issued.response, out.handle());
        if self.deps.zero_fresh_transfer_fields {
            zero_transfer_fields(&mut request);
        }

        let (deps, context) = (self.deps.clone(), self.context.clone());
        let uid = logged_in_uid(out.handle());
        let session = out.handle().id;
        let until = self.deadline.unwrap_or_else(Instant::now);
        self.pending = Some(Box::pin(async move {
            Step::LoginAnswered(begin_fresh_login(&deps, &context, uid, session, until).await)
        }));

        self.login = Some(CachedLogin { request, client_seq });
        self.phase = Phase::LoggingIn;

        None
    }

    pub(super) fn on_login_answered(
        &mut self,
        answer: Result<LoginBeginRsp, BrokerError>,
        out: &mut Outbound<'_>,
    ) -> Option<CloseReason> {
        if !matches!(self.phase, Phase::LoggingIn) {
            return None;
        }

        let answer = match answer {
            Ok(answer) => answer,
            Err(_) => {
                count_login("broker_error");
                return self.refuse_login(no_game::refusal(self.locale, UnixMillis::now()), out);
            }
        };

        let granted = grant(&answer);
        if granted.is_none() && answer.outcome == LoginOutcome::GRANTED {
            count_login("malformed_grant");
        } else {
            count_login(refuse::outcome_label(answer.outcome));
        }

        match granted {
            Some(grant) => {
                self.open_tunnel(grant, None, out.handle());
                None
            }
            None => {
                let refused = refuse::login_refusal(answer.outcome, self.locale, UnixMillis::now());
                self.refuse_login(refused, out)
            }
        }
    }

    pub(super) fn on_tunnel_ready(
        &mut self,
        ready: Result<TunnelTx, TunnelError>,
        out: &mut Outbound<'_>,
    ) -> Option<CloseReason> {
        let Phase::Opening { grant, transfer } = &self.phase else {
            return None;
        };
        let (grant, transfer) = (*grant, transfer.clone());

        let tunnel = match ready {
            Ok(tunnel) => tunnel,
            Err(error) => {
                warn!("tunnel to game {} failed: {error}", grant.game.get());
                out.handle().set_game(None);
                return match transfer {
                    None => {
                        count_login("tunnel_failed");
                        self.refuse_login(no_game::refusal(self.locale, UnixMillis::now()), out)
                    }
                    Some(_) => transfer::transfer_failed(),
                };
            }
        };

        let handle = out.handle();
        let batch = self.open_batch(handle, grant, transfer.as_ref());
        if let Err(error) = tunnel.send(batch) {
            warn!(
                "session open to game {} not sent: {error}",
                grant.game.get()
            );
            handle.set_game(None);
            return match transfer {
                None => Some(CloseReason::ServerShutdown),
                Some(_) => transfer::transfer_failed(),
            };
        }

        if transfer.is_some() {
            counter!(TRANSFERS, "outcome" => "routed").increment(1);
        }

        #[cfg(feature = "plugins")]
        if transfer.is_none() {
            self.login_unanswered = true;
        }

        self.phase = Phase::Routed { tunnel };
        self.deadline = None;

        None
    }

    /// The `SessionOpen` batch: the login, then every packet parked while it was pending.
    fn open_batch(
        &mut self,
        handle: &SessionHandle,
        grant: Grant,
        transfer: Option<&TransferTarget>,
    ) -> OutboundBatch {
        let Some(login) = &self.login else {
            unreachable!("Opening is reached only with a cached login");
        };

        let mut frames = Vec::with_capacity(1 + self.parked.len());
        match transfer {
            None => frames.push(OutFrame::encode(
                &Packet::PlayerLoginReq(login.request.clone()),
                login.client_seq,
            )),
            Some(target) => frames.push(transfer::replayed_login(&login.request, target)),
        }
        for (packet, head) in self.parked.drain(..) {
            frames.push(forward::out_frame(&packet, head));
        }

        let mut batch = OutboundBatch::default();
        let combo = self.issued.as_ref().map(|issued| issued.token.as_str());
        let open = session_open(handle, grant, transfer.cloned(), combo);
        batch.session_open(handle.id, &open, self.context.trace);
        batch.frames(handle.id, &frames);

        batch
    }

    pub(super) fn park(&mut self, packet: Packet, head: ClientHead) -> Option<CloseReason> {
        if self.parked.len() >= MAX_PARKED {
            warn!("over {MAX_PARKED} packets before the login went out, closing");
            return Some(CloseReason::LoginUnfinished);
        }

        self.parked.push((packet, head));

        None
    }

    /// Phase `Opening` on the granted game, so node's down notice for it reaches the session.
    pub(super) fn open_tunnel(
        &mut self,
        grant: Grant,
        transfer: Option<TransferTarget>,
        handle: &SessionHandle,
    ) {
        handle.set_game(Some(grant.game));

        let uid = logged_in_uid(handle);
        let fresh = transfer.is_none();
        let (deps, context) = (self.deps.clone(), self.context.clone());

        self.pending = Some(Box::pin(async move {
            let ready = deps.tunnel(grant.game).await;
            if let Err(error) = &ready {
                report_unreachable(&deps, &context, grant.game, error).await;
                if fresh {
                    abort_login(&deps, &context, uid, grant.epoch).await;
                }
            }

            Step::TunnelReady(ready)
        }));

        self.phase = Phase::Opening { grant, transfer };
    }

    /// Answers the login and gives the client a new deadline.
    ///
    /// Closed under its prompt, the client reconnects by itself and hangs on the loading screen.
    fn refuse_login(&mut self, refusal: Refusal, out: &mut Outbound<'_>) -> Option<CloseReason> {
        self.phase = Phase::AwaitLogin;
        self.deadline = Some(Instant::now() + self.deps.login_deadline);
        self.parked.clear();
        let client_seq = self
            .login
            .take()
            .map_or(ClientSeq::NONE, |login| login.client_seq);
        send_login_refusal(out, refusal, client_seq);

        None
    }
}

/// The session's issued fields win over whatever the client put in its login.
fn overwrite_session_fields(
    request: &mut PlayerLoginReq,
    issued: &GetPlayerTokenRsp,
    handle: &SessionHandle,
) {
    request.account_uid.clone_from(&issued.account_uid);
    request.gm_uid = issued.gm_uid;
    request.account_type = issued.account_type;
    request.channel_id = issued.channel_id;
    request.sub_channel_id = issued.sub_channel_id;
    request.is_guest = issued.is_guest;
    request.tag = issued.tag;
    request.country_code.clone_from(&issued.country_code);
    request.reg_platform = issued.reg_platform;
    request.birthday.clone_from(&issued.birthday);
    // KCP takes only the player connect data, never the editor's.
    request.is_editor = false;
    request.client_token = handle.kcp_token.get().map_or(0, |token| token.get());
    request.client_port = u32::from(handle.peer().port());
}

/// Zeroes the home target, since the game reads `target_home_owner_uid` on fresh logins too.
fn zero_transfer_fields(request: &mut PlayerLoginReq) {
    request.is_transfer = false;
    request.target_home_owner_uid = 0;
    request.target_home_param = 0;
}

pub(super) fn grant(answer: &LoginBeginRsp) -> Option<Grant> {
    if answer.retcode != 0 || answer.outcome != LoginOutcome::GRANTED {
        return None;
    }
    let game = ServerId::new(answer.game_server_id)?;

    Some(Grant { game, epoch: answer.login_epoch })
}

fn send_login_refusal(out: &mut Outbound<'_>, refusal: Refusal, client_seq: ClientSeq) {
    let response = Packet::PlayerLoginRsp(Box::new(PlayerLoginRsp {
        retcode: refusal.retcode.0,
        stop_server_info: refusal.stop_server,
        ..PlayerLoginRsp::default()
    }));
    if let Err(error) = out.send(&response, client_seq, Flush::Now, OutboundKey::Current) {
        debug!("login refusal not sent: {error}");
    }
}

fn count_login(outcome: &'static str) {
    counter!(LOGINS, "outcome" => outcome).increment(1);
}

/// Asks node to begin the login.
///
/// A `GRANTED` that `grant` cannot use is aborted at node before it returns.
pub(super) async fn begin_login(
    deps: &RoutingDeps,
    context: &Context,
    uid: Uid,
    session: SessionId,
    intent: login_begin_req::Intent,
) -> Result<LoginBeginRsp, BrokerError> {
    static FAILED: Throttle = Throttle::new();
    let request = LoginBeginReq {
        uid: uid.0,
        session_id: session.get(),
        intent: Some(intent),
        ..LoginBeginReq::default()
    };

    let route = deps.broker.route(&node::LOGIN_BEGIN);
    let answer = deps
        .broker
        .request(&route, &request, context)
        .await
        .inspect_err(|error| broker_failed(&FAILED, error))?;

    if answer.outcome == LoginOutcome::GRANTED && grant(&answer).is_none() {
        warn!(
            "node granted {uid} game {} with retcode {}, aborted",
            answer.game_server_id, answer.retcode
        );
        abort_login(deps, context, uid, answer.login_epoch).await;
    }

    Ok(answer)
}

/// Node's answer, asked again while no game has registered yet (a restart) until `until`.
async fn begin_fresh_login(
    deps: &RoutingDeps,
    context: &Context,
    uid: Uid,
    session: SessionId,
    until: Instant,
) -> Result<LoginBeginRsp, BrokerError> {
    loop {
        let intent = login_begin_req::Intent::Fresh(true);
        let answer = begin_login(deps, context, uid, session, intent).await?;
        let no_game = matches!(
            answer.outcome,
            LoginOutcome::NO_GAME_SERVER | LoginOutcome::NODE_RECOVERING
        );
        if !no_game || Instant::now() + no_game::RETRY_INTERVAL >= until {
            return Ok(answer);
        }

        tokio::time::sleep(no_game::RETRY_INTERVAL).await;
    }
}

pub(super) async fn abort_login(deps: &RoutingDeps, context: &Context, uid: Uid, epoch: u64) {
    static FAILED: Throttle = Throttle::new();
    let abort = LoginAbortNotify {
        uid: uid.0,
        login_epoch: epoch,
        ..LoginAbortNotify::default()
    };

    let route = deps.broker.topic(&node::LOGIN_ABORT);

    if let Err(error) = deps.broker.publish(&route, &abort, context).await {
        broker_failed(&FAILED, &error);
    }
}

/// `tunnel.open` met no game: node probes whichever incarnation it has registered (0).
async fn report_unreachable(
    deps: &RoutingDeps,
    context: &Context,
    game: ServerId,
    error: &TunnelError,
) {
    if let TunnelError::Negotiate(BrokerError::NoResponders { .. }) = error {
        router::report_unreachable(&deps.broker, context, game, 0).await;
    }
}

/// `combo` is the token the session logged in with; only its hash goes to the game.
pub(super) fn session_open(
    handle: &SessionHandle,
    grant: Grant,
    transfer: Option<TransferTarget>,
    combo: Option<&str>,
) -> TunnelSessionOpen {
    let account = handle.account.get().copied();
    let operator_key = match (account, combo) {
        (Some(account), Some(combo)) => {
            let key = OperatorKey::from_token(account, OperatorTokenKind::Combo, combo);
            key.key().to_vec()
        }
        _ => Vec::new(),
    };

    TunnelSessionOpen {
        uid: logged_in_uid(handle).0,
        account_id: account.map_or(0, |account| account.0),
        login_epoch: grant.epoch,
        client_ip: client_ip(handle.peer().ip()),
        transfer,
        client_version: handle.client_version.get().cloned().unwrap_or_default(),
        protocol_version: handle
            .version
            .get()
            .map_or_else(String::new, |version| version.name().to_owned()),
        operator_key,
        ..TunnelSessionOpen::default()
    }
}

fn client_ip(address: IpAddr) -> Vec<u8> {
    match address {
        IpAddr::V4(v4) => v4.octets().to_vec(),
        IpAddr::V6(v6) => v6.octets().to_vec(),
    }
}

#[cfg(test)]
mod tests {
    use std::net::SocketAddr;
    use std::sync::{Arc, Mutex};

    use open_shen_kcp::Conv;
    use open_shen_proto::game::PlayerLoginRsp;
    use open_shen_proto::{MessageKind, Version};
    use open_shen_transport::catalogue::node;
    use open_shen_transport::proto::{LoginOutcome, ServerUnreachableNotify};
    use open_shen_transport::tunnel::{Tunnel, TunnelEvent, TunnelListener};
    use open_shen_transport::{
        Delivery, InProcessBus, Incoming, QueueGroup, ServiceKind, Subscription,
    };
    use open_shen_types::{AccountId, Retcode, UnixMillis};
    use tokio::sync::mpsc;
    use tokio::task::JoinHandle;

    use super::*;
    use crate::metrics::testing::Counters;
    use crate::routing::Phase;
    use crate::routing::testing::{
        GAME, Harness, KCP_TOKEN, UID, after_token, answer, broker, deps, game_listener, login,
        next_event,
    };
    use crate::session::table::SessionTable;
    use crate::session::{DriverCmd, SessionInput};

    const EPOCH: u64 = 77;

    type Requests = Arc<Mutex<Vec<LoginBeginReq>>>;

    async fn node(bus: &InProcessBus, outcome: LoginOutcome) -> (Requests, JoinHandle<()>) {
        node_answering(bus, move |_| outcome).await
    }

    async fn node_answering(
        bus: &InProcessBus,
        outcome: impl Fn(usize) -> LoginOutcome + Send + 'static,
    ) -> (Requests, JoinHandle<()>) {
        let node = broker(bus, ServiceKind::Node, ServerId::new(9).unwrap());
        let requests = Requests::default();
        let seen = requests.clone();
        let route = node.route(&node::LOGIN_BEGIN);
        let task = answer(&node, route, move |request: LoginBeginReq| {
            let mut seen = seen.lock().unwrap();
            seen.push(request);
            let outcome = outcome(seen.len());
            let granted = outcome == LoginOutcome::GRANTED;
            LoginBeginRsp {
                outcome,
                game_server_id: if granted { GAME.get() } else { 0 },
                login_epoch: if granted { EPOCH } else { 0 },
                ..LoginBeginRsp::default()
            }
        })
        .await;
        (requests, task)
    }

    async fn node_topic<M: open_shen_proto::Message + Send + 'static>(
        bus: &InProcessBus,
        topic: &open_shen_transport::Topic<M>,
    ) -> Subscription<M> {
        let node = broker(bus, ServiceKind::Node, ServerId::new(9).unwrap());
        let route = node.topic(topic);
        let delivery = Delivery::Queue(QueueGroup::service(ServiceKind::Node));
        node.subscribe(&route, delivery).await.unwrap()
    }

    async fn next_message<M>(subscription: &mut Subscription<M>) -> Incoming<M>
    where
        M: open_shen_proto::Message,
    {
        let wait = std::time::Duration::from_secs(5);
        tokio::time::timeout(wait, subscription.next())
            .await
            .expect("a message within 5 s")
            .expect("the subscription is open")
    }

    fn ping() -> Packet {
        Packet::PingReq(Box::default())
    }

    fn login_retcode(packets: Vec<(Packet, ClientSeq)>) -> (Retcode, ClientSeq) {
        let [(Packet::PlayerLoginRsp(response), client_seq)] = &packets[..] else {
            panic!("expected one PlayerLoginRsp, got {packets:?}");
        };
        let PlayerLoginRsp { retcode, stop_server_info, .. } = &**response;
        let retcode = Retcode(*retcode);
        assert_eq!(stop_server_info.is_some(), retcode == Retcode::STOP_SERVER);
        (retcode, *client_seq)
    }

    /// Runs a granted login through node and the tunnel, returning the game's end.
    async fn routed(harness: &mut Harness, listener: &mut TunnelListener) -> Tunnel {
        assert_eq!(harness.client(login("combo"), ClientSeq(3)), None);
        assert_eq!(harness.step().await, None);
        assert_eq!(harness.step().await, None);
        listener.accept().await.unwrap()
    }

    #[tokio::test]
    async fn granted_login_opens_the_session_then_forwards_the_login() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let (_requests, _node) = node(&bus, LoginOutcome::GRANTED).await;
        let mut listener = game_listener(&bus, GAME).await;
        let mut harness = Harness::new(&deps);
        after_token(&mut harness);

        let mut game = routed(&mut harness, &mut listener).await;
        assert!(matches!(
            next_event(&mut game).await,
            TunnelEvent::Opened { .. }
        ));

        let TunnelEvent::Frame { session, kind, client_seq, body, .. } =
            next_event(&mut game).await
        else {
            panic!("expected the login frame");
        };
        assert_eq!(session, harness.handle().id);
        assert_eq!(
            (kind, client_seq),
            (MessageKind::PlayerLoginReq, ClientSeq(3))
        );

        let Packet::PlayerLoginReq(forwarded) = Packet::decode_base(kind, &body).unwrap() else {
            unreachable!();
        };
        assert_eq!(forwarded.token, "combo");

        assert_eq!(harness.handle().game(), Some(GAME));
        assert!(matches!(harness.routing.phase, Phase::Routed { .. }));
        assert_eq!(harness.routing.deadline(), None);
    }

    #[tokio::test]
    async fn session_open_carries_uid_account_epoch_and_ip() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let (requests, _node) = node(&bus, LoginOutcome::GRANTED).await;
        let mut listener = game_listener(&bus, GAME).await;
        let mut harness = Harness::new(&deps);
        after_token(&mut harness);

        let mut game = routed(&mut harness, &mut listener).await;
        let TunnelEvent::Opened { open, .. } = next_event(&mut game).await else {
            panic!("expected Opened");
        };

        assert_eq!(
            (open.uid, open.account_id, open.login_epoch),
            (UID, 7, EPOCH)
        );
        assert_eq!(open.client_ip, [10, 1, 2, 3]);
        assert_eq!(open.transfer, None);
        assert!(open.client_version.is_empty());

        let requests = requests.lock().unwrap();
        let [request] = &requests[..] else {
            panic!("expected one login.begin");
        };
        assert_eq!(
            (request.uid, request.session_id),
            (UID, harness.handle().id.get())
        );
        assert_eq!(request.intent, Some(login_begin_req::Intent::Fresh(true)));
    }

    #[tokio::test]
    async fn session_open_carries_the_tickets_client_version() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let (_requests, _node) = node(&bus, LoginOutcome::GRANTED).await;
        let mut listener = game_listener(&bus, GAME).await;
        let mut harness = Harness::new(&deps);
        after_token(&mut harness);
        harness
            .handle()
            .client_version
            .set("OSRELWin7.2.0".into())
            .unwrap();
        let mut game = routed(&mut harness, &mut listener).await;
        let TunnelEvent::Opened { open, .. } = next_event(&mut game).await else {
            panic!("expected Opened");
        };
        assert_eq!(open.client_version, "OSRELWin7.2.0");
    }

    #[tokio::test]
    async fn session_open_carries_the_sessions_protocol_version() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let (_requests, _node) = node(&bus, LoginOutcome::GRANTED).await;
        let mut listener = game_listener(&bus, GAME).await;
        let mut harness = Harness::new(&deps);
        after_token(&mut harness);
        let mut game = routed(&mut harness, &mut listener).await;
        let TunnelEvent::Opened { open, .. } = next_event(&mut game).await else {
            panic!("expected Opened");
        };
        assert_eq!(open.protocol_version, Version::V72.name());
    }

    #[test]
    fn session_open_leaves_an_undetected_protocol_version_empty() {
        let table = Arc::new(SessionTable::default());
        let (inbox, _receiver) = mpsc::channel(1);
        let peer = SocketAddr::from(([127, 0, 0, 1], 5000));
        let handle = table.insert(Conv::new(5).unwrap(), peer, inbox);
        handle.uid.set(Uid(UID)).unwrap();

        let grant = Grant { game: GAME, epoch: EPOCH };
        let open = session_open(&handle, grant, None, None);

        assert!(open.protocol_version.is_empty());
    }

    #[test]
    fn session_open_carries_the_hash_of_the_combo_token_and_never_the_token() {
        let table = Arc::new(SessionTable::default());
        let (inbox, _receiver) = mpsc::channel(1);
        let peer = SocketAddr::from(([127, 0, 0, 1], 5000));
        let handle = table.insert(Conv::new(5).unwrap(), peer, inbox);
        handle.uid.set(Uid(UID)).unwrap();
        handle.account.set(AccountId(7)).unwrap();
        let grant = Grant { game: GAME, epoch: EPOCH };
        let combo = "Abc123Abc123Abc123Abc123Abc123Ab";

        let open = session_open(&handle, grant, None, Some(combo));
        let expected = OperatorKey::from_token(AccountId(7), OperatorTokenKind::Combo, combo);
        assert_eq!(open.operator_key, expected.key());
        assert!(!format!("{open:?}").contains(combo));
        assert!(
            session_open(&handle, grant, None, None)
                .operator_key
                .is_empty()
        );
    }

    #[tokio::test]
    async fn session_open_carries_the_current_peer_address() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let (_requests, _node) = node(&bus, LoginOutcome::GRANTED).await;
        let mut listener = game_listener(&bus, GAME).await;
        let mut harness = Harness::new(&deps);
        after_token(&mut harness);
        let moved = SocketAddr::from(([0x2001, 0xdb8, 0, 0, 0, 0, 0, 1], 6000));
        harness.handle().set_peer(moved);
        let mut game = routed(&mut harness, &mut listener).await;
        let TunnelEvent::Opened { open, .. } = next_event(&mut game).await else {
            panic!("expected Opened");
        };
        let expected: [u8; 16] = [0x20, 0x01, 0x0d, 0xb8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1];
        assert_eq!(open.client_ip, expected);
    }

    #[tokio::test]
    async fn packets_after_the_login_are_parked_and_sent_after_it() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let (_requests, _node) = node(&bus, LoginOutcome::GRANTED).await;
        let mut listener = game_listener(&bus, GAME).await;
        let mut harness = Harness::new(&deps);
        after_token(&mut harness);
        assert_eq!(harness.client(login("combo"), ClientSeq(3)), None);
        assert_eq!(harness.client(ping(), ClientSeq(4)), None);
        assert_eq!(harness.step().await, None);
        assert_eq!(harness.client(ping(), ClientSeq(5)), None);
        assert_eq!(harness.step().await, None);
        let mut game = listener.accept().await.unwrap();
        assert!(matches!(
            next_event(&mut game).await,
            TunnelEvent::Opened { .. }
        ));
        let mut seqs = Vec::new();
        for _ in 0..3 {
            let TunnelEvent::Frame { client_seq, .. } = next_event(&mut game).await else {
                panic!("expected a frame");
            };
            seqs.push(client_seq.0);
        }
        assert_eq!(seqs, [3, 4, 5]);
    }

    #[tokio::test]
    async fn the_session_open_carries_the_sessions_trace() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let (_requests, _node) = node(&bus, LoginOutcome::GRANTED).await;
        let mut listener = game_listener(&bus, GAME).await;
        let mut harness = Harness::new(&deps);
        after_token(&mut harness);

        let mut game = routed(&mut harness, &mut listener).await;
        let TunnelEvent::Opened { trace, .. } = next_event(&mut game).await else {
            panic!("expected the session open");
        };
        assert!(trace.is_some());
        assert_eq!(trace, harness.routing.context().trace);
    }

    #[tokio::test]
    async fn parked_and_routed_packets_carry_their_sent_ms() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let (_requests, _node) = node(&bus, LoginOutcome::GRANTED).await;
        let mut listener = game_listener(&bus, GAME).await;
        let mut harness = Harness::new(&deps);
        after_token(&mut harness);
        let head = |seq, sent_ms| ClientHead {
            seq: ClientSeq(seq),
            sent_ms: Some(UnixMillis(sent_ms)),
            rtt_ms: None,
        };

        assert_eq!(harness.client(login("combo"), ClientSeq(3)), None);
        assert_eq!(harness.client_with(ping(), head(4, 1_000)), None);
        assert_eq!(harness.step().await, None);
        assert_eq!(harness.step().await, None);
        let mut game = listener.accept().await.unwrap();
        assert_eq!(harness.client_with(ping(), head(5, 2_000)), None);

        assert!(matches!(
            next_event(&mut game).await,
            TunnelEvent::Opened { .. }
        ));
        let mut stamps = Vec::new();
        for _ in 0..3 {
            let TunnelEvent::Frame { sent_ms, .. } = next_event(&mut game).await else {
                panic!("expected a frame");
            };
            stamps.push(sent_ms.map(|sent_ms| sent_ms.0));
        }
        assert_eq!(stamps, [None, Some(1_000), Some(2_000)]);
    }

    #[tokio::test(start_paused = true)]
    async fn packets_before_the_login_are_dropped() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let (_requests, _node) = node(&bus, LoginOutcome::GRANTED).await;
        let mut listener = game_listener(&bus, GAME).await;
        let mut harness = Harness::new(&deps);
        after_token(&mut harness);
        assert_eq!(harness.client(ping(), ClientSeq(2)), None);
        assert!(!harness.has_pending());
        let mut game = routed(&mut harness, &mut listener).await;
        assert!(matches!(
            next_event(&mut game).await,
            TunnelEvent::Opened { .. }
        ));
        let TunnelEvent::Frame { kind, .. } = next_event(&mut game).await else {
            panic!("expected the login frame");
        };
        assert_eq!(kind, MessageKind::PlayerLoginReq);
        let ping_reached =
            tokio::time::timeout(std::time::Duration::from_secs(1), game.rx.recv()).await;
        assert!(ping_reached.is_err());
    }

    #[tokio::test]
    async fn parking_over_the_limit_closes_the_session() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let mut harness = Harness::new(&deps);
        after_token(&mut harness);
        assert_eq!(harness.client(login("combo"), ClientSeq(3)), None);
        for seq in 0..MAX_PARKED {
            assert_eq!(harness.client(ping(), ClientSeq(seq as u32)), None);
        }
        let closed = harness.client(ping(), ClientSeq(99));
        assert_eq!(closed, Some(CloseReason::LoginUnfinished));
    }

    #[tokio::test(start_paused = true)]
    async fn node_recovering_past_the_deadline_gets_the_stop_dialog_and_waits_for_a_retry() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let (requests, _node) = node(&bus, LoginOutcome::NODE_RECOVERING).await;
        let mut harness = Harness::new(&deps);
        after_token(&mut harness);
        let deadline = harness.routing.deadline().unwrap();
        assert_eq!(harness.client(login("combo"), ClientSeq(3)), None);
        let step = harness.routing.next_step().await;
        assert!(Instant::now() < deadline);
        assert!(Instant::now() + 2 * no_game::RETRY_INTERVAL >= deadline);
        assert_eq!(harness.step_with(step), None);
        assert_eq!(
            login_retcode(harness.packets().await),
            (Retcode::STOP_SERVER, ClientSeq(3))
        );
        assert!(matches!(harness.routing.phase, Phase::AwaitLogin));
        let renewed = harness.routing.deadline().unwrap();
        assert_eq!(renewed, Instant::now() + deps.login_deadline);
        let asked = requests.lock().unwrap().len();
        assert_eq!(harness.client(login("combo"), ClientSeq(6)), None);
        assert!(harness.has_pending());
        let step = harness.routing.next_step().await;
        assert_eq!(harness.step_with(step), None);
        assert!(requests.lock().unwrap().len() > asked);
    }

    #[tokio::test]
    async fn held_uid_answers_wait_other_login() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let (_requests, _node) = node(&bus, LoginOutcome::HELD).await;
        let mut harness = Harness::new(&deps);
        after_token(&mut harness);
        assert_eq!(harness.client(login("combo"), ClientSeq(3)), None);
        assert_eq!(harness.step().await, None);
        let (retcode, _) = login_retcode(harness.packets().await);
        assert_eq!(retcode, Retcode::WAIT_OTHER_LOGIN);
    }

    #[tokio::test]
    async fn an_unreachable_node_gets_the_stop_dialog() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let mut harness = Harness::new(&deps);
        after_token(&mut harness);
        assert_eq!(harness.client(login("combo"), ClientSeq(3)), None);
        assert_eq!(harness.step().await, None);
        let (retcode, _) = login_retcode(harness.packets().await);
        assert_eq!(retcode, Retcode::STOP_SERVER);
    }

    #[tokio::test(start_paused = true)]
    async fn a_login_before_any_game_registers_is_asked_again_until_one_does() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let outcome = |asked| match asked {
            1 => LoginOutcome::NODE_RECOVERING,
            2 => LoginOutcome::NO_GAME_SERVER,
            _ => LoginOutcome::GRANTED,
        };
        let (requests, _node) = node_answering(&bus, outcome).await;
        let mut harness = Harness::new(&deps);
        after_token(&mut harness);

        let asked = Instant::now();
        assert_eq!(harness.client(login("combo"), ClientSeq(3)), None);
        let Step::LoginAnswered(Ok(answer)) = harness.routing.next_step().await else {
            panic!("expected node's answer");
        };

        assert_eq!(answer.outcome, LoginOutcome::GRANTED);
        assert_eq!(requests.lock().unwrap().len(), 3);
        assert!(asked.elapsed() >= 2 * no_game::RETRY_INTERVAL);
    }

    #[tokio::test]
    async fn login_with_another_token_is_refused_with_fail() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let mut harness = Harness::new(&deps);
        after_token(&mut harness);
        assert_eq!(harness.client(login("stolen"), ClientSeq(3)), None);
        assert!(!harness.has_pending());
        assert_eq!(
            login_retcode(harness.packets().await),
            (Retcode::FAIL, ClientSeq(3))
        );
        let Packet::PlayerLoginReq(mut replayed) = login("combo") else {
            unreachable!();
        };
        replayed.target_uid = 20_002;
        assert_eq!(
            harness.client(Packet::PlayerLoginReq(replayed), ClientSeq(4)),
            None
        );
        assert!(!harness.has_pending());
        assert_eq!(
            login_retcode(harness.packets().await),
            (Retcode::FAIL, ClientSeq(4))
        );
    }

    #[tokio::test]
    async fn second_login_request_in_flight_is_refused_with_repeat_login() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let mut harness = Harness::new(&deps);
        after_token(&mut harness);
        assert_eq!(harness.client(login("combo"), ClientSeq(3)), None);
        assert_eq!(harness.client(login("combo"), ClientSeq(4)), None);
        let (retcode, client_seq) = login_retcode(harness.packets().await);
        assert_eq!((retcode, client_seq), (Retcode::REPEAT_LOGIN, ClientSeq(4)));
    }

    #[tokio::test]
    async fn failed_tunnel_aborts_the_login_at_node() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let (_requests, _node) = node(&bus, LoginOutcome::GRANTED).await;
        let mut aborts = node_topic(&bus, &node::LOGIN_ABORT).await;
        let mut unreachable = node_topic(&bus, &node::SERVER_UNREACHABLE).await;
        let mut harness = Harness::new(&deps);
        after_token(&mut harness);

        assert_eq!(harness.client(login("combo"), ClientSeq(3)), None);
        assert_eq!(harness.step().await, None);
        assert_eq!(harness.step().await, None);

        assert_eq!(
            login_retcode(harness.packets().await),
            (Retcode::STOP_SERVER, ClientSeq(3))
        );
        assert!(matches!(harness.routing.phase, Phase::AwaitLogin));

        let aborted = next_message(&mut aborts).await;
        let abort = aborted.message;
        assert_eq!((abort.uid, abort.login_epoch), (UID, EPOCH));

        let reported = next_message(&mut unreachable).await;
        let report: ServerUnreachableNotify = reported.message;
        let game = ServiceKind::Game as u32;
        assert_eq!(
            (report.kind, report.server_id, report.incarnation),
            (game, GAME.get(), 0)
        );

        assert!(aborted.context.trace.is_some());
        assert_eq!(reported.context.trace, aborted.context.trace);
        assert_eq!(harness.handle().game(), None);
    }

    #[tokio::test]
    async fn client_leaving_while_opening_sends_login_abort() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let (_requests, _node) = node(&bus, LoginOutcome::GRANTED).await;
        let mut aborts = node_topic(&bus, &node::LOGIN_ABORT).await;
        let mut harness = Harness::new(&deps);
        after_token(&mut harness);
        assert_eq!(harness.client(login("combo"), ClientSeq(3)), None);
        assert_eq!(harness.step().await, None);
        assert!(matches!(harness.routing.phase, Phase::Opening { .. }));
        let handle = harness.core.handle.clone();
        harness
            .routing
            .on_closed(&handle, CloseReason::ClientClose)
            .await;
        let abort = next_message(&mut aborts).await.message;
        assert_eq!((abort.uid, abort.login_epoch), (UID, EPOCH));
    }

    #[tokio::test]
    async fn client_leaving_while_logging_in_aborts_the_late_grant() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let (_requests, _node) = node(&bus, LoginOutcome::GRANTED).await;
        let mut aborts = node_topic(&bus, &node::LOGIN_ABORT).await;
        let mut harness = Harness::new(&deps);
        after_token(&mut harness);
        assert_eq!(harness.client(login("combo"), ClientSeq(3)), None);
        assert!(matches!(harness.routing.phase, Phase::LoggingIn));

        let handle = harness.core.handle.clone();
        harness
            .routing
            .on_closed(&handle, CloseReason::ClientClose)
            .await;

        let abort = next_message(&mut aborts).await.message;
        assert_eq!((abort.uid, abort.login_epoch), (UID, EPOCH));
    }

    #[tokio::test(start_paused = true)]
    async fn a_close_while_logging_in_waits_for_no_answer_and_aborts_the_grant_after() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let node = broker(&bus, ServiceKind::Node, ServerId::new(9).unwrap());
        let delivery = Delivery::Queue(QueueGroup::service(ServiceKind::Node));
        let begins = node.serve(&node.route(&node::LOGIN_BEGIN), delivery).await;
        let mut begins = begins.unwrap();
        let mut aborts = node_topic(&bus, &node::LOGIN_ABORT).await;
        let mut harness = Harness::new(&deps);
        after_token(&mut harness);
        assert_eq!(harness.client(login("combo"), ClientSeq(3)), None);

        let handle = harness.core.handle.clone();
        let closed = harness.routing.on_closed(&handle, CloseReason::ClientClose);
        let quick = std::time::Duration::from_millis(10);
        tokio::time::timeout(quick, closed)
            .await
            .expect("on_closed waited for node's answer");

        let (_, _, _, responder) = begins.next().await.unwrap().into_parts();
        let granted = LoginBeginRsp {
            outcome: LoginOutcome::GRANTED,
            game_server_id: GAME.get(),
            login_epoch: EPOCH,
            ..LoginBeginRsp::default()
        };
        responder.reply(&granted).await.unwrap();
        let abort = next_message(&mut aborts).await.message;
        assert_eq!((abort.uid, abort.login_epoch), (UID, EPOCH));
    }

    #[tokio::test]
    async fn an_account_ban_while_opening_aborts_the_grant_at_node() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let (_requests, _node) = node(&bus, LoginOutcome::GRANTED).await;
        let mut aborts = node_topic(&bus, &node::LOGIN_ABORT).await;
        let mut harness = Harness::new(&deps);
        after_token(&mut harness);
        assert_eq!(harness.client(login("combo"), ClientSeq(3)), None);
        assert_eq!(harness.step().await, None);
        assert!(matches!(harness.routing.phase, Phase::Opening { .. }));
        let (inbox, mut commands, task) = harness.spawn();
        inbox.send(SessionInput::AccountKick).await.unwrap();
        let wait = std::time::Duration::from_secs(5);
        tokio::time::timeout(wait, task).await.unwrap().unwrap();
        let abort = next_message(&mut aborts).await.message;
        assert_eq!((abort.uid, abort.login_epoch), (UID, EPOCH));
        let closes = std::iter::from_fn(|| commands.try_recv().ok());
        let reasons: Vec<_> = closes
            .filter_map(|command| match command {
                DriverCmd::Close { reason, .. } => Some(reason),
                _ => None,
            })
            .collect();
        assert_eq!(reasons, [CloseReason::ServerKick]);
    }

    #[tokio::test(start_paused = true)]
    async fn login_deadline_closes_with_login_unfinished() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let mut harness = Harness::new(&deps);
        assert_eq!(harness.routing.deadline(), None);
        after_token(&mut harness);
        let (_inbox, mut commands, task) = harness.spawn();
        tokio::time::advance(std::time::Duration::from_secs(29)).await;
        assert!(!task.is_finished());
        task.await.unwrap();
        let Ok(DriverCmd::Close { reason, .. }) = commands.try_recv() else {
            panic!("no close at the login deadline");
        };
        assert_eq!(reason, CloseReason::LoginUnfinished);
    }

    #[tokio::test]
    async fn a_malformed_grant_is_refused_and_aborted_at_node() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);

        let node = broker(&bus, ServiceKind::Node, ServerId::new(9).unwrap());
        let route = node.route(&node::LOGIN_BEGIN);
        let _node = answer(&node, route, |_: LoginBeginReq| LoginBeginRsp {
            outcome: LoginOutcome::GRANTED,
            login_epoch: EPOCH,
            ..LoginBeginRsp::default()
        })
        .await;

        let mut aborts = node_topic(&bus, &node::LOGIN_ABORT).await;
        let mut harness = Harness::new(&deps);
        after_token(&mut harness);

        assert_eq!(harness.client(login("combo"), ClientSeq(3)), None);
        let step = harness.routing.next_step().await;
        let counters = Counters::default();
        let closed = metrics::with_local_recorder(&counters, || harness.step_with(step));
        assert_eq!(closed, None);

        assert_eq!(
            login_retcode(harness.packets().await),
            (Retcode::FAIL, ClientSeq(3))
        );

        let abort = next_message(&mut aborts).await.message;
        assert_eq!((abort.uid, abort.login_epoch), (UID, EPOCH));
        assert_eq!(counters.get(LOGINS, &[("outcome", "granted")]), 0);
        assert_eq!(counters.get(LOGINS, &[("outcome", "malformed_grant")]), 1);
    }

    #[tokio::test]
    async fn a_granted_login_points_the_session_at_its_game_while_opening() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let (_requests, _node) = node(&bus, LoginOutcome::GRANTED).await;
        let mut harness = Harness::new(&deps);
        after_token(&mut harness);
        assert_eq!(harness.client(login("combo"), ClientSeq(3)), None);
        assert_eq!(harness.step().await, None);
        assert!(matches!(harness.routing.phase, Phase::Opening { .. }));
        assert_eq!(harness.handle().game(), Some(GAME));
    }

    #[tokio::test]
    async fn a_failed_open_batch_points_the_session_back_at_no_game() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let (_requests, _node) = node(&bus, LoginOutcome::GRANTED).await;
        let _listener = game_listener(&bus, GAME).await;
        let mut harness = Harness::new(&deps);
        after_token(&mut harness);
        assert_eq!(harness.client(login("combo"), ClientSeq(3)), None);
        assert_eq!(harness.step().await, None);
        let step = harness.routing.next_step().await;
        let Step::TunnelReady(Ok(tunnel)) = &step else {
            panic!("expected the tunnel");
        };
        tunnel.close();
        assert_eq!(harness.step_with(step), Some(CloseReason::ServerShutdown));
        assert_eq!(harness.handle().game(), None);
    }

    #[tokio::test]
    async fn fresh_login_carries_the_gates_gm_uid_and_account_uid() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let (_requests, _node) = node(&bus, LoginOutcome::GRANTED).await;
        let mut listener = game_listener(&bus, GAME).await;
        let mut harness = Harness::new(&deps);
        after_token(&mut harness);

        let Packet::PlayerLoginReq(mut forged) = login("combo") else {
            unreachable!();
        };
        forged.gm_uid = 1;
        forged.account_uid = "8".into();

        assert_eq!(
            harness.client(Packet::PlayerLoginReq(forged), ClientSeq(3)),
            None
        );
        assert_eq!(harness.step().await, None);
        assert_eq!(harness.step().await, None);

        let mut game = listener.accept().await.unwrap();
        let _opened = next_event(&mut game).await;
        let TunnelEvent::Frame { kind, body, .. } = next_event(&mut game).await else {
            panic!("expected the login frame");
        };

        let Packet::PlayerLoginReq(forwarded) = Packet::decode_base(kind, &body).unwrap() else {
            unreachable!();
        };
        assert_eq!((forwarded.gm_uid, forwarded.account_uid.as_str()), (0, "7"));

        let cached = &harness.routing.login.as_ref().unwrap().request;
        assert_eq!((cached.gm_uid, cached.account_uid.as_str()), (0, "7"));
    }

    #[tokio::test]
    async fn fresh_login_carries_the_session_fields_the_gate_holds() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let mut harness = Harness::new(&deps);
        after_token(&mut harness);

        let issued = GetPlayerTokenRsp {
            account_uid: "7".into(),
            gm_uid: 2,
            account_type: 3,
            channel_id: 4,
            sub_channel_id: 5,
            is_guest: true,
            tag: 6,
            country_code: "US".into(),
            reg_platform: 7,
            birthday: "2000-01-01".into(),
            ..GetPlayerTokenRsp::default()
        };
        *harness.routing.issued.as_mut().unwrap().response = issued;

        let forged = PlayerLoginReq {
            token: "combo".into(),
            account_uid: "8".into(),
            gm_uid: 9,
            account_type: 9,
            channel_id: 9,
            sub_channel_id: 9,
            is_guest: false,
            tag: 9,
            country_code: "XX".into(),
            reg_platform: 9,
            birthday: "1999-09-09".into(),
            is_editor: true,
            client_token: 9,
            client_port: 9,
            ..PlayerLoginReq::default()
        };
        let packet = Packet::PlayerLoginReq(Box::new(forged));

        assert_eq!(harness.client(packet, ClientSeq(3)), None);

        let cached = &harness.routing.login.as_ref().unwrap().request;
        let expected = PlayerLoginReq {
            token: "combo".into(),
            account_uid: "7".into(),
            gm_uid: 2,
            account_type: 3,
            channel_id: 4,
            sub_channel_id: 5,
            is_guest: true,
            tag: 6,
            country_code: "US".into(),
            reg_platform: 7,
            birthday: "2000-01-01".into(),
            is_editor: false,
            client_token: KCP_TOKEN.get(),
            client_port: 5000,
            ..PlayerLoginReq::default()
        };
        assert_eq!(**cached, expected);
    }

    /// The login the gate caches for a client that set every transfer field itself.
    fn cached_forged_login(deps: &Arc<RoutingDeps>) -> Box<PlayerLoginReq> {
        let mut harness = Harness::new(deps);
        after_token(&mut harness);
        let forged = PlayerLoginReq {
            token: "combo".into(),
            is_transfer: true,
            target_home_owner_uid: 555,
            target_home_param: 9,
            ..PlayerLoginReq::default()
        };
        let packet = Packet::PlayerLoginReq(Box::new(forged));
        assert_eq!(harness.client(packet, ClientSeq(3)), None);
        harness.routing.login.take().unwrap().request
    }

    #[tokio::test]
    async fn fresh_login_keeps_the_clients_transfer_fields_by_default() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let cached = cached_forged_login(&deps);
        let fields = (
            cached.is_transfer,
            cached.target_home_owner_uid,
            cached.target_home_param,
        );
        assert_eq!(fields, (true, 555, 9));
    }

    #[tokio::test]
    async fn the_switch_zeroes_a_fresh_logins_transfer_fields() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let mut deps = Arc::into_inner(deps).expect("the only reference");
        deps.zero_fresh_transfer_fields = true;
        let cached = cached_forged_login(&Arc::new(deps));
        let fields = (
            cached.is_transfer,
            cached.target_home_owner_uid,
            cached.target_home_param,
        );
        assert_eq!(fields, (false, 0, 0));
    }

    #[tokio::test]
    async fn a_login_request_during_a_transfer_is_dropped() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let mut harness = Harness::new(&deps);
        after_token(&mut harness);
        let target = TransferTarget::default();
        let grant = Grant { game: GAME, epoch: EPOCH };
        let phases = [
            Phase::Transferring { target: target.clone() },
            Phase::Opening { grant, transfer: Some(target) },
        ];
        for phase in phases {
            harness.routing.phase = phase;
            assert_eq!(harness.client(login("combo"), ClientSeq(3)), None);
            assert!(harness.sent().await.is_empty());
        }
    }

    #[tokio::test]
    async fn a_routed_session_sends_its_close_to_the_game() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let (_requests, _node) = node(&bus, LoginOutcome::GRANTED).await;
        let mut listener = game_listener(&bus, GAME).await;
        let mut harness = Harness::new(&deps);
        after_token(&mut harness);
        let mut game = routed(&mut harness, &mut listener).await;
        let handle = harness.core.handle.clone();
        harness
            .routing
            .on_closed(&handle, CloseReason::Timeout)
            .await;
        let _opened = next_event(&mut game).await;
        let _login = next_event(&mut game).await;
        let TunnelEvent::Closed { session, reason } = next_event(&mut game).await else {
            panic!("expected the session close");
        };
        assert_eq!((session, reason), (handle.id, CloseReason::Timeout));
    }
}
