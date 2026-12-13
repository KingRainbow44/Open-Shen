//! Test environments and in-process gate tunnels for the runtime's tests.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::num::NonZeroU16;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

#[cfg(feature = "feature-home")]
use open_shen_common::proto::PlayerBrief;
use open_shen_data::OfflineOpRow;
use open_shen_ecs::prelude::{
    Component, PersistEntry, PersistScope, Registrar, Registry, SchemaVersion, WorldKind,
    changed_on_root, spawn_player,
};
use open_shen_proto::game::{PlayerLoginReq, PlayerLoginRsp};
use open_shen_proto::{MessageKind, Packet};
use open_shen_resources::{
    Area, AvatarTables, DropTables, ItemTables, NameIndex, PackDir, QuestTables, ResourcePack,
    ResourcesConfig, SceneTables, WeaponTables,
};
use open_shen_transport::catalogue::{self, dbgate};
use open_shen_transport::multi::{Partition, PartitionMap};
use open_shen_transport::proto::get_account_req::Key;
use open_shen_transport::proto::{
    AccountChangedNotify, AccountInfo, AppendOfflineOpReq, AppendOfflineOpRsp, BlockData,
    BlockSaveResult, ClaimHomeReq, ClaimHomeRsp, ClaimMailsReq, ClaimMailsRsp, CommitOutcome,
    GetAccountReq, GetAccountRsp, GetAccountsReq, GetAccountsRsp, GetMailsReq, GetMailsRsp,
    GlobalMailNotify, HomeClaimOutcome, ListOfflineOpsReq, ListOfflineOpsRsp, ListServersReq,
    ListServersRsp, LoadBlocksReq, LoadBlocksRsp, LoadHomeReq, LoadHomeRsp, LoadPlayerReq,
    LoadPlayerRsp, LocatePlayersReq, LocatePlayersRsp, LoginAbortNotify, LoginCommitReq,
    LoginCommitRsp, MpStatusVersion, NewMailNotify, NodeReannounceNotify, NodeResyncNotify,
    OfflineOpData, ParkOfflineOpReq, ParkOfflineOpRsp, PlayerStatus, PlayerStatusNotify,
    ReannounceReq, ReannounceRsp, ReleaseHomeNotify, RemoveMpStatusNotify, SaveBlocksReq,
    SaveBlocksRsp, SaveHomeReq, SaveHomeRsp, SavePlayerReq, SavePlayerRsp, SaveResult,
    SdkBackNotify, SendMailReq, SendMailRsp, ServerInfo, SocialPushNotify, TrimOfflineOpsReq,
    TrimOfflineOpsRsp, TunnelSessionOpen,
};
#[cfg(feature = "feature-home")]
use open_shen_transport::proto::{PeekBriefsReq, PeekBriefsRsp};
use open_shen_transport::tunnel::{
    DEFAULT_MAX_HANDSHAKES, OutFrame, OutboundBatch, SessionId, SessionKey, Tunnel,
    TunnelConnector, TunnelDialConfig, TunnelEvent, TunnelIdentity, TunnelListenConfig,
    TunnelListener, TunnelTx,
};
use open_shen_transport::{
    Broker, BrokerConfig, Context, Delivery, Identity, InProcessBus, QueueGroup, Region, Request,
    Scope, ServerId, Service, ServiceKind, Subscription, TraceId,
};
use open_shen_types::{
    ClientSeq, CloseReason, Retcode, SceneId, TimeZone, Uid, UnixMillis, Vec2, Vec3,
};
use open_shen_world_scene::scene::{SceneLayout, SceneLayouts};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

use super::sessions::ReaderId;
use super::{
    Route, RuntimeClock, RuntimeConfig, RuntimeEnv, SessionRef, SessionTable, WorldDirectory,
    WorldHandle, WorldKey, run_tunnel_reader,
};
use crate::commands::{CommandRegistry, LiveCommands};
use crate::config::{GameSections, LoginSaveConfig};
use crate::login::LoginService;
use crate::preset::WorldPreset;
use crate::save::offline::OfflineOpTable;
use crate::save::queue::{SaveEvent, SaveQueue};

pub(crate) const GAME: ServerId = ServerId::new(1).unwrap();
/// A missing event fails the test after this long instead of hanging the suite.
const WAIT: Duration = Duration::from_secs(5);

pub(crate) fn env(registry: Registry) -> RuntimeEnv {
    env_with(registry, RuntimeConfig::default())
}

pub(crate) fn env_with(registry: Registry, config: RuntimeConfig) -> RuntimeEnv {
    let (_bus, broker) = game_broker();
    env_on(registry, config, broker, LoginSaveConfig::default()).0
}

/// An env whose broker is `broker`, with the save events a test may read.
pub(crate) fn env_on(
    registry: Registry,
    config: RuntimeConfig,
    broker: Broker,
    login_save: LoginSaveConfig,
) -> (RuntimeEnv, mpsc::Receiver<SaveEvent>) {
    let (saves, events, _saver) = SaveQueue::start(
        broker.clone(),
        login_save.backoff(),
        CancellationToken::new(),
    );
    let env = RuntimeEnv {
        registry: Arc::new(registry),
        commands: Arc::new(LiveCommands::new(
            CommandRegistry::new(crate::commands::stock_commands()).unwrap(),
            Vec::new(),
            Vec::new(),
        )),
        offline_ops: Arc::default(),
        data: Arc::new(test_pack()),
        config,
        clock: RuntimeClock::starting_at(UnixMillis(1_000_000)),
        directory: Arc::new(WorldDirectory::new()),
        sessions: Arc::new(SessionTable::new()),
        broker,
        login: Arc::new(LoginService::new(login_save, Vec::new())),
        saves,
        preset: Arc::default(),
        http: crate::seam::audit::http_client().unwrap(),
        audits: TaskTracker::new(),
        console: crate::commands::ConsoleHandle::default(),
        shutdown: CancellationToken::new(),
        home_pending: Arc::default(),
        homes: Arc::default(),
        #[cfg(any(
            feature = "feature-activity",
            feature = "feature-gacha",
            feature = "feature-shop"
        ))]
        calendar: Default::default(),
        #[cfg(feature = "feature-gacha")]
        gacha: Default::default(),
        #[cfg(feature = "plugins")]
        plugins: None,
    };

    (env, events)
}

/// Empty tables for `init_world`, the console and the mail executor's template rewards.
pub(crate) fn test_pack() -> ResourcePack {
    let mut pack = ResourcePack::for_tests("7.2.0");
    pack.set_avatar(AvatarTables::default());
    pack.set_drops(DropTables::default());
    pack.set_item(ItemTables::default());
    pack.set_weapon(WeaponTables::default());
    pack.set_scene(SceneTables::default());
    pack.set_quest(QuestTables::default());
    pack.set_names(NameIndex::default());

    pack
}

/// open-shen-resources' `pack-minimal`: hero `10000901` and scene 3 among its rows.
pub(crate) fn fixture_pack() -> ResourcePack {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../crates/open-shen-resources/tests/fixtures/pack-minimal"
    );
    let config = ResourcesConfig { path: path.into() };
    let pack = PackDir::open(&config).unwrap();

    ResourcePack::load_from(&pack, &Area::ALL).unwrap()
}

pub(crate) fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// Daily resets pinned to UTC, so no test runs on the host's zone.
fn game_sections(extra: &str) -> GameSections {
    let mut game: GameSections =
        toml::from_str(&format!("tunnel = {{ listen = \"mem\" }}\n{extra}")).unwrap();
    game.daily.timezone = TimeZone::default();

    game
}

/// No scene laid out, so no login can resume at scene 3's born point.
pub(crate) fn unlaid_preset() -> WorldPreset {
    WorldPreset::without_vision(&game_sections(""), SceneLayouts::default())
}

