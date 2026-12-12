//! Server plugins on the game: the event bridge, the `game` imports and plugin commands.

mod bridge;
mod check;
mod command;
mod message;
mod op;
mod packet;
mod reads;
mod script;
mod storage;
#[cfg(test)]
mod testing;
mod world;

use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use arc_swap::{ArcSwap, Guard};
use open_shen_bootstrap::PluginsConfig;
use open_shen_ecs::prelude::{PluginListeners, World};
use open_shen_plugin_host::wit::events::{
    CheckKind, Event, EventKind, Mode, PlayerRef, WorldLifecycle,
};
use open_shen_plugin_host::wit::packets::Direction;
use open_shen_plugin_host::wit::types::InstanceKind;
use open_shen_plugin_host::{
    Clock, DEFERRED_DROPPED, InstanceMode, PacketHooks, PluginHost, PluginInstance, Registrations,
    ThreadInstance,
};
use open_shen_transport::Identity;
use open_shen_types::Uid;
use tracing::{info, warn};

use crate::runtime::WorldHandle;

pub(crate) use bridge::PLUGIN;
pub(crate) use check::admit;
pub(crate) use command::{
    LaterReply, PluginCommand, command_defs, follow_reloads, run_service_command, run_world_command,
};
pub(crate) use packet::{inbound, outbound};
pub(crate) use world::{PluginWorld, wake};

/// Past this many events waiting for one plugin's service instance, the oldest is dropped.
const DEFERRED_CAP: usize = 1024;
/// One bit per kind in `PluginListeners`.
const KIND_BITS: usize = 128;

/// The plugins this game process loaded, shared by every world.
pub struct GamePlugins {
    host: PluginHost,
    clock: Clock,
    /// By plugin index, as each loaded: a reload keeps it until a restart.
    modes: Vec<InstanceMode>,
    /// The plugin answering each `ScriptLib` name, fixed at load like the `Vm`s that bind them.
    scripts: BTreeMap<&'static str, usize>,
    routing: ArcSwap<Routing>,
    /// Apart from the host, so a drain job never holds the last handle to its own thread.
    deferred: Vec<Arc<Deferred>>,
}

/// What the service instances registered, rebuilt after a reload.
pub(crate) struct Routing {
    /// The host's reload count when built.
    generation: u64,
    /// By plugin index.
    registrations: Vec<Registrations>,
    /// By event kind: the plugins listening, highest priority first.
    subscribers: Vec<Vec<(usize, Mode)>>,
    listeners: PluginListeners,
    to_server: PacketHooks,
    to_client: PacketHooks,
}

/// One plugin's events on their way to its service instance.
#[derive(Default)]
struct Deferred {
    queue: Mutex<VecDeque<Event>>,
    draining: AtomicBool,
}

impl GamePlugins {
    /// None when no plugin loaded for the game, so the server runs without the bridge.
    pub fn load(config: &PluginsConfig, identity: &Identity, clock: Clock) -> Option<Arc<Self>> {
        if config.enabled.is_empty() {
            return None;
        }

        let mut host = PluginHost::new(config, identity, clock.clone(), bridge::KINDS);
        host.refuse_definitions(|name| open_shen_script::catalogue::entry(name).is_some());
        if host.is_empty() {
            warn!("no enabled plugin loaded, so the game runs without plugins");
            return None;
        }

        reads::install();
        let plugins = Self::new(host, clock);
        info!(count = plugins.host.plugins().len(), "plugins loaded");

        Some(Arc::new(plugins))
    }

    fn new(host: PluginHost, clock: Clock) -> Self {
        let routing = Routing::new(&host);
        let deferred = routing
            .registrations
            .iter()
            .map(|_| Arc::default())
            .collect();
        let modes = host
            .plugins()
            .iter()
            .map(|plugin| plugin.code().manifest().instances)
            .collect();
        let scripts = script::defined(&routing.registrations);
        open_shen_script::allow_plugin_names(scripts.keys().copied());

        Self {
            host,
            clock,
            modes,
            scripts,
            routing: ArcSwap::from_pointee(routing),
            deferred,
        }
    }

