use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use open_shen_data::{BlobKind, DatabaseConfig, SealedBlob, Store};
use open_shen_dbgate::{DbgateConfig, DbgateError, run};
use open_shen_protobuf::Message;
use open_shen_transport::catalogue::{dbgate, node};
use open_shen_transport::proto::{
    AppendOfflineOpReq, BlockData, DeleteBlocksReq, FindPlayerRsp, GetPlayerUidReq,
    HeartbeatResult, HoldLoginsRsp, ImportPlayerReq, ListGachaRecordsReq, LoadBlocksReq,
    LoadPlayerReq, RegisterServerRsp, SaveBlocksReq, SavePlayerReq, SaveResult, ServerHeartbeatRsp,
    TrimOfflineOpsReq, UidReq,
};
use open_shen_transport::{
    Broker, BrokerConfig, BrokerError, Context, Delivery, FailStatus, Identity, InProcessBus,
    QueueGroup, Region, Rpc, Scope, ServerId, ServiceKind,
};
use open_shen_types::{BlockId, Retcode, Uid};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

static NEXT_FILE: AtomicU32 = AtomicU32::new(0);

const UID: u32 = 100_000_000;
const WAIT: Duration = Duration::from_secs(10);

/// `player.find` read with a bytes body where `FindPlayerReq` holds its nickname string.
const FIND_WITH_BYTES: Rpc<AppendOfflineOpReq, FindPlayerRsp> =
    Rpc::new(ServiceKind::Dbgate, "player.find");

struct TempDb(PathBuf);

impl TempDb {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!(
            "open-shen-dbgate-{}-{}.db",
            std::process::id(),
            NEXT_FILE.fetch_add(1, Ordering::Relaxed)
        )))
    }

    fn config(&self, block_page: u32) -> DbgateConfig {
        DbgateConfig {
            database: DatabaseConfig {
                url: format!("sqlite://{}", self.0.display()),
                ..DatabaseConfig::default()
            },
            block_page,
            ..DbgateConfig::default()
        }
    }
}

impl Drop for TempDb {
    fn drop(&mut self) {
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", self.0.display()));
        }
    }
}

fn broker(bus: &InProcessBus, kind: ServiceKind, id: u32) -> Broker {
    let scope = Scope::Region(Region::new("dev").unwrap());
    let identity = Identity::new(scope, kind, ServerId::new(id).unwrap()).unwrap();
    let config: BrokerConfig = toml::from_str("kind = \"in_process\"").unwrap();
    Broker::in_process(bus, identity, &config)
}

/// Instance `id` pages `id` blocks at a time, so a block page names the instance that served it.
fn start(
    bus: &InProcessBus,
    id: u32,
    db: &TempDb,
    shutdown: &CancellationToken,
) -> JoinHandle<Result<(), open_shen_dbgate::DbgateError>> {
    let server = broker(bus, ServiceKind::Dbgate, id);
    tokio::spawn(run(db.config(id), server, shutdown.clone()))
}

async fn until_served(client: &Broker) {
    let route = client.route(&dbgate::PLAYER_UID);
    let probe = GetPlayerUidReq {
        account_id: 1,
        ..GetPlayerUidReq::default()
    };
    loop {
        match client.request(&route, &probe, &Context::default()).await {
            Err(BrokerError::NoResponders { .. }) => tokio::task::yield_now().await,
            _ => return,
        }
    }
}

/// Sends `req` once `rpc` is subscribed; `until_served` only waits for the first subject.
async fn once_served<Q: Message, R: Message>(
    client: &Broker,
    rpc: &Rpc<Q, R>,
    req: &Q,
) -> Result<R, BrokerError> {
    let route = client.route(rpc);
    let subscribed = async {
        loop {
            match client.request(&route, req, &Context::default()).await {
                Err(BrokerError::NoResponders { .. }) => tokio::task::yield_now().await,
                reply => break reply,
            }
        }
    };
    tokio::time::timeout(WAIT, subscribed)
        .await
        .expect("the subject is served")
}

fn node_group() -> Delivery {
    Delivery::Queue(QueueGroup::service(ServiceKind::Node))
}

async fn stored_block_ids(db: &TempDb) -> Vec<u32> {
    let store = Store::connect(&db.config(1).database).await.unwrap();
    let blocks = store.load_blocks_after(Uid(UID), BlockId(0), 16).await;
    store.close().await;
    blocks
        .unwrap()
        .iter()
        .map(|block| block.block_id.0)
        .collect()
}