/// `[game]` from `extra` with scene 3 laid out, born position included.
pub(crate) fn scene_three_preset(extra: &str) -> WorldPreset {
    let game = game_sections(extra);
    let layout = SceneLayout {
        begin: Vec2::new(-8704.0, -6656.0),
        size: Vec2::new(16384.0, 16384.0),
        born_pos: Vec3::new(2747.6, 194.6, -1719.0),
        born_rot: Vec3::new(0.0, 307.0, 0.0),
        die_y: -1100.0,
    };
    let layouts = SceneLayouts(Arc::new(HashMap::from([(SceneId(3), layout)])));

    WorldPreset::without_vision(&game, layouts)
}

/// A reader that closes its tunnel on `env.shutdown`, as the worlds stop.
pub(crate) fn spawn_reader(tunnel: Tunnel, env: &RuntimeEnv) -> JoinHandle<()> {
    tokio::spawn(run_tunnel_reader(tunnel, env.clone(), env.shutdown.clone()))
}

pub(crate) fn empty_registry() -> Registry {
    Registrar::new().finish().unwrap()
}

pub(crate) async fn within<T>(future: impl Future<Output = T>) -> T {
    timeout(WAIT, future).await.expect("timed out")
}

pub(crate) async fn until(mut condition: impl FnMut() -> bool) {
    within(async {
        while !condition() {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await;
}

pub(crate) fn big(owner: u32) -> WorldKey {
    WorldKey { kind: WorldKind::Big, owner: Uid(owner) }
}

/// Opens `session` on `gate`, puts player `uid` in its own world and routes the session there.
pub(crate) async fn in_world(env: &RuntimeEnv, gate: &Gate, session: u32, uid: u32) -> WorldHandle {
    gate.open(session);
    let key = gate.key(session);
    until(|| env.sessions.route(key).is_some()).await;
    let world = env.directory.get_or_start(big(uid), env);
    let tunnel = env.sessions.session(key).unwrap();
    let session = tunnel.clone();
    world
        .run(move |cx| {
            spawn_player(cx.world, Uid(uid)).unwrap();
            cx.attach(Uid(uid), tunnel);
        })
        .await
        .unwrap();
    let route = Route::InWorld { uid: Uid(uid), world: world.clone() };
    assert!(env.sessions.set_route(&session, route));

    world
}

pub(crate) fn broker(bus: &InProcessBus, kind: ServiceKind, id: u32) -> Broker {
    let scope = Scope::Region(Region::new("dev").unwrap());
    let identity = Identity::new(scope, kind, ServerId::new(id).unwrap()).unwrap();
    let config: BrokerConfig = toml::from_str("kind = \"in_process\"").unwrap();

    Broker::in_process(bus, identity, &config)
}

/// A game broker on a fresh in-process bus, for the fake services below.
pub(crate) fn game_broker() -> (InProcessBus, Broker) {
    let bus = InProcessBus::new();
    let game = broker(&bus, ServiceKind::Game, GAME.get());

    (bus, game)
}

/// Serves dbgate's player routes on `bus`, with each request waiting for the test to answer it.
pub(crate) struct Dbgate {
    saves: Service<SavePlayerReq, SavePlayerRsp>,
    loads: Service<LoadPlayerReq, LoadPlayerRsp>,
    parks: Service<ParkOfflineOpReq, ParkOfflineOpRsp>,
    trims: Service<TrimOfflineOpsReq, TrimOfflineOpsRsp>,
    appends: Service<AppendOfflineOpReq, AppendOfflineOpRsp>,
    /// Answered at once from here, so every login lists an empty queue unless a test adds ops.
    offline_ops: Arc<Mutex<Vec<OfflineOpData>>>,
    /// Joins `offline_ops` once the next list is answered.
    late_ops: Arc<Mutex<Vec<OfflineOpData>>>,
    lists: Arc<AtomicUsize>,
    lists_open: watch::Sender<bool>,
    lister: JoinHandle<()>,
    /// Block rows by id, which saves write at once unless held and loads page through.
    blocks: BlockRows,
    hold_blocks: Arc<AtomicBool>,
    block_loads: Arc<AtomicUsize>,
    held_block_saves: mpsc::UnboundedReceiver<Request<SaveBlocksReq, SaveBlocksRsp>>,
    block_tasks: [JoinHandle<()>; 2],
}

type BlockRows = Arc<Mutex<BTreeMap<u32, BlockData>>>;

impl Dbgate {
    pub(crate) async fn serve(bus: &InProcessBus) -> Self {
        let dbgate = broker(bus, ServiceKind::Dbgate, 1);
        let group = || Delivery::Queue(QueueGroup::service(ServiceKind::Dbgate));
        let saves = dbgate.route(&dbgate::PLAYER_SAVE);
        let loads = dbgate.route(&dbgate::PLAYER_LOAD);
        let parks = dbgate.route(&dbgate::OFFLINE_OP_PARK);
        let trims = dbgate.route(&dbgate::OFFLINE_OP_TRIM);
        let appends = dbgate.route(&dbgate::OFFLINE_OP_APPEND);
        let lists = dbgate.route(&dbgate::OFFLINE_OP_LIST);
        let lists = dbgate.serve(&lists, group()).await.unwrap();
        let offline_ops = Arc::<Mutex<Vec<OfflineOpData>>>::default();
        let late_ops = Arc::<Mutex<Vec<OfflineOpData>>>::default();
        let listed = Arc::<AtomicUsize>::default();
        let (lists_open, open) = watch::channel(true);
        let (queued, late) = (offline_ops.clone(), late_ops.clone());
        let lister = answer_lists(lists, queued, late, listed.clone(), open);
        let lister = tokio::spawn(lister);
        let block_saves = dbgate.route(&dbgate::BLOCK_SAVE);
        let block_saves = dbgate.serve(&block_saves, group()).await.unwrap();
        let block_loads = dbgate.route(&dbgate::BLOCK_LOAD);
        let block_loads = dbgate.serve(&block_loads, group()).await.unwrap();
        let blocks = BlockRows::default();
        let hold_blocks = Arc::new(AtomicBool::new(false));
        let (held, held_block_saves) = mpsc::unbounded_channel();
        let saver = answer_block_saves(block_saves, blocks.clone(), hold_blocks.clone(), held);
        let loaded = Arc::<AtomicUsize>::default();
        let block_tasks = [
            tokio::spawn(saver),
            tokio::spawn(answer_block_loads(
                block_loads,
                blocks.clone(),
                loaded.clone(),
            )),
        ];

        Self {
            saves: dbgate.serve(&saves, group()).await.unwrap(),
            loads: dbgate.serve(&loads, group()).await.unwrap(),
            parks: dbgate.serve(&parks, group()).await.unwrap(),
            trims: dbgate.serve(&trims, group()).await.unwrap(),
            appends: dbgate.serve(&appends, group()).await.unwrap(),
            offline_ops,
            late_ops,
            lists: listed,
            lists_open,
            lister,
            blocks,
            hold_blocks,
            block_loads: loaded,
            held_block_saves,
            block_tasks,
        }
    }

    /// Block saves from now on wait for `next_block_save` instead of being written at once.
    pub(crate) fn hold_block_saves(&self) {
        self.hold_blocks.store(true, Ordering::Relaxed);
    }

    pub(crate) async fn next_block_save(&mut self) -> Request<SaveBlocksReq, SaveBlocksRsp> {
        within(self.held_block_saves.recv()).await.unwrap()
    }

    /// `block.load` requests answered so far.
    pub(crate) fn block_loads(&self) -> usize {
        self.block_loads.load(Ordering::Relaxed)
    }

    pub(crate) fn block_rows(&self) -> Vec<BlockData> {
        lock(&self.blocks).values().cloned().collect()
    }

    pub(crate) fn put_block(&self, row: BlockData) {
        lock(&self.blocks).insert(row.block_id, row);
    }

    /// The first page `player.load` carries: one row, and the cursor when more are left.
    fn first_block_page(&self) -> (Vec<BlockData>, u32) {
        block_page(&lock(&self.blocks), 0)
    }

    pub(crate) async fn next_save(&mut self) -> Request<SavePlayerReq, SavePlayerRsp> {
        within(self.saves.next()).await.unwrap()
    }

    /// Writes every player save while `period` of paused time passes, so none backs off.
    pub(crate) async fn write_saves_for(&mut self, period: Duration) {
        let passed = tokio::time::sleep(period);
        tokio::pin!(passed);
        loop {
            tokio::select! {
                () = &mut passed => return,
                Some(request) = self.saves.next() => {
                    let reply = SavePlayerRsp {
                        retcode: Retcode::SUCC.0,
                        result: SaveResult::WRITTEN,
                        stored_data_version: request.message.data_version,
                        ..SavePlayerRsp::default()
                    };
                    request.reply(&reply).await.unwrap();
                }
            }
        }
    }

    pub(crate) async fn next_load(&mut self) -> Request<LoadPlayerReq, LoadPlayerRsp> {
        within(self.loads.next()).await.unwrap()
    }

    pub(crate) async fn next_park(&mut self) -> Request<ParkOfflineOpReq, ParkOfflineOpRsp> {
        within(self.parks.next()).await.unwrap()
    }

    /// Fails the test if a park arrives within 100 ms.
    pub(crate) async fn no_park(&mut self) {
        let next = timeout(Duration::from_millis(100), self.parks.next()).await;
        assert!(next.is_err(), "a park arrived");
    }

    pub(crate) async fn next_trim(&mut self) -> Request<TrimOfflineOpsReq, TrimOfflineOpsRsp> {
        within(self.trims.next()).await.unwrap()
    }

    pub(crate) async fn next_append(&mut self) -> Request<AppendOfflineOpReq, AppendOfflineOpRsp> {
        within(self.appends.next()).await.unwrap()
    }

    /// Fails the test if an append arrives within 100 ms.
    pub(crate) async fn no_append(&mut self) {
        let next = timeout(Duration::from_millis(100), self.appends.next()).await;
        assert!(next.is_err(), "an append arrived");
    }

    /// Fails the test if a trim arrives within 100 ms.
    pub(crate) async fn no_trim(&mut self) {
        let next = timeout(Duration::from_millis(100), self.trims.next()).await;
        assert!(next.is_err(), "a trim arrived");
    }

    /// Adds `rows` to the queue later lists answer with.
    pub(crate) fn queue_offline_ops(&self, rows: &[OfflineOpRow]) {
        lock(&self.offline_ops).extend(rows.iter().map(op_data));
    }

    /// Adds `rows` once the next list is answered, like an append racing a login's list.
    pub(crate) fn queue_offline_ops_after_the_next_list(&self, rows: &[OfflineOpRow]) {
        lock(&self.late_ops).extend(rows.iter().map(op_data));
    }

    /// Offline op lists from now on are counted but wait for `release_lists` to be answered.
    pub(crate) fn hold_lists(&self) {
        self.lists_open.send_replace(false);
    }

    pub(crate) fn release_lists(&self) {
        self.lists_open.send_replace(true);
    }

    /// `offline_op.list` requests received so far.
    pub(crate) fn lists(&self) -> usize {
        self.lists.load(Ordering::Relaxed)
    }
}

impl Drop for Dbgate {
    fn drop(&mut self) {
        self.lister.abort();
        for task in &self.block_tasks {
            task.abort();
        }
    }
}

/// One row a page, so every multi-block load pages.
fn block_page(rows: &BTreeMap<u32, BlockData>, after: u32) -> (Vec<BlockData>, u32) {
    let mut later = rows.range(after + 1..);
    let page: Vec<BlockData> = later
        .next()
        .map(|(_, row)| row.clone())
        .into_iter()
        .collect();
    let next = match (page.first(), later.next()) {
        (Some(row), Some(_)) => row.block_id,
        _ => 0,
    };

    (page, next)
}

async fn answer_block_saves(
    mut saves: Service<SaveBlocksReq, SaveBlocksRsp>,
    rows: BlockRows,
    hold: Arc<AtomicBool>,
    held: mpsc::UnboundedSender<Request<SaveBlocksReq, SaveBlocksRsp>>,
) {
    while let Some(request) = saves.next().await {
        if hold.load(Ordering::Relaxed) {
            let _ = held.send(request);
            continue;
        }

        let mut results = Vec::new();
        for block in &request.message.blocks {
            lock(&rows).insert(block.block_id, block.clone());
            results.push(BlockSaveResult {
                block_id: block.block_id,
                result: SaveResult::WRITTEN,
                stored_data_version: block.data_version,
                ..BlockSaveResult::default()
            });
        }

        let reply = SaveBlocksRsp {
            retcode: Retcode::SUCC.0,
            results,
            ..SaveBlocksRsp::default()
        };

        let _ = request.reply(&reply).await;
    }
}

async fn answer_block_loads(
    mut loads: Service<LoadBlocksReq, LoadBlocksRsp>,
    rows: BlockRows,
    loaded: Arc<AtomicUsize>,
) {
    while let Some(request) = loads.next().await {
        loaded.fetch_add(1, Ordering::Relaxed);
        let (blocks, next_block_id) = block_page(&lock(&rows), request.message.after_block_id);
        let reply = LoadBlocksRsp {
            retcode: Retcode::SUCC.0,
            blocks,
            next_block_id,
            ..LoadBlocksRsp::default()
        };

        let _ = request.reply(&reply).await;
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn op_data(row: &OfflineOpRow) -> OfflineOpData {
    OfflineOpData {
        seq: row.seq.0,
        kind: row.kind,
        payload: row.payload.clone(),
        created_at_ms: row.created_at.0,
        ..OfflineOpData::default()
    }
}

async fn answer_lists(
    mut lists: Service<ListOfflineOpsReq, ListOfflineOpsRsp>,
    offline_ops: Arc<Mutex<Vec<OfflineOpData>>>,
    late_ops: Arc<Mutex<Vec<OfflineOpData>>>,
    listed: Arc<AtomicUsize>,
    mut open: watch::Receiver<bool>,
) {
    while let Some(request) = lists.next().await {
        listed.fetch_add(1, Ordering::Relaxed);
        if open.wait_for(|open| *open).await.is_err() {
            return;
        }

        let after = request.message.after_seq;
        let limit = usize::try_from(request.message.limit).unwrap_or(usize::MAX);
        let mut ops: Vec<OfflineOpData> = {
            let mut queued = lock(&offline_ops);
            let ops = queued.iter().filter(|op| op.seq > after).cloned().collect();
            queued.append(&mut lock(&late_ops));
            ops
        };

        let more = ops.len() > limit;
        ops.truncate(limit);
        let reply = ListOfflineOpsRsp {
            retcode: Retcode::SUCC.0,
            ops,
            more,
            ..ListOfflineOpsRsp::default()
        };

        let _ = request.reply(&reply).await;
    }
}

/// Serves node's login and status routes on `bus`, and a server list naming one multi partition.
pub(crate) struct Node {
    commits: Service<LoginCommitReq, LoginCommitRsp>,
    aborts: Subscription<LoginAbortNotify>,
    statuses: Subscription<PlayerStatusNotify>,
    lister: JoinHandle<()>,
}

impl Drop for Node {
    fn drop(&mut self) {
        self.lister.abort();
    }
}

async fn answer_server_lists(mut lists: Service<ListServersReq, ListServersRsp>) {
    let partitions = PartitionMap::new(NonZeroU16::MIN).endpoint(&[Partition(0)]);
    let multi = ServerInfo {
        kind: u32::from(ServiceKind::Multi as u8),
        server_id: 1,
        endpoints: vec![partitions],
        ..ServerInfo::default()
    };

    while let Some(request) = lists.next().await {
        let reply = ListServersRsp {
            retcode: Retcode::SUCC.0,
            servers: vec![multi.clone()],
            ..ListServersRsp::default()
        };
        let _ = request.reply(&reply).await;
    }
}

impl Node {
    pub(crate) async fn serve(bus: &InProcessBus) -> Self {
        let node = broker(bus, ServiceKind::Node, 1);
        let group = || Delivery::Queue(QueueGroup::service(ServiceKind::Node));
        let commits = node.route(&catalogue::node::LOGIN_COMMIT);
        let aborts = node.topic(&catalogue::node::LOGIN_ABORT);
        let statuses = node.topic(&catalogue::node::PLAYER_STATUS);
        let lists = node.route(&catalogue::node::SERVER_LIST);
        let lists = node.serve(&lists, group()).await.unwrap();

        Self {
            commits: node.serve(&commits, group()).await.unwrap(),
            aborts: node.subscribe(&aborts, group()).await.unwrap(),
            statuses: node.subscribe(&statuses, group()).await.unwrap(),
            lister: tokio::spawn(answer_server_lists(lists)),
        }
    }

    pub(crate) async fn next_commit(&mut self) -> Request<LoginCommitReq, LoginCommitRsp> {
        within(self.commits.next()).await.unwrap()
    }

    /// Commits with `COMMITTED` and returns the request's uid.
    pub(crate) async fn commit(&mut self) -> u32 {
        let request = self.next_commit().await;
        let uid = request.message.uid;
        let reply = LoginCommitRsp {
            outcome: CommitOutcome::COMMITTED,
            current_epoch: request.message.login_epoch,
            ..LoginCommitRsp::default()
        };

        request.reply(&reply).await.unwrap();

        uid
    }

    pub(crate) async fn next_abort(&mut self) -> LoginAbortNotify {
        within(self.aborts.next()).await.unwrap().message
    }

    pub(crate) async fn next_status(&mut self) -> PlayerStatus {
        let [status] = <[PlayerStatus; 1]>::try_from(self.next_statuses().await).unwrap();

        status
    }

    pub(crate) async fn next_statuses(&mut self) -> Vec<PlayerStatus> {
        within(self.statuses.next()).await.unwrap().message.players
    }
}

/// The epoch the fake node grants every home claim.
pub(crate) const HOME_EPOCH: u64 = 7;

type HomeRows = Arc<Mutex<BTreeMap<u32, (u32, Vec<u8>)>>>;

/// Node's home claim and release and dbgate's home rows on `bus`.
///
/// Saves land unless held.
pub(crate) struct Homes {
    rows: HomeRows,
    /// Owners whose claim answers `HOSTED_ELSEWHERE` with this game id.
    #[cfg(feature = "feature-home")]
    elsewhere: Arc<Mutex<HashMap<u32, u32>>>,
    #[cfg(feature = "feature-home")]
    claims: Arc<AtomicUsize>,
    hold: Arc<AtomicBool>,
    held: mpsc::UnboundedReceiver<Request<SaveHomeReq, SaveHomeRsp>>,
    #[cfg_attr(
        not(feature = "feature-home"),
        expect(dead_code, reason = "held open so releases have a subscriber")
    )]
    releases: Subscription<ReleaseHomeNotify>,
    tasks: [JoinHandle<()>; 3],
}

impl Drop for Homes {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
    }
}

impl Homes {
    pub(crate) async fn serve(bus: &InProcessBus) -> Self {
        let node = broker(bus, ServiceKind::Node, 1);
        let dbgate = broker(bus, ServiceKind::Dbgate, 1);
        let node_group = || Delivery::Queue(QueueGroup::service(ServiceKind::Node));
        let dbgate_group = || Delivery::Queue(QueueGroup::service(ServiceKind::Dbgate));
        let claims = node.route(&catalogue::node::HOME_CLAIM);
        let claims = node.serve(&claims, node_group()).await.unwrap();
        let releases = node.topic(&catalogue::node::HOME_RELEASE);
        let releases = node.subscribe(&releases, node_group()).await.unwrap();
        let loads = dbgate.route(&dbgate::HOME_LOAD);
        let loads = dbgate.serve(&loads, dbgate_group()).await.unwrap();
        let saves = dbgate.route(&dbgate::HOME_SAVE);
        let saves = dbgate.serve(&saves, dbgate_group()).await.unwrap();

        let rows = HomeRows::default();
        let elsewhere = Arc::<Mutex<HashMap<u32, u32>>>::default();
        let claimed = Arc::<AtomicUsize>::default();
        let hold = Arc::new(AtomicBool::new(false));
        let (held_tx, held) = mpsc::unbounded_channel();
        let tasks = [
            tokio::spawn(answer_home_claims(
                claims,
                elsewhere.clone(),
                claimed.clone(),
            )),
            tokio::spawn(answer_home_loads(loads, rows.clone())),
            tokio::spawn(answer_home_saves(
                saves,
                rows.clone(),
                hold.clone(),
                held_tx,
            )),
        ];

        Self {
            rows,
            #[cfg(feature = "feature-home")]
            elsewhere,
            #[cfg(feature = "feature-home")]
            claims: claimed,
            hold,
            held,
            releases,
            tasks,
        }
    }

    pub(crate) fn hold_saves(&self) {
        self.hold.store(true, Ordering::Relaxed);
    }

    pub(crate) async fn next_save(&mut self) -> Request<SaveHomeReq, SaveHomeRsp> {
        within(self.held.recv()).await.unwrap()
    }

    /// Writes a held save into its row and answers `WRITTEN`.
    pub(crate) async fn write(&self, request: Request<SaveHomeReq, SaveHomeRsp>) {
        let reply = write_home(&self.rows, &request.message);
        request.reply(&reply).await.unwrap();
    }

    #[cfg(feature = "feature-home")]
    pub(crate) fn row(&self, owner: Uid) -> Option<(u32, Vec<u8>)> {
        lock(&self.rows).get(&owner.0).cloned()
    }

    #[cfg(feature = "feature-home")]
    pub(crate) fn set_row(&self, owner: Uid, version: u32, blob: Vec<u8>) {
        lock(&self.rows).insert(owner.0, (version, blob));
    }

    #[cfg(feature = "feature-home")]
    pub(crate) fn hosted_elsewhere(&self, owner: Uid, game: u32) {
        lock(&self.elsewhere).insert(owner.0, game);
    }

    #[cfg(feature = "feature-home")]
    pub(crate) fn claims(&self) -> usize {
        self.claims.load(Ordering::Relaxed)
    }

    #[cfg(feature = "feature-home")]
    pub(crate) async fn next_release(&mut self) -> ReleaseHomeNotify {
        within(self.releases.next()).await.unwrap().message
    }

    /// True when no release arrives within a second.
    #[cfg(feature = "feature-home")]
    pub(crate) async fn no_release(&mut self) -> bool {
        timeout(Duration::from_secs(1), self.releases.next())
            .await
            .is_err()
    }
}

async fn answer_home_claims(
    mut claims: Service<ClaimHomeReq, ClaimHomeRsp>,
    elsewhere: Arc<Mutex<HashMap<u32, u32>>>,
    claimed: Arc<AtomicUsize>,
) {
    while let Some(request) = claims.next().await {
        claimed.fetch_add(1, Ordering::Relaxed);
        let host = lock(&elsewhere).get(&request.message.owner_uid).copied();
        let reply = match host {
            Some(game) => ClaimHomeRsp {
                retcode: Retcode::SUCC.0,
                outcome: HomeClaimOutcome::HOSTED_ELSEWHERE,
                game_id: game,
                ..ClaimHomeRsp::default()
            },
            None => ClaimHomeRsp {
                retcode: Retcode::SUCC.0,
                outcome: HomeClaimOutcome::GRANTED,
                game_id: GAME.get(),
                home_epoch: HOME_EPOCH,
                ..ClaimHomeRsp::default()
            },
        };

        let _ = request.reply(&reply).await;
    }
}

async fn answer_home_loads(mut loads: Service<LoadHomeReq, LoadHomeRsp>, rows: HomeRows) {
    while let Some(request) = loads.next().await {
        let row = lock(&rows).get(&request.message.owner_uid).cloned();
        let reply = LoadHomeRsp {
            retcode: Retcode::SUCC.0,
            exists: row.is_some(),
            data_version: row.as_ref().map_or(0, |row| row.0),
            blob: row.map(|row| row.1).unwrap_or_default(),
            ..LoadHomeRsp::default()
        };
        let _ = request.reply(&reply).await;
    }
}

async fn answer_home_saves(
    mut saves: Service<SaveHomeReq, SaveHomeRsp>,
    rows: HomeRows,
    hold: Arc<AtomicBool>,
    held: mpsc::UnboundedSender<Request<SaveHomeReq, SaveHomeRsp>>,
) {
    while let Some(request) = saves.next().await {
        if hold.load(Ordering::Relaxed) {
            let _ = held.send(request);
            continue;
        }

        let reply = write_home(&rows, &request.message);
        let _ = request.reply(&reply).await;
    }
}

/// `STALE` with the stored version when the row is already at or past the save's.
fn write_home(rows: &HomeRows, save: &SaveHomeReq) -> SaveHomeRsp {
    let mut rows = lock(rows);
    let stored = rows.get(&save.owner_uid).map(|row| row.0);
    if let Some(stored) = stored.filter(|&stored| stored >= save.data_version) {
        return SaveHomeRsp {
            retcode: Retcode::SUCC.0,
            result: SaveResult::STALE,
            stored_data_version: stored,
            ..SaveHomeRsp::default()
        };
    }

    rows.insert(save.owner_uid, (save.data_version, save.blob.clone()));

    SaveHomeRsp {
        retcode: Retcode::SUCC.0,
        result: SaveResult::WRITTEN,
        stored_data_version: save.data_version,
        ..SaveHomeRsp::default()
    }
}

/// Serves partition 0's `mail.send`, `mail.list` and `mail.claim` on `bus`, answered by the test.
pub(crate) struct Multi {
    broker: Broker,
    sends: Service<SendMailReq, SendMailRsp>,
    lists: Service<GetMailsReq, GetMailsRsp>,
    claims: Service<ClaimMailsReq, ClaimMailsRsp>,
}

impl Multi {
    pub(crate) async fn serve(bus: &InProcessBus) -> Self {
        let multi = broker(bus, ServiceKind::Multi, 1);
        let sends = multi.route_part(&catalogue::multi::MAIL_SEND, 0);
        let lists = multi.route_part(&catalogue::multi::MAIL_LIST, 0);
        let claims = multi.route_part(&catalogue::multi::MAIL_CLAIM, 0);
        let group = || Delivery::Queue(QueueGroup::service(ServiceKind::Multi));

        Self {
            sends: multi.serve(&sends, group()).await.unwrap(),
            lists: multi.serve(&lists, group()).await.unwrap(),
            claims: multi.serve(&claims, group()).await.unwrap(),
            broker: multi,
        }
    }

    /// `NewMailNotify` on this test game's `push.mail`.
    pub(crate) async fn push_mail(&self, notify: NewMailNotify) {
        let route = self.broker.topic_to(&catalogue::game::PUSH_MAIL, GAME);
        self.broker
            .publish(&route, &notify, &Context::default())
            .await
            .unwrap();
    }

    /// `SocialPushNotify` on this test game's `push.social`.
    pub(crate) async fn push_social(&self, notify: SocialPushNotify) {
        let route = self.broker.topic_to(&catalogue::game::PUSH_SOCIAL, GAME);
        self.broker
            .publish(&route, &notify, &Context::default())
            .await
            .unwrap();
    }

    pub(crate) async fn announce_global_mail(&self, id: u32) {
        let route = self.broker.topic(&catalogue::game::MAIL_GLOBAL);
        let notify = GlobalMailNotify { id, ..GlobalMailNotify::default() };
        self.broker
            .publish(&route, &notify, &Context::default())
            .await
            .unwrap();
    }

    pub(crate) async fn next_list(&mut self) -> Request<GetMailsReq, GetMailsRsp> {
        within(self.lists.next()).await.unwrap()
    }

    pub(crate) async fn next_claim(&mut self) -> Request<ClaimMailsReq, ClaimMailsRsp> {
        within(self.claims.next()).await.unwrap()
    }

    pub(crate) async fn next_send(&mut self) -> Request<SendMailReq, SendMailRsp> {
        within(self.sends.next()).await.unwrap()
    }

    /// Fails the test if a list arrives within 100 ms.
    pub(crate) async fn no_list(&mut self) {
        let next = timeout(Duration::from_millis(100), self.lists.next()).await;
        assert!(next.is_err(), "a mail list arrived");
    }

    /// Fails the test if a send arrives within 100 ms.
    pub(crate) async fn no_send(&mut self) {
        let next = timeout(Duration::from_millis(100), self.sends.next()).await;
        assert!(next.is_err(), "a mail send arrived");
    }
}

/// Multi's side of the co-op directory's `mp.status.remove` on partition 0.
pub(crate) struct MpRemovals {
    _broker: Broker,
    removes: Subscription<RemoveMpStatusNotify>,
}

impl MpRemovals {
    pub(crate) async fn subscribe(bus: &InProcessBus) -> Self {
        let multi = broker(bus, ServiceKind::Multi, 1);
        let removes = multi.topic_part(&catalogue::multi::MP_STATUS_REMOVE, 0);

        Self {
            removes: multi.subscribe(&removes, Delivery::Fanout).await.unwrap(),
            _broker: multi,
        }
    }

    pub(crate) async fn next(&mut self) -> u32 {
        within(self.removes.next()).await.unwrap().message.uid
    }

    pub(crate) async fn next_stamped(&mut self) -> (u32, MpStatusVersion) {
        let removed = within(self.removes.next()).await.unwrap().message;
        (removed.uid, removed.version.unwrap_or_default())
    }

    /// Fails the test if a removal arrives within a second.
    pub(crate) async fn none(&mut self) {
        let next = timeout(Duration::from_secs(1), self.removes.next()).await;
        assert!(next.is_err(), "an mp status removal arrived");
    }
}

#[cfg(feature = "feature-home")]
type BriefRows = Arc<Mutex<BTreeMap<u32, PlayerBrief>>>;

/// Node's multi listing and partition 0's `social.brief.peek`, answered from published briefs.
#[cfg(feature = "feature-home")]
pub(crate) struct Briefs {
    rows: BriefRows,
    tasks: [JoinHandle<()>; 2],
}

#[cfg(feature = "feature-home")]
impl Drop for Briefs {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
    }
}

#[cfg(feature = "feature-home")]
impl Briefs {
    pub(crate) async fn serve(bus: &InProcessBus) -> Self {
        let node = broker(bus, ServiceKind::Node, 1);
        let multi = broker(bus, ServiceKind::Multi, 1);
        let lists = node.route(&catalogue::node::SERVER_LIST);
        let node_group = Delivery::Queue(QueueGroup::service(ServiceKind::Node));
        let lists = node.serve(&lists, node_group).await.unwrap();
        let peeks = multi.route_part(&catalogue::multi::SOCIAL_BRIEF_PEEK, 0);
        let multi_group = Delivery::Queue(QueueGroup::service(ServiceKind::Multi));
        let peeks = multi.serve(&peeks, multi_group).await.unwrap();

        let rows = BriefRows::default();
        let tasks = [
            tokio::spawn(answer_server_lists(lists)),
            tokio::spawn(answer_brief_peeks(peeks, rows.clone())),
        ];

        Self { rows, tasks }
    }

    pub(crate) fn publish(&self, brief: PlayerBrief) {
        lock(&self.rows).insert(brief.uid, brief);
    }
}

#[cfg(feature = "feature-home")]
async fn answer_brief_peeks(mut peeks: Service<PeekBriefsReq, PeekBriefsRsp>, rows: BriefRows) {
    while let Some(request) = peeks.next().await {
        let uids = request.message.uids.iter();
        let briefs = uids
            .filter_map(|uid| lock(&rows).get(uid).cloned())
            .collect();
        let reply = PeekBriefsRsp { briefs, ..PeekBriefsRsp::default() };
        let _ = request.reply(&reply).await;
    }
}

/// Serves sdk's `account.get` and `account.get_many` on `bus`, in the global scope sdk runs in.
pub(crate) struct Sdk {
    broker: Broker,
    gets: Service<GetAccountReq, GetAccountRsp>,
    batches: Service<GetAccountsReq, GetAccountsRsp>,
}

impl Sdk {
    pub(crate) async fn serve(bus: &InProcessBus) -> Self {
        let identity = Identity::new(Scope::Global, ServiceKind::Sdk, GAME).unwrap();
        let config: BrokerConfig = toml::from_str("kind = \"in_process\"").unwrap();
        let sdk = Broker::in_process(bus, identity, &config);
        let gets = sdk.route(&catalogue::sdk::ACCOUNT_GET);
        let batches = sdk.route(&catalogue::sdk::ACCOUNT_GET_MANY);
        let group = || Delivery::Queue(QueueGroup::service(ServiceKind::Sdk));

        Self {
            gets: sdk.serve(&gets, group()).await.unwrap(),
            batches: sdk.serve(&batches, group()).await.unwrap(),
            broker: sdk,
        }
    }

    /// Publishes `change` on `account.changed`, as sdk does once it commits one.
    pub(crate) async fn publish(&self, change: AccountChangedNotify) {
        let route = self.broker.topic(&catalogue::sdk::ACCOUNT_CHANGED);
        let context = Context::new_trace();
        self.broker
            .publish(&route, &change, &context)
            .await
            .unwrap();
    }

    /// Answers the next `account.get` with `account`, returning the requested account id.
    pub(crate) async fn answer(&mut self, account: AccountInfo) -> u32 {
        let reply = GetAccountRsp {
            retcode: Retcode::SUCC.0,
            account: Some(account),
            ..GetAccountRsp::default()
        };
        self.reply(reply).await
    }

    /// Answers the next `account.get` with `retcode` and no account.
    pub(crate) async fn refuse(&mut self, retcode: Retcode) -> u32 {
        let reply = GetAccountRsp { retcode: retcode.0, ..GetAccountRsp::default() };
        self.reply(reply).await
    }

    /// The next `account.get`, unanswered, returned with the requested account id.
    pub(crate) async fn next(&mut self) -> (Request<GetAccountReq, GetAccountRsp>, u32) {
        let request = within(self.gets.next()).await.unwrap();
        let Some(Key::AccountId(id)) = request.message.key else {
            panic!(
                "account.get by account id expected, got {:?}",
                request.message.key
            );
        };

        (request, id)
    }

    async fn reply(&mut self, reply: GetAccountRsp) -> u32 {
        let (request, id) = self.next().await;
        request.reply(&reply).await.unwrap();

        id
    }

    /// The next `account.get_many`, unanswered.
    pub(crate) async fn next_batch(&mut self) -> Request<GetAccountsReq, GetAccountsRsp> {
        within(self.batches.next()).await.unwrap()
    }

    /// The next `account.get_many` asked within `wait`, unanswered.
    pub(crate) async fn batch_within(
        &mut self,
        wait: Duration,
    ) -> Option<Request<GetAccountsReq, GetAccountsRsp>> {
        timeout(wait, self.batches.next()).await.ok().flatten()
    }

    /// Answers the next `account.get_many` with `FAIL`, returning the requested ids.
    pub(crate) async fn fail_batch(&mut self) -> Vec<u32> {
        let request = self.next_batch().await;
        let asked = request.message.account_ids.clone();
        let reply = GetAccountsRsp {
            retcode: Retcode::FAIL.0,
            ..GetAccountsRsp::default()
        };
        request.reply(&reply).await.unwrap();

        asked
    }

    /// Answers the next `account.get_many` with `accounts`, returning the requested ids.
    pub(crate) async fn answer_batch(&mut self, accounts: Vec<AccountInfo>) -> Vec<u32> {
        let request = self.next_batch().await;
        let asked = request.message.account_ids.clone();
        let reply = GetAccountsRsp {
            retcode: Retcode::SUCC.0,
            accounts,
            ..GetAccountsRsp::default()
        };

        request.reply(&reply).await.unwrap();

        asked
    }
}

#[derive(Debug)]
pub(crate) enum Sent {
    Packet(u32, Packet, u32),
    Closed(u32, CloseReason),
}

/// A saved player component for tests: four little-endian bytes under `game/test-level`.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Level(pub u32);

pub(crate) const LEVEL: PersistEntry = PersistEntry {
    tag: "game/test-level",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: changed_on_root::<Level>,
    save: |cx, out| {
        let level = cx.root().get::<Level>().copied().unwrap_or_default();
        out.extend_from_slice(&level.0.to_le_bytes());

        Ok(())
    },
    load: |cx, bytes| {
        let level = bytes.try_into().map_or(0, u32::from_le_bytes);
        let root = cx.root();
        cx.world().entity_mut(root).insert(Level(level));

        Ok(())
    },
};

/// The game's own plugin plus `LEVEL`, so players restore, change and save.
pub(crate) fn login_registry() -> Registry {
    let mut registrar = Registrar::new();
    registrar.add(crate::login::plugin());
    registrar.persist(LEVEL);

    registrar.finish().unwrap()
}

#[cfg(feature = "world-play")]
mod changes {
    use open_shen_ecs::prelude::{
        Registrar, Registry, Resource, Schedule, SettleLimits, World, settle,
    };
    use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
    use open_shen_types::Guid;

    /// Every `CurrentAvatarChanged` settled so far, as (old, new).
    #[derive(Resource, Default)]
    pub(crate) struct AvatarChanges(Vec<(Guid, Guid)>);

    pub(crate) fn record_avatar_changes(registrar: &mut Registrar) {
        registrar.init_world(|world, _| world.insert_resource(AvatarChanges::default()));
        registrar.on_event(|world, event: &PlayerEvent| {
            if let PlayerEventKind::CurrentAvatarChanged { old, new } = event.kind {
                world.resource_mut::<AvatarChanges>().0.push((old, new));
            }
        });
    }

    /// Settles, then every `CurrentAvatarChanged` recorded since `record_avatar_changes`.
    pub(crate) fn avatar_changes(
        world: &mut World,
        registry: &Registry,
        react: &mut Schedule,
    ) -> Vec<(Guid, Guid)> {
        settle(world, registry.routes(), react, SettleLimits::default());
        world.resource::<AvatarChanges>().0.clone()
    }
}

#[cfg(feature = "world-play")]
pub(crate) use changes::{avatar_changes, record_avatar_changes};

#[cfg(any(
    feature = "feature-activity",
    feature = "feature-role-combat",
    feature = "world-play"
))]
mod team {
    use open_shen_ecs::prelude::{Entity, World};
    use open_shen_player_core::avatar::{AddNotify, ObtainOutcome, obtain};
    use open_shen_player_core::team::init_first_team;
    use open_shen_proto::game::ActionReasonType;
    use open_shen_types::{AvatarId, Guid};

