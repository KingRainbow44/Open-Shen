use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use open_shen_types::Retcode;
use tokio::sync::mpsc::error::TrySendError;
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tokio::time::{Instant, MissedTickBehavior};
use tokio_util::sync::CancellationToken;
use tracing::{debug, error, warn};

use crate::address::identity::{Incarnation, Region, Scope};
use crate::address::subject::Delivery;
use crate::broker::Broker;
use crate::broker::incoming::{Incoming, Subscription};
use crate::catalogue::node;
use crate::error::BrokerError;
use crate::proto::{
    CommandInfo, Endpoint, HeartbeatResult, NodeStartedNotify, RegisterServerReq,
    ServerHeartbeatReq, ServerHeartbeatRsp, ServerStatus, UnregisterServerNotify,
};
use crate::wire::envelope::Context;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Load {
    /// Online players plus pending logins, as the game counts them.
    pub current: u32,
    /// 0 is no limit.
    pub max: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ServerState {
    #[default]
    Live,
    /// Node chooses no new logins or homes here.
    Draining,
}

impl ServerState {
    pub const fn status(self) -> ServerStatus {
        match self {
            Self::Live => ServerStatus::LIVE,
            Self::Draining => ServerStatus::DRAINING,
        }
    }

    /// Anything but `DRAINING` reads as live, so an unset status never stops logins.
    pub fn from_status(status: ServerStatus) -> Self {
        match status {
            ServerStatus::DRAINING => Self::Draining,
            _ => Self::Live,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LoadReport {
    pub load: Load,
    pub state: ServerState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresenceEvent {
    Registered {
        node: Incarnation,
    },
    /// Node restarted or expired this server. A game re-announces its players and homes on this.
    NodeRestarted {
        node: Incarnation,
    },
    /// A newer process owns this id. The server must shut down.
    Superseded,
}

/// Registration and heartbeats with one region's node.
///
/// Global servers run one per region.
pub struct Presence {
    task: JoinHandle<()>,
    shutdown: CancellationToken,
    commands: watch::Sender<Vec<CommandInfo>>,
}

impl Presence {
    pub fn start(
        broker: Broker,
        region: Region,
        endpoints: Vec<Endpoint>,
        commands: Vec<CommandInfo>,
        load: watch::Receiver<LoadReport>,
        heartbeat_interval: Duration,
    ) -> (Self, mpsc::Receiver<PresenceEvent>) {
        let (events, receiver) = mpsc::channel(EVENT_CAPACITY);
        let shutdown = CancellationToken::new();
        let (commands, changed) = watch::channel(commands);
        let client = Client {
            broker,
            scope: Scope::Region(region),
            register: RegisterServerReq {
                endpoints,
                commands: changed.borrow().clone(),
                ..RegisterServerReq::default()
            },
            load,
            interval: heartbeat_interval,
            events,
        };
        let task = tokio::spawn(client.run(shutdown.clone(), changed));

        (Self { task, shutdown, commands }, receiver)
    }

    /// A new list sent here registers again with it, so node's table lists what runs now.
    pub fn command_list(&self) -> watch::Sender<Vec<CommandInfo>> {
        self.commands.clone()
    }

    /// Waits for the task to publish `UnregisterServerNotify`.
    ///
    /// A superseded one publishes nothing.
    pub async fn stop(mut self) {
        self.shutdown.cancel();
        if let Err(error) = (&mut self.task).await {
            warn!("presence task ended abnormally: {error}");
        }
    }
}

impl Drop for Presence {
    /// Without `stop`, the task still unregisters on its way out.
    ///
    /// Nothing waits for it.
    fn drop(&mut self) {
        self.shutdown.cancel();
    }
}

const EVENT_CAPACITY: usize = 8;

struct Client {
    broker: Broker,
    scope: Scope,
    register: RegisterServerReq,
    load: watch::Receiver<LoadReport>,
    interval: Duration,
    events: mpsc::Sender<PresenceEvent>,
}

impl Client {
    async fn run(
        mut self,
        shutdown: CancellationToken,
        mut commands: watch::Receiver<Vec<CommandInfo>>,
    ) {
        let mut started = self.subscribe_started().await;
        let mut node = loop {
            if let Some(node) = self.register().await {
                break node;
            }
            tokio::select! {
                () = shutdown.cancelled() => {
                    // A register whose reply timed out may still have reached node.
                    self.unregister().await;
                    return;
                }
                () = tokio::time::sleep(self.interval) => {}
            }
        };

        self.emit(PresenceEvent::Registered { node });

        let mut ticker = tokio::time::interval_at(Instant::now() + self.interval, self.interval);
        ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
        // Set by `Unknown` until a register reply or a `Known` heartbeat shows node has us again.
        let mut forgotten = false;

        loop {
            tokio::select! {
                // The tick goes last: when heartbeats time out it is due on every pass.
                biased;
                () = shutdown.cancelled() => break,
                notify = next_started(&mut started) => match notify {
                    Some(notify) if notify.message.node_incarnation != node.get() => {
                        if let Some(answered) = self.register().await {
                            forgotten |= answered != node;
                            self.confirm(&mut node, answered, &mut forgotten);
                        }
                    }
                    Some(_) => {}
                    None => started = None,
                },
                Ok(()) = commands.changed() => {
                    self.register.commands = commands.borrow_and_update().clone();
                    if let Some(answered) = self.register().await {
                        forgotten |= answered != node;
                        self.confirm(&mut node, answered, &mut forgotten);
                    }
                }
                _ = ticker.tick() => {
                    let Some(reply) = self.heartbeat().await else {
                        continue;
                    };

                    match reply.result {
                        HeartbeatResult::UNKNOWN => {
                            forgotten = true;
                            if let Some(answered) = self.register().await {
                                self.confirm(&mut node, answered, &mut forgotten);
                            }
                        }
                        HeartbeatResult::SUPERSEDED => {
                            self.emit(PresenceEvent::Superseded);
                            return;
                        }
                        HeartbeatResult::KNOWN => {
                            let answered = Incarnation::new(reply.node_incarnation).unwrap_or(node);
                            // A new node whose `node.started` this server missed or failed on.
                            forgotten |= answered != node;
                            self.confirm(&mut node, answered, &mut forgotten);
                        }
                        _ => {}
                    }
                }
            }
        }

        self.unregister().await;
    }

    async fn subscribe_started(&self) -> Option<Subscription<NodeStartedNotify>> {
        let route = node::STARTED
            .to(&self.scope)
            .expect("node topics take a region");
        match self.broker.subscribe(&route, Delivery::Fanout).await {
            Ok(subscription) => Some(subscription),
            Err(error) => {
                warn!(
                    "presence in {}: no node restart topic: {error}",
                    self.scope.as_str()
                );
                None
            }
        }
    }

    /// The node's incarnation, or `None` after a logged failure.
    async fn register(&self) -> Option<Incarnation> {
        let route = node::SERVER_REGISTER
            .to(&self.scope)
            .expect("node rpcs take a region");
        let reply = self
            .broker
            .request(&route, &self.register, &Context::default())
            .await;
        let reply = match reply {
            Ok(reply) => reply,
            Err(error) => {
                warn_failure(&self.scope, "register", &error);
                return None;
            }
        };

        let node = Incarnation::new(reply.node_incarnation);
        if Retcode(reply.retcode) != Retcode::SUCC || node.is_none() {
            warn!(
                "node in {} refused the registration: retcode {}",
                self.scope.as_str(),
                reply.retcode
            );
            return None;
        }

        let server_ttl = Duration::from_millis(reply.server_ttl_ms);
        if heartbeat_too_slow(server_ttl, self.interval) {
            error!(
                "[broker] heartbeat_interval_ms {} is over half of node's server_ttl_ms {} in {}, \
                 so node can mark this server down between heartbeats",
                self.interval.as_millis(),
                server_ttl.as_millis(),
                self.scope.as_str()
            );
        }

        node
    }

    /// `Unknown` means node dropped our players and homes, restarted or not, so always report it.
    fn confirm(&self, node: &mut Incarnation, answered: Incarnation, forgotten: &mut bool) {
        *node = answered;
        if std::mem::take(forgotten) {
            self.emit(PresenceEvent::NodeRestarted { node: answered });
        }
    }

    async fn heartbeat(&self) -> Option<ServerHeartbeatRsp> {
        let report = *self.load.borrow();
        let request = ServerHeartbeatReq {
            load: report.load.current,
            max_load: report.load.max,
            status: report.state.status(),
            ..ServerHeartbeatReq::default()
        };

        let route = node::SERVER_HEARTBEAT
            .to(&self.scope)
            .expect("node rpcs take a region");
        match self
            .broker
            .request(&route, &request, &Context::default())
            .await
        {
            Ok(reply) => Some(reply),
            Err(error) => {
                warn_failure(&self.scope, "heartbeat", &error);
                None
            }
        }
    }

    async fn unregister(&self) {
        let route = node::SERVER_UNREGISTER
            .to(&self.scope)
            .expect("node topics take a region");
        let notify = UnregisterServerNotify::default();
        if let Err(error) = self
            .broker
            .publish(&route, &notify, &Context::default())
            .await
        {
            debug!(
                "unregister from node in {} failed: {error}",
                self.scope.as_str()
            );
        }
    }

    /// Never waits, or a server that keeps but never reads the receiver stops the heartbeats.
    fn emit(&self, event: PresenceEvent) {
        if let Err(TrySendError::Full(event)) = self.events.try_send(event) {
            warn!("presence event {event:?} dropped: its receiver is not read");
        }
    }
}

async fn next_started(
    started: &mut Option<Subscription<NodeStartedNotify>>,
) -> Option<Incoming<NodeStartedNotify>> {
    match started {
        Some(subscription) => subscription.next().await,
        None => std::future::pending().await,
    }
}

/// Node's `load_config` rule, two heartbeats per `server_ttl_ms`.
///
/// A zero TTL means node said none.
fn heartbeat_too_slow(server_ttl: Duration, interval: Duration) -> bool {
    !server_ttl.is_zero() && server_ttl < interval.saturating_mul(2)
}

fn warn_failure(scope: &Scope, operation: &str, error: &BrokerError) {
    static FAILURES: AtomicU32 = AtomicU32::new(0);
    let count = FAILURES.fetch_add(1, Ordering::Relaxed) + 1;
    if count == 1 || count.is_power_of_two() {
        let region = scope.as_str();
        warn!("presence {operation} with node in {region} failed ({count} so far): {error}");
    }
}

#[cfg(test)]
mod tests {
    use tokio::time::timeout;

    use super::*;
    use crate::address::identity::{Identity, ServerId, ServiceKind};
    use crate::address::subject::QueueGroup;
    use crate::broker::in_process::InProcessBus;
    use crate::broker::incoming::Service;
    use crate::proto::RegisterServerRsp;
    use crate::{BrokerConfig, Sender};

    const INTERVAL: Duration = Duration::from_secs(5);

    #[test]
    fn a_heartbeat_is_too_slow_once_node_s_ttl_holds_fewer_than_two() {
        assert!(!heartbeat_too_slow(Duration::from_secs(15), INTERVAL));
        assert!(!heartbeat_too_slow(Duration::from_secs(10), INTERVAL));
        assert!(heartbeat_too_slow(Duration::from_millis(9_999), INTERVAL));
        assert!(!heartbeat_too_slow(Duration::ZERO, INTERVAL));
    }

    fn config() -> BrokerConfig {
        toml::from_str("kind = \"in_process\"").unwrap()
    }

    fn region(name: &str) -> Region {
        Region::new(name).unwrap()
    }

    fn broker(bus: &InProcessBus, scope: Scope, kind: ServiceKind) -> Broker {
        let identity = Identity::new(scope, kind, ServerId::new(1).unwrap()).unwrap();
        Broker::in_process(bus, identity, &config())
    }

    fn game(bus: &InProcessBus) -> Broker {
        broker(bus, Scope::Region(region("dev")), ServiceKind::Game)
    }

    fn incarnation(value: u64) -> Incarnation {
        Incarnation::new(value).unwrap()
    }

    /// Answers nothing on its own.
    ///
    /// Each test replies to what it receives.
    struct FakeNode {
        broker: Broker,
        register: Service<RegisterServerReq, RegisterServerRsp>,
        heartbeat: Service<ServerHeartbeatReq, ServerHeartbeatRsp>,
        unregister: Subscription<UnregisterServerNotify>,
    }

    impl FakeNode {
        async fn new(bus: &InProcessBus, name: &str) -> Self {
            let broker = broker(bus, Scope::Region(region(name)), ServiceKind::Node);
            let group = || Delivery::Queue(QueueGroup::service(ServiceKind::Node));
            let register = broker.route(&node::SERVER_REGISTER);
            let heartbeat = broker.route(&node::SERVER_HEARTBEAT);
            let unregister = broker.topic(&node::SERVER_UNREGISTER);

            Self {
                register: broker.serve(&register, group()).await.unwrap(),
                heartbeat: broker.serve(&heartbeat, group()).await.unwrap(),
                unregister: broker.subscribe(&unregister, group()).await.unwrap(),
                broker,
            }
        }

        async fn accept_register(&mut self, node: u64) -> (RegisterServerReq, Sender) {
            let request = self.register.next().await.unwrap();
            let seen = (request.message.clone(), request.sender.clone());
            let reply = RegisterServerRsp {
                retcode: Retcode::SUCC.0,
                node_incarnation: node,
                ..RegisterServerRsp::default()
            };

            request.reply(&reply).await.unwrap();

            seen
        }

        async fn answer_heartbeat(
            &mut self,
            result: HeartbeatResult,
            node: u64,
        ) -> ServerHeartbeatReq {
            let request = self.heartbeat.next().await.unwrap();
            let seen = request.message.clone();
            let reply = ServerHeartbeatRsp {
                retcode: Retcode::SUCC.0,
                result,
                node_incarnation: node,
                ..ServerHeartbeatRsp::default()
            };

            request.reply(&reply).await.unwrap();

            seen
        }
    }

    struct Started {
        presence: Presence,
        events: mpsc::Receiver<PresenceEvent>,
        load: watch::Sender<LoadReport>,
    }

    fn start(broker: &Broker, name: &str) -> Started {
        let (load, load_rx) = watch::channel(LoadReport::default());
        let kcp = Endpoint {
            name: "kcp".into(),
            address: "203.0.113.5:22101".into(),
            ..Endpoint::default()
        };

        let endpoints = vec![kcp];
        let (presence, events) = Presence::start(
            broker.clone(),
            region(name),
            endpoints,
            Vec::new(),
            load_rx,
            INTERVAL,
        );

        Started { presence, events, load }
    }

    #[tokio::test(start_paused = true)]
    async fn new_commands_register_again_with_them() {
        let bus = InProcessBus::new();
        let mut node = FakeNode::new(&bus, "dev").await;
        let started = start(&game(&bus), "dev");
        let (first, _) = node.accept_register(11).await;
        let motd = CommandInfo { name: "motd".into(), ..CommandInfo::default() };

        started.presence.command_list().send_replace(vec![motd]);
        let (again, _) = node.accept_register(11).await;

        assert!(first.commands.is_empty());
        assert_eq!(again.commands[0].name, "motd");
    }

    #[tokio::test(start_paused = true)]
    async fn presence_registers_then_heartbeats_every_interval() {
        let bus = InProcessBus::new();
        let mut node = FakeNode::new(&bus, "dev").await;
        let mut started = start(&game(&bus), "dev");

        let (request, sender) = node.accept_register(11).await;
        let registered = Instant::now();
        let event = started.events.recv().await;
        let report = LoadReport {
            load: Load { current: 3, max: 50 },
            state: ServerState::Draining,
        };

        started.load.send(report).unwrap();
        let first = node.answer_heartbeat(HeartbeatResult::KNOWN, 11).await;
        let first_at = Instant::now();
        node.answer_heartbeat(HeartbeatResult::KNOWN, 11).await;
        let second_at = Instant::now();

        assert_eq!(request.endpoints[0].name, "kcp");
        assert_eq!((sender.kind, sender.id.get()), (ServiceKind::Game, 1));
        assert_eq!(
            event,
            Some(PresenceEvent::Registered { node: incarnation(11) })
        );
        assert_eq!(
            (first_at - registered, second_at - first_at),
            (INTERVAL, INTERVAL)
        );
        let reported = (first.load, first.max_load, first.status);
        assert_eq!(reported, (3, 50, ServerStatus::DRAINING));
        started.presence.stop().await;
    }

    #[tokio::test(start_paused = true)]
    async fn unknown_heartbeat_reregisters_and_reports_a_node_restart() {
        let bus = InProcessBus::new();
        let mut node = FakeNode::new(&bus, "dev").await;
        let mut started = start(&game(&bus), "dev");
        node.accept_register(11).await;
        started.events.recv().await;

        node.answer_heartbeat(HeartbeatResult::UNKNOWN, 22).await;
        node.accept_register(22).await;
        let event = started.events.recv().await;

        assert_eq!(
            event,
            Some(PresenceEvent::NodeRestarted { node: incarnation(22) })
        );
        started.presence.stop().await;
    }

    #[tokio::test(start_paused = true)]
    async fn unknown_heartbeat_from_the_same_node_still_reports_a_restart() {
        let bus = InProcessBus::new();
        let mut node = FakeNode::new(&bus, "dev").await;
        let mut started = start(&game(&bus), "dev");
        node.accept_register(11).await;
        started.events.recv().await;

        node.answer_heartbeat(HeartbeatResult::UNKNOWN, 11).await;
        node.accept_register(11).await;
        node.answer_heartbeat(HeartbeatResult::KNOWN, 11).await;

        assert_eq!(
            started.events.try_recv(),
            Ok(PresenceEvent::NodeRestarted { node: incarnation(11) })
        );
        started.presence.stop().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_started_notify_from_the_current_node_is_ignored() {
        let bus = InProcessBus::new();
        let mut node = FakeNode::new(&bus, "dev").await;
        let mut started = start(&game(&bus), "dev");
        node.accept_register(11).await;
        started.events.recv().await;

        let notify = NodeStartedNotify {
            node_incarnation: 11,
            ..NodeStartedNotify::default()
        };

        let topic = node.broker.topic(&node::STARTED);
        node.broker
            .publish(&topic, &notify, &Context::default())
            .await
            .unwrap();
        let register = timeout(INTERVAL / 2, node.register.next()).await;

        assert!(register.is_err(), "the current node's notify re-registered");
        assert!(started.events.try_recv().is_err());
        started.presence.stop().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_known_heartbeat_after_a_lost_register_reply_reports_the_restart() {
        let bus = InProcessBus::new();
        let mut node = FakeNode::new(&bus, "dev").await;
        let mut started = start(&game(&bus), "dev");
        node.accept_register(11).await;
        started.events.recv().await;

        node.answer_heartbeat(HeartbeatResult::UNKNOWN, 22).await;
        let unanswered = node.register.next().await.unwrap();
        drop(unanswered);
        node.answer_heartbeat(HeartbeatResult::KNOWN, 22).await;
        let event = timeout(INTERVAL, started.events.recv()).await;

        assert_eq!(
            event,
            Ok(Some(PresenceEvent::NodeRestarted { node: incarnation(22) }))
        );
        started.presence.stop().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_known_heartbeat_naming_a_new_node_reports_a_restart() {
        let bus = InProcessBus::new();
        let mut node = FakeNode::new(&bus, "dev").await;
        let mut started = start(&game(&bus), "dev");
        node.accept_register(11).await;
        started.events.recv().await;

        node.answer_heartbeat(HeartbeatResult::KNOWN, 11).await;
        node.answer_heartbeat(HeartbeatResult::KNOWN, 22).await;
        let event = timeout(INTERVAL, started.events.recv()).await;

        assert_eq!(
            event,
            Ok(Some(PresenceEvent::NodeRestarted { node: incarnation(22) }))
        );
        started.presence.stop().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_started_notify_is_heard_while_every_heartbeat_times_out() {
        let bus = InProcessBus::new();
        let mut node = FakeNode::new(&bus, "dev").await;
        let mut started = start(&game(&bus), "dev");
        node.accept_register(11).await;
        started.events.recv().await;
        let _unanswered = node.heartbeat.next().await.unwrap();

        let notify = NodeStartedNotify {
            node_incarnation: 22,
            ..NodeStartedNotify::default()
        };

        let topic = node.broker.topic(&node::STARTED);
        node.broker
            .publish(&topic, &notify, &Context::default())
            .await
            .unwrap();
        let register = timeout(INTERVAL * 4, node.register.next()).await;

        assert!(
            register.is_ok(),
            "the started notify starved behind the ticks"
        );
        started.presence.stop().await;
    }

    #[tokio::test(start_paused = true)]
    async fn superseded_heartbeat_stops_presence_and_reports_it() {
        let bus = InProcessBus::new();
        let mut node = FakeNode::new(&bus, "dev").await;
        let mut started = start(&game(&bus), "dev");
        node.accept_register(11).await;
        started.events.recv().await;

        node.answer_heartbeat(HeartbeatResult::SUPERSEDED, 11).await;
        let event = started.events.recv().await;
        let closed = started.events.recv().await;

        assert_eq!((event, closed), (Some(PresenceEvent::Superseded), None));
        started.presence.stop().await;
        let nothing = tokio::time::timeout(INTERVAL, node.unregister.next()).await;
        assert!(
            nothing.is_err(),
            "a superseded server must not unregister the newer one"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn node_started_topic_triggers_an_immediate_reregister() {
        let bus = InProcessBus::new();
        let mut node = FakeNode::new(&bus, "dev").await;
        let mut started = start(&game(&bus), "dev");
        node.accept_register(11).await;
        started.events.recv().await;
        let before = Instant::now();

        let notify = NodeStartedNotify {
            node_incarnation: 22,
            ..NodeStartedNotify::default()
        };

        let topic = node.broker.topic(&node::STARTED);
        node.broker
            .publish(&topic, &notify, &Context::default())
            .await
            .unwrap();
        node.accept_register(22).await;
        let event = started.events.recv().await;

        assert!(Instant::now() - before < INTERVAL);
        assert_eq!(
            event,
            Some(PresenceEvent::NodeRestarted { node: incarnation(22) })
        );
        started.presence.stop().await;
    }

    #[tokio::test(start_paused = true)]
    async fn registration_is_retried_until_a_node_answers() {
        let bus = InProcessBus::new();
        let game = game(&bus);
        let mut started = start(&game, "dev");
        tokio::time::sleep(INTERVAL * 2).await;
        let mut node = FakeNode::new(&bus, "dev").await;

        node.accept_register(11).await;
        let event = started.events.recv().await;

        assert_eq!(
            event,
            Some(PresenceEvent::Registered { node: incarnation(11) })
        );
        started.presence.stop().await;
    }

    #[tokio::test(start_paused = true)]
    async fn stop_publishes_unregister() {
        let bus = InProcessBus::new();
        let mut node = FakeNode::new(&bus, "dev").await;
        let game = game(&bus);
        let mut started = start(&game, "dev");
        node.accept_register(11).await;
        started.events.recv().await;

        started.presence.stop().await;
        let notify = node.unregister.next().await.unwrap();

        let identity = game.identity();
        let sender = (notify.sender.kind, notify.sender.incarnation);
        assert_eq!(sender, (identity.kind, identity.incarnation));
    }

    #[tokio::test(start_paused = true)]
    async fn an_unread_event_channel_never_stops_heartbeats_or_stop() {
        let bus = InProcessBus::new();
        let mut node = FakeNode::new(&bus, "dev").await;
        let started = start(&game(&bus), "dev");
        node.accept_register(1).await;

        for restarted in 2..=EVENT_CAPACITY as u64 + 2 {
            node.answer_heartbeat(HeartbeatResult::UNKNOWN, restarted)
                .await;
            node.accept_register(restarted).await;
        }

        let beat = timeout(INTERVAL * 3, node.heartbeat.next()).await;
        let stopped = timeout(INTERVAL * 3, started.presence.stop()).await;

        assert!(beat.is_ok(), "heartbeats stopped behind the full channel");
        assert!(stopped.is_ok(), "stop hung behind the full channel");
        assert_eq!(started.events.len(), EVENT_CAPACITY);
    }

    #[tokio::test(start_paused = true)]
    async fn dropping_presence_still_unregisters() {
        let bus = InProcessBus::new();
        let mut node = FakeNode::new(&bus, "dev").await;
        let mut started = start(&game(&bus), "dev");
        node.accept_register(11).await;
        started.events.recv().await;

        drop(started.presence);
        let notify = timeout(INTERVAL, node.unregister.next()).await;

        assert!(matches!(notify, Ok(Some(_))));
    }

    #[tokio::test(start_paused = true)]
    async fn stop_before_a_register_reply_still_unregisters() {
        let bus = InProcessBus::new();
        let mut node = FakeNode::new(&bus, "dev").await;
        let started = start(&game(&bus), "dev");
        let unanswered = node.register.next().await.unwrap();

        started.presence.stop().await;
        drop(unanswered);
        let notify = timeout(INTERVAL, node.unregister.next()).await;

        assert!(matches!(notify, Ok(Some(_))));
    }

    #[tokio::test(start_paused = true)]
    async fn a_global_server_runs_one_presence_per_region() {
        let bus = InProcessBus::new();
        let mut dev = FakeNode::new(&bus, "dev").await;
        let mut eu = FakeNode::new(&bus, "eu").await;
        let sdk = broker(&bus, Scope::Global, ServiceKind::Sdk);
        let mut in_dev = start(&sdk, "dev");
        let mut in_eu = start(&sdk, "eu");

        let (_, dev_sender) = dev.accept_register(11).await;
        let (_, eu_sender) = eu.accept_register(22).await;
        let dev_event = in_dev.events.recv().await;
        let eu_event = in_eu.events.recv().await;
        dev.answer_heartbeat(HeartbeatResult::KNOWN, 11).await;
        eu.answer_heartbeat(HeartbeatResult::KNOWN, 22).await;

        for sender in [&dev_sender, &eu_sender] {
            assert_eq!(
                (&sender.scope, sender.kind),
                (&Scope::Global, ServiceKind::Sdk)
            );
        }

        assert_eq!(
            dev_event,
            Some(PresenceEvent::Registered { node: incarnation(11) })
        );
        assert_eq!(
            eu_event,
            Some(PresenceEvent::Registered { node: incarnation(22) })
        );
        in_dev.presence.stop().await;
        in_eu.presence.stop().await;
    }
}
