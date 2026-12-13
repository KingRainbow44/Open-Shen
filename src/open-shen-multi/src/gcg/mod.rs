//! Card duel hosting: rooms around the engine, sharded per partition, snapshotted for restarts.

mod create;
mod draft;
mod room;
mod service;
mod snapshot;
#[cfg(test)]
mod testing;
mod think;
mod wire;

use std::collections::{HashMap, HashSet};
use std::num::NonZeroU32;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use open_shen_gcg_engine::CardCatalog;
use open_shen_gcg_engine::ai::AiTrees;
use open_shen_resources::{Area, ResourcePack};
use open_shen_transport::catalogue::multi;
use open_shen_transport::multi::{Partition, PartitionMap};
use open_shen_transport::proto::{
    CreateGcgDuelReq, CreateGcgDuelRsp, GcgAskDuelReq, GcgAskDuelRsp, GcgBackToDuelReq,
    GcgBackToDuelRsp, GcgGiveUpReq, GcgGiveUpRsp, GcgGmReq, GcgGmRsp, GcgInitFinishNotify,
    GcgOperateNotify, GcgPickCallReq, GcgPickCallRsp,
};
use open_shen_transport::{Broker, ClockOffset, FailStatus, Sender, ServerId};
use tokio::sync::{Semaphore, mpsc, oneshot};
use tracing::{error, info};

use crate::MultiError;
use crate::config::MultiConfig;
use crate::lease::{Owned, PartitionHooks, Serving, Tasks};
use crate::proto::RoomBin;
use crate::service::{Fail, MultiService, queue, serve_rpc, serve_topic_in_order};
use crate::status::{Offline, OfflineSinks};
use crate::store::blobs::{BlobKind, BlobStore};
use room::DuelId;
use service::{DuelIds, IdPool, Shard, Shared};

/// Room timers are milliseconds apart. A pass every 100 ms keeps them within one.
const TICK_EVERY: Duration = Duration::from_millis(100);
const QUEUE: usize = 256;
const DEFAULT_PVP_GAME: &str = "CONST_VALUE_GCG_DEFAULT_PVP_GAME_ID";

enum Command {
    Create {
        id: DuelId,
        request: Box<CreateGcgDuelReq>,
        sender: ServerId,
        reply: oneshot::Sender<CreateGcgDuelRsp>,
    },
    Init(GcgInitFinishNotify),
    Operate(GcgOperateNotify),
    Ask {
        request: GcgAskDuelReq,
        reply: oneshot::Sender<GcgAskDuelRsp>,
    },
    Back {
        request: GcgBackToDuelReq,
        sender: ServerId,
        reply: oneshot::Sender<GcgBackToDuelRsp>,
    },
    GiveUp {
        request: GcgGiveUpReq,
        reply: oneshot::Sender<GcgGiveUpRsp>,
    },
    Gm {
        request: GcgGmReq,
        reply: oneshot::Sender<GcgGmRsp>,
    },
    PickCall {
        request: GcgPickCallReq,
        sender: ServerId,
        reply: oneshot::Sender<GcgPickCallRsp>,
    },
    Offline(Vec<Offline>),
}

/// One partition's shards and its duel id counter.
#[derive(Clone)]
struct Partitioned {
    shards: Vec<mpsc::Sender<Command>>,
    ids: IdPool,
    partitions: PartitionMap,
}

impl Partitioned {
    fn shard(&self, id: DuelId) -> &mpsc::Sender<Command> {
        let count = u32::from(self.partitions.count());
        let shards = u32::try_from(self.shards.len()).expect("shard counts fit a u32");
        let index = usize::try_from(id.0.get() / count % shards).expect("an index fits usize");
        &self.shards[index]
    }

    fn of(&self, duel_id: u32) -> Result<&mpsc::Sender<Command>, Fail> {
        let id = NonZeroU32::new(duel_id)
            .map(DuelId)
            .ok_or_else(|| Fail::bad_request("duel id 0"))?;
        Ok(self.shard(id))
    }

    fn allocate(&self) -> DuelId {
        let mut pool = self.ids.lock().expect("duel id lock poisoned");
        let (ids, live) = &mut *pool;
        let id = ids.allocate(live);
        live.insert(id);
        id
    }
}

