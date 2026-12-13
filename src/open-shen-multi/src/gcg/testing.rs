//! Test-only `Region`: one partition on the in-process bus, a fake dbgate and node, time paused.

use std::collections::{BTreeMap, HashMap};
use std::num::NonZeroU16;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use open_shen_gcg_engine::ai::AiTrees;
use open_shen_gcg_engine::{CardCatalog, TestCatalog};
use open_shen_proto::Packet;
use open_shen_proto::game::{
    GCGOperation, GCGOperationPass, GCGOperationRedraw, GCGOperationReq, gcg_operation,
};
use open_shen_protobuf::Message;
use open_shen_resources::gcg_pick::BUSINESS_MATCH;
use open_shen_resources::{
    GcgDeckRow, GcgGameRow, GcgPickCandidates, GcgPickDraftRow, GcgPickGroupRow, GcgPickRoundRow,
    GcgPickSource, GcgPicker, GcgTables, ResourcePack, Table,
};
use open_shen_transport::catalogue::{dbgate, game, node};
use open_shen_transport::multi::{Partition, PartitionMap};
use open_shen_transport::proto::{
    AppendOfflineOpRsp, AppendResult, CreateGcgDuelReq, CreateGcgDuelRsp, DeleteMultiBlobRsp,
    GamePayload, GcgInitFinishNotify, GcgOperateNotify, GcgPlayerData, GcgPushNotify, GcgSettle,
    LoadMultiBlobsRsp, LocatePlayersRsp, MultiBlob, OfflineOp, OfflineOpNotify, PlayerLocation,
    PlayerPresence, SaveMultiBlobReq, SaveMultiBlobRsp, SaveResult, offline_op,
};
use open_shen_transport::{
    Broker, ClockOffset, Context, Delivery, InProcessBus, PartitionRpc, QueueGroup, ServerId,
    Service, ServiceKind, Subscription,
};
use open_shen_types::{Retcode, Uid};
use tokio::sync::{Semaphore, mpsc};
use tokio::task::JoinSet;

use super::service::Shared;
use super::{Command, Tasks, start_partition};
use crate::config::{GcgConfig, MultiConfig};
use crate::lease::Owned;
use crate::mail::fake::broker;
use crate::proto::RoomBin;
use crate::status::Offline;
use crate::store::blobs::BlobKind;

const GAME: u32 = 1101;
const ENEMY: u32 = 7;
const GAME_SERVER: u32 = 4;
/// A test pick group whose cards the engine runs. The next holds an unwritten card.
pub(super) const PLAYABLE_GROUP: u32 = 171_101;
/// The other playable group, of another character.
pub(super) const SECOND_PLAYABLE_GROUP: u32 = 171_103;
/// A pick match whose overlay row has each seat pick one of the two playable groups.
pub(super) const PICK_MATCH: u32 = 108;
/// As `PICK_MATCH`, with rounds of `PICK_ROUND_S`.
pub(super) const TIMED_PICK_MATCH: u32 = 110;
pub(super) const PICK_ROUND_S: u32 = 30;
/// As `PICK_MATCH`, naming a game the table lacks, so its duel never starts.
pub(super) const BROKEN_PICK_MATCH: u32 = 111;
const MISSING_GAME: u32 = 9_999;

/// What the fake dbgate holds.
///
/// Saves wait on `gate` once `hold_saves` is set.
#[derive(Default)]
pub(super) struct Db {
    /// `(kind, owner, key)` to `(data_version, blob)`.
    pub(super) rows: BTreeMap<(u32, u32, u32), (u32, Vec<u8>)>,
    pub(super) saves: u32,
    pub(super) fail_saves: u32,
    /// Stores these saves, then answers each with a failure as a lost reply would.
    pub(super) lose_replies: u32,
    pub(super) hold_saves: bool,
    /// Answers these uids' appends with a failed retcode, recording none.
    pub(super) fail_appends: Vec<u32>,
    /// `(uid, request_id)` of every append.
    pub(super) appends: Vec<(u32, u64)>,
    /// The settle of every append, in order.
    pub(super) settles: Vec<(u32, GcgSettle)>,
    queued: BTreeMap<(u32, u64), u64>,
}

type SharedDb = Arc<Mutex<Db>>;

