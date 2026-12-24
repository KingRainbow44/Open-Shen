//! The game server: world tasks, session routing, offline operations.
// Plugin instances hold their plugin, so `Send` checks on server futures pass 128 deep.
#![recursion_limit = "256"]

pub mod admin;
pub mod builder;
pub mod commands;
pub mod config;
pub mod coop;
mod echo;
pub mod frontend;
pub mod login;
pub(crate) mod multi;
#[cfg(feature = "plugins")]
pub mod plugin;
pub mod preset;
pub mod proto;
mod quest_scripts;
pub mod report;
pub mod runtime;
pub mod save;
pub mod seam;

use std::sync::Arc;
use std::time::Duration;
use std::{panic, thread};

use open_shen_ecs::prelude::Registry;
#[cfg(feature = "feature-activity")]
use open_shen_feature_activity::ActivityKinds;
use open_shen_lua::ScriptCache;
use open_shen_resources::{
    LoadError, PackDir, PackError, ResourcePack, ResourcesConfig, VISION_OVERLAY,
    scene_meta_scripts,
};
use open_shen_transport::catalogue::sdk;
use open_shen_transport::tunnel::{
    TunnelError, TunnelIdentity, TunnelListenConfig, TunnelListener,
};
use open_shen_transport::{Broker, BrokerError, Delivery, follow_clock};
use open_shen_types::SceneId;
use open_shen_world_gadget::NoEnvAnimalRefresh;
use open_shen_world_gadget::env_animal::gadget::EnvAnimalRules;
use open_shen_world_gadget::spawn::overlay::overlay_groups;
use open_shen_world_scene::aoi::VisionTable;
use open_shen_world_scene::scene::SceneLayouts;
use tokio::task::{JoinError, JoinHandle, JoinSet};
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;
use tracing::{Instrument, debug, error, info, info_span, warn};

pub use builder::{BuildError, GameBuilder, stock_plugins};
pub use config::{GameConfig, GameSections, load_config};

use commands::line::Console;
use commands::{CommandRegistry, ConsoleHandle, LiveCommands};
use config::ConsoleConfig;
use coop::CoopService;
use login::segment_crc::{self, SegmentTrees, TreeFileError};
use login::{LoginService, PresenceTask};
use preset::{GroupScripts, NoMainSceneLayout, SceneScriptError, VisionError, WorldPreset};
use runtime::{RuntimeClock, RuntimeEnv, SessionTable, WorldDirectory, run_tunnel_reader};
use save::offline::OfflineOpTable;
use save::queue::SaveQueue;

pub struct GameServer {
    registry: Arc<Registry>,
    commands: Arc<LiveCommands>,
    offline_ops: Arc<OfflineOpTable>,
    #[cfg(feature = "feature-activity")]
    activity_kinds: ActivityKinds,
    console: ConsoleHandle,
    /// Shared with the plugins, so their clock follows the time offset.
    clock: RuntimeClock,
    #[cfg(feature = "plugins")]
    plugins: Option<Arc<plugin::GamePlugins>>,
}