fn delete_blocks(ids: &[u32]) -> DeleteBlocksReq {
    DeleteBlocksReq {
        uid: UID,
        block_ids: ids.to_vec(),
        ..DeleteBlocksReq::default()
    }
}

async fn save_blocks(client: &Broker, ids: impl IntoIterator<Item = u32>) {
    let blob = SealedBlob::seal(BlobKind::Block, b"block").unwrap();
    let blocks = ids.into_iter().map(|block_id| BlockData {
        block_id,
        data_version: 1,
        blob: blob.as_bytes().to_vec(),
        ..BlockData::default()
    });
    let req = SaveBlocksReq {
        uid: 100_000_000,
        blocks: blocks.collect(),
        ..SaveBlocksReq::default()
    };
    let reply = once_served(client, &dbgate::BLOCK_SAVE, &req)
        .await
        .unwrap();
    assert!(
        reply
            .results
            .iter()
            .all(|block| block.result == SaveResult::WRITTEN)
    );
}

/// `block.load` is subscribed after `player.save`, so an instance paging it serves saves too.
async fn until_both_instances_serve(client: &Broker) {
    let route = client.route(&dbgate::BLOCK_LOAD);
    let req = LoadBlocksReq {
        uid: 100_000_000,
        ..LoadBlocksReq::default()
    };
    let mut page_sizes = HashSet::new();
    while page_sizes.len() < 2 {
        let page = client.request(&route, &req, &Context::default()).await;
        page_sizes.insert(page.unwrap().blocks.len());
        tokio::task::yield_now().await;
    }
    assert_eq!(page_sizes, HashSet::from([1, 2]));
}

