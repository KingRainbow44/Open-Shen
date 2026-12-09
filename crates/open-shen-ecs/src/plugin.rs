use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bevy_ecs::schedule::SingleThreadedExecutor;
use open_shen_commands::{Args, CommandDef, Failure, Reply};
use open_shen_proto::{Command, MessageKind, Packet};
use open_shen_types::{ClientSeq, Uid, UnixMillis};
use tracing::{debug, debug_span};

use crate::ids::{GuidIndex, PlayerIndex};
use crate::outbox::Outbox;
use crate::persist::{
    self, PersistEntry, PersistError, PersistRegistry, PersistRegistryError, SaveEnvelope,
    SaveOutcome, WorldRole,
};
use crate::prelude::*;
use crate::rng::WorldRng;
use crate::signal::{Event, Intent, Routes, SignalQueue};
use crate::time::clock::WallClock;
use crate::time::timer::Timers;
use crate::world::{GameData, RegistryRef, WorldInit, WorldOwner, WorldParts};

/// Bumped on every breaking change to the plugin contract.
///
/// The facade changelog names each bump.
pub const PLUGIN_API: u16 = 1;

/// A player hook at least this slow names its plugin in the log.
const SLOW_HOOK: Duration = Duration::from_millis(10);

/// The owner named for a hook registered outside any plugin's `build`.
const TOP_LEVEL: &str = "top level";

#[derive(Clone, Copy, Debug)]
pub struct Plugin {
    pub name: &'static str,
    /// The `PLUGIN_API` this plugin was written for, as a literal.
    pub api: u16,
    pub build: fn(&mut Registrar),
}

/// Chained in this order in both schedules.
///
/// Bridges run in `Bridge`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, SystemSet)]
pub enum Phase {
    World,
    Bridge,
    Player,
    Feature,
}

#[derive(ScheduleLabel, Clone, Debug, PartialEq, Eq, Hash)]
pub struct TickSchedule;

#[derive(ScheduleLabel, Clone, Debug, PartialEq, Eq, Hash)]
pub struct ReactSchedule;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PlayerPhase {
    Spawned,
    FirstLogin,
    Login,
    Leaving,
}

#[derive(Clone, Copy, Debug)]
pub struct HandlerCtx {
    pub uid: Uid,
    pub player: Entity,
    pub client_seq: ClientSeq,
    /// The client head's `sent_ms` as the gate forwarded it. `None` when it had none.
    pub sent_ms: Option<UnixMillis>,
}

/// Position of a plugin's full-state notifies in the login burst.
///
/// The game owns the rank table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LoginRank(pub u16);

type NotifyFn = Box<dyn Fn(&mut World, &HandlerCtx, Packet) + Send + Sync>;
type RequestFn = Box<dyn Fn(&mut World, &HandlerCtx, Packet) -> Packet + Send + Sync>;
type InitWorldFn = fn(&mut World, &WorldInit);
type AddSystemsFn = fn(&mut Schedule);
type PlayerHookFn = fn(&mut World, Entity);
type RouteFn = Box<dyn FnOnce(&mut Routes) -> Result<(), RegistryError>>;

/// Runs a command on its target's world, the target being `Entity`.
pub type WorldExec = fn(&mut World, Entity, &Args) -> Result<Reply, Failure>;

/// A command a plugin registers, run on the world of the player it targets.
pub type WorldCommand = CommandDef<WorldExec>;

/// The uid of a world command's target, for its reply.
pub fn target_uid(world: &World, player: Entity) -> Result<Uid, Failure> {
    world
        .get::<PlayerUid>(player)
        .map(|uid| uid.0)
        .ok_or_else(|| Failure::not_found("The target is not a player."))
}

/// A permission node a plugin checks outside any command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeclaredNode {
    pub plugin: &'static str,
    pub node: &'static str,
}

struct PlayerHook {
    plugin: &'static str,
    run: PlayerHookFn,
}

impl PlayerHook {
    fn run_timed(&self, world: &mut World, player: Entity) {
        let _span = debug_span!("hook", plugin = self.plugin).entered();
        let started = Instant::now();
        (self.run)(world, player);
        let elapsed = started.elapsed();
        if elapsed >= SLOW_HOOK {
            debug!("hook of {} took {elapsed:?}", self.plugin);
        }
    }
}

pub enum Handler {
    Notify(NotifyFn),
    /// The runtime pushes the returned response after settle, behind every notify it caused.
    Request(RequestFn),
}