#[derive(Debug, thiserror::Error)]
pub enum GameError {
    #[error("build: {0}")]
    Build(#[from] BuildError),
    #[error("resources: {0}")]
    Pack(#[from] PackError),
    #[error("resources: {0}")]
    Resources(#[from] LoadError),
    #[error("resource load task: {0}")]
    LoadTask(#[from] JoinError),
    #[error("tunnel: {0}")]
    Tunnel(#[from] TunnelError),
    #[error("broker: {0}")]
    Broker(#[from] BrokerError),
    #[error("http client: {0}")]
    Http(#[from] reqwest::Error),
    #[error("resources: {0}")]
    MainScene(#[from] NoMainSceneLayout),
    #[error("resources: {0}")]
    SceneScripts(#[from] SceneScriptError),
    #[error("resources: {0}")]
    EnvAnimal(#[from] NoEnvAnimalRefresh),
    #[error("resources: {0}")]
    Vision(#[from] VisionError),
    #[error("{0}")]
    SegmentCrc(#[from] TreeFileError),
    #[error(
        "`[game] echo` registers a fake world that commits logins without saves; \
         set `echo_i_know_this_breaks_players = true` to run it on a test deployment"
    )]
    EchoUnconfirmed,
}

impl GameServer {
    pub(crate) fn new(
        registry: Arc<Registry>,
        commands: Arc<LiveCommands>,
        offline_ops: Arc<OfflineOpTable>,
        #[cfg(feature = "feature-activity")] activity_kinds: ActivityKinds,
        clock: RuntimeClock,
        #[cfg(feature = "plugins")] plugins: Option<Arc<plugin::GamePlugins>>,
    ) -> Self {
        Self {
            registry,
            commands,
            offline_ops,
            #[cfg(feature = "feature-activity")]
            activity_kinds,
            console: ConsoleHandle::default(),
            clock,
            #[cfg(feature = "plugins")]
            plugins,
        }
    }

    pub fn commands(&self) -> Arc<CommandRegistry> {
        self.commands.get()
    }

    /// The stdin console of this server, which answers once `run` is serving.
    pub fn console(&self) -> ConsoleHandle {
        self.console.clone()
    }

    /// Serves until `shutdown`, then stops every world and waits for each to finish.
    ///
    /// With `[game] echo` it serves the echo stub instead, without the pack or any world.
    pub async fn run(
        self,
        config: GameConfig,
        broker: Broker,
        shutdown: CancellationToken,
    ) -> Result<(), GameError> {
        if config.game.echo {
            echo::confirm(config.game.echo_i_know_this_breaks_players)?;
            return echo::serve(config, broker, shutdown).await;
        }

        runtime::describe_metrics();
        runtime::record_tick_period(config.game.runtime.tick_period());
        login::describe_metrics();
        seam::audit::describe_metrics();
        save::offline::describe_metrics();

        let stop = shutdown.child_token();
        let served = self.serve(config, &broker, stop.clone()).await;
        stop.cancel();

        served
    }

    async fn serve(
        self,
        config: GameConfig,
        broker: &Broker,
        stop: CancellationToken,
    ) -> Result<(), GameError> {
        // Step 1: Load the pack and log the quest gate.
        #[cfg(feature = "plugins")]
        open_shen_resources::install_plugin_overlays(open_shen_plugin_host::overlays(
            &config.plugins,
        ));
        #[cfg(feature = "feature-gacha")]
        let gacha = seam::gacha::GachaReload::new(config.resources.path.clone());
        let (data, layouts, vision, scripts) = load_pack(config.resources, &config.game).await?;
        log_quest_gate(&data, self.registry.plugins());

        // Step 2: Build the world preset and the shutdown tokens.
        // Not children of `stop`: the listener drains first, then logins, worlds, saves, readers.
        let (worlds, readers_stop) = (CancellationToken::new(), CancellationToken::new());
        let saver_stop = CancellationToken::new();
        let _worlds_guard = worlds.clone().drop_guard();
        let _saver_guard = saver_stop.clone().drop_guard();

        let login_save = config.game.login_save;
        let cache = scripts.inputs.cache.clone();
        let groups = &config.game.groups;
        let (idle, every) = (groups.script_idle(), groups.script_evict_every());
        let evictor = tokio::spawn(evict_idle_groups(cache, idle, every, stop.clone()));

        let preset = WorldPreset::new(&config.game, layouts, vision, scripts);
        #[cfg(feature = "feature-activity")]
        let preset = preset.with_activity_kinds(self.activity_kinds.clone());
        #[cfg(feature = "feature-exploration")]
        let preset = preset.with_death_zones(&data);
        let preset = preset.with_segment_trees(load_segment_trees(&config.game).await?);
        let preset = Arc::new(preset);

        // Step 3: Build the runtime environment.
        let (saves, save_events, saver) =
            SaveQueue::start(broker.clone(), login_save.backoff(), saver_stop.clone());
        let console_config = config.game.console.clone();
        let env = RuntimeEnv {
            registry: self.registry,
            commands: self.commands,
            offline_ops: self.offline_ops,
            data,
            config: config.game.runtime,
            clock: self.clock,
            directory: Arc::new(WorldDirectory::new()),
            sessions: Arc::new(SessionTable::new()),
            broker: broker.clone(),
            login: Arc::new(LoginService::new(login_save, config.hotfix)),
            saves,
            preset,
            http: seam::audit::http_client()?,
            audits: TaskTracker::new(),
            console: self.console.clone(),
            shutdown: worlds.clone(),
            home_pending: Arc::default(),
            homes: Arc::default(),
            #[cfg(any(
                feature = "feature-activity",
                feature = "feature-gacha",
                feature = "feature-shop"
            ))]
            calendar: Default::default(),
            #[cfg(feature = "feature-gacha")]
            gacha,
            #[cfg(feature = "plugins")]
            plugins: self.plugins,
        };

        // Step 4: Start the background services and the tunnel listener.
        let save_events = tokio::spawn(login::run_save_events(env.clone(), save_events));
        #[cfg(feature = "plugins")]
        if let Some(plugins) = &env.plugins {
            plugins.connect(broker, Arc::clone(&env.directory)).await?;
        }

        let clock = start_clock(&env, broker, stop.clone()).await?;

        let console_stop = CancellationToken::new();
        let _console_guard = console_stop.clone().drop_guard();
        #[cfg(feature = "feature-gacha")]
        seam::gacha::serve_reloads(&env, console_stop.clone()).await?;
        // The handle only holds a weak ref, so keep the console alive until `serve` returns.
        let (_console, console_serve) =
            start_console(&env, &console_config, &self.console, console_stop.clone()).await?;
        #[cfg(feature = "plugins")]
        if let Some(plugins) = &env.plugins {
            tokio::spawn(plugin::follow_reloads(
                Arc::clone(plugins),
                Arc::clone(&env.commands),
                Arc::clone(&_console),
                console_stop.clone(),
            ));
        }

        let coop = coop::start(&env).await?;

        let push_stop = CancellationToken::new();
        let _push_guard = push_stop.clone().drop_guard();
        let pushes = multi::push::start(env.clone(), push_stop.clone()).await?;
        #[cfg(feature = "feature-gcg")]
        let duel_pushes = multi::gcg::start(env.clone(), push_stop.clone()).await?;

        let tunnel = &config.game.tunnel;
        let (listener, presence) = open_tunnels(
            &env,
            broker,
            tunnel,
            config.heartbeat_interval,
            stop.clone(),
        )
        .await?;

        // Last, so a ping means the pack is loaded; the all-in-one waits only 5 s for it.
        let ping_stop = stop.child_token();
        let ping = broker.serve_ping(ping_stop.clone()).await?;

        let mut running = Running {
            worlds,
            saver_stop,
            readers_stop,
            console_stop,
            push_stop,
            ping_stop,
            listener,
            presence,
            ping,
            console_serve,
            coop,
            pushes,
            #[cfg(feature = "feature-gcg")]
            duel_pushes,
            saver,
            save_events,
            evictor,
            clock,
        };

        // Step 5: Accept tunnels until shutdown.
        let readers =
            accept_tunnels(&mut running.listener, &env, &stop, &running.readers_stop).await;

        // Step 6: Shut down in dependency order, listener first.
        running.shutdown(&env, readers).await;

        Ok(())
    }
}

/// Everything `serve` started, kept so `shutdown` can wind it down in dependency order.
struct Running {
    worlds: CancellationToken,
    saver_stop: CancellationToken,
    readers_stop: CancellationToken,
    console_stop: CancellationToken,
    push_stop: CancellationToken,
    ping_stop: CancellationToken,
    listener: TunnelListener,
    presence: PresenceTask,
    ping: JoinHandle<()>,
    console_serve: JoinHandle<()>,
    coop: CoopService,
    pushes: JoinHandle<()>,
    #[cfg(feature = "feature-gcg")]
    duel_pushes: JoinHandle<()>,
    saver: JoinHandle<()>,
    save_events: JoinHandle<()>,
    evictor: JoinHandle<()>,
    clock: JoinHandle<()>,
}

impl Running {
    /// Stops the listener first, then the services, saves and readers.
    async fn shutdown(self, env: &RuntimeEnv, mut readers: JoinSet<()>) {
        #[cfg(feature = "plugins")]
        if let Some(plugins) = &env.plugins {
            plugins.server_stopping();
        }
        self.ping_stop.cancel();
        if let Err(error) = self.ping.await {
            error!("game ping task failed: {error}");
        }

        self.listener.drain();
        self.presence.drain();

        self.console_stop.cancel();
        if let Err(error) = self.console_serve.await {
            error!("console task failed: {error}");
        }

        self.coop.stop().await;

        self.push_stop.cancel();
        if let Err(error) = self.pushes.await {
            error!("multi push task failed: {error}");
        }
        #[cfg(feature = "feature-gcg")]
        if let Err(error) = self.duel_pushes.await {
            error!("card game push task failed: {error}");
        }

        env.login.stop().await;
        self.worlds.cancel();
        if let Err(left) = save::shutdown::drain(env).await {
            error!("{} saves were still unacknowledged at shutdown", left.len());
        }

        self.saver_stop.cancel();
        if let Err(error) = self.saver.await {
            error!("saver task failed: {error}");
        }

        if let Err(error) = self.save_events.await {
            error!("save events task failed: {error}");
        }

        if let Err(error) = self.evictor.await {
            error!("group script eviction task failed: {error}");
        }

        if let Err(error) = self.clock.await {
            error!("region clock task failed: {error}");
        }

        env.login.settle().await;
        self.presence.stop().await;
        self.readers_stop.cancel();
        while let Some(finished) = readers.join_next().await {
            log_reader_exit(finished);
        }
    }
}

/// Follows the region clock setting until `stop`.
async fn start_clock(
    env: &RuntimeEnv,
    broker: &Broker,
    stop: CancellationToken,
) -> Result<JoinHandle<()>, GameError> {
    let setting_changes = broker.topic(&sdk::SETTING_CHANGED);
    let setting_changes = broker.subscribe(&setting_changes, Delivery::Fanout).await?;
    let clock = follow_clock(
        broker.clone(),
        env.clock.offset().clone(),
        setting_changes,
        stop,
    );

    Ok(tokio::spawn(clock))
}

/// Starts the stdin console and attaches it to the server's handle, returning the console.
async fn start_console(
    env: &RuntimeEnv,
    config: &ConsoleConfig,
    handle: &ConsoleHandle,
    stop: CancellationToken,
) -> Result<(Arc<Console>, JoinHandle<()>), GameError> {
    let lang = config
        .lang()
        .expect("console language validated at config load");
    let console = Arc::new(Console::new(env.clone(), lang, config.reply_timeout()));
    let serving = admin::serve::start(console.clone(), stop).await?;
    handle.attach(&console);

    Ok((console, serving))
}

/// Starts the tunnel listener, then registers its endpoint with node.
async fn open_tunnels(
    env: &RuntimeEnv,
    broker: &Broker,
    config: &TunnelListenConfig,
    heartbeat: Duration,
    stop: CancellationToken,
) -> Result<(TunnelListener, PresenceTask), GameError> {
    let identity = TunnelIdentity::generate()?;
    let listener = TunnelListener::start(broker, config, identity, stop.clone()).await?;
    info!("game serving tunnels at {}", listener.endpoint());
    let endpoint = listener.endpoint().to_string();
    let presence = login::start_presence(env, endpoint, heartbeat, stop).await?;

    Ok((listener, presence))
}

/// Bounded by the save drain, so an audit service that never answers can't hold up shutdown.
pub(crate) async fn drain_audits(audits: &TaskTracker, deadline: tokio::time::Instant) {
    audits.close();
    if tokio::time::timeout_at(deadline, audits.wait())
        .await
        .is_err()
    {
        warn!(
            "{} audit POSTs still in flight at shutdown, dropped",
            audits.len()
        );
    }
}

/// Drops the group structs no world fetched for `idle`, every `period`.
async fn evict_idle_groups(
    cache: Arc<ScriptCache>,
    idle: Duration,
    period: Duration,
    stop: CancellationToken,
) {
    let mut every = tokio::time::interval(period);

    loop {
        tokio::select! {
            () = stop.cancelled() => return,
            _ = every.tick() => {
                let now = tokio::time::Instant::now().into_std();
                let evicted = cache.evict_idle(idle, now);
                if evicted > 0 {
                    debug!("evicted {evicted} idle group scripts");
                }
            }
        }
    }
}

/// Logs how many main quests can start and how many the gate recovered.
fn log_quest_gate(data: &ResourcePack, plugins: &[&str]) {
    let quests = open_shen_player_quest::gate::report::report(data, plugins);
    info!(
        mains = quests.mains,
        startable = quests.startable,
        recovered = quests.recovered.len(),
        "quest gate"
    );
}

/// Accepts tunnels and spawns a reader for each, until `stop` fires or the listener closes.
///
/// Returns the reader set.
async fn accept_tunnels(
    listener: &mut TunnelListener,
    env: &RuntimeEnv,
    stop: &CancellationToken,
    readers_stop: &CancellationToken,
) -> JoinSet<()> {
    let mut readers = JoinSet::new();

    loop {
        tokio::select! {
            () = stop.cancelled() => break,
            tunnel = listener.accept() => match tunnel {
                Some(tunnel) => {
                    let span = info_span!("tunnel", gate = tunnel.peer.id.get());
                    let reader = run_tunnel_reader(tunnel, env.clone(), readers_stop.clone());
                    readers.spawn(reader.instrument(span));
                }
                None => break,
            },
            Some(finished) = readers.join_next() => log_reader_exit(finished),
        }
    }

    readers
}

fn log_reader_exit(finished: Result<(), JoinError>) {
    if let Err(error) = finished {
        error!("tunnel reader failed: {error}");
    }
}

type LoadedPack = (Arc<ResourcePack>, SceneLayouts, VisionTable, GroupScripts);

async fn load_segment_trees(game: &GameSections) -> Result<SegmentTrees, GameError> {
    let Some(dir) = game.segment_crc.dir.clone() else {
        return Ok(SegmentTrees::default());
    };

    let trees = tokio::task::spawn_blocking(move || segment_crc::load(&dir)).await??;
    info!("segment crc check on, {} module trees", trees.len());

    Ok(trees)
}

/// A bad scene meta script, a missing env animal refresh row or a bad vision file refuses start.
async fn load_pack(
    resources: ResourcesConfig,
    game: &GameSections,
) -> Result<LoadedPack, GameError> {
    let limits = game.lua;
    let groups = preset::group_load_config(&game.groups);
    let areas = preset::pack_areas(&game.world);
    let world_spawns = game.world.world_spawns;

    tokio::task::spawn_blocking(move || {
        let pack = PackDir::open(&resources)?;
        // The scripts are many small files, read while the tables keep the cores busy.
        let (data, scripts) = thread::scope(|scope| {
            let scripts = scope.spawn(|| pack.read_scripts());
            let data = ResourcePack::load_from(&pack, &areas);
            let scripts = scripts.join();
            (
                data,
                scripts.unwrap_or_else(|panic| panic::resume_unwind(panic)),
            )
        });
        let (data, scripts) = (data?, scripts?);
        EnvAnimalRules::from_const_values(&data.item().const_values)?;

        let overlay = pack.exists(VISION_OVERLAY).then_some(&data.scene().vision);
        let vision = preset::vision_table(overlay)?;

        let metas = scene_meta_scripts(&scripts);
        let scenes: Vec<SceneId> = metas.iter().map(|meta| meta.scene).collect();
        let layouts = preset::scene_layouts(metas, limits)?;
        preset::require_main_scene(&layouts)?;

        let mut levels =
            preset::member_levels(data.monster().monsters.iter(), data.gadget().gadgets.iter());
        levels.sought = preset::sought_members(&data);
        let mut scripts =
            preset::group_scripts(scripts, &scenes, &levels, &vision, &groups, limits)?;

        if world_spawns {
            let rows = &data.world_spawns().spawns;
            let overlays = overlay_groups(&scripts.scenes, rows, &levels, &vision, &groups);
            info!("world spawns overlay on: {} scenes", overlays.0.len());
            scripts.overlays = Some(overlays);
        }

        Ok((Arc::new(data), layouts, vision, scripts))
    })
    .await?
}

#[cfg(test)]
mod tests {
    use open_shen_lua::{ChunkKey, SandboxSpec, Vm, VmLimits};
    use open_shen_types::GroupId;

    use super::*;

    #[tokio::test(start_paused = true)]
    async fn the_audit_drain_gives_up_at_the_save_drain_deadline() {
        let audits = TaskTracker::new();
        audits.spawn(std::future::pending::<()>());
        let started = tokio::time::Instant::now();

        drain_audits(&audits, started + Duration::from_secs(60)).await;

        assert_eq!(started.elapsed(), Duration::from_secs(60));
    }

    #[tokio::test(start_paused = true)]
    async fn the_evict_timer_drops_a_group_no_world_fetched_for_five_minutes() {
        let path = "Scene/3/scene3_group7.lua";
        let source = "gadgets = {}\ninit_config = { suite = 1 }\n";
        let cache = ScriptCache::preload([(path.to_owned(), source.as_bytes().to_vec())]);
        let mut vm = Vm::new(cache.clone(), &SandboxSpec::default(), VmLimits::default()).unwrap();
        vm.load_group(SceneId(3), GroupId(7)).unwrap();
        vm.unload(&ChunkKey::Group(GroupId(7)));

        let stop = CancellationToken::new();
        let groups = config::GroupsSection::default();
        let (idle, every) = (groups.script_idle(), groups.script_evict_every());
        let timer = tokio::spawn(evict_idle_groups(cache.clone(), idle, every, stop.clone()));

        tokio::time::sleep(idle + 2 * every).await;
        stop.cancel();
        timer.await.unwrap();

        assert!(cache.group(path).is_none());
    }
}
