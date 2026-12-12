//! Server plugins at the gate: session events, the token check and per-session packet hooks.

use std::num::NonZeroU32;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

use bytes::Bytes;
use open_shen_bootstrap::PluginsConfig;
use open_shen_plugin_host::wit::events::{
    Check, CheckKind, Event, EventKind, SessionClose, SessionLogin, SessionOpen, SessionToken,
    SessionVersion, Verdict,
};
use open_shen_plugin_host::wit::packets::{Direction, PacketAction};
use open_shen_plugin_host::wit::types::InstanceKind;
use open_shen_plugin_host::{
    Clock, Hooked, PacketHooks, PluginHost, PluginInstance, Registrations, Sent, SessionRef,
};
use open_shen_proto::{MessageKind, Packet};
use open_shen_transport::Identity;
use open_shen_types::UnixMillis;
use tracing::{info, warn};

use crate::throttle::Throttle;

/// Every event the gate raises; a plugin subscribing to another fails its `init`.
const RAISED: &[EventKind] = &[
    EventKind::SessionOpened,
    EventKind::SessionVersionDetected,
    EventKind::SessionLoggedIn,
    EventKind::SessionClosed,
];
/// Shared with the game, which counts the same drop.
const EVENTS_DROPPED: &str = "open_shen_plugin_deferred_dropped_total";

/// The plugins loaded for the gate, each with its own gate workers.
pub(crate) struct GatePlugins {
    host: PluginHost,
    registrations: Vec<Registrations>,
    /// By plugin, then worker.
    workers: Vec<Vec<Mutex<PluginInstance>>>,
    to_server: PacketHooks,
    to_client: PacketHooks,
}

/// What the hooks left of a packet.
#[derive(Debug)]
pub(crate) enum Kept {
    Passed,
    Dropped,
    Replaced(Packet),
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

    fn new(host: PluginHost, clock: &Clock) -> Self {
        let registrations: Vec<Registrations> = host
            .plugins()
            .iter()
            .map(|plugin| plugin.registrations())
            .collect();
        let workers = host
            .plugins()
            .iter()
            .map(|plugin| {
                let count = plugin.config().workers.unwrap_or_else(default_workers);
                let worker = |index| plugin.instance(InstanceKind::Worker(index), clock.clone());
                (0..count.get())
                    .map(|index| Mutex::new(worker(index)))
                    .collect()
            })
            .collect();
        let to_server = PacketHooks::new(&registrations, Direction::ToServer);
        let to_client = PacketHooks::new(&registrations, Direction::ToClient);

        Self { host, registrations, workers, to_server, to_client }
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
        let listening = |registration: &Registrations| registration.event_mode(kind).is_some();
        if !self.registrations.iter().any(listening) {
            return;
        }

        let event = build();
        for (plugin, registration) in self.host.plugins().iter().zip(&self.registrations) {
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
                metrics::counter!(EVENTS_DROPPED, "plugin" => id).increment(1);
            }
        }
    }

    /// The first plugin's refusal, asked on the session's worker in priority order.
    pub fn token_denied(&self, token: &SessionToken) -> Option<String> {
        let answering = self.registrations.iter().enumerate();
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
        self.hooks(direction).hears(kind)
    }

    /// Runs the hooks on `body` in priority order, each seeing the last one's rewrite.
    ///
    /// Also hands back what the plugins sent toward the session meanwhile.
    pub fn hook(
        &self,
        direction: Direction,
        session: SessionRef,
        kind: MessageKind,
        body: &[u8],
    ) -> (Kept, Vec<Sent>) {
        let mut replaced: Option<(Packet, Bytes)> = None;
        let mut sent = Vec::new();
        for &plugin in self.hooks(direction).plugins(kind) {
            let current = replaced.as_ref().map_or(body, |(_, body)| &body[..]);
            let (action, sent_now) = self.on_worker(plugin, session.session, |instance| {
                instance.on_session_packet(session, direction, kind, current)
            });
            sent.extend(sent_now);

            match self.accepted(plugin, kind, action) {
                Hooked::Pass => {}
                Hooked::Drop => return (Kept::Dropped, sent),
                Hooked::Exclude(uids) if session.uid.is_some_and(|uid| uids.contains(&uid)) => {
                    return (Kept::Dropped, sent);
                }
                Hooked::Exclude(_) => {}
                Hooked::Replace { packet, body } => replaced = Some((packet, body)),
            }
        }

        let kept = replaced.map_or(Kept::Passed, |(packet, _)| Kept::Replaced(packet));

        (kept, sent)
    }

    fn hooks(&self, direction: Direction) -> &PacketHooks {
        match direction {
            Direction::ToServer => &self.to_server,
            Direction::ToClient => &self.to_client,
        }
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

    /// The hook's answer, or a pass when its plugin may not give that answer.
    fn accepted(&self, plugin: usize, kind: MessageKind, action: PacketAction) -> Hooked {
        static REFUSED: Throttle = Throttle::new();
        let loaded = &self.host.plugins()[plugin];

        loaded.accept(kind, action).unwrap_or_else(|refused| {
            if let Some(count) = REFUSED.hit() {
                let id = loaded.id();
                warn!(plugin = %id, "passed {} unchanged ({count} so far): {refused}", kind.name());
            }

            Hooked::Pass
        })
    }
}