/// What one plugin's `build` registered, committed only after its dependencies'.
#[derive(Default)]
struct Pending {
    init_world: Vec<InitWorldFn>,
    tick: Vec<AddSystemsFn>,
    react: Vec<AddSystemsFn>,
    routes: Vec<RouteFn>,
    player_hooks: Vec<(PlayerPhase, PlayerHook)>,
    login: Vec<(LoginRank, PlayerHook)>,
    commands: Vec<WorldCommand>,
}

#[derive(Default)]
pub struct Registrar {
    plugins: Vec<&'static str>,
    building: Vec<&'static str>,
    pending: Pending,
    init_world: Vec<InitWorldFn>,
    tick: Vec<AddSystemsFn>,
    react: Vec<AddSystemsFn>,
    handlers: HashMap<MessageKind, Handler>,
    fallbacks: HashMap<MessageKind, Handler>,
    routes: Routes,
    player_hooks: Vec<(PlayerPhase, PlayerHook)>,
    login: Vec<(LoginRank, PlayerHook)>,
    persist: Vec<PersistEntry>,
    commands: Vec<WorldCommand>,
    permissions: Vec<DeclaredNode>,
    errors: Vec<RegistryError>,
}

impl Registrar {
    pub fn new() -> Self {
        Self::default()
    }

    /// Depth first and idempotent by name: a plugin's registrations land after its dependencies'.
    pub fn add(&mut self, plugin: Plugin) -> &mut Self {
        if self.plugins.contains(&plugin.name) {
            return self;
        }

        if let Some(start) = self.building.iter().position(|name| *name == plugin.name) {
            let mut cycle = self.building[start..].to_vec();
            cycle.push(plugin.name);
            self.errors.push(RegistryError::PluginCycle(cycle));
            return self;
        }

        if plugin.api != PLUGIN_API {
            self.plugins.push(plugin.name);
            self.errors.push(RegistryError::PluginApi {
                plugin: plugin.name,
                built_for: plugin.api,
                current: PLUGIN_API,
            });
            return self;
        }

        self.building.push(plugin.name);
        let outer = std::mem::take(&mut self.pending);
        (plugin.build)(self);
        let own = std::mem::replace(&mut self.pending, outer);
        self.commit(own);
        self.building.pop();
        self.plugins.push(plugin.name);

        self
    }

    fn commit(&mut self, pending: Pending) {
        self.init_world.extend(pending.init_world);
        self.tick.extend(pending.tick);
        self.react.extend(pending.react);
        self.player_hooks.extend(pending.player_hooks);
        self.login.extend(pending.login);
        self.commands.extend(pending.commands);
        for route in pending.routes {
            if let Err(error) = route(&mut self.routes) {
                self.errors.push(error);
            }
        }
    }

    pub fn has(&self, name: &str) -> bool {
        self.plugins.contains(&name) || self.building.contains(&name)
    }

    pub fn init_world(&mut self, init: InitWorldFn) {
        self.pending.init_world.push(init);
    }

    pub fn tick(&mut self, add: AddSystemsFn) {
        self.pending.tick.push(add);
    }

    pub fn react(&mut self, add: AddSystemsFn) {
        self.pending.react.push(add);
    }

