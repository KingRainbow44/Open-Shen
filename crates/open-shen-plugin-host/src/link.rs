//! A host's broker link: plugin messages in and out, and node's servers kept for `peers`.

use std::sync::{Arc, MutexGuard, PoisonError};

use open_shen_transport::catalogue::node;
use open_shen_transport::plugin::PluginTarget;
use open_shen_transport::proto::{
    ListServersReq, PluginMessage, PluginReply, PluginReplyStatus, ServerChangedNotify,
};
use open_shen_transport::{
    Broker, BrokerError, Context, Delivery, Scope, Sender, Service, Subscription,
};
use open_shen_types::Retcode;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinSet;
use tracing::debug;

use crate::host::PluginHost;
use crate::instance::CallError;
use crate::messages::{Link, MAX_PAYLOAD_BYTES, Messaging, OUTBOX, Outgoing, WorldPost, answer_of};
use crate::plugin::LoadedPlugin;
use crate::series::DEFERRED_DROPPED;
use crate::state::{region, wit_service};
use crate::wit::events::{Event, EventKind, ServerChange};
use crate::wit::messages::{Message, Sender as WitSender};

const STOPPED: &str = "the plugin's service instance stopped";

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
        let changes = match scope {
            Scope::Region(_) => {
                let topic = broker.topic(&node::SERVER_CHANGED);
                Some(broker.subscribe(&topic, Delivery::Fanout).await?)
            }
            Scope::Global => None,
        };

        let (outbox, outgoing) = mpsc::channel(OUTBOX);
        self.messaging.set_link(Link { outbox, worlds });

        let plugins: Plugins = self.plugins.clone().into();
        let mut tasks = self.tasks();
        tasks.spawn(publish(broker.clone(), outgoing));
        tasks.spawn(serve(Arc::clone(&plugins), instance));
        tasks.spawn(serve(Arc::clone(&plugins), any));
        tasks.spawn(cast(Arc::clone(&plugins), every));
        if let Some(changes) = changes {
            let messaging = Arc::clone(&self.messaging);
            tasks.spawn(follow_servers(broker.clone(), plugins, messaging, changes));
        }

        Ok(())
    }

    fn tasks(&self) -> MutexGuard<'_, JoinSet<()>> {
        self.tasks.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Sends in queue order; requests wait for their answer off the queue.
async fn publish(broker: Broker, mut outgoing: mpsc::Receiver<Outgoing>) {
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
    let route = broker.route(&node::SERVER_LIST);
    let listed = broker
        .request(&route, &ListServersReq::default(), &Context::default())
        .await;
    match listed {
        Ok(listed) if listed.retcode == Retcode::SUCC.0 => {
            messaging.peers().listed(&listed.servers);
        }
        Ok(listed) => debug!("node refused the server list: retcode {}", listed.retcode),
        Err(error) => debug!("node did not list the servers: {error}"),
    }

    while let Some(incoming) = changes.next().await {
        let change = messaging.peers().changed(&incoming.message);
        if let Some(change) = change {
            raise_server_changed(&plugins, &change);
        }
    }
}

fn raise_server_changed(plugins: &Plugins, change: &ServerChange) {
    let kind = EventKind::NodeServerChanged;
    for plugin in plugins.iter() {
        if plugin.registrations_mut().event_mode(kind).is_none() {
            continue;
        }

        let event = Event::NodeServerChanged(change.clone());
        let queued = plugin.run_on_service(move |instance| {
            // A fault is logged and counted by the instance.
            let _ = instance.on_event(&event);
        });
        if queued.is_err() {
            let id = plugin.id().to_string();
            metrics::counter!(DEFERRED_DROPPED, "plugin" => id).increment(1);
        }
    }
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
        Ok(Err(error)) => refusal(PluginReplyStatus::FAILED, error),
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
    use std::time::Duration;

    use open_shen_transport::{BrokerConfig, InProcessBus};

    use super::*;
    use crate::messages::ToWorld;
    use crate::state::InstanceState;
    use crate::testing::{TestPlugins, clock, game_server};
    use crate::wit::host::{Host as _, LocalTarget};
    use crate::wit::messages::{Host as _, Target};
    use crate::wit::replies::Reply;
    use crate::wit::types::{HostError, InstanceKind, ServerRef, ServiceKind as WitKind};

    const PINGER: &str =
        "requires = [\"message.send.ponger\", \"command.register\", \"storage.local\"]";
    const PINGER_GRANTS: &str = "message.send.ponger,command.register,storage.local";
    const PONGER: &str = "requires = [\"message.receive\", \"storage.local\"]";
    const PONGER_GRANTS: &str = "message.receive,storage.local";
    const WORLD: u64 = 7;

    fn broker(bus: &InProcessBus, server: u32) -> Broker {
        let config: BrokerConfig = toml::from_str("kind = \"in_process\"").unwrap();
        Broker::in_process(bus, game_server(server), &config)
    }

    /// Polls `found` until it gives something.
    async fn eventually<T>(mut found: impl FnMut() -> Option<T>) -> T {
        for _ in 0..500 {
            if let Some(value) = found() {
                return value;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("nothing arrived in time");
    }

    fn plugin<'a>(host: &'a PluginHost, id: &str) -> &'a Arc<LoadedPlugin> {
        let mut plugins = host.plugins().iter();

        plugins.find(|plugin| plugin.id().as_str() == id).unwrap()
    }

    fn local(host: &PluginHost, id: &str, key: &str) -> Option<String> {
        let value = plugin(host, id).local().get(key)?;

        Some(String::from_utf8(value).unwrap())
    }

    fn state(host: &PluginHost, id: &str, kind: InstanceKind) -> InstanceState {
        InstanceState::new(Arc::clone(plugin(host, id)), kind, clock()).unwrap()
    }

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

    /// Hands every world delivery to the returned receiver.
    fn worlds() -> (WorldPost, std::sync::mpsc::Receiver<(String, u64, ToWorld)>) {
        let (deliveries, delivered) = std::sync::mpsc::channel();
        let deliveries = std::sync::Mutex::new(deliveries);
        let post: WorldPost = Box::new(move |plugin, world, delivery| {
            let sent = deliveries
                .lock()
                .unwrap()
                .send((plugin.to_string(), world, delivery));
            sent.map_err(|_| HostError::NotLoaded)
        });

        (post, delivered)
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

        let (plugin, world, delivery) = eventually(|| delivered.try_recv().ok()).await;
        assert_eq!((plugin.as_str(), world), ("pinger", WORLD));
        assert!(matches!(
            delivery,
            ToWorld::Reply(answered, Reply::Message(Err(HostError::NotLoaded))) if answered == ticket
        ));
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

        let (_, _, delivery) = eventually(|| delivered.try_recv().ok()).await;
        assert!(matches!(
            delivery,
            ToWorld::Reply(_, Reply::Message(Err(HostError::NotLoaded)))
        ));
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
        let (plugin, world, delivery) = delivered.try_recv().unwrap();
        assert_eq!((plugin.as_str(), world), ("ponger", WORLD));
        let ToWorld::Message(message) = delivery else {
            panic!("{delivery:?}");
        };
        assert_eq!(
            (message.channel.as_str(), &message.payload[..]),
            ("down", &b"d"[..])
        );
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
