//! Server plugins at the gate: session events, the token check and per-session packet hooks.

use std::num::NonZeroU32;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

use arc_swap::{ArcSwap, Guard};
use open_shen_bootstrap::PluginsConfig;
use open_shen_i18n::Locale;
use open_shen_plugin_host::wit::events::{
    Check, CheckKind, Event, EventKind, SessionClose, SessionLogin, SessionOpen, SessionToken,
    SessionVersion, Verdict,
};
use open_shen_plugin_host::wit::packets::Direction;
use open_shen_plugin_host::wit::types::InstanceKind;
use open_shen_plugin_host::{
    Clock, ConsoleCommand, DEFERRED_DROPPED, Kept, PacketHooks, PluginHost, PluginInstance,
    Registrations, Sent, SessionRef, run_console,
};
use open_shen_proto::MessageKind;
use open_shen_transport::{Broker, BrokerError, Identity};
use open_shen_types::UnixMillis;
use tracing::{info, warn};

/// Every event the gate raises; a plugin subscribing to another fails its `init`.
const RAISED: &[EventKind] = &[
    EventKind::SessionOpened,
    EventKind::SessionVersionDetected,
    EventKind::SessionLoggedIn,
    EventKind::SessionClosed,
];

/// The plugins loaded for the gate, each with its own gate workers.
pub(crate) struct GatePlugins {
    host: PluginHost,
    /// By plugin, then worker.
    workers: Vec<Vec<Mutex<PluginInstance>>>,
    routing: ArcSwap<Routing>,
}

/// What the service instances registered, rebuilt after a reload.
struct Routing {
    /// The host's reload count when built.
    generation: u64,
    registrations: Vec<Registrations>,
    to_server: PacketHooks,
    to_client: PacketHooks,
}

impl Routing {
    fn new(host: &PluginHost) -> Self {
        // Read before the registrations, so a reload landing between them rebuilds once more.
        let generation = host.reloaded();
        let registrations: Vec<Registrations> = host
            .plugins()
            .iter()
            .map(|plugin| plugin.registrations())
            .collect();
        let to_server = PacketHooks::new(&registrations, Direction::ToServer);
        let to_client = PacketHooks::new(&registrations, Direction::ToClient);

        Self { generation, registrations, to_server, to_client }
    }

    fn hooks(&self, direction: Direction) -> &PacketHooks {
        match direction {
            Direction::ToServer => &self.to_server,
            Direction::ToClient => &self.to_client,
        }
    }
}

impl GatePlugins {
    /// None when no plugin loaded for the gate, so sessions never look for hooks.
    pub fn load(config: &PluginsConfig, identity: &Identity) -> Option<Arc<Self>> {
        if config.enabled.is_empty() {
            return None;
        }

        let clock: Clock = Arc::new(|| UnixMillis::now().0);
        let host = PluginHost::new(config, identity, clock.clone(), RAISED);
        if host.is_empty() {
            warn!("no enabled plugin loaded, so the gate runs without plugins");
            return None;
        }

        let plugins = Self::new(host, &clock);
        info!(count = plugins.host.plugins().len(), "plugins loaded");

        Some(Arc::new(plugins))
    }

    /// Links the plugins to the broker; the gate runs no worlds to post to.
    pub(crate) async fn connect(&self, broker: &Broker) -> Result<(), BrokerError> {
        self.host.connect(broker, None).await
    }

    fn new(host: PluginHost, clock: &Clock) -> Self {
        let routing = Routing::new(&host);
        let workers = host
            .plugins()
            .iter()
            .zip(&routing.registrations)
            .map(|(plugin, registration)| {
                let count = plugin.config().workers.unwrap_or_else(default_workers);
                let worker = |index| {
                    let mut worker = plugin.instance(InstanceKind::Worker(index), clock.clone());
                    // Now, so no session waits out an instantiation under the worker's lock.
                    if uses_workers(registration) {
                        worker.warm_up();
                    }
                    Mutex::new(worker)
                };
                (0..count.get()).map(worker).collect()
            })
            .collect();

        Self {
            host,
            workers,
            routing: ArcSwap::from_pointee(routing),
        }
    }

    /// The current registrations, rebuilt here first when a reload has happened since.
    fn routing(&self) -> Guard<Arc<Routing>> {
        let current = self.routing.load();
        if current.generation == self.host.reloaded() {
            return current;
        }

        let rebuilt = Arc::new(Routing::new(&self.host));
        self.routing.store(Arc::clone(&rebuilt));

        Guard::from_inner(rebuilt)
    }