pub(super) struct Region {
    bus: InProcessBus,
    pub(super) db: SharedDb,
    pub(super) gate: Arc<Semaphore>,
    /// Moves the draft clock, which reads the system time and not paused tokio time.
    pub(super) clock: ClockOffset,
    tasks: Tasks,
    shards: Vec<mpsc::Sender<Command>>,
    _fakes: JoinSet<()>,
}

impl Region {
    pub(super) async fn new() -> Self {
        let bus = InProcessBus::new();
        let db = SharedDb::default();
        let gate = Arc::new(Semaphore::new(0));
        let mut fakes = JoinSet::new();
        fake_dbgate(&bus, &db, &gate, &mut fakes).await;
        fake_node(&bus, &mut fakes).await;

        let clock = ClockOffset::default();
        let (tasks, shards) = serve(&bus, &clock).await;

        Self { bus, db, gate, clock, tasks, shards, _fakes: fakes }
    }

    /// Stops the partition and starts it again over the same stored rooms.
    pub(super) async fn restart(&mut self) {
        self.tasks.shutdown().await;
        (self.tasks, self.shards) = serve(&self.bus, &self.clock).await;
    }

    /// As node's offline notice, which reaches every shard.
    pub(super) async fn offline(&self, uids: &[u32]) {
        let players: Vec<Offline> = uids
            .iter()
            .map(|&uid| Offline { uid: Uid(uid), login_epoch: 0 })
            .collect();
        for shard in &self.shards {
            shard.send(Command::Offline(players.clone())).await.unwrap();
        }
    }

    pub(super) fn db(&self) -> std::sync::MutexGuard<'_, Db> {
        self.db.lock().unwrap()
    }

    pub(super) fn stored(&self, duel_id: u32) -> Option<(u32, RoomBin)> {
        let db = self.db();
        let (version, blob) = db.rows.get(&(BlobKind::GcgRoom as u32, 0, duel_id))?;
        Some((*version, RoomBin::decode(&blob[..]).unwrap()))
    }

    fn game(&self) -> Broker {
        broker(&self.bus, ServiceKind::Game, GAME_SERVER)
    }

    pub(super) async fn call<Q: Message, R: Message>(
        &self,
        rpc: &PartitionRpc<Q, R>,
        request: &Q,
    ) -> R {
        let game = self.game();
        let route = game.route_part(rpc, 0);
        game.request(&route, request, &Context::default())
            .await
            .unwrap()
    }

    pub(super) async fn create(&self, uids: &[u32]) -> CreateGcgDuelRsp {
        self.create_pick(uids, 0).await
    }

    /// As `create`, for a pick team's match when `pick_match_id` is not 0.
    pub(super) async fn create_pick(&self, uids: &[u32], pick_match_id: u32) -> CreateGcgDuelRsp {
        let request = CreateGcgDuelReq {
            game_id: GAME,
            players: uids.iter().map(|uid| player(*uid)).collect(),
            pick_match_id,
            ..CreateGcgDuelReq::default()
        };
        self.call(&super::multi::GCG_DUEL_CREATE, &request).await
    }

    pub(super) async fn pushes(&self) -> Subscription<GcgPushNotify> {
        let game = self.game();
        let route = game.topic_to(&game::PUSH_GCG, server(GAME_SERVER));
        game.subscribe(&route, Delivery::Fanout).await.unwrap()
    }

    pub(super) async fn settle_notifies(&self) -> Subscription<OfflineOpNotify> {
        let game = self.game();
        let route = game.topic_to(&game::PUSH_OFFLINE_OP, server(GAME_SERVER));
        game.subscribe(&route, Delivery::Fanout).await.unwrap()
    }

    pub(super) async fn init(&self, duel: &CreateGcgDuelRsp, uid: u32) {
        let notify = GcgInitFinishNotify {
            duel_id: duel.duel_id,
            verify_code: duel.verify_code,
            uid,
            ..GcgInitFinishNotify::default()
        };
        let game = self.game();
        let route = game.topic_part(&super::multi::GCG_DUEL_INIT, 0);
        game.publish(&route, &notify, &Context::default())
            .await
            .unwrap();
    }

    pub(super) async fn operate(
        &self,
        duel: &CreateGcgDuelRsp,
        uid: u32,
        op_seq: u32,
        op: gcg_operation::Op,
    ) {
        let request = GCGOperationReq {
            op_seq,
            op: Some(GCGOperation { op: Some(op), ..GCGOperation::default() }),
            ..GCGOperationReq::default()
        };

        let notify = GcgOperateNotify {
            duel_id: duel.duel_id,
            verify_code: duel.verify_code,
            uid,
            request: Some(GamePayload::from_packet(&Packet::from(request))),
            ..GcgOperateNotify::default()
        };

        let game = self.game();
        let route = game.topic_part(&super::multi::GCG_DUEL_OPERATE, 0);
        game.publish(&route, &notify, &Context::default())
            .await
            .unwrap();
    }

    /// Waits in paused time until `check` holds. 60 s of it is a hang.
    pub(super) async fn until(&self, mut check: impl FnMut(&Db) -> bool) {
        for _ in 0..1200 {
            if check(&self.db()) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("the fake dbgate never reached the expected state");
    }
}