fn default_workers() -> NonZeroU32 {
    let parallelism = thread::available_parallelism().ok();

    parallelism
        .and_then(|count| NonZeroU32::try_from(count).ok())
        .unwrap_or(NonZeroU32::MIN)
}

/// The worker a session's calls run on, the same one for the session's whole life.
fn pin(session: u64, workers: usize) -> usize {
    (session % workers as u64) as usize
}

#[cfg(test)]
pub(crate) mod testing {
    use std::fs;
    use std::path::{Path, PathBuf};

    use open_shen_bootstrap::PluginConfig;
    use open_shen_transport::{Region, Scope, ServerId, ServiceKind};
    use open_shen_types::PermissionSet;

    use super::*;

    const FIXTURES: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../open-shen-plugin-sdk/fixtures"
    );
    /// A debug build can spend the real 1 ms worker budget before the guest does anything.
    const TEST_DEADLINE_MS: u32 = 1_000;
    pub const TOKEN_CHECK: &str = "check.gate.session.token";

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

    fn identity() -> Identity {
        let scope = Scope::Region(Region::new("dev").unwrap());

        Identity::new(scope, ServiceKind::Gate, ServerId::new(2).unwrap()).unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{Fixtures, TOKEN_CHECK};
    use super::*;

    const SESSION: u64 = 7;
    const UID: u32 = 10_001;

    fn token(address: &str) -> SessionToken {
        SessionToken {
            session: SESSION,
            uid: UID,
            account_id: "7".into(),
            address: address.into(),
        }
    }

    #[test]
    fn a_session_stays_on_one_worker_and_sessions_spread_over_all() {
        let pinned: Vec<usize> = (1..=6).map(|session| pin(session, 3)).collect();

        assert_eq!(pinned, [1, 2, 0, 1, 2, 0]);
        assert_eq!(pin(SESSION, 3), pin(SESSION, 3));
        assert_eq!(pin(SESSION, 1), 0);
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
            plugins.hook(Direction::ToClient, session, kind, &[]).0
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

    #[test]
    fn a_gate_hook_drops_and_rewrites_with_the_last_rewrite_winning() {
        let mut ping = Vec::new();
        Packet::PingReq(Box::default()).encode_base(&mut ping);
        let fixtures = Fixtures::new("rules")
            .add(
                "drops",
                "packet_rules",
                &["packet.write.ping_req"],
                "drop ping_req",
            )
            .add(
                "rewrites",
                "packet_rules",
                &["packet.write.ping_rsp"],
                "replace ping_rsp 0801",
            );
        let plugins = fixtures.load().unwrap();
        let session = SessionRef { session: SESSION, uid: Some(UID) };

        let (dropped, _) = plugins.hook(Direction::ToServer, session, MessageKind::PingReq, &ping);
        let (rewritten, _) = plugins.hook(Direction::ToClient, session, MessageKind::PingRsp, &[]);

        assert!(matches!(dropped, Kept::Dropped));
        let Kept::Replaced(Packet::PingRsp(rsp)) = rewritten else {
            panic!("{rewritten:?}");
        };
        assert_eq!(rsp.retcode, 1);
    }
}