fn save(version: u32) -> SavePlayerReq {
    let blob = SealedBlob::seal(BlobKind::Player, &version.to_le_bytes()).unwrap();
    SavePlayerReq {
        uid: 100_000_000,
        data_version: version,
        nickname: format!("v{version}"),
        level: 1,
        blob: blob.as_bytes().to_vec(),
        ..SavePlayerReq::default()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_undecodable_request_is_answered_with_bad_request() {
    let (bus, db, shutdown) = (InProcessBus::new(), TempDb::new(), CancellationToken::new());
    let served = start(&bus, 1, &db, &shutdown);
    let client = broker(&bus, ServiceKind::Admin, 1);

    let garbage = AppendOfflineOpReq {
        payload: vec![0xff, 0xfe],
        ..AppendOfflineOpReq::default()
    };
    let result = once_served(&client, &FIND_WITH_BYTES, &garbage).await;
    assert!(matches!(
        result,
        Err(BrokerError::Remote {
            status: FailStatus::BadRequest,
            ..
        })
    ));
    shutdown.cancel();
    served.await.unwrap().unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_uid_exists_from_its_allocation_before_any_save() {
    let (bus, db, shutdown) = (InProcessBus::new(), TempDb::new(), CancellationToken::new());
    let served = start(&bus, 1, &db, &shutdown);
    let (gate, multi) = (
        broker(&bus, ServiceKind::Gate, 1),
        broker(&bus, ServiceKind::Multi, 1),
    );
    let account = GetPlayerUidReq {
        account_id: 1,
        ..GetPlayerUidReq::default()
    };
    let uid = once_served(&gate, &dbgate::PLAYER_UID, &account)
        .await
        .unwrap()
        .uid;

    let ask = |uid| UidReq {
        uid,
        ..UidReq::default()
    };
    let found = once_served(&multi, &dbgate::PLAYER_EXISTS, &ask(uid)).await;
    let found = found.unwrap();
    assert_eq!(
        (Retcode(found.retcode), found.exists),
        (Retcode::SUCC, true)
    );
    let other = once_served(&multi, &dbgate::PLAYER_EXISTS, &ask(uid + 1)).await;
    assert!(!other.unwrap().exists);
    let refused = once_served(&gate, &dbgate::PLAYER_EXISTS, &ask(uid)).await;
    assert!(matches!(
        refused,
        Err(BrokerError::Remote {
            status: FailStatus::BadRequest,
            ..
        })
    ));

    shutdown.cancel();
    served.await.unwrap().unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn two_dbgate_instances_split_requests_and_never_regress_a_save() {
    let (bus, db, shutdown) = (InProcessBus::new(), TempDb::new(), CancellationToken::new());
    let first = start(&bus, 1, &db, &shutdown);
    let client = broker(&bus, ServiceKind::Game, 1);
    until_served(&client).await;
    let second = start(&bus, 2, &db, &shutdown);
    save_blocks(&client, [1, 2, 3]).await;
    let both = until_both_instances_serve(&client);
    tokio::time::timeout(Duration::from_secs(10), both)
        .await
        .expect("the second instance never served");

    let route = client.route(&dbgate::PLAYER_SAVE);
    let mut highest_written = 0;
    for version in [3, 1, 5, 2, 4, 5, 6, 1] {
        let reply = client
            .request(&route, &save(version), &Context::default())
            .await;
        let reply = reply.unwrap();
        if reply.result == SaveResult::WRITTEN {
            assert!(
                version >= highest_written,
                "v{version} written after v{highest_written}"
            );
            highest_written = version;
        } else {
            assert_eq!(reply.result, SaveResult::STALE);
            assert_eq!(reply.stored_data_version, highest_written);
        }
    }

    let load = LoadPlayerReq {
        uid: 100_000_000,
        ..LoadPlayerReq::default()
    };
    let loaded = client
        .request(
            &client.route(&dbgate::PLAYER_LOAD),
            &load,
            &Context::default(),
        )
        .await
        .unwrap();
    assert_eq!((loaded.data_version, loaded.nickname.as_str()), (6, "v6"));
    shutdown.cancel();
    first.await.unwrap().unwrap();
    second.await.unwrap().unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_trim_past_the_last_issued_seq_is_answered_fail() {
    let (bus, db, shutdown) = (InProcessBus::new(), TempDb::new(), CancellationToken::new());
    let served = start(&bus, 1, &db, &shutdown);
    let client = broker(&bus, ServiceKind::Game, 1);
    until_served(&client).await;

    let trim = TrimOfflineOpsReq {
        uid: 100_000_000,
        upto_seq: 1,
        ..TrimOfflineOpsReq::default()
    };
    let route = client.route(&dbgate::OFFLINE_OP_TRIM);
    // `offline_op.trim` is subscribed after `player.uid`, which is all `until_served` waits for.
    let subscribed = async {
        loop {
            match client.request(&route, &trim, &Context::default()).await {
                Err(BrokerError::NoResponders { .. }) => tokio::task::yield_now().await,
                reply => break reply.unwrap(),
            }
        }
    };
    let reply = tokio::time::timeout(Duration::from_secs(10), subscribed)
        .await
        .expect("`offline_op.trim` is served");
    assert_eq!(
        (reply.retcode, reply.removed, reply.parked),
        (Retcode::FAIL.0, 0, 0)
    );
    shutdown.cancel();
    served.await.unwrap().unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn dbgate_lists_itself_with_node_after_serving_and_leaves_on_shutdown() {
    let (bus, db, shutdown) = (InProcessBus::new(), TempDb::new(), CancellationToken::new());
    let node = broker(&bus, ServiceKind::Node, 1);
    let register = node.route(&node::SERVER_REGISTER);
    let mut register = node.serve(&register, node_group()).await.unwrap();
    let unregister = node.topic(&node::SERVER_UNREGISTER);
    let mut unregister = node.subscribe(&unregister, node_group()).await.unwrap();
    let served = start(&bus, 1, &db, &shutdown);

    let request = tokio::time::timeout(WAIT, register.next())
        .await
        .expect("dbgate registers")
        .unwrap();
    assert_eq!(request.sender.kind, ServiceKind::Dbgate);
    // A game may not call `gacha.list`, but its refusal shows the last subject is served.
    let game = broker(&bus, ServiceKind::Game, 1);
    let last_subscribed = ListGachaRecordsReq {
        uid: UID,
        size: 1,
        ..ListGachaRecordsReq::default()
    };
    let route = game.route(&dbgate::GACHA_LIST);
    let listed = game
        .request(&route, &last_subscribed, &Context::default())
        .await;
    assert!(
        !matches!(listed, Err(BrokerError::NoResponders { .. })),
        "registered before serving every subject"
    );
    let reply = RegisterServerRsp {
        retcode: Retcode::SUCC.0,
        node_incarnation: 7,
        ..RegisterServerRsp::default()
    };
    request.reply(&reply).await.unwrap();

    shutdown.cancel();
    served.await.unwrap().unwrap();
    let left = tokio::time::timeout(WAIT, unregister.next()).await;
    assert_eq!(
        left.expect("dbgate unregisters").unwrap().sender.kind,
        ServiceKind::Dbgate
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_superseded_dbgate_shuts_down() {
    let (bus, db, shutdown) = (InProcessBus::new(), TempDb::new(), CancellationToken::new());
    let node = broker(&bus, ServiceKind::Node, 1);
    let register = node.route(&node::SERVER_REGISTER);
    let mut register = node.serve(&register, node_group()).await.unwrap();
    let heartbeat = node.route(&node::SERVER_HEARTBEAT);
    let mut heartbeat = node.serve(&heartbeat, node_group()).await.unwrap();
    let config = DbgateConfig {
        heartbeat_interval: Duration::from_millis(20),
        ..db.config(1)
    };
    let served = tokio::spawn(run(
        config,
        broker(&bus, ServiceKind::Dbgate, 1),
        shutdown.clone(),
    ));

    let request = tokio::time::timeout(WAIT, register.next())
        .await
        .unwrap()
        .unwrap();
    let registered = RegisterServerRsp {
        retcode: Retcode::SUCC.0,
        node_incarnation: 7,
        ..RegisterServerRsp::default()
    };
    request.reply(&registered).await.unwrap();
    let request = tokio::time::timeout(WAIT, heartbeat.next())
        .await
        .unwrap()
        .unwrap();
    let superseded = ServerHeartbeatRsp {
        retcode: Retcode::SUCC.0,
        result: HeartbeatResult::SUPERSEDED,
        node_incarnation: 7,
        ..ServerHeartbeatRsp::default()
    };
    request.reply(&superseded).await.unwrap();

    let ended = tokio::time::timeout(WAIT, served)
        .await
        .expect("dbgate stops");
    assert!(matches!(ended.unwrap(), Err(DbgateError::Superseded)));
}

#[tokio::test(flavor = "multi_thread")]
async fn block_delete_for_an_online_uid_is_refused_with_another_login() {
    let (bus, db, shutdown) = (InProcessBus::new(), TempDb::new(), CancellationToken::new());
    let node = broker(&bus, ServiceKind::Node, 1);
    let hold = node.route(&node::PLAYER_HOLD);
    let mut hold = node.serve(&hold, node_group()).await.unwrap();
    let served = start(&bus, 1, &db, &shutdown);
    let game = broker(&bus, ServiceKind::Game, 1);
    until_served(&game).await;
    save_blocks(&game, [1, 2]).await;

    let admin = broker(&bus, ServiceKind::Admin, 1);
    let req = delete_blocks(&[1]);
    let delete = once_served(&admin, &dbgate::BLOCK_DELETE, &req);
    let online = async {
        let request = tokio::time::timeout(WAIT, hold.next())
            .await
            .unwrap()
            .unwrap();
        let refused = HoldLoginsRsp {
            retcode: Retcode::ANOTHER_LOGIN.0,
            ..HoldLoginsRsp::default()
        };
        request.reply(&refused).await.unwrap();
    };
    let (reply, ()) = tokio::join!(delete, online);
    let reply = reply.unwrap();
    assert_eq!(
        (reply.retcode, reply.deleted),
        (Retcode::ANOTHER_LOGIN.0, 0)
    );
    assert_eq!(stored_block_ids(&db).await, [1, 2]);
    shutdown.cancel();
    served.await.unwrap().unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn block_delete_takes_the_hold_before_deleting() {
    let (bus, db, shutdown) = (InProcessBus::new(), TempDb::new(), CancellationToken::new());
    let node = broker(&bus, ServiceKind::Node, 1);
    let hold = node.route(&node::PLAYER_HOLD);
    let mut hold = node.serve(&hold, node_group()).await.unwrap();
    let served = start(&bus, 1, &db, &shutdown);
    let game = broker(&bus, ServiceKind::Game, 1);
    until_served(&game).await;
    save_blocks(&game, [1, 2]).await;

    let admin = broker(&bus, ServiceKind::Admin, 1);
    let req = delete_blocks(&[1, 9]);
    let delete = once_served(&admin, &dbgate::BLOCK_DELETE, &req);
    let held = async {
        let request = tokio::time::timeout(WAIT, hold.next())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(request.sender.kind, ServiceKind::Dbgate);
        assert_eq!(
            (request.message.uid, request.message.hold_ms),
            (UID, 30_000)
        );
        assert_eq!(
            stored_block_ids(&db).await,
            [1, 2],
            "deleted before the hold"
        );
        let granted = HoldLoginsRsp {
            retcode: Retcode::SUCC.0,
            ..HoldLoginsRsp::default()
        };
        request.reply(&granted).await.unwrap();
    };
    let (reply, ()) = tokio::join!(delete, held);
    let reply = reply.unwrap();
    assert_eq!((reply.retcode, reply.deleted), (Retcode::SUCC.0, 1));
    assert_eq!(stored_block_ids(&db).await, [2]);
    shutdown.cancel();
    served.await.unwrap().unwrap();
}

fn import_blocks(ids: &[u32]) -> ImportPlayerReq {
    let blob = SealedBlob::seal(BlobKind::Block, b"imported").unwrap();
    let blocks = ids.iter().map(|&block_id| BlockData {
        block_id,
        blob: blob.as_bytes().to_vec(),
        ..BlockData::default()
    });
    ImportPlayerReq {
        uid: UID,
        blob: SealedBlob::seal(BlobKind::Player, b"imported")
            .unwrap()
            .as_bytes()
            .to_vec(),
        blocks: blocks.collect(),
        ..ImportPlayerReq::default()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_admin_import_writes_the_blocks_once_node_grants_the_hold() {
    for (hold, blocks) in [
        (Retcode::SUCC, vec![2, 3]),
        (Retcode::ANOTHER_LOGIN, vec![1, 2]),
    ] {
        let (bus, db, shutdown) = (InProcessBus::new(), TempDb::new(), CancellationToken::new());
        let node = broker(&bus, ServiceKind::Node, 1);
        let route = node.route(&node::PLAYER_HOLD);
        let mut holds = node.serve(&route, node_group()).await.unwrap();
        let served = start(&bus, 1, &db, &shutdown);
        let game = broker(&bus, ServiceKind::Game, 1);
        until_served(&game).await;
        save_blocks(&game, [1, 2]).await;

        let admin = broker(&bus, ServiceKind::Admin, 1);
        let req = import_blocks(&[2, 3]);
        let import = once_served(&admin, &dbgate::PLAYER_IMPORT, &req);
        let answered = async {
            let request = tokio::time::timeout(WAIT, holds.next())
                .await
                .unwrap()
                .unwrap();
            assert_eq!(
                stored_block_ids(&db).await,
                [1, 2],
                "written before the hold"
            );
            let reply = HoldLoginsRsp {
                retcode: hold.0,
                ..HoldLoginsRsp::default()
            };
            request.reply(&reply).await.unwrap();
        };
        let (reply, ()) = tokio::join!(import, answered);

        let reply = reply.unwrap();
        assert_eq!(reply.retcode, hold.0);
        let written = hold == Retcode::SUCC;
        assert_eq!(reply.result == SaveResult::WRITTEN, written, "{hold:?}");
        assert_eq!(stored_block_ids(&db).await, blocks, "{hold:?}");
        shutdown.cancel();
        served.await.unwrap().unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn block_delete_without_a_node_is_unavailable_and_deletes_nothing() {
    let (bus, db, shutdown) = (InProcessBus::new(), TempDb::new(), CancellationToken::new());
    let served = start(&bus, 1, &db, &shutdown);
    let game = broker(&bus, ServiceKind::Game, 1);
    until_served(&game).await;
    save_blocks(&game, [1]).await;

    let admin = broker(&bus, ServiceKind::Admin, 1);
    let reply = once_served(&admin, &dbgate::BLOCK_DELETE, &delete_blocks(&[1])).await;
    assert!(matches!(
        reply,
        Err(BrokerError::Remote {
            status: FailStatus::Unavailable,
            ..
        })
    ));
    assert_eq!(stored_block_ids(&db).await, [1]);
    shutdown.cancel();
    served.await.unwrap().unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn block_delete_gives_up_on_a_slow_node_before_the_caller_times_out() {
    let (bus, db, shutdown) = (InProcessBus::new(), TempDb::new(), CancellationToken::new());
    let node = broker(&bus, ServiceKind::Node, 1);
    let hold = node.route(&node::PLAYER_HOLD);
    let mut hold = node.serve(&hold, node_group()).await.unwrap();
    let served = start(&bus, 1, &db, &shutdown);
    let game = broker(&bus, ServiceKind::Game, 1);
    until_served(&game).await;
    save_blocks(&game, [1]).await;

    let admin = broker(&bus, ServiceKind::Admin, 1);
    let req = delete_blocks(&[1]);
    let delete = once_served(&admin, &dbgate::BLOCK_DELETE, &req);
    let (reply, unanswered) = tokio::join!(delete, hold.next());
    assert!(
        matches!(
            reply,
            Err(BrokerError::Remote {
                status: FailStatus::Unavailable,
                ..
            })
        ),
        "{reply:?}"
    );
    drop(unanswered);
    assert_eq!(stored_block_ids(&db).await, [1]);
    shutdown.cancel();
    served.await.unwrap().unwrap();
}