/// Loads the engine once; each partition won restores its rooms and serves `gcg.duel.*`.
pub(crate) async fn start(
    broker: &Broker,
    config: &MultiConfig,
    clock: &ClockOffset,
    owned: &Owned,
    sinks: &OfflineSinks,
) -> Result<PartitionHooks, MultiError> {
    let resources = config.resources.clone();
    let load = tokio::task::spawn_blocking(move || {
        ResourcePack::load(&resources, &[Area::Gcg, Area::Item])
    });
    let pack = load.await??;
    let catalog = CardCatalog::load(pack.gcg()).unwrap_or_else(|errors| {
        error!("card catalog refused the pack, no duel can start: {errors:?}");
        CardCatalog::default()
    });
    let (ai, refused) = AiTrees::load(pack.gcg(), &catalog);
    for error in refused {
        error!("AI tree refused, the decks naming it play the default tree: {error}");
    }
    let shared = Arc::new(Shared {
        catalog,
        ai,
        default_pvp_game: pack.item().const_values.u32(DEFAULT_PVP_GAME),
        pack,
        config: config.gcg.clone(),
        partitions: config.partition_map(),
        seated: Mutex::new(HashMap::new()),
        clock: clock.clone(),
        owned: owned.clone(),
    });

    let (broker, config) = (broker.clone(), config.clone());
    let (serving, sinks, forgetting) = (Arc::clone(&shared), sinks.clone(), sinks.clone());
    let serve = move |partition| -> Serving {
        let (broker, config) = (broker.clone(), config.clone());
        let (shared, sinks) = (Arc::clone(&serving), sinks.clone());
        Box::pin(async move {
            let mut tasks = Tasks::new();
            let served = start_partition(&broker, &config, &shared, partition, &mut tasks).await?;
            let offline = forward_offline(served.shards, partition, &mut tasks);
            sinks.insert(MultiService::Gcg, partition, offline);
            Ok(tasks)
        })
    };
    let forget = move |partition| {
        forgetting.remove(MultiService::Gcg, partition);
        shared.unseat_partition(partition);
    };

    Ok(PartitionHooks::new(serve, forget))
}

/// Hands node's offline players to every shard of `partition`.
fn forward_offline(
    shards: Vec<mpsc::Sender<Command>>,
    partition: Partition,
    tasks: &mut Tasks,
) -> mpsc::Sender<Vec<Offline>> {
    let (offline, mut inbox) = mpsc::channel::<Vec<Offline>>(QUEUE);
    tasks.spawn(async move {
        while let Some(players) = inbox.recv().await {
            for shard in &shards {
                if shard.send(Command::Offline(players.clone())).await.is_err() {
                    break;
                }
            }
        }

        (MultiService::Gcg, partition)
    });

    offline
}

async fn start_partition(
    broker: &Broker,
    config: &MultiConfig,
    shared: &Arc<Shared>,
    partition: Partition,
    tasks: &mut Tasks,
) -> Result<Partitioned, MultiError> {
    let stored = BlobStore::new(broker.clone(), shared.owned.clone())
        .load_all::<RoomBin>(BlobKind::GcgRoom, u32::from(partition.0))
        .await
        .map_err(|error| {
            error!(
                "gcg partition {} could not load its rooms: {error}",
                partition.0
            );
            MultiError::ServiceStopped(MultiService::Gcg, partition)
        })?;
    let map = shared.partitions;
    let shard_count = config.gcg.shards;
    let mut by_shard: Vec<Vec<_>> = (0..shard_count).map(|_| Vec::new()).collect();
    let mut live = HashSet::new();
    for (key, room) in stored {
        let Some(id) = NonZeroU32::new(key).map(DuelId) else {
            continue;
        };
        live.insert(id);
        let shards = u32::try_from(shard_count).expect("shard counts fit a u32");
        let index = id.0.get() / u32::from(map.count()) % shards;
        by_shard[usize::try_from(index).expect("an index fits usize")].push((key, room));
    }
    info!(
        "gcg partition {} restoring {} rooms",
        partition.0,
        live.len()
    );

    let ids: IdPool = Arc::new(Mutex::new((DuelIds::new(partition, map), live)));
    let mut shards = Vec::new();
    for restored in by_shard {
        let (commands, inbox) = mpsc::channel(QUEUE);
        let pool = Arc::clone(&ids);
        let mut shard = Shard::new(broker.clone(), Arc::clone(shared), partition, pool);
        shard.restore(restored);
        tasks.spawn(run_shard(shard, inbox, partition));
        shards.push(commands);
    }
    let served = Partitioned { shards, ids, partitions: map };

    serve(broker, config, &served, partition, tasks).await?;
    Ok(served)
}