    pub fn on_notify<M: Command + 'static>(&mut self, handler: fn(&mut World, &HandlerCtx, M)) {
        let notify: NotifyFn = Box::new(move |world, ctx, packet| {
            handler(world, ctx, decode(packet));
        });
        insert_handler(
            &mut self.handlers,
            &mut self.errors,
            M::KIND,
            Handler::Notify(notify),
        );
    }

    pub fn on_request<Q: Command + 'static, P: Command + 'static>(
        &mut self,
        handler: fn(&mut World, &HandlerCtx, Q) -> P,
    ) {
        let request = request_handler(handler);
        insert_handler(&mut self.handlers, &mut self.errors, Q::KIND, request);
    }

    /// Answers `Q` only when no plugin registered a handler for it, in any order.
    pub fn on_request_fallback<Q: Command + 'static, P: Command + 'static>(
        &mut self,
        handler: fn(&mut World, &HandlerCtx, Q) -> P,
    ) {
        let request = request_handler(handler);
        insert_handler(&mut self.fallbacks, &mut self.errors, Q::KIND, request);
    }

    pub fn on_event<E: Event>(&mut self, subscriber: fn(&mut World, &E)) {
        self.pending
            .routes
            .push(Box::new(move |routes| routes.subscribe(subscriber)));
    }

    pub fn on_intent<I: Intent>(&mut self, executor: fn(&mut World, I)) {
        self.pending
            .routes
            .push(Box::new(move |routes| routes.execute(executor)));
    }

    pub fn on_player(&mut self, phase: PlayerPhase, hook: PlayerHookFn) {
        let hook = self.owned(hook);
        self.pending.player_hooks.push((phase, hook));
    }

    pub fn login_notify(&mut self, rank: LoginRank, hook: PlayerHookFn) {
        let hook = self.owned(hook);
        self.pending.login.push((rank, hook));
    }

    fn owned(&self, run: PlayerHookFn) -> PlayerHook {
        let plugin = self.building.last().copied().unwrap_or(TOP_LEVEL);
        PlayerHook { plugin, run }
    }

    pub fn persist(&mut self, entry: PersistEntry) {
        self.persist.push(entry);
    }

    /// Registers a command that exists only while this plugin does.
    pub fn command(&mut self, command: WorldCommand) {
        self.pending.commands.push(command);
    }

    /// Lists a permission node the plugin checks outside any command, for `help` to show.
    pub fn permission(&mut self, node: &'static str) {
        let plugin = self.building.last().copied().unwrap_or(TOP_LEVEL);
        self.permissions.push(DeclaredNode { plugin, node });
    }

    /// Returns the first problem any registration ran into.
    pub fn finish(mut self) -> Result<Registry, RegistryError> {
        let top_level = std::mem::take(&mut self.pending);
        self.commit(top_level);
        if !self.errors.is_empty() {
            return Err(self.errors.swap_remove(0));
        }

        for (kind, fallback) in self.fallbacks {
            self.handlers.entry(kind).or_insert(fallback);
        }

        // Stable, so equal ranks keep registration order.
        self.login.sort_by_key(|(rank, _)| *rank);
        let persist = PersistRegistry::new(self.persist)?;

        Ok(Registry {
            plugins: self.plugins,
            init_world: self.init_world,
            tick: self.tick,
            react: self.react,
            handlers: self.handlers,
            routes: self.routes,
            player_hooks: self.player_hooks,
            login: self.login,
            persist,
            commands: self.commands,
            permissions: self.permissions,
        })
    }
}

fn decode<M: Command>(packet: Packet) -> M {
    M::try_from(packet).expect("the runtime routes each packet by its MessageKind")
}

fn request_handler<Q: Command + 'static, P: Command + 'static>(
    handler: fn(&mut World, &HandlerCtx, Q) -> P,
) -> Handler {
    Handler::Request(Box::new(move |world, ctx, packet| {
        handler(world, ctx, decode(packet)).into()
    }))
}

fn insert_handler(
    handlers: &mut HashMap<MessageKind, Handler>,
    errors: &mut Vec<RegistryError>,
    kind: MessageKind,
    handler: Handler,
) {
    match handlers.entry(kind) {
        Entry::Occupied(_) => errors.push(RegistryError::DuplicateHandler(kind)),
        Entry::Vacant(slot) => {
            slot.insert(handler);
        }
    }
}

/// The registered hooks, immutable once built.
///
/// Every world task shares it through an `Arc`.
pub struct Registry {
    plugins: Vec<&'static str>,
    init_world: Vec<InitWorldFn>,
    tick: Vec<AddSystemsFn>,
    react: Vec<AddSystemsFn>,
    handlers: HashMap<MessageKind, Handler>,
    routes: Routes,
    player_hooks: Vec<(PlayerPhase, PlayerHook)>,
    login: Vec<(LoginRank, PlayerHook)>,
    persist: PersistRegistry,
    commands: Vec<WorldCommand>,
    permissions: Vec<DeclaredNode>,
}

impl Registry {
    /// Plugin names in registration order.
    pub fn plugins(&self) -> &[&'static str] {
        &self.plugins
    }

    /// Core resources, then `preset`, then each plugin's `init_world` in registration order.
    pub fn new_world(
        self: &Arc<Self>,
        init: &WorldInit,
        preset: &dyn Fn(&mut World),
    ) -> WorldParts {
        let mut world = World::new();
        world.insert_resource(WorldOwner { uid: init.owner, kind: init.kind });
        world.insert_resource(GameData(Arc::clone(&init.data)));
        world.insert_resource(RegistryRef(Arc::clone(self)));
        world.insert_resource(WallClock::new(init.now));
        world.insert_resource(WorldRng::from_seed(init.seed));
        world.init_resource::<Outbox>();
        world.init_resource::<SignalQueue>();
        world.init_resource::<Timers>();
        world.init_resource::<PlayerIndex>();
        world.init_resource::<GuidIndex>();
        preset(&mut world);
        for init_world in &self.init_world {
            init_world(&mut world, init);
        }

        WorldParts {
            world,
            tick: self.build_tick(),
            react: self.build_react(),
        }
    }

    pub fn build_tick(&self) -> Schedule {
        let mut schedule = build_schedule(TickSchedule, &self.tick);
        schedule.add_systems(persist::clamp_save_cursors.in_set(Phase::World));

        schedule
    }

