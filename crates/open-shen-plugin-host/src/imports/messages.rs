//! The `messages` imports: plugin messages and requests over the broker, rate limited.

use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use open_shen_transport::admin::AdminRequest;
use open_shen_transport::plugin::{MAX_CHANNEL_BYTES, MAX_PAYLOAD_BYTES, PluginTarget};
use open_shen_transport::proto::{PluginKvReq, PluginMessage, PluginReply, PluginReplyStatus};
use open_shen_transport::{BrokerError, Route, ServerId, ServiceKind, TopicRoute};
use tokio::sync::mpsc;

use crate::imports::kv::KvAnswer;
use crate::imports::peers::Peers;
use crate::instance::state::InstanceState;
use crate::plugin::LoadedPlugin;
use crate::plugin::manifest::PluginId;
use crate::wit::game::OpError;
use crate::wit::messages::{self, Message, Target};
use crate::wit::replies::Reply;
use crate::wit::types::{self, HostError, InstanceKind};

/// Per plugin per process.
const MESSAGES_PER_SECOND: f64 = 200.0;
const BURST: f64 = 400.0;
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_TIMEOUT: Duration = Duration::from_secs(30);
/// Messages waiting for the broker, over every plugin of the host.
pub(crate) const OUTBOX: usize = 4096;
const MESSAGE_SEND: &str = "message.send";

/// What a role hands a plugin's world instance: a message, or a ticket's reply.
#[derive(Debug)]
pub enum ToWorld {
    Message(Message),
    Reply(u64, Reply),
}

/// Hands `ToWorld` to the plugin in world task `world`, on thread instance `thread` if it asked.
pub type WorldPost =
    Box<dyn Fn(&PluginId, u64, Option<u32>, ToWorld) -> Result<(), HostError> + Send + Sync>;

/// Takes a request's answer, or why there is none.
pub(crate) type Answer = Box<dyn FnOnce(Result<Vec<u8>, HostError>) + Send>;

/// Takes a routed op's output lines, or its error.
pub(crate) type OpAnswer = Box<dyn FnOnce(Result<Vec<String>, OpError>) + Send>;

pub(crate) enum Outgoing {
    Send {
        route: TopicRoute<PluginMessage>,
        message: PluginMessage,
    },
    Request {
        route: Route<PluginMessage, PluginReply>,
        message: PluginMessage,
        timeout: Duration,
        answer: Answer,
    },
    /// A key-value call, to dbgate or sdk.
    Kv {
        request: PluginKvReq,
        answer: KvAnswer,
    },
    /// A service instance's `run-op`, for the admin router.
    Admin {
        request: Box<AdminRequest>,
        answer: OpAnswer,
    },
}

/// What a host's plugins share: the broker link once it is up, and the region's servers.
#[derive(Default)]
pub(crate) struct Messaging {
    link: OnceLock<Link>,
    peers: Mutex<Peers>,
}

pub(crate) struct Link {
    pub(crate) outbox: mpsc::Sender<Outgoing>,
    pub(crate) worlds: Option<WorldPost>,
}

/// Which instance a request's reply goes back to.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Asker {
    Service,
    World(u64),
    /// Answered in the world its call came from, since the awaiting code lives in its memory.
    Thread {
        world: u64,
        thread: u32,
    },
}

impl Messaging {
    pub(crate) fn link(&self) -> Option<&Link> {
        self.link.get()
    }

    /// A second link is ignored.
    pub(crate) fn set_link(&self, link: Link) {
        let _ = self.link.set(link);
    }

    pub(crate) fn peers(&self) -> MutexGuard<'_, Peers> {
        self.peers.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Refilled at `MESSAGES_PER_SECOND`, holding at most `BURST`.
#[derive(Debug)]
pub(crate) struct TokenBucket {
    tokens: f64,
    filled: Instant,
}

impl TokenBucket {
    pub(crate) fn new(now: Instant) -> Self {
        Self { tokens: BURST, filled: now }
    }

