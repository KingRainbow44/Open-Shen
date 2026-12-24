use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard};

use open_shen_common::proto::{ItemCount, MailAttachment, MailBody};
use open_shen_protobuf::Message;
use open_shen_transport::catalogue::{dbgate, node};
use open_shen_transport::multi::PartitionMap;
use open_shen_transport::proto::{
    AppendOfflineOpRsp, AppendResult, DeleteMultiBlobRsp, LoadMultiBlobsRsp, LocatePlayersRsp,
    MultiBlob, PlayerExistsRsp, PlayerLocation, PlayerPresence, SaveMultiBlobReq, SaveMultiBlobRsp,
    SaveResult,
};
use open_shen_transport::{
    Broker, BrokerConfig, ClockOffset, Delivery, FailStatus, Identity, InProcessBus, Incarnation,
    QueueGroup, Region, Request, Scope, Sender, ServerId, Service, ServiceKind,
};
use tokio::task::JoinSet;

use super::mailbox::MailCaps;
use super::service::MailService;
use crate::config::MultiConfig;
use crate::lease::Owned;
use crate::proto::MailboxBin;

const MULTI: &[ServiceKind] = &[ServiceKind::Multi];
const MULTI_OR_GAME: &[ServiceKind] = &[ServiceKind::Multi, ServiceKind::Game];

/// What the fake dbgate holds and how it misbehaves next.
#[derive(Debug)]
pub(crate) struct DbState {
    /// `(kind, owner, key)` to `(data_version, blob)`.
    pub(crate) rows: BTreeMap<(u32, u32, u32), (u32, Vec<u8>)>,
    pub(crate) players: BTreeSet<u32>,
    /// The next this many saves fail with `Internal`.
    pub(crate) fail_saves: u32,
    /// The next this many saves are stored but never answered, so the caller times out.
    pub(crate) drop_saves: u32,
    /// Another writer moves the row on right before each of the next this many saves.
    pub(crate) conflicts: u32,
    /// The next this many loads fail with `Internal`.
    pub(crate) fail_loads: u32,
    /// `(uid, request_id)` of every append dbgate saw, answered or not.
    pub(crate) appends: Vec<(u32, u64)>,
    /// Request id to seq of every queued op.
    pub(crate) queued: BTreeMap<u64, u64>,
    /// The next this many appends are queued but never answered, so the caller times out.
    pub(crate) drop_appends: u32,
    pub(crate) refuse_appends: Option<AppendResult>,
}

impl Default for DbState {
    fn default() -> Self {
        Self {
            rows: BTreeMap::new(),
            players: BTreeSet::from([7, 9]),
            fail_saves: 0,
            drop_saves: 0,
            conflicts: 0,
            fail_loads: 0,
            appends: Vec::new(),
            queued: BTreeMap::new(),
            drop_appends: 0,
            refuse_appends: None,
        }
    }
}

impl DbState {
    pub(crate) fn append_requests(&self) -> Vec<u64> {
        self.appends.iter().map(|&(_, request)| request).collect()
    }
}

pub(crate) type Db = Arc<Mutex<DbState>>;

pub(crate) struct Fixture {
    pub(crate) bus: InProcessBus,
    pub(crate) service: Arc<MailService>,
    pub(crate) db: Db,
    pub(crate) _tasks: JoinSet<()>,
}

impl Fixture {
    pub(crate) async fn new() -> Self {
        let (bus, db, mut tasks) = (InProcessBus::new(), Db::default(), JoinSet::new());
        fake_dbgate(&bus, Arc::clone(&db), &mut tasks).await;
        let service = MailService::new(
            broker(&bus, ServiceKind::Multi, 1),
            &MultiConfig::default(),
            MailCaps::OFFICIAL,
            ClockOffset::default(),
            Owned::every(PartitionMap::ALL_IN_ONE),
        );

        Self { bus, service: Arc::new(service), db, _tasks: tasks }
    }

    #[cfg(feature = "plugins")]
    pub(crate) fn with_plugins(self, plugins: crate::plugin::Plugins) -> Self {
        let service = Arc::into_inner(self.service).expect("no other handle yet");

        Self {
            service: Arc::new(service.with_plugins(plugins)),
            ..self
        }
    }