    /// The current registrations, rebuilt here first when a reload has happened since.
    pub(crate) fn routing(&self) -> Guard<Arc<Routing>> {
        let current = self.routing.load();
        if current.generation == self.host.reloaded() {
            return current;
        }

        let rebuilt = Arc::new(Routing::new(&self.host));
        self.routing.store(Arc::clone(&rebuilt));

        Guard::from_inner(rebuilt)
    }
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

        let mut subscribers = vec![Vec::new(); KIND_BITS];
        for &kind in bridge::KINDS {
            for (index, registration) in registrations.iter().enumerate() {
                let Some(mode) = registration.event_mode(kind) else {
                    continue;
                };

                subscribers[kind as usize].push((index, delivery(host, index, kind, mode)));
            }
        }

        let heard = |kind: EventKind| !subscribers[kind as usize].is_empty();
        let kinds = bridge::KINDS.iter().filter(|&&kind| heard(kind));
        let types = bridge::types()
            .into_iter()
            .filter(|(_, kinds)| kinds.iter().any(|&kind| heard(kind)));
        let listeners = PluginListeners::new(
            kinds.map(|&kind| kind as u8),
            types.map(|(type_id, _)| type_id),
        );

        let to_server = PacketHooks::new(&registrations, Direction::ToServer);
        let to_client = PacketHooks::new(&registrations, Direction::ToClient);

        Self {
            generation,
            registrations,
            subscribers,
            listeners,
            to_server,
            to_client,
        }
    }
}

impl GamePlugins {
    /// Gives `world` its plugin slots and listeners.
    ///
    /// `inputs` is the world task's own handle, for packets a plugin injects.
    pub(crate) fn attach(self: &Arc<Self>, world: &mut World, inputs: WorldHandle) {
        let routing = self.routing();
        world.insert_resource(routing.listeners.clone());
        world.insert_resource(PluginWorld::new(
            Arc::clone(self),
            inputs,
            routing.generation,
        ));
        check::install(world);
    }

    /// The plugins of the world, read once per flush.
    pub(crate) fn of(world: &World) -> Option<Arc<Self>> {
        let plugins = world.get_resource::<PluginWorld>()?;

        Some(Arc::clone(plugins.plugins()))
    }

    /// The plugins that subscribed to `kind`, highest priority first.
    fn checkers(&self, kind: CheckKind) -> Vec<usize> {
        let routing = self.routing();
        let answering = routing.registrations.iter().enumerate();

        answering
            .filter(|(_, registration)| registration.answers_check(kind))
            .map(|(plugin, _)| plugin)
            .collect()
    }

    pub(crate) fn world_started(&self, world: u64, owner: Uid) {
        let started = WorldLifecycle { world, owner: owner.0 };
        self.raise(EventKind::WorldStarted, || Event::WorldStarted(started));
    }

    pub(crate) fn world_stopped(&self, world: u64, owner: Uid) {
        let stopped = WorldLifecycle { world, owner: owner.0 };
        self.raise(EventKind::WorldStopped, || Event::WorldStopped(stopped));
    }

    pub(crate) fn player_saved(&self, uid: Uid) {
        let saved = PlayerRef { uid: uid.0 };
        self.raise(EventKind::PlayerSaved, || Event::PlayerSaved(saved));
    }

    pub(crate) fn server_stopping(&self) {
        self.raise(EventKind::ServerStopping, || Event::ServerStopping);
    }

    /// Queues an event no world raises for every listener's service instance.
    pub(crate) fn raise(&self, kind: EventKind, build: impl FnOnce() -> Event) {
        if !self.listens(kind) {
            return;
        }

        let event = build();
        let routing = self.routing();
        for &(plugin, _) in &routing.subscribers[kind as usize] {
            self.defer(plugin, event.clone());
        }
    }

    fn listens(&self, kind: EventKind) -> bool {
        self.routing().listeners.listens(kind as u8)
    }

    fn world_instance(&self, plugin: usize, world: u64) -> PluginInstance {
        self.host.plugins()[plugin].instance(InstanceKind::World(world), self.clock.clone())
    }