    /// False when the bucket is empty, so the message is dropped.
    pub(crate) fn take(&mut self, now: Instant) -> bool {
        let refill = now.saturating_duration_since(self.filled).as_secs_f64() * MESSAGES_PER_SECOND;
        self.tokens = (self.tokens + refill).min(BURST);
        self.filled = now;
        if self.tokens < 1.0 {
            return false;
        }

        self.tokens -= 1.0;

        true
    }
}

/// 0 asks for the default.
fn request_timeout(timeout_ms: u32) -> Duration {
    match timeout_ms {
        0 => DEFAULT_TIMEOUT,
        ms => Duration::from_millis(u64::from(ms)).min(MAX_TIMEOUT),
    }
}

/// The requester's view of what came back, or of why nothing did.
pub(crate) fn answer_of(replied: Result<PluginReply, BrokerError>) -> Result<Vec<u8>, HostError> {
    let reply = match replied {
        Ok(reply) => reply,
        Err(BrokerError::Timeout { .. }) => return Err(HostError::Timeout),
        Err(BrokerError::NoResponders { .. }) => return Err(HostError::NotLoaded),
        Err(error) => return Err(HostError::Unavailable(error.to_string())),
    };

    match reply.status {
        PluginReplyStatus::OK => Ok(reply.payload),
        PluginReplyStatus::FAILED => Err(HostError::Failed(reply.error)),
        PluginReplyStatus::NOT_LOADED => Err(HostError::NotLoaded),
        _ => Err(HostError::Unavailable(reply.error)),
    }
}

pub(crate) fn check_sizes(channel: &str, payload: &[u8]) -> Result<(), HostError> {
    if channel.len() > MAX_CHANNEL_BYTES {
        return Err(HostError::InvalidArgument(format!(
            "channels are at most {MAX_CHANNEL_BYTES} bytes"
        )));
    }
    if payload.len() > MAX_PAYLOAD_BYTES {
        return Err(HostError::InvalidArgument(format!(
            "payloads are at most {MAX_PAYLOAD_BYTES} bytes"
        )));
    }

    Ok(())
}

fn target(target: Target) -> Result<PluginTarget, HostError> {
    Ok(match target {
        Target::Instance(server) => {
            let id = ServerId::new(server.server_id)
                .ok_or_else(|| HostError::InvalidArgument("server id 0".into()))?;
            PluginTarget::Instance(service_kind(server.kind), id)
        }
        Target::Any(kind) => PluginTarget::Any(service_kind(kind)),
        Target::Every(kind) => PluginTarget::Every(service_kind(kind)),
    })
}

pub(crate) fn service_kind(kind: types::ServiceKind) -> ServiceKind {
    match kind {
        types::ServiceKind::Sdk => ServiceKind::Sdk,
        types::ServiceKind::Dispatch => ServiceKind::Dispatch,
        types::ServiceKind::Gate => ServiceKind::Gate,
        types::ServiceKind::Node => ServiceKind::Node,
        types::ServiceKind::Game => ServiceKind::Game,
        types::ServiceKind::Dbgate => ServiceKind::Dbgate,
        types::ServiceKind::Multi => ServiceKind::Multi,
        types::ServiceKind::Admin => ServiceKind::Admin,
    }
}

fn invalid(error: impl ToString) -> HostError {
    HostError::InvalidArgument(error.to_string())
}

impl InstanceState {
    /// Checks the grant and sizes of one message, and stamps the sender's plugin id.
    fn outgoing(
        &mut self,
        to_plugin: String,
        channel: String,
        payload: Vec<u8>,
    ) -> Result<PluginMessage, HostError> {
        let to = PluginId::parse(&to_plugin).map_err(invalid)?;
        self.require(&format!("{MESSAGE_SEND}.{to}"))?;
        check_sizes(&channel, &payload)?;
        self.mutate()?;

        Ok(PluginMessage {
            to_plugin,
            from_plugin: self.plugin().id().to_string(),
            channel,
            payload,
            ..PluginMessage::default()
        })
    }

    pub(crate) fn asker(&self) -> Result<Asker, HostError> {
        match self.kind() {
            InstanceKind::Service => Ok(Asker::Service),
            InstanceKind::World(world) => Ok(Asker::World(world)),
            InstanceKind::Thread(thread) => {
                let world = self.world.ok_or(HostError::WrongInstance)?;
                Ok(Asker::Thread { world, thread })
            }
            InstanceKind::Worker(_) => Err(HostError::WrongInstance),
        }
    }
}

impl messages::Host for InstanceState {
    fn send(
        &mut self,
        to_plugin: String,
        target: Target,
        channel: String,
        payload: Vec<u8>,
    ) -> Result<(), HostError> {
        let target = self::target(target)?;
        let message = self.outgoing(to_plugin, channel, payload)?;
        let scope = &self.plugin().identity().scope;
        let route = target.message_route(scope).map_err(invalid)?;

        self.plugin().send(Outgoing::Send { route, message })
    }

