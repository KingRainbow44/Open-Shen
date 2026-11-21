//! Service tests: one partition on the in-process bus, a fake dbgate and node, time paused.

use std::collections::{BTreeMap, HashMap};
use std::num::NonZeroU16;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use open_shen_gcg_engine::{CardCatalog, TestCatalog};
use open_shen_proto::Packet;
use open_shen_proto::game::{
    GCGOperation, GCGOperationPass, GCGOperationRedraw, GCGOperationReq, gcg_operation,
};
use open_shen_protobuf::Message;
use open_shen_resources::{GcgDeckRow, GcgGameRow, GcgTables, ResourcePack, Table};
use open_shen_transport::catalogue::{dbgate, game, node};
use open_shen_transport::multi::{Partition, PartitionMap};
use open_shen_transport::proto::{
    AppendOfflineOpRsp, AppendResult, CreateGcgDuelReq, CreateGcgDuelRsp, DeleteMultiBlobRsp,
    GamePayload, GcgAskDuelReq, GcgBackToDuelReq, GcgGiveUpReq, GcgInitFinishNotify,
    GcgOperateNotify, GcgPlayerData, GcgPushNotify, LoadMultiBlobsRsp, LocatePlayersRsp, MultiBlob,
    OfflineOpNotify, PlayerLocation, PlayerPresence, SaveMultiBlobRsp, SaveResult,
};
use open_shen_transport::{
    Broker, Context, Delivery, InProcessBus, PartitionRpc, QueueGroup, ServerId, ServiceKind,
    Subscription,
};
use open_shen_types::Retcode;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

use super::service::Shared;
use super::{Tasks, start_partition};
use crate::blobs::BlobKind;
use crate::config::{GcgConfig, MultiConfig};
use crate::mail::fake::broker;
use crate::proto::RoomBin;

const GAME: u32 = 1101;
const ENEMY: u32 = 7;
const GAME_SERVER: u32 = 4;

/// What the fake dbgate holds; saves wait on `gate` once `hold_saves` is set.
#[derive(Default)]
struct Db {
    /// `(kind, owner, key)` to `(data_version, blob)`.
    rows: BTreeMap<(u32, u32, u32), (u32, Vec<u8>)>,
    saves: u32,
    fail_saves: u32,
    hold_saves: bool,
    /// `(uid, request_id)` of every append.
    appends: Vec<(u32, u64)>,
    queued: BTreeMap<(u32, u64), u64>,
}

type SharedDb = Arc<Mutex<Db>>;

struct Region {
    bus: InProcessBus,
    db: SharedDb,
    gate: Arc<Semaphore>,
    tasks: Tasks,
    _fakes: JoinSet<()>,
}

impl Region {
    async fn new() -> Self {
        let bus = InProcessBus::new();
        let db = SharedDb::default();
        let gate = Arc::new(Semaphore::new(0));
        let mut fakes = JoinSet::new();
        fake_dbgate(&bus, &db, &gate, &mut fakes).await;
        fake_node(&bus, &mut fakes).await;
        let tasks = serve(&bus).await;

        Self {
            bus,
            db,
            gate,
            tasks,
            _fakes: fakes,
        }
    }

    /// Stops the partition and starts it again over the same stored rooms.
    async fn restart(&mut self) {
        self.tasks.shutdown().await;
        self.tasks = serve(&self.bus).await;
    }

