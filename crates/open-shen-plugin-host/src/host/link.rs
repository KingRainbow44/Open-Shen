//! A host's broker link: plugin messages in and out, and node's servers kept for `peers`.

use std::sync::{Arc, MutexGuard, PoisonError};
use std::time::Duration;

use open_shen_transport::admin::AdminRouter;
use open_shen_transport::catalogue::node;
use open_shen_transport::plugin::{MAX_PAYLOAD_BYTES, PluginTarget, admin_route};
use open_shen_transport::proto::{
    ListServersReq, PluginAdminReq, PluginAdminResult, PluginAdminRsp, PluginMessage, PluginReply,
    PluginReplyStatus, ServerChangedNotify,
};
use open_shen_transport::{
    Broker, BrokerError, Context, Delivery, Scope, Sender, Service, Subscription,
};
use open_shen_types::{PermissionNode, Retcode};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinSet;
use tracing::{debug, warn};

use crate::host::admin;
use crate::host::console::{self, Linked};
use crate::host::role;
use crate::host::{PluginHost, Reloader};
use crate::imports::kv::{self, STORAGE_KV, kv_answer, kv_changes, kv_route};
use crate::imports::messages::{Link, Messaging, OUTBOX, Outgoing, WorldPost, answer_of};
use crate::imports::op::op_answer;
use crate::instance::CallError;
use crate::instance::state::{region, wit_service};
use crate::plugin::LoadedPlugin;
use crate::wit::events::{Event, EventKind, ServerChange};
use crate::wit::messages::{Message, Sender as WitSender};

const STOPPED: &str = "the plugin's service instance stopped";
/// An `on-request` error is cut to this, as a refusal reason is.
const MAX_ERROR_CHARS: usize = 1000;
const LIST_RETRY_FIRST: Duration = Duration::from_secs(1);
const LIST_RETRY_MAX: Duration = Duration::from_secs(30);

type Plugins = Arc<[Arc<LoadedPlugin>]>;
/// What a service instance's `on-request` gave, or why it gave nothing.
type Answered = Result<Result<Vec<u8>, String>, CallError>;

impl PluginHost {
    /// Takes plugin messages on this server's subjects and sends its own; `worlds` posts to worlds.
    pub async fn connect(
        &self,
        broker: &Broker,
        worlds: Option<WorldPost>,
    ) -> Result<(), BrokerError> {
        if self.messaging.link().is_some() {
            return Ok(());
        }

        let scope = broker.scope();
        let [instance, any, every] = PluginTarget::own(broker.identity());
        let instance = broker
            .serve(&instance.request_route(scope)?, instance.delivery())
            .await?;
        let any = broker
            .serve(&any.request_route(scope)?, any.delivery())
            .await?;
        let every = broker
            .subscribe(&every.message_route(scope)?, every.delivery())
            .await?;
        let identity = broker.identity();
        let admin = admin_route(scope, identity.kind, identity.id)?;
        let admin = broker.serve(&admin, Delivery::Fanout).await?;
        let changes = match scope {
            Scope::Region(_) => {
                let topic = broker.topic(&node::SERVER_CHANGED);
                Some(broker.subscribe(&topic, Delivery::Fanout).await?)
            }
            Scope::Global => None,
        };
        let rows_changed = if plugins_use_kv(&self.plugins) {
            Some(
                broker
                    .subscribe(&kv_changes(broker), Delivery::Fanout)
                    .await?,
            )
        } else {
            None
        };

        let (outbox, outgoing) = mpsc::channel(OUTBOX);
        self.messaging.set_link(Link { outbox, worlds });

        let linked = Linked::of(self);
        let plugins: Plugins = Arc::clone(&linked.plugins);
        console::link(linked);
        let mut tasks = self.tasks();
        tasks.spawn(publish(broker.clone(), outgoing));
        tasks.spawn(serve(Arc::clone(&plugins), instance));
        tasks.spawn(serve(Arc::clone(&plugins), any));
        tasks.spawn(cast(Arc::clone(&plugins), every));
        tasks.spawn(answer_admin(
            Arc::clone(&plugins),
            Arc::clone(&self.reloader),
            admin,
        ));
        if let Some(rows_changed) = rows_changed {
            tasks.spawn(kv::follow(Arc::clone(&plugins), rows_changed));
        }
        if let Some(changes) = changes {
            let messaging = Arc::clone(&self.messaging);
            tasks.spawn(follow_servers(
                broker.clone(),
                Arc::clone(&plugins),
                messaging,
                changes,
            ));
        }

        for plugin in plugins.iter() {
            for prefix in plugin.unloaded_watches() {
                if let Err(error) = plugin.load_watch(prefix) {
                    let _entered = plugin.log.span().enter();
                    warn!("kv-watch not copied until it is called again: {error:?}");
                }
            }
        }

        Ok(())
    }