    /// `fixture_pack`'s only avatar alone in `player`'s first team, the avatar to change from.
    pub(crate) fn first_team(world: &mut World, player: Entity) -> Guid {
        let reason = ActionReasonType::ADD_AVATAR;
        let outcome = obtain(world, player, AvatarId(10_000_901), reason, AddNotify::Skip);
        let ObtainOutcome::Created { guid } = outcome else {
            panic!("the fixture avatar was not obtained: {outcome:?}");
        };

        init_first_team(world, player, guid);

        guid
    }
}

#[cfg(any(
    feature = "feature-activity",
    feature = "feature-role-combat",
    feature = "world-play"
))]
pub(crate) use team::first_team;

/// A game with fake node and dbgate services and one gate tunnel, for login tests.
pub(crate) struct Harness {
    pub env: RuntimeEnv,
    pub node: Node,
    pub dbgate: Dbgate,
    pub gate: Gate,
    _link: Link,
    bus: InProcessBus,
}

impl Harness {
    pub(crate) async fn new(registry: Registry, login_save: LoginSaveConfig) -> Self {
        Self::with_world(registry, login_save, test_pack(), WorldPreset::default()).await
    }

    /// `new` with offline ops applied through `table`.
    pub(crate) async fn with_offline_ops(
        registry: Registry,
        login_save: LoginSaveConfig,
        table: OfflineOpTable,
    ) -> Self {
        let preset = WorldPreset::default();
        Self::start(registry, login_save, test_pack(), preset, table).await
    }