    pub fn session_opened(&self, session: u64, address: String) {
        let open = SessionOpen { session, address };
        self.raise(EventKind::SessionOpened, || Event::SessionOpened(open));
    }

    pub fn version_detected(&self, session: u64, version: &str) {
        let detected = SessionVersion { session, version: version.to_owned() };
        self.raise(EventKind::SessionVersionDetected, || {
            Event::SessionVersionDetected(detected)
        });
    }

    pub fn logged_in(&self, session: u64, uid: u32) {
        let login = SessionLogin { session, uid };
        self.raise(EventKind::SessionLoggedIn, || Event::SessionLoggedIn(login));
    }

    pub fn closed(&self, session: SessionRef) {
        let close = SessionClose { session: session.session, uid: session.uid };
        self.raise(EventKind::SessionClosed, || Event::SessionClosed(close));
    }

    /// Queues the event for every listener's service instance: the gate has no world to stop.
    fn raise(&self, kind: EventKind, build: impl FnOnce() -> Event) {
        let routing = self.routing();
        let listening = |registration: &Registrations| registration.event_mode(kind).is_some();
        if !routing.registrations.iter().any(listening) {
            return;
        }

        let event = build();
        for (plugin, registration) in self.host.plugins().iter().zip(&routing.registrations) {
            if !listening(registration) {
                continue;
            }

            let event = event.clone();
            let posted = self.host.service(plugin.id()).map(|service| {
                // A fault is logged and counted by the instance.
                service.run(move |instance| {
                    let _ = instance.on_event(&event);
                })
            });
            if !matches!(posted, Some(Ok(()))) {
                let id = plugin.id().to_string();
                metrics::counter!(DEFERRED_DROPPED, "plugin" => id).increment(1);
            }
        }
    }

    /// The first plugin's refusal, asked on the session's worker in priority order.
    pub fn token_denied(&self, token: &SessionToken) -> Option<String> {
        let routing = self.routing();
        let answering = routing.registrations.iter().enumerate();
        let checkers = answering
            .filter(|(_, registration)| registration.answers_check(CheckKind::SessionToken))
            .map(|(plugin, _)| plugin);

        for plugin in checkers {
            let check = Check::SessionToken(token.clone());
            let verdict =
                self.on_worker(plugin, token.session, |instance| instance.on_check(&check));
            if let Verdict::Deny(reason) = verdict {
                return Some(reason);
            }
        }

        None
    }

    pub fn hears(&self, direction: Direction, kind: MessageKind) -> bool {
        self.routing().hooks(direction).hears(kind)
    }

    /// Runs the hooks on `body`, with what each plugin sent toward the session meanwhile.
    ///
    /// The plugin that injected the packet, `injected_by`, never sees it.
    pub fn hook(
        &self,
        direction: Direction,
        session: SessionRef,
        kind: MessageKind,
        body: &[u8],
        injected_by: Option<usize>,
    ) -> (Kept, Vec<(usize, Sent)>) {
        let mut sent = Vec::new();
        let routing = self.routing();
        let hooks = routing.hooks(direction);
        let kept = hooks.run(kind, body, session.uid, injected_by, |plugin, current| {
            let (action, sent_now) = self.on_worker(plugin, session.session, |instance| {
                instance.on_session_packet(session, direction, kind, current)
            });
            sent.extend(sent_now.into_iter().map(|one| (plugin, one)));

            Some(self.host.plugins()[plugin].accepted(kind, action))
        });

        (kept, sent)
    }