    fn tasks(&self) -> MutexGuard<'_, JoinSet<()>> {
        self.tasks.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Sends in queue order; requests wait for their answer off the queue.
async fn publish(broker: Broker, mut outgoing: mpsc::Receiver<Outgoing>) {
    let kv = Arc::new(kv_route(&broker));
    let mut requests = JoinSet::new();
    while let Some(next) = outgoing.recv().await {
        while requests.try_join_next().is_some() {}

        match next {
            Outgoing::Send { route, message } => {
                let sent = broker.publish(&route, &message, &Context::default()).await;
                if let Err(error) = sent {
                    debug!("plugin message to {} dropped: {error}", message.to_plugin);
                }
            }
            Outgoing::Kv { request, answer } => {
                let (broker, route) = (broker.clone(), Arc::clone(&kv));
                requests.spawn(async move {
                    let replied = broker.request(&route, &request, &Context::default()).await;
                    answer(kv_answer(replied));
                });
            }
            Outgoing::Request { route, message, timeout, answer } => {
                let broker = broker.clone();
                requests.spawn(async move {
                    let context = Context::default();
                    let replied = broker
                        .request_with_timeout(&route, &message, &context, timeout)
                        .await;
                    answer(answer_of(replied));
                });
            }
            Outgoing::Admin { request, answer } => {
                let router = AdminRouter::new(broker.clone());
                requests.spawn(async move { answer(op_answer(router.run(*request).await)) });
            }
        }
    }
}

/// One plugin message subject: a one-way message or a request, told apart by its reply inbox.
async fn serve(plugins: Plugins, mut service: Service<PluginMessage, PluginReply>) {
    let mut answers = JoinSet::new();
    while let Some(request) = service.next().await {
        while answers.try_join_next().is_some() {}

        let (message, sender, _, responder) = request.into_parts();
        if !responder.wants_reply() {
            deliver(&plugins, message, &sender);
            continue;
        }

        let to = message.to_plugin.clone();
        let asked = ask(&plugins, message, &sender);
        answers.spawn(async move {
            let reply = match asked {
                Ok(answer) => match answer.await {
                    Ok(answered) => reply_of(answered),
                    Err(_) => refusal(PluginReplyStatus::UNAVAILABLE, STOPPED.into()),
                },
                Err(refused) => refused,
            };
            if let Err(error) = responder.reply(&reply).await {
                debug!("answer to a request for plugin {to} not sent: {error}");
            }
        });
    }
}

/// One at a time, so two reloads of a plugin never race.
async fn answer_admin(
    plugins: Plugins,
    reloader: Arc<Reloader>,
    mut service: Service<PluginAdminReq, PluginAdminRsp>,
) {
    while let Some(request) = service.next().await {
        let (asked, _, _, responder) = request.into_parts();
        let plugins = Arc::clone(&plugins);
        let reloader = Arc::clone(&reloader);
        let answered =
            tokio::task::spawn_blocking(move || admin::answer(&plugins, &reloader, &asked)).await;
        let answer = answered.unwrap_or_else(|_| {
            warn!("a plugin admin call panicked");
            PluginAdminRsp {
                result: PluginAdminResult::FAILED,
                error: "the plugin host panicked".to_owned(),
                ..PluginAdminRsp::default()
            }
        });
        if let Err(error) = responder.reply(&answer).await {
            debug!("plugin admin answer not sent: {error}");
        }
    }
}

async fn cast(plugins: Plugins, mut every: Subscription<PluginMessage>) {
    while let Some(incoming) = every.next().await {
        deliver(&plugins, incoming.message, &incoming.sender);
    }
}

/// Keeps `peers` current from node and raises `node.server_changed` for its listeners.
async fn follow_servers(
    broker: Broker,
    plugins: Plugins,
    messaging: Arc<Messaging>,
    mut changes: Subscription<ServerChangedNotify>,
) {
    let follow = async {
        while let Some(incoming) = changes.next().await {
            let change = messaging.peers().changed(&incoming.message);
            if let Some(change) = change {
                raise_server_changed(&plugins, &change);
            }
        }
    };

    tokio::join!(list_servers(&broker, &messaging), follow);
}

/// Asks node until it answers, waiting longer after each miss.
async fn list_servers(broker: &Broker, messaging: &Messaging) {
    let route = broker.route(&node::SERVER_LIST);
    let mut wait = LIST_RETRY_FIRST;
    loop {
        let listed = broker
            .request(&route, &ListServersReq::default(), &Context::default())
            .await;
        match listed {
            Ok(listed) if listed.retcode == Retcode::SUCC.0 => {
                messaging.peers().listed(&listed.servers);
                return;
            }
            Ok(listed) => debug!("node refused the server list: retcode {}", listed.retcode),
            Err(error) => debug!("node did not list the servers: {error}"),
        }

        tokio::time::sleep(wait).await;
        wait = (wait * 2).min(LIST_RETRY_MAX);
    }
}

fn raise_server_changed(plugins: &Plugins, change: &ServerChange) {
    let kind = EventKind::NodeServerChanged;
    role::raise(plugins, kind, || Event::NodeServerChanged(*change));
}

fn plugins_use_kv(plugins: &[Arc<LoadedPlugin>]) -> bool {
    let node = PermissionNode::parse(STORAGE_KV).expect("a valid node");

    plugins
        .iter()
        .any(|plugin| plugin.code().capabilities().allows(&node))
}

/// The plugin a message names, if it takes messages here.
fn receiver<'a>(plugins: &'a Plugins, to_plugin: &str) -> Option<&'a Arc<LoadedPlugin>> {
    let plugin = plugins
        .iter()
        .find(|plugin| plugin.id().as_str() == to_plugin)?;

    plugin.receives().then_some(plugin)
}

