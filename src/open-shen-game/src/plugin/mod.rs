//! Server plugins on the game: the event bridge, the `game` imports and plugin commands.

mod bridge;
mod command;
mod reads;
#[cfg(test)]
mod testing;
mod world;

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use open_shen_bootstrap::PluginsConfig;
use open_shen_ecs::prelude::{PluginListeners, World};
use open_shen_plugin_host::wit::events::{Event, EventKind, Mode};
use open_shen_plugin_host::wit::types::InstanceKind;
use open_shen_plugin_host::{Clock, InstanceMode, PluginHost, PluginInstance, Registrations};
use open_shen_transport::Identity;
use tracing::{info, warn};

pub(crate) use bridge::PLUGIN;
pub(crate) use command::{PluginCommand, command_defs, run_service_command, run_world_command};
pub(crate) use world::PluginWorld;

/// Past this many events waiting for one plugin's service instance, the oldest is dropped.
const DEFERRED_CAP: usize = 1024;
/// One bit per kind in `PluginListeners`.
const KINDS: usize = 128;

/// The plugins this game process loaded, shared by every world.
pub struct GamePlugins {
    host: PluginHost,
    clock: Clock,
    /// Fixed after each service instance's `init`, by plugin index.
    registrations: Vec<Registrations>,
    /// By event kind: the plugins listening, highest priority first.
    subscribers: Vec<Vec<(usize, Mode)>>,
    listeners: PluginListeners,
    /// Apart from the host, so a drain job never holds the last handle to its own thread.
    deferred: Vec<Arc<Deferred>>,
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

        let host = PluginHost::new(config, identity, clock.clone(), bridge::KINDS);
        if host.is_empty() {
            warn!("no enabled plugin loaded, so the game runs without plugins");
            return None;
        }
        for plugin in host.plugins() {
            if plugin.manifest().instances == InstanceMode::Thread {
                let id = plugin.id();
                warn!(plugin = %id, "thread instances aren't built yet, so it runs world instances");
            }
        }

        reads::install();
        let plugins = Self::new(host, clock);
        info!(count = plugins.host.plugins().len(), "plugins loaded");

        Some(Arc::new(plugins))
    }

    fn new(host: PluginHost, clock: Clock) -> Self {
        let registrations: Vec<Registrations> = host
            .plugins()
            .iter()
            .map(|plugin| plugin.registrations())
            .collect();

        let mut subscribers = vec![Vec::new(); KINDS];
        for &kind in bridge::KINDS {
            for (index, registration) in registrations.iter().enumerate() {
                let Some(mode) = registration.event_mode(kind) else {
                    continue;
                };

                subscribers[kind as usize].push((index, delivery(&host, index, kind, mode)));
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

        let deferred = registrations.iter().map(|_| Arc::default()).collect();

        Self {
            host,
            clock,
            registrations,
            subscribers,
            listeners,
            deferred,
        }
    }

    /// Gives `world` its plugin slots and listeners; `id` is the world task's.
    pub(crate) fn attach(self: &Arc<Self>, world: &mut World, id: u64) {
        world.insert_resource(self.listeners.clone());
        world.insert_resource(PluginWorld::new(Arc::clone(self), id));
    }

    fn subscribers(&self, kind: EventKind) -> &[(usize, Mode)] {
        &self.subscribers[kind as usize]
    }

    fn listens(&self, kind: EventKind) -> bool {
        self.listeners.listens(kind as u8)
    }

    fn world_instance(&self, plugin: usize, world: u64) -> PluginInstance {
        self.host.plugins()[plugin].instance(InstanceKind::World(world), self.clock.clone())
    }

    /// Queues `event` for the plugin's service instance and posts one drain if none runs.
    fn defer(&self, plugin: usize, event: Event) {
        let deferred = &self.deferred[plugin];
        {
            let mut queue = deferred
                .queue
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if queue.len() == DEFERRED_CAP {
                queue.pop_front();
                let id = self.host.plugins()[plugin].id().to_string();
                metrics::counter!("open_shen_plugin_deferred_dropped_total", "plugin" => id)
                    .increment(1);
            }
            queue.push_back(event);
        }

        if deferred.draining.swap(true, Ordering::AcqRel) {
            return;
        }

        let queue = Arc::clone(deferred);
        let id = self.host.plugins()[plugin].id();
        let posted = self
            .host
            .service(id)
            .map(|service| service.run(move |instance| queue.drain(instance)));
        if !matches!(posted, Some(Ok(()))) {
            deferred.draining.store(false, Ordering::Release);
            warn!(plugin = %id, "the service instance took no deferred events");
        }
    }
}

impl Deferred {
    fn drain(&self, instance: &mut PluginInstance) {
        loop {
            let next = self
                .queue
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .pop_front();
            if let Some(event) = next {
                // A fault is logged and counted by the instance.
                let _ = instance.on_event(&event);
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

/// `entity.damaged` comes too often to stop the world for a plugin, so it's never sync.
fn delivery(host: &PluginHost, plugin: usize, kind: EventKind, mode: Mode) -> Mode {
    if kind == EventKind::EntityDamaged && mode == Mode::Sync {
        let id = host.plugins()[plugin].id();
        warn!(plugin = %id, "entity.damaged is delivered deferred, never sync");
        return Mode::Deferred;
    }

    mode
}
