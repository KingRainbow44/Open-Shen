use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use open_shen_data::{BlobKind, DatabaseConfig, SealedBlob};
use open_shen_dbgate::{DbgateConfig, run};
use open_shen_transport::catalogue::dbgate;
use open_shen_transport::proto::{
    AppendOfflineOpReq, FindPlayerRsp, GetPlayerUidReq, LoadPlayerReq, SavePlayerReq, SaveResult,
};
use open_shen_transport::{
    Broker, BrokerConfig, BrokerError, Context, FailStatus, Identity, InProcessBus, Region, Rpc,
    Scope, ServerId, ServiceKind,
};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

static NEXT_FILE: AtomicU32 = AtomicU32::new(0);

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

    fn config(&self) -> DbgateConfig {
        DbgateConfig {
            database: DatabaseConfig {
                url: format!("sqlite://{}", self.0.display()),
                ..DatabaseConfig::default()
            },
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

fn start(
    bus: &InProcessBus,
    id: u32,
    db: &TempDb,
    shutdown: &CancellationToken,
) -> JoinHandle<Result<(), open_shen_dbgate::DbgateError>> {
    let server = broker(bus, ServiceKind::Dbgate, id);
    tokio::spawn(run(db.config(), server, shutdown.clone()))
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
    until_served(&client).await;

    let garbage = AppendOfflineOpReq {
        payload: vec![0xff, 0xfe],
        ..AppendOfflineOpReq::default()
    };
    let route = client.route(&FIND_WITH_BYTES);
    let result = client.request(&route, &garbage, &Context::default()).await;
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
async fn two_dbgate_instances_split_requests_and_never_regress_a_save() {
    let (bus, db, shutdown) = (InProcessBus::new(), TempDb::new(), CancellationToken::new());
    let first = start(&bus, 1, &db, &shutdown);
    let client = broker(&bus, ServiceKind::Game, 1);
    until_served(&client).await;
    let second = start(&bus, 2, &db, &shutdown);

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