    /// `new` with the worlds built over `data` and `preset`.
    pub(crate) async fn with_world(
        registry: Registry,
        login_save: LoginSaveConfig,
        data: ResourcePack,
        preset: WorldPreset,
    ) -> Self {
        Self::start(registry, login_save, data, preset, OfflineOpTable::new()).await
    }

    pub(crate) async fn start(
        registry: Registry,
        login_save: LoginSaveConfig,
        data: ResourcePack,
        preset: WorldPreset,
        offline_ops: OfflineOpTable,
    ) -> Self {
        let (bus, broker) = game_broker();
        let node = Node::serve(&bus).await;
        let dbgate = Dbgate::serve(&bus).await;
        let (mut env, events) = env_on(registry, RuntimeConfig::default(), broker, login_save);
        env.data = Arc::new(data);
        env.preset = Arc::new(preset);
        env.offline_ops = Arc::new(offline_ops);
        env.login
            .spawn(crate::login::run_save_events(env.clone(), events));
        let mut link = Link::new().await;
        let (gate, game_end) = link.gate(2).await;
        env.login.spawn(run_tunnel_reader(
            game_end,
            env.clone(),
            env.shutdown.clone(),
        ));

        Self { env, node, dbgate, gate, _link: link, bus }
    }

    /// Another game `id` on this bus, sharing node and dbgate, reached through gate `gate`.
    pub(crate) async fn peer(
        &self,
        id: u32,
        gate: u32,
        registry: Registry,
        (data, preset): (ResourcePack, WorldPreset),
    ) -> Peer {
        let game = broker(&self.bus, ServiceKind::Game, id);
        let login_save = self.env.login.config;
        let (mut env, events) = env_on(registry, RuntimeConfig::default(), game, login_save);
        env.data = Arc::new(data);
        env.preset = Arc::new(preset);
        env.login
            .spawn(crate::login::run_save_events(env.clone(), events));
        let mut link = Link::new().await;
        let (gate, game_end) = link.gate(gate).await;
        let shutdown = env.shutdown.clone();
        env.login
            .spawn(run_tunnel_reader(game_end, env.clone(), shutdown));

        Peer { env, gate, _link: link }
    }