    pub(crate) fn db(&self) -> MutexGuard<'_, DbState> {
        self.db.lock().unwrap()
    }

    pub(crate) fn game(&self) -> Sender {
        Sender {
            scope: Scope::Region(Region::new("dev").unwrap()),
            kind: ServiceKind::Game,
            id: ServerId::new(4).unwrap(),
            incarnation: Incarnation::random(),
        }
    }

    pub(crate) fn stored_mailbox(&self, uid: u32) -> MailboxBin {
        let db = self.db();
        MailboxBin::decode(&db.rows[&mailbox_rows(uid)].1).unwrap()
    }
}

pub(crate) fn mailbox_rows(uid: u32) -> (u32, u32, u32) {
    (1, uid, 0)
}

pub(crate) fn broker(bus: &InProcessBus, kind: ServiceKind, id: u32) -> Broker {
    let scope = Scope::Region(Region::new("dev").unwrap());
    let identity = Identity::new(scope, kind, ServerId::new(id).unwrap()).unwrap();
    let config: BrokerConfig = toml::from_str("kind = \"in_process\"").unwrap();
    Broker::in_process(bus, identity, &config)
}

/// Node reports every uid online on game 4.
pub(crate) async fn online_on_game_four(fixture: &Fixture) {
    let node = broker(&fixture.bus, ServiceKind::Node, 1);
    let group = Delivery::Queue(QueueGroup::service(ServiceKind::Node));
    let mut locate = node
        .serve(&node.route(&node::PLAYER_LOCATE), group)
        .await
        .unwrap();
    tokio::spawn(async move {
        while let Some(request) = locate.next().await {
            let players = request
                .message
                .uids
                .iter()
                .map(|&uid| PlayerLocation {
                    uid,
                    presence: PlayerPresence::ONLINE,
                    game_id: 4,
                    ..PlayerLocation::default()
                })
                .collect();

            let reply = LocatePlayersRsp { players, ..LocatePlayersRsp::default() };
            request.reply(&reply).await.unwrap();
        }
    });
}

pub(crate) fn item_body(item: u32, count: u32) -> MailBody {
    let attachment = MailAttachment {
        item: Some(ItemCount { item, count, ..ItemCount::default() }),
        ..MailAttachment::default()
    };
    MailBody { items: vec![attachment], ..MailBody::default() }
}