    /// None while this thread's instance is on this thread's stack, or away answering too long.
    fn thread_instance(&self, plugin: usize, world: u64) -> Option<ThreadInstance> {
        self.host.plugins()[plugin].thread_instance(&self.clock, world)
    }

    /// Queues `event` for the plugin's service instance and posts one drain if none runs.
    fn defer(&self, plugin: usize, event: Event) {
        let deferred = &self.deferred[plugin];
        if deferred.push(event) == Pushed::DroppedOldest {
            let id = self.host.plugins()[plugin].id().to_string();
            metrics::counter!(DEFERRED_DROPPED, "plugin" => id).increment(1);
        }

        if deferred.draining.swap(true, Ordering::AcqRel) {
            return;
        }

        let queue = Arc::clone(deferred);
        let id = self.host.plugins()[plugin].id();
        let posted = self.host.service(id).map(|service| {
            service.run(move |instance| {
                // A fault is logged and counted by the instance.
                queue.drain(|event| {
                    let _ = instance.on_event(event);
                });
            })
        });
        if !matches!(posted, Some(Ok(()))) {
            deferred.draining.store(false, Ordering::Release);
            warn!(plugin = %id, "the service instance took no deferred events");
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pushed {
    Queued,
    DroppedOldest,
}

impl Deferred {
    fn push(&self, event: Event) -> Pushed {
        let mut queue = self.queue.lock().unwrap_or_else(PoisonError::into_inner);
        let pushed = if queue.len() == DEFERRED_CAP {
            queue.pop_front();
            Pushed::DroppedOldest
        } else {
            Pushed::Queued
        };
        queue.push_back(event);

        pushed
    }

    /// Hands every queued event to `deliver` once, oldest first, then clears `draining`.
    fn drain(&self, mut deliver: impl FnMut(&Event)) {
        loop {
            let next = self
                .queue
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .pop_front();
            if let Some(event) = next {
                deliver(&event);
                continue;
            }

            self.draining.store(false, Ordering::Release);
            // An event queued after the empty pop saw `draining` set and posted nothing.
            let refilled = !self
                .queue
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .is_empty();
            if !refilled || self.draining.swap(true, Ordering::AcqRel) {
                return;
            }
        }
    }
}

/// `entity.damaged` comes too often to stop the world, and the rest have no world to stop.
fn delivery(host: &PluginHost, plugin: usize, kind: EventKind, mode: Mode) -> Mode {
    if bridge::DEFERRED_ONLY.contains(&kind) && mode == Mode::Sync {
        let id = host.plugins()[plugin].id();
        warn!(plugin = %id, ?kind, "this event is delivered deferred, never sync");
        return Mode::Deferred;
    }

    mode
}

#[cfg(test)]
mod tests {
    use open_shen_plugin_host::wit::events::PlayerLogin;

    use super::*;

    fn login(uid: u32) -> Event {
        Event::PlayerLoggedIn(PlayerLogin { uid, last_ms: 0, now_ms: 0 })
    }

    fn drained(deferred: &Deferred) -> Vec<u32> {
        let mut uids = Vec::new();
        deferred.drain(|event| {
            if let Event::PlayerLoggedIn(login) = event {
                uids.push(login.uid);
            }
        });

        uids
    }

    #[test]
    fn a_full_deferred_queue_drops_its_oldest_event() {
        let deferred = Deferred::default();
        let cap = u32::try_from(DEFERRED_CAP).unwrap();
        for uid in 0..cap {
            assert_eq!(deferred.push(login(uid)), Pushed::Queued);
        }

        assert_eq!(deferred.push(login(cap)), Pushed::DroppedOldest);
        assert_eq!(drained(&deferred), (1..=cap).collect::<Vec<_>>());
    }

    #[test]
    fn a_drain_delivers_each_event_once_then_stops_draining() {
        let deferred = Deferred::default();
        deferred.draining.store(true, Ordering::Release);
        deferred.push(login(1));
        deferred.push(login(2));

        assert_eq!(drained(&deferred), [1, 2]);
        assert!(drained(&deferred).is_empty());
        assert!(!deferred.draining.load(Ordering::Acquire));
    }
}