    fn on_worker<R>(
        &self,
        plugin: usize,
        session: u64,
        call: impl FnOnce(&mut PluginInstance) -> R,
    ) -> R {
        let workers = &self.workers[plugin];
        let worker = &workers[pin(session, workers.len())];

        call(&mut worker.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

/// Only packet hooks and the token check run on workers.
///
/// Events go to the service instance.
fn uses_workers(registration: &Registrations) -> bool {
    !registration.packet_hooks().is_empty() || registration.answers_check(CheckKind::SessionToken)
}

fn default_workers() -> NonZeroU32 {
    let parallelism = thread::available_parallelism().ok();

    parallelism
        .and_then(|count| NonZeroU32::try_from(count).ok())
        .unwrap_or(NonZeroU32::MIN)
}

/// The replies to a `plugin` stdin line, None for any other line.
pub(crate) fn console_line(line: &str) -> Option<Vec<String>> {
    let words: Vec<&str> = line.split_whitespace().collect();
    let [first, rest @ ..] = words.as_slice() else {
        return None;
    };
    if !first.eq_ignore_ascii_case("plugin") {
        return None;
    }

    // The gate has no console language of its own.
    let locale = Locale::EnUs;
    let Some(command) = ConsoleCommand::parse(rest) else {
        return Some(vec![console_usage()]);
    };
    let (Ok(lines) | Err(lines)) = run_console(&command, locale);

    Some(lines)
}

/// Also printed after the proto usage, so a gate operator learns the `plugin` lines.
pub(crate) fn console_usage() -> String {
    Locale::EnUs.text("operator-plugin-console-usage")
}

/// The worker a session's calls run on, the same one for the session's whole life.
fn pin(session: u64, workers: usize) -> usize {
    (session % workers as u64) as usize
}

#[cfg(test)]
pub(crate) mod testing {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::mpsc;
    use std::time::Duration;

    use open_shen_bootstrap::PluginConfig;
    use open_shen_plugin_host::wit::commands::{CommandCall, CommandReply};
    use open_shen_transport::{Region, Scope, ServerId, ServiceKind};
    use open_shen_types::PermissionSet;

    use super::*;

    const FIXTURES: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../open-shen-plugin-sdk/fixtures"
    );
    /// A debug build can spend the real 1 ms worker budget before the guest does anything.
    const TEST_DEADLINE_MS: u32 = 1_000;
    const REPLY_WAIT: Duration = Duration::from_secs(10);
    pub const TOKEN_CHECK: &str = "check.gate.session.token";
    /// What the `session_log` fixture asks for.
    pub const SESSION_LOG: &[&str] = &[
        "command.register",
        "event.gate.session.closed",
        "event.gate.session.logged_in",
        "event.gate.session.opened",
        "event.gate.session.version_detected",
    ];

    /// A plugins dir under the system temp dir, removed on drop.
    pub struct Fixtures {
        dir: PathBuf,
        config: PluginsConfig,
    }

    impl Fixtures {
        pub fn new(test: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "open-shen-gate-plugins-{}-{test}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&dir);
            let config = PluginsConfig {
                dir: dir.join("plugins"),
                cache_dir: dir.join("cache"),
                ..PluginsConfig::default()
            };

            Self { dir, config }
        }

        /// `fixture` as plugin `id` with `config`, asking for and granted `nodes`.
        pub fn add(mut self, id: &str, fixture: &str, nodes: &[&str], config: &str) -> Self {
            let folder = self.config.dir.join(id);
            fs::create_dir_all(&folder).unwrap();
            let requires: Vec<String> = nodes.iter().map(|node| format!("\"{node}\"")).collect();
            let manifest = format!(
                "id = \"{id}\"\nversion = \"1.0.0\"\napi = \"0.1\"\nservices = [\"gate\"]\n\
                 requires = [{}]\n",
                requires.join(", ")
            );
            fs::write(folder.join("plugin.toml"), manifest).unwrap();
            let wasm = Path::new(FIXTURES).join(format!("{fixture}.wasm"));
            fs::write(folder.join("plugin.wasm"), fs::read(wasm).unwrap()).unwrap();

            let operator = PluginConfig {
                grants: PermissionSet::parse(&nodes.join(",")).unwrap(),
                deadline_ms: NonZeroU32::new(TEST_DEADLINE_MS),
                workers: NonZeroU32::new(2),
                config: config.to_owned(),
                ..PluginConfig::default()
            };
            self.config.plugins.insert(id.to_owned(), operator);
            self.config.enabled.push(id.to_owned());

            self
        }

        pub fn load(&self) -> Option<Arc<GatePlugins>> {
            GatePlugins::load(&self.config, &identity())
        }
    }

    impl Drop for Fixtures {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    /// The lines the first plugin, a `session_log`, logged so far.
    pub fn logged(plugins: &GatePlugins) -> Vec<String> {
        let call = CommandCall {
            id: 0,
            path: vec!["sessions".into()],
            args: Vec::new(),
            caller: None,
            target: None,
        };
        let (answer, answered) = mpsc::channel();
        let service = plugins
            .host
            .service(plugins.host.plugins()[0].id())
            .unwrap();
        // Queued behind the events raised before it, on the same thread.
        service
            .run(move |instance| {
                let _ = answer.send(instance.on_command(&call));
            })
            .unwrap();

        let Ok(CommandReply::Output(output)) = answered.recv_timeout(REPLY_WAIT).unwrap() else {
            panic!("`sessions` answers with its lines");
        };
        let text: String = output
            .lines
            .iter()
            .flat_map(|line| &line.spans)
            .map(|span| span.text.as_str())
            .collect();

        text.lines().map(str::to_owned).collect()
    }

    fn identity() -> Identity {
        let scope = Scope::Region(Region::new("dev").unwrap());

        Identity::new(scope, ServiceKind::Gate, ServerId::new(2).unwrap()).unwrap()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::Packet;
    use open_shen_proto::game::PingReq;

    use super::testing::{Fixtures, SESSION_LOG, TOKEN_CHECK, logged};
    use super::*;

    const SESSION: u64 = 7;
    const UID: u32 = 10_001;
    const WRITE_PING: &[&str] = &["packet.write.ping_req"];

    fn token(address: &str) -> SessionToken {
        SessionToken {
            session: SESSION,
            uid: UID,
            account_id: "7".into(),
            address: address.into(),
        }
    }

    #[test]
    fn only_a_plugin_line_is_taken_and_a_malformed_one_gets_the_usage() {
        let usage = Locale::EnUs.text("operator-plugin-console-usage");

        assert_eq!(console_line("proto clear v72"), None);
        assert_eq!(console_line(""), None);
        for line in ["plugin", "PLUGIN enable", "plugin unload greeter"] {
            assert_eq!(console_line(line), Some(vec![usage.clone()]), "{line}");
        }
        let absent = console_line("plugin reload absent").unwrap();
        assert_eq!(absent, ["No plugin 'absent' runs in this process."]);
    }

    #[test]
    fn a_session_stays_on_one_worker_and_sessions_spread_over_all() {
        let pinned: Vec<usize> = (1..=6).map(|session| pin(session, 3)).collect();

        assert_eq!(pinned, [1, 2, 0, 1, 2, 0]);
        assert_eq!(pin(SESSION, 3), pin(SESSION, 3));
        assert_eq!(pin(SESSION, 1), 0);
    }

    fn live_workers(plugins: &GatePlugins, plugin: usize) -> usize {
        let workers = plugins.workers[plugin].iter();

        workers
            .filter(|worker| worker.lock().unwrap().is_live())
            .count()
    }

    #[test]
    fn only_a_plugin_that_hooks_or_checks_starts_its_workers_at_load() {
        let fixtures = Fixtures::new("workers")
            .add("a_quiet", "session_log", SESSION_LOG, "")
            .add("b_guard", "address_guard", &[TOKEN_CHECK], "10.1.2.3")
            .add("c_rules", "packet_rules", WRITE_PING, "drop ping_req");
        let plugins = fixtures.load().unwrap();

        assert_eq!(live_workers(&plugins, 0), 0);
        assert_eq!(live_workers(&plugins, 1), 2);
        assert_eq!(live_workers(&plugins, 2), 2);
    }

    #[test]
    fn the_token_check_refuses_a_listed_address_only() {
        let fixtures = Fixtures::new("token").add(
            "address_guard",
            "address_guard",
            &[TOKEN_CHECK],
            "10.1.2.3\n10.9.9.9",
        );
        let plugins = fixtures.load().unwrap();

        let refused = plugins.token_denied(&token("10.1.2.3"));
        let allowed = plugins.token_denied(&token("10.4.5.6"));

        assert_eq!(refused.as_deref(), Some("this address may not log in"));
        assert_eq!(allowed, None);
    }

    #[test]
    fn a_session_before_login_is_its_own_target_and_a_player_after() {
        let fixtures = Fixtures::new("target").add(
            "quiet",
            "do_not_disturb",
            &["packet.write.private_chat_notify"],
            &UID.to_string(),
        );
        let plugins = fixtures.load().unwrap();
        let kind = MessageKind::PrivateChatNotify;
        let hook = |uid| {
            let session = SessionRef { session: SESSION, uid };
            plugins
                .hook(Direction::ToClient, session, kind, &[], None)
                .0
        };

        assert!(matches!(hook(None), Kept::Passed));
        assert!(matches!(hook(Some(UID)), Kept::Dropped));
        assert!(matches!(hook(Some(UID + 1)), Kept::Passed));
    }

    #[test]
    fn a_denied_message_is_never_hooked_at_the_gate() {
        let fixtures = Fixtures::new("denied")
            .add(
                "token_rules",
                "packet_rules",
                &["packet.write.get_player_token_req"],
                "drop get_player_token_req",
            )
            .add(
                "ping_rules",
                "packet_rules",
                &["packet.write.ping_req"],
                "drop ping_req",
            );
        let plugins = fixtures.load().unwrap();

        assert_eq!(plugins.host.failed().len(), 1);
        assert!(!plugins.hears(Direction::ToServer, MessageKind::GetPlayerTokenReq));
        assert!(plugins.hears(Direction::ToServer, MessageKind::PingReq));
    }

    fn encoded(packet: impl Into<Packet>) -> Vec<u8> {
        let mut body = Vec::new();
        packet.into().encode_base(&mut body);
        body
    }

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    fn ping(seq: u32) -> Vec<u8> {
        encoded(PingReq { seq, ..PingReq::default() })
    }

    fn hook_ping(plugins: &GatePlugins, body: &[u8]) -> Kept {
        let session = SessionRef { session: SESSION, uid: Some(UID) };
        let kind = MessageKind::PingReq;

        plugins
            .hook(Direction::ToServer, session, kind, body, None)
            .0
    }

    #[test]
    fn each_gate_hook_sees_the_rewrite_before_it_and_the_last_rewrite_wins() {
        let (first, second) = (hex(&ping(1)), hex(&ping(2)));
        let rewrites = Fixtures::new("chain-rewrites")
            .add(
                "a_first",
                "packet_rules",
                WRITE_PING,
                &format!("replace ping_req {first}"),
            )
            .add(
                "b_second",
                "packet_rules",
                WRITE_PING,
                &format!("replace ping_req {second}"),
            );
        let drops = Fixtures::new("chain-drops")
            .add(
                "a_first",
                "packet_rules",
                WRITE_PING,
                &format!("replace ping_req {first}"),
            )
            .add(
                "b_second",
                "packet_rules",
                WRITE_PING,
                &format!("drop ping_req {first}"),
            );

        let rewritten = hook_ping(&rewrites.load().unwrap(), &ping(0));
        let dropped = hook_ping(&drops.load().unwrap(), &ping(0));

        let Kept::Replaced(Packet::PingReq(rewritten)) = rewritten else {
            panic!("{rewritten:?}");
        };
        assert_eq!(rewritten.seq, 2);
        assert!(matches!(dropped, Kept::Dropped));
    }

    #[test]
    fn a_hook_sends_and_injects_tagged_with_its_plugin() {
        let fixtures = Fixtures::new("sends").add(
            "echo",
            "packet_rules",
            &["packet.write.ping_req", "packet.write.ping_rsp"],
            "send ping_req ping_rsp\ninject ping_req ping_req",
        );
        let plugins = fixtures.load().unwrap();
        let session = SessionRef { session: SESSION, uid: Some(UID) };

        let (kept, sent) = plugins.hook(
            Direction::ToServer,
            session,
            MessageKind::PingReq,
            &ping(0),
            None,
        );
        let (_, unseen) = plugins.hook(
            Direction::ToServer,
            session,
            MessageKind::PingReq,
            &ping(0),
            Some(0),
        );

        assert!(matches!(kept, Kept::Passed));
        assert!(matches!(
            sent.as_slice(),
            [
                (0, Sent::ToClient(Packet::PingRsp(_))),
                (0, Sent::ToServer(Packet::PingReq(_)))
            ]
        ));
        assert!(unseen.is_empty());
    }

    #[test]
    fn a_faulting_hook_passes_and_a_faulting_token_check_allows() {
        let nodes = ["packet.write.ping_req", TOKEN_CHECK];
        let fixtures = Fixtures::new("faults").add("panicker", "panicker", &nodes, "");
        let plugins = fixtures.load().unwrap();

        assert!(matches!(hook_ping(&plugins, &ping(0)), Kept::Passed));
        assert_eq!(plugins.token_denied(&token("10.1.2.3")), None);
    }

    #[test]
    fn the_service_instance_hears_each_session_event() {
        let fixtures = Fixtures::new("events").add("session_log", "session_log", SESSION_LOG, "");
        let plugins = fixtures.load().unwrap();

        plugins.session_opened(SESSION, "10.1.2.3".into());
        plugins.version_detected(SESSION, "7.2");
        plugins.logged_in(SESSION, UID);
        plugins.closed(SessionRef { session: SESSION, uid: Some(UID) });

        assert_eq!(
            logged(&plugins),
            [
                "7 opened from 10.1.2.3",
                "7 runs 7.2",
                "7 logged in as 10001",
                "7 closed for 10001"
            ]
        );
    }

    #[test]
    fn an_event_no_plugin_listens_to_is_never_built() {
        let fixtures = Fixtures::new("unheard").add("noop", "noop", &[], "");
        let plugins = fixtures.load().unwrap();

        plugins.raise(EventKind::SessionOpened, || {
            unreachable!("no plugin listens")
        });
    }
}