    fn request(
        &mut self,
        to_plugin: String,
        target: Target,
        channel: String,
        payload: Vec<u8>,
        timeout_ms: u32,
    ) -> Result<u64, HostError> {
        let target = self::target(target)?;
        if let PluginTarget::Every(_) = target {
            return Err(invalid("a request goes to one server, so never to `every`"));
        }
        let asker = self.asker()?;
        let message = self.outgoing(to_plugin, channel, payload)?;
        let scope = &self.plugin().identity().scope;
        let route = target.request_route(scope).map_err(invalid)?;

        let ticket = self.plugin().next_ticket();
        let plugin = Arc::clone(self.plugin());
        let answer: Answer =
            Box::new(move |answered| plugin.reply_to(asker, ticket, Reply::Message(answered)));
        let timeout = request_timeout(timeout_ms);
        self.plugin()
            .send(Outgoing::Request { route, message, timeout, answer })?;

        Ok(ticket)
    }
}

impl LoadedPlugin {
    /// Hands `outgoing` to the broker link, past the plugin's rate limit.
    pub(crate) fn send(&self, outgoing: Outgoing) -> Result<(), HostError> {
        let Some(link) = self.messaging.link() else {
            return Err(HostError::Unavailable(
                "plugin messages before the broker link is up".into(),
            ));
        };
        if !self.bucket().take(Instant::now()) {
            self.series.message_dropped();
            return Err(HostError::LimitReached("messages per second".into()));
        }

        let sent = link.outbox.try_send(outgoing);
        if sent.is_ok() {
            self.series.message_sent();
        }

        sent.map_err(|error| {
            self.series.message_dropped();
            match error {
                mpsc::error::TrySendError::Full(_) => {
                    HostError::LimitReached("message queue".into())
                }
                mpsc::error::TrySendError::Closed(_) => {
                    HostError::Unavailable("the broker link is closed".into())
                }
            }
        })
    }

    /// Delivers a ticket's reply on the instance that asked; a world that left takes none.
    pub(crate) fn reply_to(&self, asker: Asker, ticket: u64, reply: Reply) {
        let delivered = match asker {
            Asker::Service => self.run_on_service(move |instance| {
                // A fault is logged and counted by the instance.
                let _ = instance.on_reply(ticket, &reply);
            }),
            Asker::World(world) => self.post_to_world(world, None, ToWorld::Reply(ticket, reply)),
            Asker::Thread { world, thread } => {
                self.post_to_world(world, Some(thread), ToWorld::Reply(ticket, reply))
            }
        };

        let error = match delivered {
            // A world that stopped took the ticket's future with it.
            Ok(()) | Err(HostError::NotFound) => return,
            Err(error) => error,
        };

        let dropped = self.series.reply_dropped();
        if dropped == 1 || dropped.is_power_of_two() {
            let _entered = self.log.span().enter();
            tracing::warn!(
                "reply to ticket {ticket} dropped, never to resolve ({dropped} so far): {error:?}"
            );
        }
    }

    pub(crate) fn post_to_world(
        &self,
        world: u64,
        thread: Option<u32>,
        delivery: ToWorld,
    ) -> Result<(), HostError> {
        let link = self.messaging.link();
        let Some(post) = link.and_then(|link| link.worlds.as_ref()) else {
            return Err(HostError::Unavailable("this server runs no worlds".into()));
        };

        post(self.id(), world, thread, delivery)
    }
}

#[cfg(test)]
mod tests {
    use open_shen_transport::Subject;

    use super::*;
    use crate::testing::{TestPlugins, clock};
    use crate::wit::messages::Host as _;
    use crate::wit::types::ServiceKind as WitKind;

    fn reply(status: PluginReplyStatus, payload: &[u8], error: &str) -> PluginReply {
        PluginReply {
            status,
            payload: payload.to_vec(),
            error: error.to_owned(),
            ..PluginReply::default()
        }
    }

    #[test]
    fn a_full_bucket_takes_its_burst_then_refills_at_its_rate() {
        let start = Instant::now();
        let mut bucket = TokenBucket::new(start);
        for _ in 0..400 {
            assert!(bucket.take(start));
        }
        assert!(!bucket.take(start));

        let later = start + Duration::from_millis(10);
        assert!(bucket.take(later));
        assert!(bucket.take(later));
        assert!(!bucket.take(later));
    }

    #[test]
    fn a_quiet_bucket_refills_no_further_than_its_burst() {
        let start = Instant::now();
        let mut bucket = TokenBucket::new(start);
        let much_later = start + Duration::from_secs(60);

        let taken = (0..1_000).filter(|_| bucket.take(much_later)).count();

        assert_eq!(taken, 400);
    }