    pub(crate) async fn sdk(&self) -> Sdk {
        Sdk::serve(&self.bus).await
    }

    /// Publishes `node.sdk.back`, as node does when an sdk registers with none live.
    pub(crate) async fn sdk_back(&self) {
        let node = broker(&self.bus, ServiceKind::Node, 1);
        let route = node.topic(&catalogue::node::SDK_BACK);
        let notify = SdkBackNotify::default();
        node.publish(&route, &notify, &Context::new_trace())
            .await
            .unwrap();
    }

    /// Publishes `node.resync`, as node does once it read its state back.
    pub(crate) async fn resync(&self) {
        self.resync_partitions(0, Vec::new()).await;
    }

    /// Publishes `node.resync` for `partitions` of `count`, as after a partition takeover.
    pub(crate) async fn resync_partitions(&self, count: u32, partitions: Vec<u32>) {
        let node = broker(&self.bus, ServiceKind::Node, 1);
        let route = node.topic(&catalogue::node::RESYNC);
        let notify = NodeResyncNotify {
            partition_count: count,
            partitions,
            ..NodeResyncNotify::default()
        };
        node.publish(&route, &notify, &Context::new_trace())
            .await
            .unwrap();
    }

    /// Publishes node's ask to re-announce the uids in `partitions` of `count`.
    pub(crate) async fn ask_reannounce(&self, count: u32, partitions: Vec<u32>) {
        let node = broker(&self.bus, ServiceKind::Node, 1);
        let route = node.topic(&catalogue::node::REANNOUNCE_ASK);
        let notify = NodeReannounceNotify {
            partition_count: count,
            partitions,
            ..NodeReannounceNotify::default()
        };
        node.publish(&route, &notify, &Context::new_trace())
            .await
            .unwrap();
    }