    pub fn build_react(&self) -> Schedule {
        build_schedule(ReactSchedule, &self.react)
    }

    pub fn handler(&self, kind: MessageKind) -> Option<&Handler> {
        self.handlers.get(&kind)
    }

    pub fn routes(&self) -> &Routes {
        &self.routes
    }

    pub fn run_player_hooks(&self, world: &mut World, phase: PlayerPhase, player: Entity) {
        let _span = debug_span!("hooks", phase = ?phase).entered();
        for (hook_phase, hook) in &self.player_hooks {
            if *hook_phase == phase {
                hook.run_timed(world, player);
            }
        }
    }

    /// Login notifies by ascending rank, ties in registration order.
    pub fn run_login_burst(&self, world: &mut World, player: Entity) {
        let _span = debug_span!("burst").entered();
        for (_, hook) in &self.login {
            hook.run_timed(world, player);
        }
    }

    pub fn persist(&self) -> &PersistRegistry {
        &self.persist
    }

    /// Every plugin's commands, in registration order.
    pub fn commands(&self) -> &[WorldCommand] {
        &self.commands
    }

    /// The nodes plugins check outside any command.
    pub fn permissions(&self) -> &[DeclaredNode] {
        &self.permissions
    }

    /// Restores a player, then runs the `PlayerPhase::Spawned` hooks.
    pub fn restore_player(
        &self,
        world: &mut World,
        uid: Uid,
        envelope: &SaveEnvelope,
        role: WorldRole,
    ) -> Result<Entity, PersistError> {
        let player = persist::restore_player(world, &self.persist, uid, envelope, role)?;
        self.run_player_hooks(world, PlayerPhase::Spawned, player);

        Ok(player)
    }

    pub fn snapshot_player(
        &self,
        world: &mut World,
        player: Entity,
    ) -> Result<SaveOutcome, PersistError> {
        persist::snapshot(world, &self.persist, player)
    }

    /// Extracts a player after running the `PlayerPhase::Leaving` hooks.
    ///
    /// A failure is `LeaveAborted` if the player still exists.
    pub fn extract_player(
        &self,
        world: &mut World,
        uid: Uid,
    ) -> Result<SaveEnvelope, PersistError> {
        let player = persist::player_entity(world, uid)?;
        self.run_player_hooks(world, PlayerPhase::Leaving, player);

        persist::extract_player(world, &self.persist, uid).map_err(|source| {
            if world.get_entity(player).is_err() {
                return source;
            }
            PersistError::LeaveAborted { player, source: Box::new(source) }
        })
    }
}

fn build_schedule(label: impl ScheduleLabel, adds: &[AddSystemsFn]) -> Schedule {
    let mut schedule = Schedule::new(label);
    schedule.set_executor(SingleThreadedExecutor::new());
    schedule.configure_sets((Phase::World, Phase::Bridge, Phase::Player, Phase::Feature).chain());
    for add in adds {
        add(&mut schedule);
    }

    schedule
}