fn deliver(plugins: &Plugins, message: PluginMessage, sender: &Sender) {
    let Some(plugin) = receiver(plugins, &message.to_plugin) else {
        debug!(
            "plugin message for {}, which takes none here, dropped",
            message.to_plugin
        );
        return;
    };

    if let Err(error) = plugin.post_to_service(wit_message(message, sender)) {
        debug!("plugin message for {} dropped: {error:?}", plugin.id());
    }
}

/// Queues the request on the plugin's service instance, or refuses it at once.
fn ask(
    plugins: &Plugins,
    message: PluginMessage,
    sender: &Sender,
) -> Result<oneshot::Receiver<Answered>, PluginReply> {
    let Some(plugin) = receiver(plugins, &message.to_plugin) else {
        return Err(refusal(PluginReplyStatus::NOT_LOADED, String::new()));
    };

    let message = wit_message(message, sender);
    let (answered, answer) = oneshot::channel();
    let queued = plugin.run_on_service(move |instance| {
        let _ = answered.send(instance.on_request(&message));
    });
    queued.map_err(|error| refusal(PluginReplyStatus::UNAVAILABLE, format!("{error:?}")))?;

    Ok(answer)
}

fn reply_of(answered: Answered) -> PluginReply {
    match answered {
        Ok(Ok(payload)) if payload.len() > MAX_PAYLOAD_BYTES => refusal(
            PluginReplyStatus::FAILED,
            format!("answers are at most {MAX_PAYLOAD_BYTES} bytes"),
        ),
        Ok(Ok(payload)) => PluginReply { payload, ..PluginReply::default() },
        Ok(Err(error)) => {
            let error = error.chars().take(MAX_ERROR_CHARS).collect();
            refusal(PluginReplyStatus::FAILED, error)
        }
        Err(error) => refusal(PluginReplyStatus::UNAVAILABLE, error.to_string()),
    }
}