fn server(id: u32) -> ServerId {
    ServerId::new(id).unwrap()
}

pub(super) fn redraw() -> gcg_operation::Op {
    gcg_operation::Op::OpRedraw(GCGOperationRedraw::default())
}

pub(super) fn pass() -> gcg_operation::Op {
    gcg_operation::Op::OpPass(GCGOperationPass::default())
}

fn player(uid: u32) -> GcgPlayerData {
    let deck = TestCatalog::deck();
    GcgPlayerData {
        uid,
        characters: deck.characters.iter().map(|card| card.0).collect(),
        cards: deck.cards.iter().map(|card| card.0).collect(),
        ..GcgPlayerData::default()
    }
}

fn tables() -> GcgTables {
    let deck = TestCatalog::deck();
    let enemy = GcgDeckRow {
        id: ENEMY,
        character_list: deck.characters.iter().map(|card| card.0).collect(),
        card_list: deck.cards.iter().map(|card| card.0).collect(),
        reserve: Vec::new(),
    };

    let game = GcgGameRow {
        id: GAME,
        rule_id: TestCatalog::RULE.0,
        enemy_card_group_id: ENEMY,
        ..GcgGameRow::default()
    };

    let group = |id, character: usize, cards: Vec<u32>| GcgPickGroupRow {
        id,
        character_id: deck.characters[character].0,
        cards,
        weight: 100,
    };
    let groups = vec![
        group(PLAYABLE_GROUP, 0, vec![deck.cards[0].0]),
        group(PLAYABLE_GROUP + 1, 0, vec![TestCatalog::UNWRITTEN.0]),
        group(SECOND_PLAYABLE_GROUP, 1, vec![deck.cards[1].0]),
    ];

    let round = |round, picker| GcgPickRoundRow { round, picker, pick_num: 1, duration_s: None };
    let draft = GcgPickDraftRow {
        business_type: BUSINESS_MATCH,
        game_id: GAME,
        match_id: PICK_MATCH,
        rounds: vec![round(1, GcgPicker::First), round(2, GcgPicker::Second)],
        candidates: GcgPickCandidates {
            source: GcgPickSource::PickGroup,
            count: 2,
            seen: Vec::new(),
        },
        drafts: 1,
    };

    let mut timed = GcgPickDraftRow { match_id: TIMED_PICK_MATCH, ..draft.clone() };
    for round in &mut timed.rounds {
        round.duration_s = Some(PICK_ROUND_S);
    }

    let broken = GcgPickDraftRow {
        game_id: MISSING_GAME,
        match_id: BROKEN_PICK_MATCH,
        ..draft.clone()
    };

    let mut tables = CardCatalog::for_tests().tables();
    tables.decks = Table::from_rows("decks", vec![enemy]).unwrap();
    tables.games = Table::from_rows("games", vec![game]).unwrap();
    tables.pick_groups = Table::from_rows("groups", groups).unwrap();
    tables.pick_drafts = Table::from_rows("drafts", vec![draft, timed, broken]).unwrap();

    tables
}