    #[test]
    fn a_request_waits_5_s_unless_asked_and_never_past_30_s() {
        assert_eq!(request_timeout(0), Duration::from_secs(5));
        assert_eq!(request_timeout(250), Duration::from_millis(250));
        assert_eq!(request_timeout(60_000), Duration::from_secs(30));
    }

    #[test]
    fn each_reply_status_answers_the_requester_its_own_way() {
        let ok = answer_of(Ok(reply(PluginReplyStatus::OK, b"pong", "")));
        let failed = answer_of(Ok(reply(PluginReplyStatus::FAILED, b"", "no such key")));
        let missing = answer_of(Ok(reply(PluginReplyStatus::NOT_LOADED, b"", "")));
        let faulted = answer_of(Ok(reply(PluginReplyStatus::UNAVAILABLE, b"", "faulted")));

        assert!(matches!(ok, Ok(payload) if payload == b"pong"));
        assert!(matches!(failed, Err(HostError::Failed(why)) if why == "no such key"));
        assert!(matches!(missing, Err(HostError::NotLoaded)));
        assert!(matches!(faulted, Err(HostError::Unavailable(why)) if why == "faulted"));
    }

    #[test]
    fn a_request_nobody_took_is_not_loaded_and_a_slow_one_times_out() {
        let subject = Subject::parse("dev.game.plugin.msg").unwrap();

        let nobody = answer_of(Err(BrokerError::NoResponders { subject: subject.clone() }));
        let slow = answer_of(Err(BrokerError::Timeout {
            subject,
            timeout: DEFAULT_TIMEOUT,
        }));

        assert!(matches!(nobody, Err(HostError::NotLoaded)));
        assert!(matches!(slow, Err(HostError::Timeout)));
    }

    #[tokio::test]
    async fn sends_past_the_burst_are_refused_until_the_bucket_refills() {
        let bus = open_shen_transport::InProcessBus::new();
        let mut plugins = TestPlugins::new("messages-bucket");
        let requires = "requires = [\"message.send.ponger\", \"command.register\"]";
        plugins.add(
            "pinger",
            "pinger",
            requires,
            "message.send.ponger,command.register",
        );
        let host = plugins.host();
        host.connect(&crate::testing::broker(&bus, 1), None)
            .await
            .unwrap();
        let pinger = crate::testing::plugin(&host, "pinger");
        let scope = &pinger.identity().scope;
        let send = || {
            let route = PluginTarget::Any(ServiceKind::Game).message_route(scope);
            let message = PluginMessage::default();
            pinger.send(Outgoing::Send { route: route.unwrap(), message })
        };

        let sent = (0..1_000).take_while(|_| send().is_ok()).count();

        assert!((400..410).contains(&sent), "{sent} sent");
        assert!(matches!(send(), Err(HostError::LimitReached(_))));
    }

    #[test]
    fn a_message_out_of_bounds_or_grant_is_refused_before_it_is_sent() {
        let mut plugins = TestPlugins::new("messages-refused");
        let requires = "requires = [\"message.send.ponger\", \"command.register\"]";
        plugins.add(
            "pinger",
            "pinger",
            requires,
            "message.send.ponger,command.register",
        );
        let host = plugins.host();
        let plugin = Arc::clone(&host.plugins()[0]);
        let code = plugin.code();
        let world = InstanceState::new(
            Arc::clone(&plugin),
            Arc::clone(&code),
            InstanceKind::World(1),
            clock(),
        );
        let mut world = world.unwrap();
        let thread = InstanceState::new(plugin, code, InstanceKind::Thread(0), clock());
        let mut thread = thread.unwrap();
        let any = || Target::Any(WitKind::Game);
        let long = "x".repeat(MAX_CHANNEL_BYTES + 1);

        let to_every = world.request(
            "ponger".into(),
            Target::Every(WitKind::Game),
            "a".into(),
            Vec::new(),
            0,
        );
        let ungranted = world.send("other".into(), any(), "a".into(), Vec::new());
        let too_long = world.send("ponger".into(), any(), long, Vec::new());
        let from_thread = thread.request("ponger".into(), any(), "a".into(), Vec::new(), 0);
        let unlinked = world.send("ponger".into(), any(), "a".into(), Vec::new());

        assert!(matches!(to_every, Err(HostError::InvalidArgument(_))));
        assert!(matches!(ungranted, Err(HostError::Denied(node)) if node == "message.send.other"));
        assert!(matches!(too_long, Err(HostError::InvalidArgument(_))));
        assert!(matches!(from_thread, Err(HostError::WrongInstance)));
        assert!(matches!(unlinked, Err(HostError::Unavailable(_))));
    }
}