fn refusal(status: PluginReplyStatus, error: String) -> PluginReply {
    PluginReply { status, error, ..PluginReply::default() }
}

/// The sender's server comes from the envelope its host filled in, never from the plugin.
fn wit_message(message: PluginMessage, sender: &Sender) -> Message {
    let sender = WitSender {
        plugin: message.from_plugin,
        service: wit_service(sender.kind),
        server_id: sender.id.get(),
        region: region(&sender.scope),
        incarnation: sender.incarnation.get(),
        world: None,
    };

    Message {
        sender,
        channel: message.channel,
        payload: message.payload,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use open_shen_i18n::Locale;
    use open_shen_transport::hub::serve_hub;
    use open_shen_transport::proto::{ServerChange, ServerInfo};
    use open_shen_transport::{
        BackendConfig, BrokerConfig, Identity, InProcessBus, Region, ServerId, ServiceKind,
    };
    use tokio::sync::Semaphore;
    use tokio_util::sync::CancellationToken;

    use super::*;
    use crate::imports::messages::{Answer, ToWorld};
    use crate::testing::game_server;
    use crate::testing::{TestPlugins, broker, clock, eventually, local, plugin, state, worlds};
    use crate::wit::host::{Host as _, LocalTarget};
    use crate::wit::messages::{Host as _, Target};
    use crate::wit::replies::Reply;
    use crate::wit::types::{HostError, InstanceKind, ServerRef, ServiceKind as WitKind};

    const PINGER: &str =
        "requires = [\"message.send.ponger\", \"command.register\", \"storage.local\"]";
    const PINGER_GRANTS: &str = "message.send.ponger,command.register,storage.local";
    const PONGER: &str = "requires = [\"message.receive\", \"storage.local\"]";
    const PONGER_GRANTS: &str = "message.receive,storage.local";
    const CHANGED: &str = "event.node.node.server_changed";
    const WORLD: u64 = 7;

    fn ping(channel: &str, payload: &[u8]) -> Message {
        let sender = WitSender {
            plugin: "test".into(),
            service: WitKind::Game,
            server_id: 1,
            region: None,
            incarnation: 0,
            world: None,
        };

        Message {
            sender,
            channel: channel.into(),
            payload: payload.to_vec(),
        }
    }

    fn game(server_id: u32) -> Target {
        Target::Instance(ServerRef { kind: WitKind::Game, server_id })
    }

    #[tokio::test]
    async fn pinger_asks_ponger_through_the_broker_and_keeps_its_pong() {
        let bus = InProcessBus::new();
        let mut plugins = TestPlugins::new("link-round-trip");
        plugins.add("pinger", "pinger", PINGER, PINGER_GRANTS);
        plugins.add("ponger", "ponger", PONGER, PONGER_GRANTS);
        let host = plugins.host();
        assert!(host.failed().is_empty(), "{:?}", host.failed());
        host.connect(&broker(&bus, 1), None).await.unwrap();

        plugin(&host, "pinger")
            .post_to_service(ping("go", b"!"))
            .unwrap();

        let answer = eventually(|| local(&host, "pinger", "answer")).await;
        assert_eq!(answer, "pong!");
    }

    #[tokio::test]
    async fn a_message_names_the_sending_plugin_and_server_from_the_envelope() {
        let bus = InProcessBus::new();
        let mut sending = TestPlugins::new("link-sender-1");
        sending.add("pinger", "pinger", PINGER, PINGER_GRANTS);
        let mut receiving = TestPlugins::new("link-sender-2");
        receiving.add("ponger", "ponger", PONGER, PONGER_GRANTS);
        let (one, two) = (sending.host_on(1), receiving.host_on(2));
        one.connect(&broker(&bus, 1), None).await.unwrap();
        two.connect(&broker(&bus, 2), None).await.unwrap();

        let mut pinger = state(&one, "pinger", InstanceKind::Service);
        pinger
            .send("ponger".into(), game(2), "hello".into(), b"x".to_vec())
            .unwrap();

        let last = eventually(|| local(&two, "ponger", "last")).await;
        assert_eq!(last, "pinger ServiceKind::Game 1 hello");
    }

    #[tokio::test]
    async fn a_connected_host_is_on_the_console_until_it_drops() {
        let bus = InProcessBus::new();
        let mut plugins = TestPlugins::new("link-console");
        plugins.add("console_listed", "noop", "", "");
        let host = plugins.host_on(3);
        host.connect(&broker(&bus, 3), None).await.unwrap();
        let listed = || {
            let (Ok(lines) | Err(lines)) =
                console::run_console(&console::ConsoleCommand::List, Locale::EnUs);
            lines.iter().any(|line| line.contains(" console_listed "))
        };
        assert!(listed());

        drop(host);

        assert!(!listed());
    }

    #[tokio::test]
    async fn a_request_for_a_plugin_not_loaded_there_answers_not_loaded() {
        let bus = InProcessBus::new();
        let mut sending = TestPlugins::new("link-not-loaded-1");
        sending.add("pinger", "pinger", PINGER, PINGER_GRANTS);
        let receiving = TestPlugins::new("link-not-loaded-2");
        let (one, two) = (sending.host_on(1), receiving.host_on(2));
        let (post, delivered) = worlds();
        one.connect(&broker(&bus, 1), Some(post)).await.unwrap();
        two.connect(&broker(&bus, 2), None).await.unwrap();

        let mut pinger = state(&one, "pinger", InstanceKind::World(WORLD));
        let asked = pinger.request("ponger".into(), game(2), "ping".into(), Vec::new(), 0);
        let ticket = asked.unwrap();

        let (plugin, world, _, delivery) = eventually(|| delivered.try_recv().ok()).await;
        assert_eq!((plugin.as_str(), world), ("pinger", WORLD));
        assert!(matches!(
            delivery,
            ToWorld::Reply(answered, Reply::Message(Err(HostError::NotLoaded))) if answered == ticket
        ));
    }

    #[tokio::test]
    async fn a_thread_instances_answer_goes_to_its_world_and_thread() {
        let bus = InProcessBus::new();
        let mut sending = TestPlugins::new("link-thread-1");
        sending.add("pinger", "pinger", PINGER, PINGER_GRANTS);
        let receiving = TestPlugins::new("link-thread-2");
        let (one, two) = (sending.host_on(1), receiving.host_on(2));
        let (post, delivered) = worlds();
        one.connect(&broker(&bus, 1), Some(post)).await.unwrap();
        two.connect(&broker(&bus, 2), None).await.unwrap();

        let mut pinger = state(&one, "pinger", InstanceKind::Thread(3));
        pinger.world = Some(WORLD);
        let asked = pinger.request("ponger".into(), game(2), "ping".into(), Vec::new(), 0);
        let ticket = asked.unwrap();

        let (_, world, thread, delivery) = eventually(|| delivered.try_recv().ok()).await;
        assert_eq!((world, thread), (WORLD, Some(3)));
        assert!(matches!(delivery, ToWorld::Reply(answered, _) if answered == ticket));
    }

    #[tokio::test]
    async fn a_request_to_a_server_nobody_runs_answers_not_loaded() {
        let bus = InProcessBus::new();
        let mut plugins = TestPlugins::new("link-no-server");
        plugins.add("pinger", "pinger", PINGER, PINGER_GRANTS);
        let host = plugins.host();
        let (post, delivered) = worlds();
        host.connect(&broker(&bus, 1), Some(post)).await.unwrap();

        let mut pinger = state(&host, "pinger", InstanceKind::World(WORLD));
        pinger
            .request("ponger".into(), game(9), "ping".into(), Vec::new(), 0)
            .unwrap();

        let (_, _, _, delivery) = eventually(|| delivered.try_recv().ok()).await;
        assert!(matches!(
            delivery,
            ToWorld::Reply(_, Reply::Message(Err(HostError::NotLoaded)))
        ));
    }

    #[tokio::test]
    async fn a_request_nobody_answers_times_out_after_the_wait_it_asked_for() {
        let bus = InProcessBus::new();
        let mut plugins = TestPlugins::new("link-timeout");
        plugins.add("pinger", "pinger", PINGER, PINGER_GRANTS);
        let host = plugins.host();
        let (post, delivered) = worlds();
        host.connect(&broker(&bus, 1), Some(post)).await.unwrap();
        let silent = broker(&bus, 2);
        let target = PluginTarget::Instance(ServiceKind::Game, ServerId::new(2).unwrap());
        let route = target.request_route(silent.scope()).unwrap();
        let mut held = silent.serve(&route, target.delivery()).await.unwrap();
        tokio::spawn(async move {
            let mut unanswered = Vec::new();
            while let Some(request) = held.next().await {
                unanswered.push(request);
            }
        });

        let mut pinger = state(&host, "pinger", InstanceKind::World(WORLD));
        let asked = Instant::now();
        pinger
            .request("ponger".into(), game(2), "ping".into(), Vec::new(), 50)
            .unwrap();
        let (_, _, _, delivery) = eventually(|| delivered.try_recv().ok()).await;

        assert!(matches!(
            delivery,
            ToWorld::Reply(_, Reply::Message(Err(HostError::Timeout)))
        ));
        assert!(asked.elapsed() < Duration::from_secs(1));
    }

    #[tokio::test]
    async fn a_message_to_every_game_reaches_the_plugin_on_each() {
        let bus = InProcessBus::new();
        let mut sending = TestPlugins::new("link-every-1");
        sending.add("pinger", "pinger", PINGER, PINGER_GRANTS);
        let mut second = TestPlugins::new("link-every-2");
        second.add("ponger", "ponger", PONGER, PONGER_GRANTS);
        let mut third = TestPlugins::new("link-every-3");
        third.add("ponger", "ponger", PONGER, PONGER_GRANTS);
        let hosts = [sending.host_on(1), second.host_on(2), third.host_on(3)];
        for (server, host) in (1..).zip(&hosts) {
            host.connect(&broker(&bus, server), None).await.unwrap();
        }

        let mut pinger = state(&hosts[0], "pinger", InstanceKind::Service);
        let every = Target::Every(WitKind::Game);
        pinger
            .send("ponger".into(), every, "hello".into(), Vec::new())
            .unwrap();

        for host in &hosts[1..] {
            let last = eventually(|| local(host, "ponger", "last")).await;
            assert_eq!(last, "pinger ServiceKind::Game 1 hello");
        }
    }

    #[tokio::test]
    async fn a_server_node_reports_reaches_a_plugin_listening_for_it() {
        let bus = InProcessBus::new();
        let mut plugins = TestPlugins::new("link-server-changed");
        let requires =
            format!("requires = [\"message.receive\", \"storage.local\", \"{CHANGED}\"]");
        plugins.add(
            "ponger",
            "ponger",
            &requires,
            &format!("{PONGER_GRANTS},{CHANGED}"),
        );
        let host = plugins.host();
        host.connect(&broker(&bus, 1), None).await.unwrap();

        let scope = Scope::Region(Region::new("dev").unwrap());
        let identity = Identity::new(scope, ServiceKind::Node, ServerId::new(1).unwrap());
        let config: BrokerConfig = toml::from_str("kind = \"in_process\"").unwrap();
        let node = Broker::in_process(&bus, identity.unwrap(), &config);
        let server = ServerInfo {
            kind: ServiceKind::Gate as u32,
            server_id: 4,
            ..ServerInfo::default()
        };
        let notify = ServerChangedNotify {
            server: Some(server),
            change: ServerChange::UP,
            ..ServerChangedNotify::default()
        };
        let topic = node.topic(&node::SERVER_CHANGED);
        node.publish(&topic, &notify, &Context::default())
            .await
            .unwrap();
        let changed = eventually(|| local(&host, "ponger", "changed")).await;

        assert_eq!(changed, "ServiceKind::Gate 4 ServerState::Up");
    }

    #[tokio::test]
    async fn post_local_goes_from_a_world_to_the_service_and_back() {
        let bus = InProcessBus::new();
        let mut plugins = TestPlugins::new("link-post-local");
        plugins.add("ponger", "ponger", PONGER, PONGER_GRANTS);
        let host = plugins.host();
        let (post, delivered) = worlds();
        host.connect(&broker(&bus, 1), Some(post)).await.unwrap();

        let mut world = state(&host, "ponger", InstanceKind::World(WORLD));
        world
            .post_local(LocalTarget::Service, "up".into(), Vec::new())
            .unwrap();
        let mut service = state(&host, "ponger", InstanceKind::Service);
        let down = LocalTarget::World(WORLD);
        service
            .post_local(down, "down".into(), b"d".to_vec())
            .unwrap();

        let last = eventually(|| local(&host, "ponger", "last")).await;
        assert_eq!(last, "ponger ServiceKind::Game 1 up");
        let (plugin, world, _, delivery) = delivered.try_recv().unwrap();
        assert_eq!((plugin.as_str(), world), ("ponger", WORLD));
        let ToWorld::Message(message) = delivery else {
            panic!("{delivery:?}");
        };
        assert_eq!(
            (message.channel.as_str(), &message.payload[..]),
            ("down", &b"d"[..])
        );
    }

    /// `pinger` on server 1 asking `ponger` on server 2, `in_flight` requests at a time.
    struct Measured {
        per_second: f64,
        median: Duration,
        p99: Duration,
        failed: usize,
    }

    /// Fed to the outbox directly, so the plugin's 200-a-second bucket stays out of it.
    async fn measure(one: &Broker, two: &Broker, test: &str, in_flight: usize) -> Measured {
        const REQUESTS: usize = 20_000;
        let mut plugins = TestPlugins::new(&format!("{test}-1"));
        plugins.add("pinger", "pinger", PINGER, PINGER_GRANTS);
        let mut others = TestPlugins::new(&format!("{test}-2"));
        others.add("ponger", "ponger", PONGER, PONGER_GRANTS);
        let (sending, answering) = (plugins.host_on(1), others.host_on(2));
        sending.connect(one, None).await.unwrap();
        answering.connect(two, None).await.unwrap();

        let outbox = plugin(&sending, "pinger")
            .messaging
            .link()
            .unwrap()
            .outbox
            .clone();
        let target = PluginTarget::Instance(ServiceKind::Game, ServerId::new(2).unwrap());
        let permits = Arc::new(Semaphore::new(in_flight));
        let (answered, mut answers) = mpsc::unbounded_channel();
        let started = Instant::now();
        for _ in 0..REQUESTS {
            let permit = Arc::clone(&permits).acquire_owned().await.unwrap();
            let answered = answered.clone();
            let asked = Instant::now();
            let answer: Answer = Box::new(move |answer| {
                drop(permit);
                let _ = answered.send((answer.is_ok(), asked.elapsed()));
            });
            let message = PluginMessage {
                to_plugin: "ponger".into(),
                from_plugin: "pinger".into(),
                channel: "ping".into(),
                ..PluginMessage::default()
            };
            let route = target.request_route(one.scope()).unwrap();
            let timeout = Duration::from_secs(5);
            let request = Outgoing::Request { route, message, timeout, answer };
            assert!(outbox.send(request).await.is_ok());
        }

        let mut taken = Vec::with_capacity(REQUESTS);
        let mut failed = 0;
        for _ in 0..REQUESTS {
            let (ok, took) = answers.recv().await.unwrap();
            failed += usize::from(!ok);
            taken.push(took);
        }
        let per_second = REQUESTS as f64 / started.elapsed().as_secs_f64();
        taken.sort();

        Measured {
            per_second,
            median: taken[REQUESTS / 2],
            p99: taken[REQUESTS * 99 / 100],
            failed,
        }
    }

    fn report(path: &str, throughput: &Measured, round_trip: &Measured) {
        println!(
            "plugin_messages {path}: {:.0} requests/s with 256 in flight ({} failed); \
             one at a time, round trip median {:?}, p99 {:?} ({} failed)",
            throughput.per_second,
            throughput.failed,
            round_trip.median,
            round_trip.p99,
            round_trip.failed
        );
    }

    /// Run with `--release --ignored --nocapture`: both hosts share this process, the hub too.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "a benchmark, run by hand in release"]
    async fn plugin_messages() {
        let bus = InProcessBus::new();
        let throughput = measure(&broker(&bus, 1), &broker(&bus, 2), "bench-bus", 256).await;
        let bus = InProcessBus::new();
        let round_trip = measure(&broker(&bus, 1), &broker(&bus, 2), "bench-bus-one", 1).await;
        report("in process", &throughput, &round_trip);

        let socket =
            std::env::temp_dir().join(format!("open-shen-bench-{}.sock", std::process::id()));
        let text = format!(
            "kind = \"hub\"\n[hub]\naddress = \"unix:{}\"\nserve = true",
            socket.display()
        );
        let config: BrokerConfig = toml::from_str(&text).unwrap();
        let BackendConfig::Hub { hub } = &config.backend else {
            unreachable!("built as a hub config");
        };
        let served = serve_hub(hub, CancellationToken::new()).await.unwrap();
        let connect = async |server| Broker::connect(&config, game_server(server)).await.unwrap();
        let throughput = measure(&connect(1).await, &connect(2).await, "bench-hub", 256).await;
        let round_trip = measure(&connect(1).await, &connect(2).await, "bench-hub-one", 1).await;
        served.stop().await;
        report("over the socket hub", &throughput, &round_trip);
    }

    #[test]
    fn a_world_instance_takes_a_message_posted_to_it() {
        let mut plugins = TestPlugins::new("link-deliver");
        plugins.add("ponger", "ponger", PONGER, PONGER_GRANTS);
        let host = plugins.host();
        let mut world = plugin(&host, "ponger").instance(InstanceKind::World(WORLD), clock());

        world.deliver(&ToWorld::Message(ping("down", b""))).unwrap();

        assert_eq!(
            local(&host, "ponger", "last").unwrap(),
            "test ServiceKind::Game 1 down"
        );
    }

    #[test]
    fn a_server_without_worlds_cannot_post_to_one() {
        let mut plugins = TestPlugins::new("link-no-worlds");
        plugins.add("ponger", "ponger", PONGER, PONGER_GRANTS);
        let host = plugins.host();

        let mut service = state(&host, "ponger", InstanceKind::Service);
        let posted = service.post_local(LocalTarget::World(WORLD), "down".into(), Vec::new());

        assert!(matches!(posted, Err(HostError::Unavailable(_))));
    }
}