async fn serve(bus: &InProcessBus, clock: &ClockOffset) -> (Tasks, Vec<mpsc::Sender<Command>>) {
    let mut pack = ResourcePack::for_tests("7.2.0");
    pack.set_gcg(tables());
    let shared = Arc::new(Shared {
        catalog: CardCatalog::load(&tables()).unwrap(),
        ai: AiTrees::default(),
        pack,
        default_pvp_game: None,
        config: GcgConfig::default(),
        partitions: PartitionMap::new(NonZeroU16::MIN),
        seated: Mutex::new(HashMap::new()),
        clock: clock.clone(),
        owned: Owned::every(PartitionMap::ALL_IN_ONE),
    });

    let multi = broker(bus, ServiceKind::Multi, 1);
    let mut tasks = JoinSet::new();
    let config = MultiConfig::default();
    let served = start_partition(&multi, &config, &shared, Partition(0), &mut tasks)
        .await
        .unwrap();

    (tasks, served.shards)
}

/// `multi.*` blobs written only one past the stored version, and `offline_op.append` per uid.
async fn fake_dbgate(
    bus: &InProcessBus,
    db: &SharedDb,
    gate: &Arc<Semaphore>,
    fakes: &mut JoinSet<()>,
) {
    let dbgate = broker(bus, ServiceKind::Dbgate, 1);
    let group = || Delivery::Queue(QueueGroup::service(ServiceKind::Dbgate));
    let mut load = dbgate
        .serve(&dbgate.route(&dbgate::MULTI_LOAD), group())
        .await
        .unwrap();
    let save = dbgate
        .serve(&dbgate.route(&dbgate::MULTI_SAVE), group())
        .await
        .unwrap();
    let create = dbgate
        .serve(&dbgate.route(&dbgate::MULTI_CREATE), group())
        .await
        .unwrap();
    let mut delete = dbgate
        .serve(&dbgate.route(&dbgate::MULTI_DELETE), group())
        .await
        .unwrap();
    let mut append = dbgate
        .serve(&dbgate.route(&dbgate::OFFLINE_OP_APPEND), group())
        .await
        .unwrap();

    let state = Arc::clone(db);
    fakes.spawn(async move {
        while let Some(request) = load.next().await {
            let asked = &request.message;
            let blobs = state
                .lock()
                .unwrap()
                .rows
                .range((asked.kind, asked.owner, 0)..=(asked.kind, asked.owner, u32::MAX))
                .map(|(&(kind, owner, key), (version, blob))| MultiBlob {
                    kind,
                    owner,
                    key,
                    data_version: *version,
                    blob: blob.clone(),
                    ..MultiBlob::default()
                })
                .collect();

            let reply = LoadMultiBlobsRsp { blobs, ..LoadMultiBlobsRsp::default() };
            request.reply(&reply).await.unwrap();
        }
    });

    for (writes, create) in [(save, false), (create, true)] {
        fakes.spawn(serve_saves(
            writes,
            Arc::clone(db),
            Arc::clone(gate),
            create,
        ));
    }

    let state = Arc::clone(db);
    fakes.spawn(async move {
        while let Some(request) = delete.next().await {
            let asked = &request.message;
            let key = (asked.kind, asked.owner, asked.key);
            let deleted = {
                let mut db = state.lock().unwrap();
                let rows = &mut db.rows;
                let at_version = rows
                    .get(&key)
                    .is_some_and(|row| row.0 == asked.data_version);
                at_version && rows.remove(&key).is_some()
            };
            let reply = DeleteMultiBlobRsp { deleted, ..DeleteMultiBlobRsp::default() };

            request.reply(&reply).await.unwrap();
        }
    });

    let state = Arc::clone(db);
    fakes.spawn(async move {
        while let Some(request) = append.next().await {
            let (uid, id) = (request.message.uid, request.message.request_id);
            if state.lock().unwrap().fail_appends.contains(&uid) {
                let failed = AppendOfflineOpRsp {
                    retcode: Retcode::FAIL.0,
                    ..AppendOfflineOpRsp::default()
                };
                request.reply(&failed).await.unwrap();
                continue;
            }

            let reply = {
                let mut db = state.lock().unwrap();
                db.appends.push((uid, id));
                if let Ok(OfflineOp { op: Some(offline_op::Op::GcgSettle(settle)), .. }) =
                    OfflineOp::decode(request.message.payload.as_slice())
                {
                    db.settles.push((uid, settle));
                }

                let next = db.queued.len() as u64 + 1;
                let fresh = !db.queued.contains_key(&(uid, id));
                let seq = *db.queued.entry((uid, id)).or_insert(next);
                let result = if fresh {
                    AppendResult::APPENDED
                } else {
                    AppendResult::DUPLICATE
                };

                AppendOfflineOpRsp { seq, result, ..AppendOfflineOpRsp::default() }
            };

            request.reply(&reply).await.unwrap();
        }
    });
}