#[derive(Debug, thiserror::Error)]
pub enum RegistryError {
    #[error("plugin cycle: {0:?}")]
    PluginCycle(Vec<&'static str>),
    #[error("plugin {plugin} was written for plugin API {built_for}, this build is {current}")]
    PluginApi {
        plugin: &'static str,
        built_for: u16,
        current: u16,
    },
    #[error("two handlers for {0:?}")]
    DuplicateHandler(MessageKind),
    #[error("two executors for intent {0}")]
    DuplicateExecutor(&'static str),
    #[error("{0} is routed both as an event and as an intent")]
    RouteKindConflict(&'static str),
    #[error(transparent)]
    Persist(#[from] PersistRegistryError),
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{PingReq, PingRsp, ServerTimeNotify};
    use open_shen_resources::ResourcePack;
    use open_shen_types::UnixMillis;

    use super::*;
    use crate::persist::test_entries::{
        self, BAG, Counter, Item, LEVEL, LINKS, Level, Links, UID, full_envelope,
    };
    use crate::signal::{SettleLimits, emit, request, settle};
    use crate::world::WorldKind;

    #[derive(Resource, Default)]
    struct Log(Vec<&'static str>);

    fn log(world: &mut World, line: &'static str) {
        world.get_resource_or_init::<Log>().0.push(line);
    }

    fn lines(world: &World) -> &[&'static str] {
        &world.resource::<Log>().0
    }

    fn plugin(name: &'static str, build: fn(&mut Registrar)) -> Plugin {
        Plugin { name, api: 1, build }
    }

    fn registry(plugins: &[Plugin]) -> Result<Registry, RegistryError> {
        let mut registrar = Registrar::new();
        for plugin in plugins {
            registrar.add(*plugin);
        }

        registrar.finish()
    }

    fn init() -> WorldInit {
        WorldInit {
            owner: Uid(10001),
            kind: WorldKind::Big,
            seed: 7,
            data: Arc::new(ResourcePack::for_tests("7.2.0")),
            now: UnixMillis(1_000),
        }
    }

    fn ctx(world: &mut World) -> HandlerCtx {
        HandlerCtx {
            uid: Uid(10001),
            player: world.spawn_empty().id(),
            client_seq: ClientSeq(3),
            sent_ms: None,
        }
    }

    fn answer(registry: &Registry, world: &mut World, request: PingReq) -> PingRsp {
        let ctx = ctx(world);
        let Some(Handler::Request(handler)) = registry.handler(MessageKind::PingReq) else {
            panic!("no request handler for PingReq");
        };

        PingRsp::try_from(handler(world, &ctx, request.into())).unwrap()
    }

    fn real_ping(_: &mut World, _: &HandlerCtx, request: PingReq) -> PingRsp {
        PingRsp { seq: request.seq, ..Default::default() }
    }

    fn stub_ping(_: &mut World, _: &HandlerCtx, _: PingReq) -> PingRsp {
        PingRsp { retcode: -1, ..Default::default() }
    }

    #[test]
    fn a_plugin_written_for_another_api_version_fails_finish() {
        let old = Plugin { name: "old", api: 0, build: |_| {} };
        assert!(matches!(
            registry(&[old]),
            Err(RegistryError::PluginApi { plugin: "old", built_for: 0, current: PLUGIN_API })
        ));
    }

    #[test]
    fn adding_a_plugin_twice_registers_it_once() {
        let counted = plugin("counted", |r| r.init_world(|world, _| log(world, "init")));
        let registry = Arc::new(registry(&[counted, counted]).unwrap());
        assert_eq!(registry.plugins(), ["counted"]);

        let parts = registry.new_world(&init(), &|_| {});
        assert_eq!(lines(&parts.world), ["init"]);
    }

    #[test]
    fn dependencies_register_before_their_dependents() {
        #[derive(Debug)]
        struct Opened;
        impl Event for Opened {}

        const CORE: Plugin = Plugin {
            name: "core",
            api: 1,
            build: |r| {
                r.init_world(|world, _| log(world, "core init"));
                r.on_event::<Opened>(|world, _| log(world, "core event"));
                r.on_player(PlayerPhase::Spawned, |world, _| log(world, "core spawned"));
            },
        };

        const ITEM: Plugin = Plugin {
            name: "item",
            api: 1,
            build: |r| {
                r.add(CORE);
                assert!(r.has("core") && r.has("item"));
                r.init_world(|world, _| log(world, "item init"));
            },
        };

        const QUEST: Plugin = Plugin {
            name: "quest",
            api: 1,
            build: |r| {
                r.init_world(|world, _| log(world, "quest init"));
                r.on_event::<Opened>(|world, _| log(world, "quest event"));
                r.on_player(PlayerPhase::Spawned, |world, _| log(world, "quest spawned"));
                r.add(ITEM);
            },
        };

        let registry = Arc::new(registry(&[QUEST, CORE]).unwrap());
        assert_eq!(registry.plugins(), ["core", "item", "quest"]);
        let mut parts = registry.new_world(&init(), &|_| {});
        assert_eq!(
            lines(&parts.world),
            ["core init", "item init", "quest init"]
        );

        parts.world.resource_mut::<Log>().0.clear();
        emit(&mut parts.world, Opened);
        settle(
            &mut parts.world,
            registry.routes(),
            &mut parts.react,
            SettleLimits::default(),
        );
        let player = parts.world.spawn_empty().id();
        registry.run_player_hooks(&mut parts.world, PlayerPhase::Spawned, player);
        assert_eq!(
            lines(&parts.world),
            ["core event", "quest event", "core spawned", "quest spawned"]
        );
    }

    #[test]
    fn commands_register_after_their_plugins_dependencies() {
        fn rain(_: &mut World, _: Entity, _: &Args) -> Result<Reply, Failure> {
            Ok(Reply::success("It rains."))
        }

        const WEATHER: Plugin = Plugin {
            name: "weather",
            api: 1,
            build: |r| r.command(open_shen_commands::command("rain", "command.rain").runs(rain)),
        };

        const SNOW: Plugin = Plugin {
            name: "snow",
            api: 1,
            build: |r| {
                r.command(open_shen_commands::command("snow", "command.snow").runs(rain));
                r.add(WEATHER);
            },
        };

        let registry = registry(&[SNOW]).unwrap();
        let names: Vec<&str> = registry.commands().iter().map(CommandDef::name).collect();

        assert_eq!(names, ["rain", "snow"]);
    }

    #[test]
    fn a_plugin_cycle_is_reported_by_finish() {
        const A: Plugin = Plugin {
            name: "a",
            api: 1,
            build: |r| {
                r.add(B);
            },
        };

        const B: Plugin = Plugin {
            name: "b",
            api: 1,
            build: |r| {
                r.add(A);
            },
        };

        let Err(RegistryError::PluginCycle(cycle)) = registry(&[A]) else {
            panic!("expected a plugin cycle");
        };

        assert_eq!(cycle, ["a", "b", "a"]);
    }

    #[test]
    fn two_handlers_for_one_message_fail_finish() {
        let first = plugin("first", |r| r.on_request(real_ping));
        let second = plugin("second", |r| r.on_request(stub_ping));
        assert!(matches!(
            registry(&[first, second]),
            Err(RegistryError::DuplicateHandler(MessageKind::PingReq))
        ));

        let notify = plugin("notify", |r| r.on_notify::<PingReq>(|_, _, _| {}));
        assert!(matches!(
            registry(&[first, notify]),
            Err(RegistryError::DuplicateHandler(MessageKind::PingReq))
        ));
    }

    #[test]
    fn two_executors_for_one_intent_fail_finish() {
        #[derive(Debug)]
        struct Refresh;
        impl Intent for Refresh {}

        let first = plugin("first", |r| r.on_intent::<Refresh>(|_, _| {}));
        let second = plugin("second", |r| r.on_intent::<Refresh>(|_, _| {}));
        assert!(matches!(
            registry(&[first, second]),
            Err(RegistryError::DuplicateExecutor(name)) if name.ends_with("Refresh")
        ));
    }

    #[test]
    fn a_registered_handler_overrides_a_fallback_registered_before_or_after_it() {
        let stub = plugin("stub", |r| r.on_request_fallback(stub_ping));
        let real = plugin("real", |r| r.on_request(real_ping));
        let request = PingReq { seq: 9, ..Default::default() };

        for order in [[stub, real], [real, stub]] {
            let registry = registry(&order).unwrap();
            let mut world = World::new();
            let response = answer(&registry, &mut world, request.clone());
            assert_eq!((response.retcode, response.seq), (0, 9));
        }
    }

    #[test]
    fn a_fallback_answers_a_message_no_plugin_handles() {
        let stub = plugin("stub", |r| r.on_request_fallback(stub_ping));
        let registry = registry(&[stub]).unwrap();
        let mut world = World::new();
        assert_eq!(
            answer(&registry, &mut world, PingReq::default()).retcode,
            -1
        );
        assert!(registry.handler(MessageKind::PingRsp).is_none());
    }

    #[test]
    fn a_notify_handler_receives_the_decoded_message() {
        let notify = plugin("notify", |r| {
            r.on_notify::<ServerTimeNotify>(|world, ctx, message| {
                world.resource_mut::<Outbox>().respond(ctx, message);
            })
        });

        let registry = registry(&[notify]).unwrap();
        let mut world = World::new();
        world.init_resource::<Outbox>();
        let ctx = ctx(&mut world);
        let Some(Handler::Notify(handler)) = registry.handler(MessageKind::ServerTimeNotify) else {
            panic!("no notify handler");
        };

        let message = ServerTimeNotify { server_time: 5, ..Default::default() };
        handler(&mut world, &ctx, message.clone().into());
        let sent = world.resource_mut::<Outbox>().take();
        assert_eq!(sent[0].packet, message.into());
        assert_eq!(sent[0].client_seq, Some(ClientSeq(3)));
    }

    #[test]
    fn two_fallbacks_for_one_message_fail_finish() {
        let first = plugin("first", |r| r.on_request_fallback(stub_ping));
        let second = plugin("second", |r| r.on_request_fallback(stub_ping));
        assert!(matches!(
            registry(&[first, second]),
            Err(RegistryError::DuplicateHandler(MessageKind::PingReq))
        ));
    }

    #[test]
    fn new_world_holds_every_core_resource_and_plugin_resource() {
        #[derive(Resource)]
        struct QuestState;

        let quest = plugin("quest", |r| {
            r.init_world(|world, _| {
                world.insert_resource(QuestState);
            })
        });

        let registry = Arc::new(registry(&[quest]).unwrap());
        let parts = registry.new_world(&init(), &|_| {});
        let world = &parts.world;

        let owner = world.resource::<WorldOwner>();
        assert_eq!(owner.uid, Uid(10001));
        assert_eq!(owner.kind, WorldKind::Big);
        assert_eq!(world.resource::<GameData>().0.client_version(), "7.2.0");
        assert!(Arc::ptr_eq(&world.resource::<RegistryRef>().0, &registry));
        assert_eq!(world.resource::<WallClock>().now(), UnixMillis(1_000));
        assert!(world.contains_resource::<WorldRng>());
        assert!(world.contains_resource::<Outbox>());
        assert!(world.contains_resource::<SignalQueue>());
        assert!(world.contains_resource::<Timers>());
        assert!(world.contains_resource::<PlayerIndex>());
        assert!(world.contains_resource::<GuidIndex>());
        assert!(world.contains_resource::<QuestState>());
    }

    #[test]
    fn a_plugin_init_world_sees_the_resources_preset_inserted() {
        #[derive(Resource)]
        struct Config(u32);
        #[derive(Resource)]
        struct Seen(u32);

        let reader = plugin("reader", |r| {
            r.init_world(|world, _| {
                let value = world.resource::<Config>().0;
                world.insert_resource(Seen(value));
            })
        });

        let registry = Arc::new(registry(&[reader]).unwrap());
        let parts = registry.new_world(&init(), &|world| world.insert_resource(Config(42)));
        assert_eq!(parts.world.resource::<Seen>().0, 42);
    }

    #[test]
    fn player_hooks_run_for_their_phase_in_registration_order() {
        let hooks = plugin("hooks", |r| {
            r.on_player(PlayerPhase::Login, |world, _| log(world, "login one"));
            r.on_player(PlayerPhase::Spawned, |world, _| log(world, "spawned"));
            r.on_player(PlayerPhase::Login, |world, _| log(world, "login two"));
        });

        let registry = registry(&[hooks]).unwrap();
        let mut world = World::new();
        let player = world.spawn_empty().id();
        registry.run_player_hooks(&mut world, PlayerPhase::Login, player);
        assert_eq!(lines(&world), ["login one", "login two"]);
    }

    #[test]
    fn login_burst_runs_hooks_by_ascending_rank_ties_in_registration_order() {
        let first = plugin("first", |r| {
            r.login_notify(LoginRank(20), |world, _| log(world, "first 20"));
            r.login_notify(LoginRank(10), |world, _| log(world, "first 10"));
        });

        let second = plugin("second", |r| {
            r.login_notify(LoginRank(10), |world, _| log(world, "second 10"));
            r.login_notify(LoginRank(5), |world, _| log(world, "second 5"));
        });

        let registry = registry(&[first, second]).unwrap();
        let mut world = World::new();
        let player = world.spawn_empty().id();
        registry.run_login_burst(&mut world, player);
        assert_eq!(
            lines(&world),
            ["second 5", "first 10", "second 10", "first 20"]
        );
    }

    #[test]
    fn react_schedule_runs_phases_in_order() {
        fn feature(world: &mut World) {
            log(world, "feature");
        }

        fn player(world: &mut World) {
            log(world, "player");
        }

        fn bridge(world: &mut World) {
            log(world, "bridge");
        }

        fn world_side(world: &mut World) {
            log(world, "world");
        }

        let late = plugin("late", |r| {
            r.react(|s| {
                s.add_systems(feature.in_set(Phase::Feature));
                s.add_systems(player.in_set(Phase::Player));
            })
        });

        let early = plugin("early", |r| {
            r.react(|s| {
                s.add_systems(bridge.in_set(Phase::Bridge));
                s.add_systems(world_side.in_set(Phase::World));
            });

            r.tick(|s| {
                s.add_systems(feature.in_set(Phase::Feature));
            });
        });

        let registry = Arc::new(registry(&[late, early]).unwrap());
        let mut parts = registry.new_world(&init(), &|world| {
            world.init_resource::<Log>();
        });

        parts.react.run(&mut parts.world);
        assert_eq!(
            lines(&parts.world),
            ["world", "bridge", "player", "feature"]
        );
        parts.tick.run(&mut parts.world);
        assert_eq!(lines(&parts.world).len(), 5);
    }

    #[test]
    fn registered_routes_drive_settle() {
        #[derive(Debug)]
        struct Opened;
        impl Event for Opened {}
        #[derive(Debug)]
        struct Grant;
        impl Intent for Grant {}

        let routes = plugin("routes", |r| {
            r.on_event::<Opened>(|world, _| {
                log(world, "opened");
                request(world, Grant);
            });
            r.on_intent::<Grant>(|world, _| log(world, "granted"));
        });

        let registry = Arc::new(registry(&[routes]).unwrap());
        let mut parts = registry.new_world(&init(), &|world| {
            world.init_resource::<Log>();
        });

        emit(&mut parts.world, Opened);
        settle(
            &mut parts.world,
            registry.routes(),
            &mut parts.react,
            SettleLimits::default(),
        );
        assert_eq!(lines(&parts.world), ["opened", "granted"]);
    }

    #[derive(Resource, Debug, PartialEq, Eq)]
    struct SeenAtSpawn {
        level: u32,
        items: usize,
    }

    const SAVED: Plugin = Plugin {
        name: "saved",
        api: 1,
        build: |r| {
            r.persist(LEVEL);
            r.persist(BAG);
            r.on_player(PlayerPhase::Spawned, |world, player| {
                let level = world.get::<Level>(player).map_or(0, |level| level.0);
                let items = world.query::<&Item>().iter(world).count();
                world.insert_resource(SeenAtSpawn { level, items });
            });
        },
    };

    #[test]
    fn spawned_hooks_run_after_every_tag_is_loaded() {
        let registry = registry(&[SAVED]).unwrap();
        let mut world = test_entries::world();
        registry
            .restore_player(&mut world, UID, &full_envelope(), WorldRole::Owner)
            .unwrap();
        assert_eq!(
            world.resource::<SeenAtSpawn>(),
            &SeenAtSpawn { level: 5, items: 2 }
        );
    }

    #[test]
    fn changes_made_by_spawned_hooks_are_saved() {
        let levelling = plugin("levelling", |r| {
            r.add(SAVED);
            r.on_player(PlayerPhase::Spawned, |world, player| {
                world.get_mut::<Level>(player).unwrap().0 = 99;
            });
        });

        let registry = registry(&[levelling]).unwrap();
        let mut world = test_entries::world();
        let player = registry
            .restore_player(&mut world, UID, &full_envelope(), WorldRole::Owner)
            .unwrap();
        let outcome = registry.snapshot_player(&mut world, player).unwrap();
        assert_eq!(outcome.encoded, 1);
        assert_eq!(
            &*outcome.envelope.components["test/level"].data,
            test_entries::level_bytes(99)
        );
    }

    #[test]
    fn leaving_hooks_run_before_the_extract_snapshot() {
        let leaving = plugin("leaving", |r| {
            r.add(SAVED);
            r.on_player(PlayerPhase::Leaving, |world, player| {
                assert!(world.get::<Counter<0>>(player).is_some());
                world.get_mut::<Level>(player).unwrap().0 = 42;
            });
        });

        let registry = registry(&[leaving]).unwrap();
        let mut world = test_entries::world();
        registry
            .restore_player(&mut world, UID, &full_envelope(), WorldRole::Owner)
            .unwrap();
        let envelope = registry.extract_player(&mut world, UID).unwrap();
        assert_eq!(
            &*envelope.components["test/level"].data,
            test_entries::level_bytes(42)
        );
        assert!(world.resource::<PlayerIndex>().is_empty());
        assert!(matches!(
            registry.extract_player(&mut world, UID),
            Err(PersistError::NoSuchPlayer(UID))
        ));
    }

    #[test]
    fn a_failed_extract_snapshot_keeps_the_player() {
        let unsavable = plugin("unsavable", |r| {
            r.persist(LINKS);
            r.on_player(PlayerPhase::Leaving, |world, player| {
                let gadget = world.spawn_empty().id();
                world.get_mut::<Links>(player).unwrap().0 = vec![gadget];
            });
        });

        let registry = registry(&[unsavable]).unwrap();
        let mut world = test_entries::world();
        let player = registry
            .restore_player(&mut world, UID, &SaveEnvelope::default(), WorldRole::Owner)
            .unwrap();
        let Err(PersistError::LeaveAborted { player: kept, source }) =
            registry.extract_player(&mut world, UID)
        else {
            panic!("a failed extract snapshot after the Leaving hooks is LeaveAborted");
        };

        assert_eq!(kept, player);
        assert!(matches!(
            *source,
            PersistError::Part { tag: "test/links", source: PartError::Unsaved(_) }
        ));
        assert_eq!(world.resource::<PlayerIndex>().get(UID), Some(player));
    }

    #[test]
    fn a_leaving_hook_that_despawns_the_player_is_not_leave_aborted() {
        let despawning = plugin("despawning", |r| {
            r.on_player(PlayerPhase::Leaving, |world, player| {
                world.despawn(player);
            });
        });

        let registry = registry(&[despawning]).unwrap();
        let mut world = test_entries::world();
        registry
            .restore_player(&mut world, UID, &SaveEnvelope::default(), WorldRole::Owner)
            .unwrap();
        assert!(matches!(
            registry.extract_player(&mut world, UID),
            Err(PersistError::NoSuchPlayer(UID))
        ));
    }
}