/// Serves `multi.*` with the store's rules, `offline_op.append` and `player.exists`.
pub(crate) async fn fake_dbgate(bus: &InProcessBus, db: Db, tasks: &mut JoinSet<()>) {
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
    let mut exists = dbgate
        .serve(&dbgate.route(&dbgate::PLAYER_EXISTS), group())
        .await
        .unwrap();

    let state = Arc::clone(&db);
    tasks.spawn(async move {
        while let Some(request) = load.next().await {
            let Some(request) = admitted(request, MULTI).await else {
                continue;
            };

            let asked = &request.message;
            let failed = {
                let mut db = state.lock().unwrap();
                let failed = db.fail_loads > 0;
                db.fail_loads -= u32::from(failed);
                failed
            };
            if failed {
                request.fail(FailStatus::Internal, "disk").await.unwrap();
                continue;
            }

            let blobs = state
                .lock()
                .unwrap()
                .rows
                .range((asked.kind, asked.owner, 0)..=(asked.kind, asked.owner, u32::MAX))
                .filter(|((.., key), _)| asked.keys.is_empty() || asked.keys.contains(key))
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

    tasks.spawn(serve_saves(save, Arc::clone(&db), RowWrite::Save));
    tasks.spawn(serve_saves(create, Arc::clone(&db), RowWrite::Create));

    let state = Arc::clone(&db);
    tasks.spawn(async move {
        while let Some(request) = delete.next().await {
            let Some(request) = admitted(request, MULTI).await else {
                continue;
            };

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

    let state = Arc::clone(&db);
    tasks.spawn(async move {
        while let Some(request) = append.next().await {
            let Some(request) = admitted(request, MULTI_OR_GAME).await else {
                continue;
            };

            let asked = &request.message;
            let reply = append_op(&mut state.lock().unwrap(), asked.uid, asked.request_id);
            if let Some(reply) = reply {
                request.reply(&reply).await.unwrap();
            }
        }
    });

    tasks.spawn(async move {
        while let Some(request) = exists.next().await {
            let Some(request) = admitted(request, MULTI).await else {
                continue;
            };

            let uid = request.message.uid;
            let reply = PlayerExistsRsp {
                exists: db.lock().unwrap().players.contains(&uid),
                ..PlayerExistsRsp::default()
            };

            request.reply(&reply).await.unwrap();
        }
    });
}

#[derive(Clone, Copy)]
enum RowWrite {
    Save,
    Create,
}

async fn serve_saves(
    mut saves: Service<SaveMultiBlobReq, SaveMultiBlobRsp>,
    state: Db,
    write: RowWrite,
) {
    while let Some(request) = saves.next().await {
        let Some(request) = admitted(request, MULTI).await else {
            continue;
        };

        let blob = request.message.blob.clone().unwrap_or_default();
        let (reply, dropped) = {
            let mut db = state.lock().unwrap();
            let reply = save_row(&mut db, blob, write);
            let dropped = reply.is_some() && db.drop_saves > 0;
            db.drop_saves -= u32::from(dropped);
            (reply, dropped)
        };

        match reply {
            Some(_) if dropped => {}
            Some(reply) => request.reply(&reply).await.unwrap(),
            None => request.fail(FailStatus::Internal, "disk").await.unwrap(),
        }
    }
}

/// dbgate refuses a caller kind outside the subject's list with `BadRequest`. So does the fake.
async fn admitted<Q, R: Message>(
    request: Request<Q, R>,
    callers: &[ServiceKind],
) -> Option<Request<Q, R>> {
    if callers.contains(&request.sender.kind) {
        return Some(request);
    }

    let refusal = format!("{:?} may not call this subject", request.sender.kind);
    request
        .fail(FailStatus::BadRequest, &refusal)
        .await
        .unwrap();
    None
}

/// `None` answers the save with a failure.
fn save_row(db: &mut DbState, blob: MultiBlob, write: RowWrite) -> Option<SaveMultiBlobRsp> {
    if db.fail_saves > 0 {
        db.fail_saves -= 1;
        return None;
    }

    let key = (blob.kind, blob.owner, blob.key);
    if db.conflicts > 0 {
        db.conflicts -= 1;
        db.rows.entry(key).or_default().0 += 1;
    }

    let stored = db.rows.get(&key).map(|row| row.0);
    let resent = db.rows.get(&key) == Some(&(blob.data_version, blob.blob.clone()));
    let taken = match write {
        RowWrite::Save => !resent && stored.unwrap_or_default() + 1 != blob.data_version,
        RowWrite::Create => stored.is_some(),
    };
    if taken {
        return Some(SaveMultiBlobRsp {
            result: SaveResult::STALE,
            stored_data_version: stored.unwrap_or_default(),
            ..SaveMultiBlobRsp::default()
        });
    }

    db.rows.insert(key, (blob.data_version, blob.blob));

    Some(SaveMultiBlobRsp {
        result: SaveResult::WRITTEN,
        ..SaveMultiBlobRsp::default()
    })
}

/// `None` leaves the append unanswered.
fn append_op(db: &mut DbState, uid: u32, request: u64) -> Option<AppendOfflineOpRsp> {
    db.appends.push((uid, request));
    if let Some(result) = db.refuse_appends {
        return Some(AppendOfflineOpRsp { result, ..AppendOfflineOpRsp::default() });
    }

    let next = db.queued.len() as u64 + 1;
    let fresh = !db.queued.contains_key(&request);
    let seq = *db.queued.entry(request).or_insert(next);
    if db.drop_appends > 0 {
        db.drop_appends -= 1;
        return None;
    }

    let result = if fresh {
        AppendResult::APPENDED
    } else {
        AppendResult::DUPLICATE
    };

    Some(AppendOfflineOpRsp { seq, result, ..AppendOfflineOpRsp::default() })
}