    fn db(&self) -> std::sync::MutexGuard<'_, Db> {
        self.db.lock().unwrap()
    }

    fn stored(&self, duel_id: u32) -> Option<(u32, RoomBin)> {
        let db = self.db();
        let (version, blob) = db.rows.get(&(BlobKind::GcgRoom as u32, 0, duel_id))?;
        Some((*version, RoomBin::decode(&blob[..]).unwrap()))
    }

    fn game(&self) -> Broker {
        broker(&self.bus, ServiceKind::Game, GAME_SERVER)
    }

    async fn call<Q: Message, R: Message>(&self, rpc: &PartitionRpc<Q, R>, request: &Q) -> R {
        let game = self.game();
        let route = game.route_part(rpc, 0);
        game.request(&route, request, &Context::default())
            .await
            .unwrap()
    }

    async fn create(&self, uids: &[u32]) -> CreateGcgDuelRsp {
        let request = CreateGcgDuelReq {
            game_id: GAME,
            players: uids.iter().map(|uid| player(*uid)).collect(),
            ..CreateGcgDuelReq::default()
        };
        self.call(&super::multi::GCG_DUEL_CREATE, &request).await
    }

    async fn pushes(&self) -> Subscription<GcgPushNotify> {
        let game = self.game();
        let route = game.topic_to(&game::PUSH_GCG, server(GAME_SERVER));
        game.subscribe(&route, Delivery::Fanout).await.unwrap()
    }

    async fn settle_notifies(&self) -> Subscription<OfflineOpNotify> {
        let game = self.game();
        let route = game.topic_to(&game::PUSH_OFFLINE_OP, server(GAME_SERVER));
        game.subscribe(&route, Delivery::Fanout).await.unwrap()
    }

    async fn init(&self, duel: &CreateGcgDuelRsp, uid: u32) {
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

    async fn operate(&self, duel: &CreateGcgDuelRsp, uid: u32, op_seq: u32, op: gcg_operation::Op) {
        let request = GCGOperationReq {
            op_seq,
            op: Some(GCGOperation {
                op: Some(op),
                ..GCGOperation::default()
            }),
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

    /// Waits in paused time until `check` holds; 60 s of it is a hang.
    async fn until(&self, mut check: impl FnMut(&Db) -> bool) {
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

fn redraw() -> gcg_operation::Op {
    gcg_operation::Op::OpRedraw(GCGOperationRedraw::default())
}

fn pass() -> gcg_operation::Op {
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
    };
    let game = GcgGameRow {
        id: GAME,
        rule_id: TestCatalog::RULE.0,
        enemy_card_group_id: ENEMY,
        ..GcgGameRow::default()
    };
    let mut tables = CardCatalog::for_tests().tables();
    tables.decks = Table::from_rows("decks", vec![enemy]).unwrap();
    tables.games = Table::from_rows("games", vec![game]).unwrap();
    tables
}

async fn serve(bus: &InProcessBus) -> Tasks {
    let mut pack = ResourcePack::for_tests("7.2.0");
    pack.set_gcg(tables());
    let shared = Arc::new(Shared {
        catalog: CardCatalog::load(&tables()).unwrap(),
        pack,
        default_pvp_game: None,
        config: GcgConfig::default(),
        partitions: PartitionMap::new(NonZeroU16::MIN),
        seated: Mutex::new(HashMap::new()),
    });
    let multi = broker(bus, ServiceKind::Multi, 1);
    let mut tasks = JoinSet::new();
    let config = MultiConfig::default();
    start_partition(&multi, &config, &shared, Partition(0), &mut tasks)
        .await
        .unwrap();
    tasks
}

/// `multi.*` blobs with the store's `data_version <=` rule and `offline_op.append` per uid.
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
    let mut save = dbgate
        .serve(&dbgate.route(&dbgate::MULTI_SAVE), group())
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
            let reply = LoadMultiBlobsRsp {
                blobs,
                ..LoadMultiBlobsRsp::default()
            };
            request.reply(&reply).await.unwrap();
        }
    });

    let (state, gate) = (Arc::clone(db), Arc::clone(gate));
    fakes.spawn(async move {
        while let Some(request) = save.next().await {
            if state.lock().unwrap().hold_saves {
                gate.acquire().await.unwrap().forget();
            }
            let blob = request.message.blob.clone().unwrap_or_default();
            let reply = {
                let mut db = state.lock().unwrap();
                db.saves += 1;
                save_row(&mut db, blob)
            };
            match reply {
                Some(reply) => request.reply(&reply).await.unwrap(),
                None => request
                    .fail(open_shen_transport::FailStatus::Internal, "disk")
                    .await
                    .unwrap(),
            }
        }
    });

    let state = Arc::clone(db);
    fakes.spawn(async move {
        while let Some(request) = delete.next().await {
            let asked = &request.message;
            let key = (asked.kind, asked.owner, asked.key);
            let removed = state.lock().unwrap().rows.remove(&key);
            let reply = DeleteMultiBlobRsp {
                deleted: removed.is_some(),
                ..DeleteMultiBlobRsp::default()
            };
            request.reply(&reply).await.unwrap();
        }
    });

    let state = Arc::clone(db);
    fakes.spawn(async move {
        while let Some(request) = append.next().await {
            let (uid, id) = (request.message.uid, request.message.request_id);
            let reply = {
                let mut db = state.lock().unwrap();
                db.appends.push((uid, id));
                let next = db.queued.len() as u64 + 1;
                let fresh = !db.queued.contains_key(&(uid, id));
                let seq = *db.queued.entry((uid, id)).or_insert(next);
                let result = if fresh {
                    AppendResult::APPENDED
                } else {
                    AppendResult::DUPLICATE
                };
                AppendOfflineOpRsp {
                    seq,
                    result,
                    ..AppendOfflineOpRsp::default()
                }
            };
            request.reply(&reply).await.unwrap();
        }
    });
}