    /// Serves node's re-announce route, so a test answers each re-announce itself.
    pub(crate) async fn reannounces(&self) -> Service<ReannounceReq, ReannounceRsp> {
        let node = broker(&self.bus, ServiceKind::Node, 1);
        let route = node.route(&catalogue::node::PLAYER_REANNOUNCE);
        let group = Delivery::Queue(QueueGroup::service(ServiceKind::Node));

        node.serve(&route, group).await.unwrap()
    }

    pub(crate) async fn multi(&self) -> Multi {
        Multi::serve(&self.bus).await
    }

    #[cfg(feature = "feature-home")]
    pub(crate) async fn homes(&self) -> Homes {
        Homes::serve(&self.bus).await
    }

    pub(crate) async fn mp_removals(&self) -> MpRemovals {
        MpRemovals::subscribe(&self.bus).await
    }

    /// Answers node's `player.locate` with `answer` for as long as the task runs.
    pub(crate) async fn serve_locate(
        &self,
        answer: impl Fn(&LocatePlayersReq) -> LocatePlayersRsp + Send + 'static,
    ) -> JoinHandle<()> {
        let node = broker(&self.bus, ServiceKind::Node, 2);
        let route = node.route(&catalogue::node::PLAYER_LOCATE);
        let group = Delivery::Queue(QueueGroup::service(ServiceKind::Node));
        let mut locates = node.serve(&route, group).await.unwrap();

        tokio::spawn(async move {
            let _node = node;
            while let Some(request) = locates.next().await {
                let reply = answer(&request.message);
                let _ = request.reply(&reply).await;
            }
        })
    }