async fn serve_saves(
    mut writes: Service<SaveMultiBlobReq, SaveMultiBlobRsp>,
    state: SharedDb,
    gate: Arc<Semaphore>,
    create: bool,
) {
    while let Some(request) = writes.next().await {
        if state.lock().unwrap().hold_saves {
            gate.acquire().await.unwrap().forget();
        }

        let blob = request.message.blob.clone().unwrap_or_default();
        let reply = {
            let mut db = state.lock().unwrap();
            db.saves += 1;
            let reply = save_row(&mut db, blob, create);
            let lost = reply.is_some() && db.lose_replies > 0;
            db.lose_replies -= u32::from(lost);
            reply.filter(|_| !lost)
        };

        match reply {
            Some(reply) => request.reply(&reply).await.unwrap(),
            None => request
                .fail(open_shen_transport::FailStatus::Internal, "disk")
                .await
                .unwrap(),
        }
    }
}

/// `None` answers the save with a failure; `create` inserts at any version, but only a new key.
fn save_row(db: &mut Db, blob: MultiBlob, create: bool) -> Option<SaveMultiBlobRsp> {
    if db.fail_saves > 0 {
        db.fail_saves -= 1;
        return None;
    }

    let key = (blob.kind, blob.owner, blob.key);
    let stored = db.rows.get(&key);
    let version = stored.map_or(0, |row| row.0);
    let resent = !create && stored == Some(&(blob.data_version, blob.blob.clone()));
    let fits = if create {
        stored.is_none()
    } else {
        version + 1 == blob.data_version
    };
    if !resent && !fits {
        return Some(SaveMultiBlobRsp {
            result: SaveResult::STALE,
            stored_data_version: version,
            ..SaveMultiBlobRsp::default()
        });
    }

    db.rows.insert(key, (blob.data_version, blob.blob));

    Some(SaveMultiBlobRsp {
        result: SaveResult::WRITTEN,
        ..SaveMultiBlobRsp::default()
    })
}

/// Node knows every uid online on game 4.
async fn fake_node(bus: &InProcessBus, fakes: &mut JoinSet<()>) {
    let node = broker(bus, ServiceKind::Node, 1);
    let group = Delivery::Queue(QueueGroup::service(ServiceKind::Node));
    let route = node.route(&node::PLAYER_LOCATE);
    let mut locate = node.serve(&route, group).await.unwrap();

    fakes.spawn(async move {
        while let Some(request) = locate.next().await {
            let players = request
                .message
                .uids
                .iter()
                .map(|&uid| PlayerLocation {
                    uid,
                    presence: PlayerPresence::ONLINE,
                    game_id: GAME_SERVER,
                    ..PlayerLocation::default()
                })
                .collect();

            let reply = LocatePlayersRsp { players, ..LocatePlayersRsp::default() };
            request.reply(&reply).await.unwrap();
        }
    });
}

/// The next push for `uid` that is not a heartbeat.
pub(super) async fn next_push(pushes: &mut Subscription<GcgPushNotify>, uid: u32) -> GcgPushNotify {
    loop {
        let wait = tokio::time::timeout(Duration::from_secs(5), pushes.next());
        let push = wait.await.expect("a push").unwrap().message;
        let beat = push
            .packets
            .iter()
            .all(|payload| matches!(payload.to_packet(), Ok(Packet::GCGHeartBeatNotify(_))));
        if push.uid == uid && !(beat && push.answer.is_none()) {
            return push;
        }
    }
}

pub(super) fn pack_seqs(push: &GcgPushNotify) -> Vec<u32> {
    push.packets
        .iter()
        .filter_map(|payload| match payload.to_packet() {
            Ok(Packet::GCGMessagePackNotify(notify)) => Some(notify.server_seq),
            _ => None,
        })
        .collect()
}

pub(super) async fn started(region: &Region) -> CreateGcgDuelRsp {
    let duel = region.create(&[1, 2]).await;
    assert_eq!(Retcode(duel.retcode), Retcode::SUCC);
    region.init(&duel, 1).await;
    region.init(&duel, 2).await;

    duel
}