/// `None` answers the save with a failure.
fn save_row(db: &mut Db, blob: MultiBlob) -> Option<SaveMultiBlobRsp> {
    if db.fail_saves > 0 {
        db.fail_saves -= 1;
        return None;
    }

    let row = db
        .rows
        .entry((blob.kind, blob.owner, blob.key))
        .or_default();
    if row.0 > blob.data_version {
        return Some(SaveMultiBlobRsp {
            result: SaveResult::STALE,
            stored_data_version: row.0,
            ..SaveMultiBlobRsp::default()
        });
    }

    *row = (blob.data_version, blob.blob);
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
            let reply = LocatePlayersRsp {
                players,
                ..LocatePlayersRsp::default()
            };
            request.reply(&reply).await.unwrap();
        }
    });
}

/// The next push for `uid` that is not a heartbeat.
async fn next_push(pushes: &mut Subscription<GcgPushNotify>, uid: u32) -> GcgPushNotify {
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

fn pack_seqs(push: &GcgPushNotify) -> Vec<u32> {
    push.packets
        .iter()
        .filter_map(|payload| match payload.to_packet() {
            Ok(Packet::GCGMessagePackNotify(notify)) => Some(notify.server_seq),
            _ => None,
        })
        .collect()
}

async fn started(region: &Region) -> CreateGcgDuelRsp {
    let duel = region.create(&[1, 2]).await;
    assert_eq!(Retcode(duel.retcode), Retcode::SUCC);
    region.init(&duel, 1).await;
    region.init(&duel, 2).await;
    duel
}

#[tokio::test(start_paused = true)]
async fn a_finished_duel_appends_one_settle_per_player_and_pushes_it() {
    let region = Region::new().await;
    let mut notifies = region.settle_notifies().await;
    let duel = started(&region).await;
    region.until(|db| db.rows.len() == 1).await;

    let give_up = GcgGiveUpReq {
        duel_id: duel.duel_id,
        verify_code: duel.verify_code,
        uid: 1,
        ..GcgGiveUpReq::default()
    };
    let gave_up = region.call(&super::multi::GCG_DUEL_GIVE_UP, &give_up).await;

    assert_eq!(gave_up.retcode, 0);
    region.until(|db| db.appends.len() == 2).await;
    let request = (u64::from(duel.duel_id) << 32) | u64::from(duel.verify_code);
    let mut appended = region.db().appends.clone();
    appended.sort_unstable();
    assert_eq!(appended, [(1, request), (2, request)]);
    let mut notified = Vec::new();
    for _ in 0..2 {
        let wait = tokio::time::timeout(Duration::from_secs(5), notifies.next());
        notified.push(wait.await.unwrap().unwrap().message.uid);
    }
    notified.sort_unstable();
    assert_eq!(notified, [1, 2]);
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert!(
        region.db().rows.is_empty(),
        "the snapshot goes with the settle, not the linger"
    );
    let again = region.create(&[1, 2]).await;
    assert_eq!(Retcode(again.retcode), Retcode::SUCC);
}

#[tokio::test(start_paused = true)]
async fn a_settled_duel_is_not_replayed_or_settled_again_after_a_restart() {
    let mut region = Region::new().await;
    let duel = started(&region).await;
    region.operate(&duel, 1, 1, redraw()).await;
    region.until(|db| db.rows.len() == 1).await;
    let give_up = GcgGiveUpReq {
        duel_id: duel.duel_id,
        verify_code: duel.verify_code,
        uid: 2,
        ..GcgGiveUpReq::default()
    };
    region.call(&super::multi::GCG_DUEL_GIVE_UP, &give_up).await;
    region.until(|db| db.appends.len() == 2).await;
    tokio::time::sleep(Duration::from_secs(1)).await;

    region.restart().await;
    tokio::time::sleep(Duration::from_secs(300)).await;

    assert_eq!(region.db().appends.len(), 2);
    assert!(region.db().rows.is_empty());
}

#[tokio::test(start_paused = true)]
async fn pushes_for_one_viewer_arrive_in_order_across_many_operations() {
    let region = Region::new().await;
    let mut pushes = region.pushes().await;
    let duel = started(&region).await;
    assert_eq!(pack_seqs(&next_push(&mut pushes, 1).await), [1]);

    region.operate(&duel, 1, 1, redraw()).await;
    for op_seq in 2..=10 {
        region.operate(&duel, 1, op_seq, pass()).await;
    }
    region.operate(&duel, 2, 1, redraw()).await;

    for op_seq in 1..=10 {
        let push = next_push(&mut pushes, 1).await;
        assert_eq!(push.answer.map(|answer| answer.op_seq), Some(op_seq));
    }
    let after = next_push(&mut pushes, 1).await;
    assert_eq!(pack_seqs(&after), [2]);
    assert!(after.answer.is_none());
}

#[tokio::test(start_paused = true)]
async fn a_restarted_partition_restores_its_rooms_and_answers_back() {
    let mut region = Region::new().await;
    let duel = started(&region).await;
    region.operate(&duel, 1, 1, redraw()).await;
    region.operate(&duel, 2, 1, redraw()).await;
    region
        .until(|db| {
            db.rows
                .values()
                .any(|(_, blob)| RoomBin::decode(&blob[..]).unwrap().ops.len() == 2)
        })
        .await;

    region.restart().await;

    let back = |uid, verify_code| GcgBackToDuelReq {
        duel_id: duel.duel_id,
        verify_code,
        uid,
        ..GcgBackToDuelReq::default()
    };
    let stale = region
        .call(&super::multi::GCG_DUEL_BACK, &back(2, duel.verify_code ^ 1))
        .await;
    assert_eq!(Retcode(stale.retcode), Retcode::GCG_BACK_DUEL_NO_GAME);
    let rebound = region
        .call(&super::multi::GCG_DUEL_BACK, &back(2, duel.verify_code))
        .await;
    assert_eq!(rebound.retcode, 0);
    let ask = GcgAskDuelReq {
        duel_id: duel.duel_id,
        verify_code: duel.verify_code,
        uid: 2,
        ..GcgAskDuelReq::default()
    };
    let asked = region.call(&super::multi::GCG_DUEL_ASK, &ask).await;
    let Some(Ok(Packet::GCGAskDuelRsp(snapshot))) = asked.duel.map(|duel| duel.to_packet()) else {
        panic!("the ask should carry the board");
    };
    assert_eq!(snapshot.duel.unwrap().server_seq, 2);
    assert!(region.db().appends.is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_seat_away_since_a_restart_is_back_once_it_operates() {
    let mut region = Region::new().await;
    let duel = started(&region).await;
    region.until(|db| db.rows.len() == 1).await;
    region.restart().await;
    let mut pushes = region.pushes().await;

    region.operate(&duel, 1, 1, redraw()).await;
    region.operate(&duel, 2, 1, redraw()).await;

    let answered = next_push(&mut pushes, 1).await;
    assert_eq!(answered.answer.map(|answer| answer.op_seq), Some(1));
    tokio::time::sleep(Duration::from_secs(200)).await;
    assert!(
        region.db().appends.is_empty(),
        "nobody lost on a disconnect"
    );
}

#[tokio::test(start_paused = true)]
async fn a_burst_of_operations_writes_one_coalesced_snapshot() {
    let region = Region::new().await;
    let mut pushes = region.pushes().await;
    region.db.lock().unwrap().hold_saves = true;
    let duel = started(&region).await;
    region.operate(&duel, 1, 1, redraw()).await;
    region.operate(&duel, 2, 1, redraw()).await;
    for _ in 0..2 {
        next_push(&mut pushes, 2).await;
    }

    region.gate.add_permits(10);
    region.until(|db| db.saves == 2).await;
    tokio::time::sleep(Duration::from_secs(5)).await;

    assert_eq!(region.db().saves, 2);
    let (version, stored) = region.stored(duel.duel_id).unwrap();
    assert_eq!(version, 2);
    assert_eq!((stored.ops.len(), stored.server_seq), (2, vec![2, 2]));
}

#[tokio::test(start_paused = true)]
async fn a_failed_snapshot_write_is_retried_after_a_growing_backoff() {
    let region = Region::new().await;
    region.db.lock().unwrap().fail_saves = 1000;
    let duel = region.create(&[1, 2]).await;

    tokio::time::sleep(Duration::from_secs(10)).await;

    let tried = 1000 - region.db().fail_saves;
    assert!((3..=5).contains(&tried), "{tried} writes in 10 s");
    region.db.lock().unwrap().fail_saves = 0;
    region.until(|db| db.saves > tried).await;
    tokio::time::sleep(Duration::from_secs(60)).await;
    assert!(region.stored(duel.duel_id).is_some());
}

#[tokio::test(start_paused = true)]
async fn a_snapshot_refused_as_stale_is_not_written_again() {
    let region = Region::new().await;
    let stale = (BlobKind::GcgRoom as u32, 0, 1);
    region
        .db
        .lock()
        .unwrap()
        .rows
        .insert(stale, (50, Vec::new()));
    let duel = region.create(&[1, 2]).await;
    assert_eq!(duel.duel_id, 1);
    region.until(|db| db.saves == 1).await;

    region.init(&duel, 1).await;
    region.init(&duel, 2).await;
    tokio::time::sleep(Duration::from_secs(30)).await;

    assert_eq!(region.db().saves, 1);
}

#[tokio::test(start_paused = true)]
async fn operation_with_a_wrong_verify_code_is_ignored() {
    let region = Region::new().await;
    let mut pushes = region.pushes().await;
    let duel = started(&region).await;
    next_push(&mut pushes, 1).await;
    let forged = CreateGcgDuelRsp {
        verify_code: duel.verify_code ^ 1,
        ..duel.clone()
    };

    region.operate(&forged, 1, 7, redraw()).await;
    region.operate(&duel, 1, 8, redraw()).await;

    let push = next_push(&mut pushes, 1).await;
    assert_eq!(push.answer.map(|answer| answer.op_seq), Some(8));
}