    /// Opens `session` with a `PlayerLoginReq` at client seq 1, with the epoch as the session id.
    pub(crate) fn start_login(&self, session: u32, uid: u32) {
        self.start_account_login(session, uid, uid);
    }

    /// `start_login` for a uid of `account`.
    pub(crate) fn start_account_login(&self, session: u32, uid: u32, account: u32) {
        self.gate
            .open_account_login(session, uid, account, u64::from(session));
        let req = PlayerLoginReq { client_token: session, ..PlayerLoginReq::default() };
        self.gate.send_packet(session, req.into(), 1);
    }

    /// Answers dbgate's load: a new player when `blob` is `None`.
    pub(crate) async fn answer_load(&mut self, blob: Option<Vec<u8>>, version: u32) -> u32 {
        let request = self.dbgate.next_load().await;
        let uid = request.message.uid;
        let (blocks, next_block_id) = self.dbgate.first_block_page();
        let reply = LoadPlayerRsp {
            exists: blob.is_some(),
            data_version: version,
            blob: blob.unwrap_or_default(),
            created_at_ms: 42,
            blocks,
            next_block_id,
            ..LoadPlayerRsp::default()
        };

        request.reply(&reply).await.unwrap();

        uid
    }

    /// A fresh login of a new player on `session`, through commit, load and the response.
    pub(crate) async fn log_in_new(&mut self, session: u32, uid: u32) -> PlayerLoginRsp {
        self.start_login(session, uid);
        self.node.commit().await;
        self.answer_load(None, 0).await;

        self.gate.login_rsp(session).await.0
    }