async fn serve(
    broker: &Broker,
    config: &MultiConfig,
    served: &Partitioned,
    partition: Partition,
    tasks: &mut Tasks,
) -> Result<(), MultiError> {
    let limit = Arc::new(Semaphore::new(config.max_inflight));
    let tag = (MultiService::Gcg, partition);

    let to = served.clone();
    let create = move |request, from: Sender| {
        let to = to.clone();
        async move {
            let id = to.allocate();
            let (reply, answer) = oneshot::channel();
            let sender = from.id;
            let command = Command::Create { id, request: Box::new(request), sender, reply };
            ask(to.shard(id), command, answer).await
        }
    };
    serve_rpc(broker, &multi::GCG_DUEL_CREATE, tag, &limit, tasks, create).await?;

    let to = served.clone();
    let ask_duel = move |request: GcgAskDuelReq, _| {
        let to = to.clone();
        async move {
            let (reply, answer) = oneshot::channel();
            let shard = to.of(request.duel_id)?;
            ask(shard, Command::Ask { request, reply }, answer).await
        }
    };
    serve_rpc(broker, &multi::GCG_DUEL_ASK, tag, &limit, tasks, ask_duel).await?;

    let to = served.clone();
    let back = move |request: GcgBackToDuelReq, from: Sender| {
        let to = to.clone();
        async move {
            let (reply, answer) = oneshot::channel();
            let shard = to.of(request.duel_id)?;
            let sender = from.id;
            ask(shard, Command::Back { request, sender, reply }, answer).await
        }
    };
    serve_rpc(broker, &multi::GCG_DUEL_BACK, tag, &limit, tasks, back).await?;

    let to = served.clone();
    let give_up = move |request: GcgGiveUpReq, _| {
        let to = to.clone();
        async move {
            let (reply, answer) = oneshot::channel();
            let shard = to.of(request.duel_id)?;
            ask(shard, Command::GiveUp { request, reply }, answer).await
        }
    };
    serve_rpc(
        broker,
        &multi::GCG_DUEL_GIVE_UP,
        tag,
        &limit,
        tasks,
        give_up,
    )
    .await?;

    let to = served.clone();
    let gm = move |request: GcgGmReq, _| {
        let to = to.clone();
        async move {
            let (reply, answer) = oneshot::channel();
            let shard = to.of(request.duel_id)?;
            ask(shard, Command::Gm { request, reply }, answer).await
        }
    };
    serve_rpc(broker, &multi::GCG_DUEL_GM, tag, &limit, tasks, gm).await?;

    let to = served.clone();
    let pick_call = move |request: GcgPickCallReq, from: Sender| {
        let to = to.clone();
        async move {
            let (reply, answer) = oneshot::channel();
            let shard = to.of(request.draft_id)?;
            let sender = from.id;
            let command = Command::PickCall { request, sender, reply };
            ask(shard, command, answer).await
        }
    };
    serve_rpc(broker, &multi::GCG_PICK_CALL, tag, &limit, tasks, pick_call).await?;

    let to = served.clone();
    let init = move |notify: GcgInitFinishNotify| {
        let to = to.clone();
        async move { send(to.of(notify.duel_id)?, Command::Init(notify)).await }
    };
    serve_topic_in_order(broker, &multi::GCG_DUEL_INIT, tag, queue(), tasks, init).await?;

    let to = served.clone();
    let operate = move |notify: GcgOperateNotify| {
        let to = to.clone();
        async move { send(to.of(notify.duel_id)?, Command::Operate(notify)).await }
    };
    serve_topic_in_order(
        broker,
        &multi::GCG_DUEL_OPERATE,
        tag,
        queue(),
        tasks,
        operate,
    )
    .await?;

    Ok(())
}

async fn send(shard: &mpsc::Sender<Command>, command: Command) -> Result<(), Fail> {
    shard.send(command).await.map_err(|_| stopped())
}

async fn ask<R>(
    shard: &mpsc::Sender<Command>,
    command: Command,
    answer: oneshot::Receiver<R>,
) -> Result<R, Fail> {
    send(shard, command).await?;
    answer.await.map_err(|_| stopped())
}

fn stopped() -> Fail {
    Fail {
        status: FailStatus::Unavailable,
        reason: "the gcg shard stopped".into(),
    }
}

/// The shard's actor: commands, finished snapshot writes and the room pass, one at a time.
async fn run_shard(
    mut shard: Shard,
    mut inbox: mpsc::Receiver<Command>,
    partition: Partition,
) -> (MultiService, Partition) {
    let mut pass = tokio::time::interval(TICK_EVERY);
    pass.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            command = inbox.recv() => {
                let Some(command) = command else { break };
                handle(&mut shard, command).await;
            }
            Some(Ok(done)) = shard.write_tasks.join_next() => shard.written(done),
            Some(Ok(done)) = shard.settle_tasks.join_next() => shard.settled(done),
            _ = pass.tick() => shard.tick().await,
        }
    }

    (MultiService::Gcg, partition)
}

async fn handle(shard: &mut Shard, command: Command) {
    match command {
        Command::Create { id, request, sender, reply } => {
            let _ = reply.send(shard.create(id, *request, sender).await);
        }
        Command::Init(notify) => shard.init(notify).await,
        Command::Operate(notify) => shard.operate(notify).await,
        Command::Ask { request, reply } => {
            let _ = reply.send(shard.ask(&request).await);
        }
        Command::Back { request, sender, reply } => {
            let _ = reply.send(shard.back(&request, sender));
        }
        Command::GiveUp { request, reply } => {
            let answered = shard.give_up(&request).await;
            let _ = reply.send(answered);
        }
        Command::Gm { request, reply } => {
            let _ = reply.send(shard.gm(&request).await);
        }
        Command::PickCall { request, sender, reply } => {
            let _ = reply.send(shard.pick_call(request, sender).await);
        }
        Command::Offline(players) => shard.offline(&players),
    }
}