    pub(crate) fn world(&self, uid: u32) -> WorldHandle {
        self.env
            .login
            .locator
            .world_of(Uid(uid))
            .expect("the player is online")
    }

    pub(crate) async fn shutdown(self) {
        self.env.shutdown.cancel();
        within(self.env.directory.wait_all()).await;
    }
}

/// A second game beside a `Harness`, with its own gate tunnel.
pub(crate) struct Peer {
    pub env: RuntimeEnv,
    pub gate: Gate,
    _link: Link,
}

impl Peer {
    pub(crate) async fn shutdown(self) {
        self.env.shutdown.cancel();
        within(self.env.directory.wait_all()).await;
    }
}

/// A game listener on an in-process bus that gates dial with `gate`.
pub(crate) struct Link {
    bus: InProcessBus,
    listener: TunnelListener,
}

/// The gate end of one tunnel, where `events` carries what the game sent.
pub(crate) struct Gate {
    pub id: ServerId,
    pub reader: ReaderId,
    pub tx: TunnelTx,
    pub events: mpsc::Receiver<(ServerId, TunnelEvent)>,
    _connector: TunnelConnector,
}

impl Link {
    pub(crate) async fn new() -> Self {
        let bus = InProcessBus::new();
        let game = broker(&bus, ServiceKind::Game, GAME.get());
        let config = TunnelListenConfig {
            listen: "mem".to_owned(),
            advertise: None,
            max_handshakes: DEFAULT_MAX_HANDSHAKES,
        };

        let identity = TunnelIdentity::generate().unwrap();
        let listener = TunnelListener::start(&game, &config, identity, CancellationToken::new())
            .await
            .unwrap();

        Self { bus, listener }
    }

    /// The gate end and the game end of a fresh tunnel from gate `id`.
    pub(crate) async fn gate(&mut self, id: u32) -> (Gate, Tunnel) {
        let gate = broker(&self.bus, ServiceKind::Gate, id);
        let (connector, events) = TunnelConnector::new(gate, TunnelDialConfig::default());
        let tx = within(connector.get(GAME)).await.unwrap();
        let game_end = within(self.listener.accept()).await.unwrap();
        let gate = Gate {
            id: ServerId::new(id).unwrap(),
            reader: ReaderId::for_tests(),
            tx,
            events,
            _connector: connector,
        };

        (gate, game_end)
    }
}

impl Gate {
    pub(crate) fn key(&self, session: u32) -> SessionKey {
        SessionKey {
            gate: self.id,
            session: SessionId::new(session).unwrap(),
        }
    }

    /// What the game end would hold for this gate's `session`.
    pub(crate) fn session_ref(&self, session: u32, game_end: &Tunnel) -> SessionRef {
        SessionRef {
            key: self.key(session),
            tunnel: game_end.tx.clone(),
            reader: self.reader,
        }
    }

    /// `session` as a restarted gate's new tunnel opens it: the same key under another reader.
    pub(crate) fn reused_session(&self, session: u32) -> SessionRef {
        SessionRef {
            key: self.key(session),
            tunnel: self.tx.clone(),
            reader: ReaderId::for_tests(),
        }
    }

    /// Opens `session` for `uid` with login epoch `epoch`, as a gate routing a login here.
    pub(crate) fn open_login(&self, session: u32, uid: u32, epoch: u64) {
        self.open_account_login(session, uid, uid, epoch);
    }

    pub(crate) fn open_account_login(&self, session: u32, uid: u32, account: u32, epoch: u64) {
        let open = TunnelSessionOpen {
            uid,
            account_id: account,
            login_epoch: epoch,
            ..TunnelSessionOpen::default()
        };
        self.open_with(session, &open, None);
    }

    pub(crate) fn open_with(&self, session: u32, open: &TunnelSessionOpen, trace: Option<TraceId>) {
        let mut batch = OutboundBatch::default();
        batch.session_open(SessionId::new(session).unwrap(), open, trace);
        self.tx.send(batch).unwrap();
    }

    pub(crate) fn send_packet(&self, session: u32, packet: Packet, seq: u32) {
        self.send(session, &[OutFrame::encode(&packet, ClientSeq(seq))]);
    }

    /// The next frame or close the game sent, frames decoded.
    pub(crate) async fn next_sent(&mut self) -> Sent {
        loop {
            match self.next().await {
                TunnelEvent::Frame { session, kind, client_seq, body, .. } => {
                    let packet = Packet::decode_base(kind, &body).unwrap();
                    return Sent::Packet(session.get(), packet, client_seq.0);
                }
                TunnelEvent::Fanout { kind, body, .. } => {
                    let packet = Packet::decode_base(kind, &body).unwrap();
                    return Sent::Packet(0, packet, 0);
                }
                TunnelEvent::Closed { session, reason } => {
                    return Sent::Closed(session.get(), reason);
                }
                _ => {}
            }
        }
    }

    /// Skips frames until `session` is closed.
    pub(crate) async fn closed(&mut self, session: u32) -> CloseReason {
        loop {
            if let Sent::Closed(closed, reason) = self.next_sent().await
                && closed == session
            {
                return reason;
            }
        }
    }

    /// What reached `session` up to and including the first `last`, which is returned too.
    pub(crate) async fn kinds_until(
        &mut self,
        session: u32,
        last: MessageKind,
    ) -> (Vec<MessageKind>, Packet, u32) {
        let mut kinds = Vec::new();
        loop {
            match self.next_sent().await {
                Sent::Packet(to, packet, seq) if to == session => {
                    kinds.push(packet.kind());
                    if packet.kind() == last {
                        return (kinds, packet, seq);
                    }
                }
                Sent::Closed(closed, reason) if closed == session => {
                    panic!("session {session} closed with {reason:?} before {last:?}")
                }
                _ => {}
            }
        }
    }

    /// `kinds_until` with the packets themselves, `last` included.
    pub(crate) async fn packets_until(&mut self, session: u32, last: MessageKind) -> Vec<Packet> {
        let mut packets = Vec::new();
        loop {
            match self.next_sent().await {
                Sent::Packet(to, packet, _) if to == session => {
                    let done = packet.kind() == last;
                    packets.push(packet);
                    if done {
                        return packets;
                    }
                }
                Sent::Closed(closed, reason) if closed == session => {
                    panic!("session {session} closed with {reason:?} before {last:?}")
                }
                _ => {}
            }
        }
    }

    /// Skips frames until a `PlayerLoginRsp` reaches `session`.
    pub(crate) async fn login_rsp(&mut self, session: u32) -> (PlayerLoginRsp, u32) {
        loop {
            match self.next_sent().await {
                Sent::Packet(to, Packet::PlayerLoginRsp(rsp), seq) if to == session => {
                    return (*rsp, seq);
                }
                Sent::Closed(closed, reason) if closed == session => {
                    panic!("session {session} closed with {reason:?} before its login response")
                }
                _ => {}
            }
        }
    }

    pub(crate) fn open(&self, session: u32) {
        self.open_login(session, session, 1);
    }

    pub(crate) fn send(&self, session: u32, frames: &[OutFrame]) {
        let mut batch = OutboundBatch::default();
        batch.frames(SessionId::new(session).unwrap(), frames);
        self.tx.send(batch).unwrap();
    }

    pub(crate) async fn next(&mut self) -> TunnelEvent {
        within(self.events.recv()).await.unwrap().1
    }
}
