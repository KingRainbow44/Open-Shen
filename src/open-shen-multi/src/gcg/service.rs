use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::num::{NonZeroU32, NonZeroU64};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use open_shen_data::{DataVersion, OfflineOpRequestId};
use open_shen_gcg_engine::ai::AiTrees;
use open_shen_gcg_engine::{CardCatalog, DuelSetup};
use open_shen_proto::Packet;
use open_shen_proto::game::GCGGameBriefDataNotify;
use open_shen_resources::ResourcePack;
use open_shen_transport::catalogue::game;
use open_shen_transport::multi::{Partition, PartitionMap};
use open_shen_transport::proto::{
    CreateGcgDuelReq, CreateGcgDuelRsp, GamePayload, GcgAskDuelReq, GcgAskDuelRsp,
    GcgBackToDuelReq, GcgBackToDuelRsp, GcgGiveUpReq, GcgGiveUpRsp, GcgGmReq, GcgGmRsp,
    GcgInitFinishNotify, GcgOperateNotify, GcgPickCallReq, GcgPickCallRsp, GcgPickStart,
    GcgPushNotify, GcgSettle, OfflineOp, OfflineOpNotify, offline_op,
};
use open_shen_transport::{Broker, ClockOffset, Context, ServerId};
use open_shen_types::{Retcode, Uid};
use rand::RngExt;
use tokio::task::JoinSet;
use tracing::{debug, error, warn};

use super::create::{CreateData, plan, playable_pick_groups, room_times, setup_retcode};
use super::draft::{DraftRoom, DraftState};
use super::room::{
    Delivery, DuelId, NewRoom, Room, RoomTimes, Seat, Settle, VerifyCode, seat_characters,
    seat_faces,
};
use super::snapshot::{Restored, failed_settles, pending_bin, restore, room_bin};
use super::wire::{self, RoomMeta};
use crate::config::GcgConfig;
use crate::delivery::offline::{self, Appended};
use crate::delivery::push::Pusher;
use crate::lease::Owned;
use crate::metrics;
use crate::proto::RoomBin;
use crate::service::MultiService;
use crate::status::Offline;
use crate::store::blobs::{BlobKind, BlobStore, StoreError, Versioned, fresh_version};

const SETTLE_TRIES: u32 = 3;
const RETRY_FIRST: Duration = Duration::from_secs(1);
const RETRY_MAX: Duration = Duration::from_secs(60);
const MILLIS_PER_SECOND: u64 = 1000;
const MAX_BACKOFF_DOUBLINGS: u32 = 16;
const DRAFT_SEATS: usize = 2;

/// What every shard of a process shares: the pack, the config and who sits where.
pub(super) struct Shared {
    pub(super) catalog: CardCatalog,
    pub(super) ai: AiTrees,
    /// `Area::Gcg` and `Area::Item`.
    pub(super) pack: ResourcePack,
    pub(super) default_pvp_game: Option<u32>,
    pub(super) config: GcgConfig,
    pub(super) partitions: PartitionMap,
    /// A uid in a room that is not finished, across every shard of the process.
    pub(super) seated: Mutex<HashMap<Uid, DuelId>>,
    pub(super) clock: ClockOffset,
    pub(super) owned: Owned,
}

impl Shared {
    /// Frees the seats of `partition`'s rooms, which went with the partition.
    pub(super) fn unseat_partition(&self, partition: Partition) {
        let mut seated = self.seated.lock().expect("seated lock poisoned");
        seated.retain(|_, id| self.partitions.of_key(id.0.get()) != partition);
    }

    fn times_for(&self, setup: &DuelSetup) -> RoomTimes {
        room_times(self.pack.gcg(), &self.catalog, setup.rule, &self.config)
    }

    fn seat(&self, room: &Room) {
        let mut seated = self.seated.lock().expect("seated lock poisoned");
        for uid in room.players() {
            seated.insert(uid, room.id);
        }
    }

    /// Seats every uid in `id` unless one already sits somewhere, under one lock for all shards.
    fn claim(&self, uids: &[Uid], id: DuelId) -> bool {
        let mut seated = self.seated.lock().expect("seated lock poisoned");
        if uids.iter().any(|uid| seated.contains_key(uid)) {
            return false;
        }

        for uid in uids {
            seated.insert(*uid, id);
        }
        true
    }

    fn release(&self, uids: impl IntoIterator<Item = Uid>, id: DuelId) {
        let mut seated = self.seated.lock().expect("seated lock poisoned");
        for uid in uids {
            if seated.get(&uid) == Some(&id) {
                seated.remove(&uid);
            }
        }
    }

    fn unseat(&self, room: &Room) {
        self.release(room.players(), room.id);
    }
}

/// A partition's id counter and the ids its rooms hold, shared by its shards.
pub(super) type IdPool = Arc<Mutex<(DuelIds, HashSet<DuelId>)>>;

/// Hands out a partition's duel ids: its number, then steps of the partition count.
#[derive(Debug)]
pub(super) struct DuelIds {
    partition: u32,
    step: u32,
    next: u32,
}

impl DuelIds {
    pub(super) fn new(partition: Partition, partitions: PartitionMap) -> Self {
        let partition = u32::from(partition.0);
        Self {
            partition,
            step: u32::from(partitions.count()),
            next: partition,
        }
    }

    /// Wraps back to the partition's number before `u32` overflows, so ids stay congruent.
    pub(super) fn allocate(&mut self, live: &HashSet<DuelId>) -> DuelId {
        loop {
            let candidate = self.next;
            self.next = self.next.checked_add(self.step).unwrap_or(self.partition);
            if let Some(id) = NonZeroU32::new(candidate).map(DuelId)
                && !live.contains(&id)
            {
                return id;
            }
        }
    }
}

/// The snapshot write state of one room: one write in flight, the next coalesced.
#[derive(Debug, Default)]
struct Writes {
    version: DataVersion,
    in_flight: bool,
    /// What the last finished write held. `None` before the first.
    written: Option<WriteKey>,
    /// A failed write waits until then before the next try.
    retry_at: Option<Instant>,
    failures: u32,
    /// After a version conflict or an oversized room, since no later write would land.
    halted: bool,
    /// Every settle is queued, so the snapshot goes once no write is in flight.
    settled: bool,
    /// Settles not yet queued, stored in place of the room so a restart appends them as is.
    pending: Vec<Settle>,
    /// Held until `pending` is stored or saves give up, or a restart could replay a queued seat.
    unsent: Option<Vec<Settle>>,
    /// A failed write goes out again as is, so a copy that landed anyway reads as written.
    in_doubt: Option<(RoomBin, WriteKey)>,
    /// Until then the row may not exist, so writes create it at a clock-seeded version.
    on_disk: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum WriteKey {
    /// The operation count and each seat's server seq, which a replay must reach.
    Room(usize, [u32; 2]),
    /// The pending settle count, which only shrinks.
    Settles(usize),
}

type WriteDone = (DuelId, Result<DataVersion, StoreError>, WriteKey, RoomBin);

/// The duel's settles that are not queued.
type SettleDone = (DuelId, Vec<Settle>);

/// One shard's rooms, run by one actor task so every room change is atomic.
pub(super) struct Shard {
    pub(super) broker: Broker,
    pub(super) shared: Arc<Shared>,
    pub(super) partition: Partition,
    ids: IdPool,
    store: BlobStore,
    pusher: Pusher,
    rooms: BTreeMap<DuelId, Room>,
    /// Runtime only: a restart drops them, and their seats' next call answers no game.
    drafts: BTreeMap<DuelId, DraftRoom>,
    writes: HashMap<DuelId, Writes>,
    pub(super) write_tasks: JoinSet<WriteDone>,
    pub(super) settle_tasks: JoinSet<SettleDone>,
    side_tasks: JoinSet<()>,
}

impl Shard {
    pub(super) fn new(
        broker: Broker,
        shared: Arc<Shared>,
        partition: Partition,
        ids: IdPool,
    ) -> Self {
        Self {
            ids,
            store: BlobStore::new(broker.clone(), shared.owned.clone()),
            pusher: Pusher::new(broker.clone(), MultiService::Gcg),
            broker,
            shared,
            partition,
            rooms: BTreeMap::new(),
            drafts: BTreeMap::new(),
            writes: HashMap::new(),
            write_tasks: JoinSet::new(),
            settle_tasks: JoinSet::new(),
            side_tasks: JoinSet::new(),
        }
    }

    /// Builds the room under `id`, freeing the id again on a refusal or a lone player's draft.
    pub(super) async fn create(
        &mut self,
        id: DuelId,
        request: CreateGcgDuelReq,
        sender: ServerId,
    ) -> CreateGcgDuelRsp {
        if request.pick_match_id != 0 && request.players.len() == DRAFT_SEATS {
            return self.open_draft(id, &request, sender);
        }

        if request.pick_match_id != 0 {
            self.free(id);
            return self.pick_start(&request);
        }

        let created = self.build(id, request, sender);
        if created.retcode != Retcode::SUCC.0 {
            self.free(id);
        }

        created
    }

    /// A lone player drafts against the AI seat on its own game.
    fn pick_start(&self, request: &CreateGcgDuelReq) -> CreateGcgDuelRsp {
        if request.players.len() != 1 {
            return refused(Retcode::FEATURE_CLOSED);
        }

        let groups = playable_pick_groups(self.shared.pack.gcg(), &self.shared.catalog);
        let pick = GcgPickStart {
            match_id: request.pick_match_id,
            game_id: request.game_id,
            groups,
            ..GcgPickStart::default()
        };

        CreateGcgDuelRsp { pick: Some(pick), ..CreateGcgDuelRsp::default() }
    }

    /// Two players draft here under `id`, which their duel takes over once both have picked.
    ///
    /// A seat already in a draft or a duel refuses it, so no uid is in two drafts.
    fn open_draft(
        &mut self,
        id: DuelId,
        request: &CreateGcgDuelReq,
        sender: ServerId,
    ) -> CreateGcgDuelRsp {
        let tables = self.shared.pack.gcg();
        let groups = playable_pick_groups(tables, &self.shared.catalog);
        let playable: BTreeSet<u32> = groups.into_iter().collect();
        let now_s = self.now_s();
        let opened = DraftRoom::open(tables, request, &playable, sender, now_s, &mut below);
        let room = match opened {
            Ok(room) => room,
            Err(retcode) => {
                self.free(id);
                return refused(retcode);
            }
        };
        let uids = room.seats().map(|(uid, _)| uid);
        if !self.shared.claim(&uids, id) {
            self.free(id);
            return refused(Retcode::GCG_ALREADY_IN_DUEL);
        }

        self.drafts.insert(id, room);
        let pick = GcgPickStart {
            match_id: request.pick_match_id,
            game_id: request.game_id,
            draft_id: id.0.get(),
            ..GcgPickStart::default()
        };

        CreateGcgDuelRsp { pick: Some(pick), ..CreateGcgDuelRsp::default() }
    }

    /// A seat's select, confirm, detail, give up or rejoin from `sender`. A draft gone is no game.
    pub(super) async fn pick_call(
        &mut self,
        request: GcgPickCallReq,
        sender: ServerId,
    ) -> GcgPickCallRsp {
        let id = NonZeroU32::new(request.draft_id).map(DuelId);
        let now_s = self.now_s();
        let found = id.and_then(|id| self.drafts.get_mut(&id).map(|room| (id, room)));
        let Some((id, room)) = found else {
            return GcgPickCallRsp {
                retcode: Retcode::GCG_PICK_BACK_NO_GAME.0,
                list: request.list,
                ..GcgPickCallRsp::default()
            };
        };

        room.seat_on(Uid(request.uid), sender, request.login_epoch);
        let (rsp, deliveries, state) = room.call(&request, now_s, &mut below);
        self.deliver(id, deliveries).await;
        self.after_draft(id, state).await;

        rsp
    }

    /// Picks for the seats whose round ran out.
    async fn expire_drafts(&mut self) {
        let now_s = self.now_s();
        let ids: Vec<DuelId> = self.drafts.keys().copied().collect();

        for id in ids {
            let Some(room) = self.drafts.get_mut(&id) else {
                continue;
            };

            let (deliveries, state) = room.expire(now_s, &mut below);
            self.deliver(id, deliveries).await;
            self.after_draft(id, state).await;
        }
    }

    /// A finished draft becomes its duel under the same id.
    ///
    /// Either way both seats are told.
    async fn after_draft(&mut self, id: DuelId, state: DraftState) {
        if state == DraftState::Running {
            return;
        }

        let Some(room) = self.drop_draft(id) else {
            return;
        };

        let duel = match state {
            DraftState::Finished => self.start_drafted(id, &room).await,
            DraftState::Stopped | DraftState::Running => {
                self.free(id);
                None
            }
        };

        for (uid, game) in room.seats() {
            let Some(game) = game else {
                continue;
            };

            let push = GcgPushNotify {
                uid: uid.0,
                duel_id: id.0.get(),
                pick_ended: true,
                duel: duel.clone(),
                ..GcgPushNotify::default()
            };
            let route = self.broker.topic_to(&game::PUSH_GCG, game);
            if let Err(error) = self
                .broker
                .publish(&route, &push, &Context::for_player(uid))
                .await
            {
                warn!("draft {} end push to {uid} dropped: {error}", id.0);
            }
        }
    }

    /// A duel that cannot start force stops both seats, so neither is left past the pick page.
    async fn start_drafted(&mut self, id: DuelId, room: &DraftRoom) -> Option<CreateGcgDuelRsp> {
        let request = room.duel_request(self.shared.pack.gcg(), &mut below);
        let [(_, first_game), _] = room.seats();
        let sender = first_game.expect("a draft seats only players with a game");

        let created = self.build(id, request, sender);
        if created.retcode == Retcode::SUCC.0 {
            return Some(created);
        }

        warn!(
            "draft {} finished but its duel was refused: {:?}",
            id.0,
            Retcode(created.retcode)
        );
        self.free(id);

        let stops = room.stop(None, self.now_s());
        self.deliver(id, stops).await;

        None
    }

    /// Frees the seats but not the id, which a finished draft's duel takes over.
    fn drop_draft(&mut self, id: DuelId) -> Option<DraftRoom> {
        let room = self.drafts.remove(&id)?;
        self.shared.release(room.seats().map(|(uid, _)| uid), id);
        Some(room)
    }

    fn now_s(&self) -> u32 {
        let now = self.shared.clock.now().0 / MILLIS_PER_SECOND;
        u32::try_from(now).unwrap_or(u32::MAX)
    }

    /// The reply carries the brief the caller forwards to the client.
    fn build(
        &mut self,
        id: DuelId,
        request: CreateGcgDuelReq,
        sender: ServerId,
    ) -> CreateGcgDuelRsp {
        let shared = Arc::clone(&self.shared);
        let data = CreateData {
            tables: shared.pack.gcg(),
            catalog: &shared.catalog,
            default_pvp_game: shared.default_pvp_game,
        };
        let planned = match plan(&request, sender, &data, &shared.config) {
            Ok(planned) => planned,
            Err(retcode) => return refused(retcode),
        };
        let uids: Vec<Uid> = planned
            .seats
            .iter()
            .filter_map(|seat| match seat {
                Seat::Player { uid, .. } => Some(*uid),
                Seat::Ai { .. } => None,
            })
            .collect();
        if !shared.claim(&uids, id) {
            return refused(Retcode::GCG_ALREADY_IN_DUEL);
        }

        let verify = VerifyCode(rand::random::<u32>().max(1));
        let meta = RoomMeta {
            duel_id: id.0.get(),
            verify_code: verify.0,
            business: request.business_type,
            game_id: planned.game_id,
            seats: planned.shows,
            epoch_ms: shared.clock.now().0,
        };
        let new = NewRoom {
            id,
            verify,
            meta,
            custom_params: request.custom_params,
            setup: planned.setup,
            seats: planned.seats.clone(),
            seed: rand::random(),
            times: planned.times,
        };
        let room = match Room::create(new, &shared.catalog, now()) {
            Ok(room) => room,
            Err(error) => {
                debug!("duel for game {} refused: {error}", planned.game_id);
                shared.release(uids, id);
                return refused(setup_retcode(&error, &planned.seats));
            }
        };

        let brief = brief_payload(&room, true);
        self.rooms.insert(id, room);
        self.write(id);

        CreateGcgDuelRsp {
            duel_id: id.0.get(),
            verify_code: verify.0,
            brief: Some(brief),
            ..CreateGcgDuelRsp::default()
        }
    }

    pub(super) async fn init(&mut self, notify: GcgInitFinishNotify) {
        let catalog = &self.shared.catalog;
        let Some(room) = verified(&mut self.rooms, notify.duel_id, notify.verify_code) else {
            return;
        };

        room.rejoin(Uid(notify.uid), ServerId::new(notify.game));
        let deliveries = room.init_finished(Uid(notify.uid), catalog, now());
        let id = room.id;
        self.after_change(id, deliveries).await;
    }

    pub(super) async fn operate(&mut self, notify: GcgOperateNotify) {
        let catalog = &self.shared.catalog;
        let Some(room) = verified(&mut self.rooms, notify.duel_id, notify.verify_code) else {
            return;
        };

        let request = notify.request.as_ref().map(GamePayload::to_packet);
        let Some(Ok(Packet::GCGOperationReq(request))) = request else {
            debug!(
                "operation for duel {} without a GCGOperationReq",
                notify.duel_id
            );
            return;
        };

        let op = request.op.clone().unwrap_or_default();
        room.rejoin(Uid(notify.uid), ServerId::new(notify.game));
        let deliveries = room.operate(Uid(notify.uid), request.op_seq, &op, catalog, now());
        let id = room.id;
        self.after_change(id, deliveries).await;
    }

    pub(super) async fn ask(&mut self, request: &GcgAskDuelReq) -> GcgAskDuelRsp {
        let catalog = &self.shared.catalog;
        let uid = Uid(request.uid);
        let asked =
            verified(&mut self.rooms, request.duel_id, request.verify_code).and_then(|room| {
                let started = room.start_on_ask(uid, catalog, now());
                room.ask(uid, catalog)
                    .map(|snapshot| (room.id, started, snapshot))
            });
        let Some((id, started, snapshot)) = asked else {
            return GcgAskDuelRsp {
                retcode: Retcode::GCG_BACK_DUEL_NO_GAME.0,
                ..GcgAskDuelRsp::default()
            };
        };

        self.after_change(id, started).await;

        GcgAskDuelRsp {
            duel: Some(GamePayload::from_packet(&Packet::from(snapshot))),
            ..GcgAskDuelRsp::default()
        }
    }

    pub(super) fn back(&mut self, request: &GcgBackToDuelReq, game: ServerId) -> GcgBackToDuelRsp {
        let room = verified(&mut self.rooms, request.duel_id, request.verify_code);
        let back = room.is_some_and(|room| room.back(Uid(request.uid), game));
        let retcode = if back {
            Retcode::SUCC
        } else {
            Retcode::GCG_BACK_DUEL_NO_GAME
        };

        GcgBackToDuelRsp { retcode: retcode.0, ..GcgBackToDuelRsp::default() }
    }

    pub(super) async fn give_up(&mut self, request: &GcgGiveUpReq) -> GcgGiveUpRsp {
        let Some(room) = verified(&mut self.rooms, request.duel_id, request.verify_code) else {
            return GcgGiveUpRsp {
                retcode: Retcode::GCG_BACK_DUEL_NO_GAME.0,
                ..GcgGiveUpRsp::default()
            };
        };

        let deliveries = room.give_up(Uid(request.uid), &self.shared.catalog, now());
        let id = room.id;
        self.after_change(id, deliveries).await;

        GcgGiveUpRsp::default()
    }

    pub(super) async fn gm(&mut self, request: &GcgGmReq) -> GcgGmRsp {
        let answer = |retcode: Retcode| GcgGmRsp { retcode: retcode.0, ..GcgGmRsp::default() };
        let Some(room) = verified(&mut self.rooms, request.duel_id, request.verify_code) else {
            return answer(Retcode::GCG_BACK_DUEL_NO_GAME);
        };

        let Some(change) = &request.change else {
            return answer(Retcode::GCG_OPERATION_PARAM_ERROR);
        };

        let changed = room.gm(Uid(request.uid), change, &self.shared.catalog, now());
        let id = room.id;

        match changed {
            Ok(deliveries) => {
                self.after_change(id, deliveries).await;
                answer(Retcode::SUCC)
            }
            Err(retcode) => answer(retcode),
        }
    }

    /// A draft with one seat gone stays open.
    ///
    /// One with both gone is dropped, as none can call.
    pub(super) fn offline(&mut self, players: &[Offline]) {
        let now = now();
        for room in self.rooms.values_mut() {
            for player in players {
                room.disconnected(player.uid, now);
            }
        }

        let mut abandoned = Vec::new();
        for (id, room) in &mut self.drafts {
            for player in players {
                room.disconnected(player.uid, player.login_epoch);
            }
            if room.is_abandoned() {
                abandoned.push(*id);
            }
        }
        for id in abandoned {
            debug!("draft {} dropped, both seats offline", id.0);
            self.drop_draft(id);
            self.free(id);
        }
    }

    /// Timeouts, AI moves and heartbeats of every room, then drops the rooms past their linger.
    pub(super) async fn tick(&mut self) {
        self.expire_drafts().await;
        let now = now();
        let ids: Vec<DuelId> = self.rooms.keys().copied().collect();
        for id in ids {
            let catalog = &self.shared.catalog;
            let Some(room) = self.rooms.get_mut(&id) else {
                continue;
            };

            let deliveries = room.tick(catalog, &self.shared.ai, now);
            self.after_change(id, deliveries).await;
        }

        let expired: Vec<DuelId> = self
            .rooms
            .iter()
            .filter(|(_, room)| room.expired(now))
            .map(|(id, _)| *id)
            .collect();
        for id in expired {
            self.drop_room(id);
        }
        let roomless: Vec<DuelId> = self
            .writes
            .keys()
            .filter(|id| !self.rooms.contains_key(id))
            .copied()
            .collect();
        for id in roomless {
            self.write(id);
        }
        while self.side_tasks.try_join_next().is_some() {}
    }

    /// Restores this shard's share of the partition's snapshots.
    pub(super) fn restore(&mut self, stored: Vec<(u32, Versioned<RoomBin>)>) {
        let shared = Arc::clone(&self.shared);
        for (key, stored) in stored {
            let Some(id) = self::key(key) else {
                continue;
            };

            let bin = stored.value;
            let failed = failed_settles(&bin);
            let restored = restore(
                bin,
                &shared.catalog,
                |setup| shared.times_for(setup),
                shared.clock.now().0,
                now(),
            );
            let mut writes = Writes {
                version: stored.version,
                on_disk: true,
                ..Writes::default()
            };

            match restored {
                Ok(Restored::Room(room)) => {
                    shared.seat(&room);
                    self.rooms.insert(id, *room);
                    self.writes.insert(id, writes);
                    self.write(id);
                }
                Ok(Restored::Settles(settles)) => {
                    writes.written = Some(WriteKey::Settles(settles.len()));
                    self.writes.insert(id, writes);
                    self.settle(id, settles);
                }
                Err(error) => {
                    error!("duel {key} not restored, settled as disconnected: {error}");
                    self.writes.insert(id, writes);
                    self.settle(id, failed);
                }
            }
        }
    }

    /// A finished write.
    ///
    /// The next goes out if the room moved on, a failed one after a backoff.
    pub(super) fn written(&mut self, (id, result, key, value): WriteDone) {
        let Some(writes) = self.writes.get_mut(&id) else {
            return;
        };

        writes.in_flight = false;
        match result {
            Ok(version) => {
                writes.version = version;
                writes.on_disk = true;
                writes.written = Some(key);
                writes.retry_at = None;
                writes.failures = 0;
            }
            Err(
                error @ (StoreError::Stale { .. }
                | StoreError::TooLarge { .. }
                | StoreError::VersionExhausted { .. }),
            ) => {
                error!(
                    "snapshot of duel {} stopped, a restart cannot restore it: {error}",
                    id.0
                );
                writes.halted = true;
            }
            Err(error) => {
                writes.in_doubt = Some((value, key));
                writes.failures += 1;
                let backoff = retry_backoff(writes.failures);
                warn!(
                    "snapshot of duel {} not written, again in {backoff:?}: {error}",
                    id.0
                );
                writes.retry_at = Some(now() + backoff);
            }
        }
        self.send_settles(id);

        let Some(writes) = self.writes.get_mut(&id) else {
            return;
        };

        if writes.settled {
            self.delete_snapshot(id);
            return;
        }

        self.write(id);
    }

    /// Every seat's settle is queued, so the snapshot goes.
    ///
    /// Otherwise it keeps the rest.
    pub(super) fn settled(&mut self, (id, unqueued): SettleDone) {
        let writes = self.writes.entry(id).or_default();
        if !unqueued.is_empty() {
            error!(
                "duel {} keeps {} settles in its snapshot, a restart appends them",
                id.0,
                unqueued.len()
            );
            writes.pending = unqueued;
            self.write(id);
            return;
        }

        writes.settled = true;
        if !writes.in_flight {
            self.delete_snapshot(id);
        }
    }

    async fn after_change(&mut self, id: DuelId, deliveries: Vec<Delivery>) {
        self.deliver(id, deliveries).await;

        let settles = self
            .rooms
            .get_mut(&id)
            .map(Room::take_settles)
            .unwrap_or_default();
        if !settles.is_empty() {
            if let Some(room) = self.rooms.get(&id) {
                self.shared.unseat(room);
            }
            self.settle(id, settles);
            return;
        }

        self.write(id);
    }

    /// Publishes in order from this one actor, so each viewer's packets stay in client order.
    async fn deliver(&self, id: DuelId, deliveries: Vec<Delivery>) {
        for delivery in deliveries {
            let push = GcgPushNotify {
                uid: delivery.uid.0,
                duel_id: id.0.get(),
                packets: delivery
                    .packets
                    .iter()
                    .map(GamePayload::from_packet)
                    .collect(),
                answer: delivery.answer,
                ..GcgPushNotify::default()
            };
            let route = self.broker.topic_to(&game::PUSH_GCG, delivery.game);
            let context = Context::for_player(delivery.uid);
            if let Err(error) = self.broker.publish(&route, &push, &context).await {
                warn!("duel {} push to {} dropped: {error}", id.0, delivery.uid);
            }
        }
    }

    /// Writes the pending settles or the running room unless in flight, backing off or unchanged.
    fn write(&mut self, id: DuelId) {
        let room = self.rooms.get(&id);
        if room.is_none() && !self.writes.contains_key(&id) {
            return;
        }

        let writes = self.writes.entry(id).or_default();
        let key = match room {
            _ if !writes.pending.is_empty() => WriteKey::Settles(writes.pending.len()),
            Some(room) if room_needs_snapshot(room) => {
                WriteKey::Room(room.ops.len(), room.server_seq)
            }
            _ => return,
        };

        let backing_off = writes.retry_at.is_some_and(|at| now() < at);
        let stopped = writes.halted || writes.settled;
        if writes.in_flight || backing_off || stopped || writes.written == Some(key) {
            return;
        }

        writes.in_flight = true;
        let (value, key) = match (writes.in_doubt.take(), room) {
            (Some(doubt), _) => doubt,
            (None, Some(room)) if matches!(key, WriteKey::Room(..)) => (room_bin(room), key),
            (None, _) => (pending_bin(id, &writes.pending), key),
        };
        // A reused duel id's row starts past every version a stalled former owner could send.
        if !writes.on_disk && writes.version == DataVersion(0) {
            writes.version = fresh_version(self.shared.clock.now());
        }
        let mut versioned = Versioned { value, version: writes.version };
        let create = !writes.on_disk;
        let store = self.store.clone();
        let owner = u32::from(self.partition.0);
        self.write_tasks.spawn(async move {
            let (kind, row) = (BlobKind::GcgRoom, id.0.get());
            let saved = if create {
                create_row(&store, owner, row, &mut versioned).await
            } else {
                store.save(kind, owner, row, &mut versioned).await
            };
            (id, saved.map(|()| versioned.version), key, versioned.value)
        });
    }

    /// The id stays taken while the snapshot does, so no new room overwrites an unsettled one.
    fn drop_room(&mut self, id: DuelId) {
        let Some(room) = self.rooms.remove(&id) else {
            return;
        };

        self.shared.unseat(&room);
        let deleted = self
            .writes
            .get(&id)
            .is_none_or(|writes| writes.settled && !writes.in_flight);
        if deleted {
            self.writes.remove(&id);
            self.free(id);
        }
    }

    fn delete_snapshot(&mut self, id: DuelId) {
        let (version, sent) = self
            .writes
            .get(&id)
            .map_or((DataVersion(0), None), |writes| {
                let sent = writes.in_doubt.as_ref().map(|(value, _)| value.clone());
                (writes.version, sent)
            });
        self.delete(id.0.get(), version, sent);
        if !self.rooms.contains_key(&id) {
            self.writes.remove(&id);
            self.free(id);
        }
    }

    fn free(&self, id: DuelId) {
        let mut pool = self.ids.lock().expect("duel id lock poisoned");
        pool.1.remove(&id);
    }

    fn delete(&mut self, key: u32, version: DataVersion, sent: Option<RoomBin>) {
        let store = self.store.clone();
        let owner = u32::from(self.partition.0);
        self.side_tasks.spawn(async move {
            if let Err(error) = delete_row(&store, owner, key, version, sent).await {
                warn!("snapshot of duel {key} not deleted: {error}");
            }
        });
    }

    /// Stores the settles in the snapshot, then appends them once that write landed.
    fn settle(&mut self, id: DuelId, settles: Vec<Settle>) {
        let writes = self.writes.entry(id).or_default();
        writes.pending.clone_from(&settles);
        writes.unsent = Some(settles);

        self.write(id);
        self.send_settles(id);
    }

    /// Appends each settle through dbgate, then tells the game.
    fn send_settles(&mut self, id: DuelId) {
        let Some(writes) = self.writes.get_mut(&id) else {
            return;
        };

        let stored = writes.written == Some(WriteKey::Settles(writes.pending.len()));
        let given_up = writes.halted || writes.failures >= SETTLE_TRIES;
        if !(stored || given_up || writes.pending.is_empty()) {
            return;
        }

        let Some(settles) = writes.unsent.take() else {
            return;
        };

        let broker = self.broker.clone();
        let pusher = self.pusher.clone();
        let tag = (MultiService::Gcg, self.partition);
        self.settle_tasks.spawn(async move {
            let mut unqueued = Vec::new();
            for settle in settles {
                if !append_settle(&broker, &pusher, tag, &settle).await {
                    unqueued.push(settle);
                }
            }

            (id, unqueued)
        });
    }
}

async fn append_settle(
    broker: &Broker,
    pusher: &Pusher,
    tag: metrics::Tag,
    Settle { uid, settle }: &Settle,
) -> bool {
    let uid = *uid;
    let request = settle_request(settle);
    let op = OfflineOp {
        op: Some(offline_op::Op::GcgSettle(settle.clone())),
        ..OfflineOp::default()
    };
    let seq = match offline::append(broker, tag, uid, request, &op, SETTLE_TRIES).await {
        Appended::Queued(seq) => seq,
        Appended::Refused(reason) | Appended::Unsettled(reason) => {
            error!("card game settle for {uid} not queued: {reason}");
            return false;
        }
    };

    let notify = OfflineOpNotify { uid: uid.0, seq, ..OfflineOpNotify::default() };
    if let Err(error) = pusher.push(&game::PUSH_OFFLINE_OP, uid, &notify).await {
        debug!("settle notify to {uid} failed: {error}");
    }
    true
}

/// The same for every append of one seat's settle, so dbgate queues it once.
fn settle_request(settle: &GcgSettle) -> OfflineOpRequestId {
    let id = (u64::from(settle.duel_id) << 32) | u64::from(settle.verify_code);
    OfflineOpRequestId(NonZeroU64::new(id).unwrap_or(NonZeroU64::MIN))
}

fn retry_backoff(failures: u32) -> Duration {
    let doublings = failures.saturating_sub(1).min(MAX_BACKOFF_DOUBLINGS);
    RETRY_FIRST.saturating_mul(1 << doublings).min(RETRY_MAX)
}

/// A finished room keeps no snapshot worth replaying.
///
/// Its settle is already on its way.
fn room_needs_snapshot(room: &Room) -> bool {
    room.outcome().is_none()
}

/// `GCGGameBriefDataNotify`, new for a create and old for a relog.
pub(super) fn brief_payload(room: &Room, is_new_game: bool) -> GamePayload {
    let characters = seat_characters(&room.setup);
    let faces = seat_faces(&room.setup);
    let brief = wire::brief(
        &room.meta,
        [&characters[0], &characters[1]],
        [&faces[0], &faces[1]],
    );
    let notify = GCGGameBriefDataNotify {
        gcg_brief_data: Some(brief),
        is_new_game,
        ..GCGGameBriefDataNotify::default()
    };

    GamePayload::from_packet(&Packet::from(notify))
}

fn verified(
    rooms: &mut BTreeMap<DuelId, Room>,
    duel_id: u32,
    verify_code: u32,
) -> Option<&mut Room> {
    let room = rooms.get_mut(&key(duel_id)?)?;
    if room.verify.0 != verify_code {
        debug!("duel {duel_id} called with a stale verify code");
        return None;
    }

    Some(room)
}

fn key(duel_id: u32) -> Option<DuelId> {
    NonZeroU32::new(duel_id).map(DuelId)
}

fn refused(retcode: Retcode) -> CreateGcgDuelRsp {
    CreateGcgDuelRsp { retcode: retcode.0, ..CreateGcgDuelRsp::default() }
}

/// A uniform draw for the shared draft rules, 0 below a bound of 0.
fn below(bound: u32) -> u32 {
    if bound == 0 {
        return 0;
    }

    rand::rng().random_range(0..bound)
}

/// A create resent after a lost reply finds its own row, which counts as written.
async fn create_row(
    store: &BlobStore,
    owner: u32,
    row: u32,
    versioned: &mut Versioned<RoomBin>,
) -> Result<(), StoreError> {
    let created = store.create(BlobKind::GcgRoom, owner, row, versioned).await;
    let Err(StoreError::Stale { stored, .. }) = created else {
        return created;
    };

    let landed = store.load::<RoomBin>(BlobKind::GcgRoom, owner, row).await?;
    if stored == versioned.version.0 + 1 && landed.value == versioned.value {
        versioned.version = landed.version;
        return Ok(());
    }

    created
}

/// A write that failed may have landed anyway, a version ahead: then the delete goes there.
async fn delete_row(
    store: &BlobStore,
    owner: u32,
    key: u32,
    version: DataVersion,
    sent: Option<RoomBin>,
) -> Result<(), StoreError> {
    if store.delete(BlobKind::GcgRoom, owner, key, version).await? {
        return Ok(());
    }

    let stored = store.load::<RoomBin>(BlobKind::GcgRoom, owner, key).await?;
    if stored.version == DataVersion(0) {
        return Ok(());
    }
    let ours = sent.is_some_and(|sent| sent == stored.value);
    let deleted = ours
        && store
            .delete(BlobKind::GcgRoom, owner, key, stored.version)
            .await?;
    if !deleted {
        warn!(
            "snapshot of duel {key} kept: version {} isn't the one this room wrote",
            stored.version.0
        );
    }

    Ok(())
}

fn now() -> Instant {
    tokio::time::Instant::now().into_std()
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU16;

    use open_shen_gcg_engine::EndReason;
    use open_shen_protobuf::Message;
    use open_shen_transport::Subscription;
    use open_shen_transport::catalogue::multi;
    use open_shen_transport::proto::GcgPickAction;

    use super::*;
    use crate::gcg::testing::*;

    #[test]
    fn duel_ids_of_a_partition_are_congruent_to_its_number() {
        let map = PartitionMap::new(NonZeroU16::new(3).unwrap());
        let mut ids = DuelIds::new(Partition(2), map);
        let live = HashSet::from([DuelId(NonZeroU32::new(5).unwrap())]);

        let drawn: Vec<u32> = (0..3).map(|_| ids.allocate(&live).0.get()).collect();

        assert_eq!(drawn, [2, 8, 11]);
        let mut first = DuelIds::new(Partition(0), map);
        assert_eq!(
            first.allocate(&HashSet::new()).0.get(),
            3,
            "0 is never an id"
        );
    }

    #[test]
    fn an_id_counter_wraps_back_to_its_partition_before_overflowing() {
        let map = PartitionMap::new(NonZeroU16::new(3).unwrap());
        let mut ids = DuelIds::new(Partition(1), map);
        ids.next = u32::MAX - 2;

        let drawn: Vec<u32> = (0..2)
            .map(|_| ids.allocate(&HashSet::new()).0.get())
            .collect();

        assert_eq!(drawn, [u32::MAX - 2, 1]);
        assert!(drawn.iter().all(|id| map.of_key(*id) == Partition(1)));
    }

    #[test]
    fn a_call_with_a_wrong_verify_code_finds_no_room() {
        let catalog = open_shen_gcg_engine::CardCatalog::for_tests().build();
        let room = crate::gcg::room::tests::pvp(&catalog, Instant::now());
        let mut rooms = BTreeMap::from([(room.id, room)]);

        assert!(verified(&mut rooms, 3, 78).is_none());
        assert!(verified(&mut rooms, 0, 77).is_none());
        assert!(verified(&mut rooms, 3, 77).is_some());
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
        let gave_up = region.call(&multi::GCG_DUEL_GIVE_UP, &give_up).await;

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
    async fn a_pick_team_gets_the_playable_pick_groups_and_no_duel() {
        let region = Region::new().await;

        let lone = region.create_pick(&[1], 104).await;
        let pair = region.create_pick(&[1, 2], 104).await;

        assert_eq!(Retcode(lone.retcode), Retcode::SUCC);
        assert_eq!(lone.duel_id, 0);
        let pick = lone.pick.unwrap();
        assert_eq!((pick.match_id, pick.game_id), (104, 1101));
        assert_eq!(pick.groups, [PLAYABLE_GROUP, SECOND_PLAYABLE_GROUP]);
        assert_eq!(Retcode(pair.retcode), Retcode::FEATURE_CLOSED);
        let duel = region.create(&[1, 2]).await;
        assert_eq!(Retcode(duel.retcode), Retcode::SUCC);
    }

    async fn pick_call(region: &Region, draft_id: u32, uid: u32, list: &[u32]) -> Retcode {
        pick_action(region, draft_id, uid, GcgPickAction::CONFIRM, list).await
    }

    async fn pick_action(
        region: &Region,
        draft_id: u32,
        uid: u32,
        action: GcgPickAction,
        list: &[u32],
    ) -> Retcode {
        let request = GcgPickCallReq {
            draft_id,
            uid,
            action,
            list: list.to_vec(),
            ..GcgPickCallReq::default()
        };
        let reply = region.call(&multi::GCG_PICK_CALL, &request).await;

        Retcode(reply.retcode)
    }

    async fn drafted(region: &Region, pick_match_id: u32) -> u32 {
        let formed = region.create_pick(&[1, 2], pick_match_id).await;
        assert_eq!(Retcode(formed.retcode), Retcode::SUCC);

        formed.pick.map_or(0, |pick| pick.draft_id)
    }

    /// The first push for `uid` that ends its draft.
    /// `next_push` would skip this one: it carries no packets, like a heartbeat.
    async fn draft_end(pushes: &mut Subscription<GcgPushNotify>, uid: u32) -> GcgPushNotify {
        loop {
            let wait = tokio::time::timeout(Duration::from_secs(5), pushes.next());
            let push = wait.await.expect("a draft end").unwrap().message;
            if push.uid == uid && push.pick_ended {
                return push;
            }
        }
    }

    /// Every packet pushed to `uid` up to the push that ends its draft.
    async fn heard_until_end(
        pushes: &mut Subscription<GcgPushNotify>,
        uid: u32,
    ) -> (Vec<Packet>, GcgPushNotify) {
        let mut heard = Vec::new();
        loop {
            let wait = tokio::time::timeout(Duration::from_secs(5), pushes.next());
            let push = wait.await.expect("a draft end").unwrap().message;
            if push.uid != uid {
                continue;
            }
            heard.extend(
                push.packets
                    .iter()
                    .filter_map(|payload| payload.to_packet().ok()),
            );
            if push.pick_ended {
                return (heard, push);
            }
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_pick_team_of_two_drafts_here_and_its_finish_starts_their_duel() {
        let region = Region::new().await;
        let mut pushes = region.pushes().await;

        let formed = region.create_pick(&[1, 2], PICK_MATCH).await;
        let draft_id = formed.pick.as_ref().map_or(0, |pick| pick.draft_id);
        let asked = pick_action(&region, draft_id, 2, GcgPickAction::DETAIL, &[]).await;
        let opened = next_push(&mut pushes, 2).await;
        let early = pick_call(&region, draft_id, 2, &[SECOND_PLAYABLE_GROUP]).await;
        let first = pick_call(&region, draft_id, 1, &[PLAYABLE_GROUP]).await;
        let second = pick_call(&region, draft_id, 2, &[SECOND_PLAYABLE_GROUP]).await;

        assert_eq!(
            (Retcode(formed.retcode), formed.duel_id),
            (Retcode::SUCC, 0)
        );
        assert_ne!(draft_id, 0);
        assert_eq!(asked, Retcode::SUCC);
        let Ok(Packet::GCGPickDetailNotify(detail)) = opened.packets[0].to_packet() else {
            panic!("the second seat sees the draft open");
        };
        assert_eq!(detail.first_hand_uid, 1);
        assert_eq!(early, Retcode::GCG_PICK_CUR_UID_NOT_MATCH);
        assert_eq!((first, second), (Retcode::SUCC, Retcode::SUCC));
        for uid in [1, 2] {
            let ended = draft_end(&mut pushes, uid).await;
            let duel = ended.duel.expect("the finish names the duel");
            assert_eq!(Retcode(duel.retcode), Retcode::SUCC);
            assert_eq!(duel.duel_id, draft_id);
        }
        let ended_call = pick_call(&region, draft_id, 1, &[PLAYABLE_GROUP]).await;
        assert_eq!(ended_call, Retcode::GCG_PICK_BACK_NO_GAME);
    }

    #[tokio::test(start_paused = true)]
    async fn a_give_up_ends_a_two_seat_draft_for_both_with_no_duel() {
        let region = Region::new().await;
        let mut pushes = region.pushes().await;
        let formed = region.create_pick(&[1, 2], PICK_MATCH).await;
        let draft_id = formed.pick.as_ref().map_or(0, |pick| pick.draft_id);
        let give_up = GcgPickCallReq {
            draft_id,
            uid: 2,
            action: GcgPickAction::GIVE_UP,
            ..GcgPickCallReq::default()
        };

        let reply = region.call(&multi::GCG_PICK_CALL, &give_up).await;

        assert_eq!(Retcode(reply.retcode), Retcode::SUCC);
        for uid in [1, 2] {
            let ended = draft_end(&mut pushes, uid).await;
            assert!(ended.duel.is_none());
        }
        let duel = region.create(&[1, 2]).await;
        assert_eq!(Retcode(duel.retcode), Retcode::SUCC);
    }

    #[tokio::test(start_paused = true)]
    async fn a_seat_in_a_running_draft_is_refused_a_second_draft_or_a_duel() {
        let region = Region::new().await;
        drafted(&region, PICK_MATCH).await;

        let second_draft = region.create_pick(&[1, 3], PICK_MATCH).await;
        let duel = region.create(&[2, 3]).await;

        assert_eq!(Retcode(second_draft.retcode), Retcode::GCG_ALREADY_IN_DUEL);
        assert_eq!(Retcode(duel.retcode), Retcode::GCG_ALREADY_IN_DUEL);
        let free = region.create(&[3, 4]).await;
        assert_eq!(Retcode(free.retcode), Retcode::SUCC);
    }

    #[tokio::test(start_paused = true)]
    async fn a_draft_is_dropped_once_both_seats_are_offline() {
        let region = Region::new().await;
        let draft_id = drafted(&region, PICK_MATCH).await;

        region.offline(&[1]).await;
        let one_away = pick_action(&region, draft_id, 2, GcgPickAction::DETAIL, &[]).await;
        region.offline(&[1, 2]).await;
        let both_away = pick_action(&region, draft_id, 2, GcgPickAction::DETAIL, &[]).await;

        assert_eq!(one_away, Retcode::SUCC);
        assert_eq!(both_away, Retcode::GCG_PICK_BACK_NO_GAME);
        let duel = region.create(&[1, 2]).await;
        assert_eq!(Retcode(duel.retcode), Retcode::SUCC);
    }

    #[tokio::test(start_paused = true)]
    async fn a_finish_whose_duel_cannot_start_force_stops_both_seats() {
        let region = Region::new().await;
        let mut pushes = [region.pushes().await, region.pushes().await];
        let draft_id = drafted(&region, BROKEN_PICK_MATCH).await;

        pick_call(&region, draft_id, 1, &[PLAYABLE_GROUP]).await;
        pick_call(&region, draft_id, 2, &[SECOND_PLAYABLE_GROUP]).await;

        for (uid, pushes) in [1, 2].into_iter().zip(&mut pushes) {
            let (heard, ended) = heard_until_end(pushes, uid).await;
            let stops = heard.iter().filter(|packet| {
                matches!(packet, Packet::GCGPickFinishNotify(finish) if finish.is_force_stop)
            });
            assert_eq!(stops.count(), 1, "{uid} hears the force stop");
            assert!(ended.duel.is_none());
        }
        let duel = region.create(&[1, 2]).await;
        assert_eq!(Retcode(duel.retcode), Retcode::SUCC);
    }

    #[tokio::test(start_paused = true)]
    async fn a_draft_past_its_round_times_picks_on_the_tick_and_starts_its_duel() {
        let region = Region::new().await;
        let mut pushes = region.pushes().await;
        let draft_id = drafted(&region, TIMED_PICK_MATCH).await;
        let round_ms = i64::from(PICK_ROUND_S) * 1000;

        region.clock.swap(round_ms);
        let round_two = next_push(&mut pushes, 2).await;
        region.clock.swap(2 * round_ms);

        let Ok(Packet::GCGPickRoundInfoUpdateNotify(update)) = round_two.packets[0].to_packet()
        else {
            panic!("the late round ends on the tick");
        };
        assert_eq!(update.round_info.unwrap().cur_uid, 2);
        for uid in [1, 2] {
            let ended = draft_end(&mut pushes, uid).await;
            let duel = ended.duel.expect("the finish names the duel");
            assert_eq!(
                (Retcode(duel.retcode), duel.duel_id),
                (Retcode::SUCC, draft_id)
            );
        }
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
        region.call(&multi::GCG_DUEL_GIVE_UP, &give_up).await;
        region.until(|db| db.appends.len() == 2).await;
        tokio::time::sleep(Duration::from_secs(1)).await;

        region.restart().await;
        tokio::time::sleep(Duration::from_secs(300)).await;

        assert_eq!(region.db().appends.len(), 2);
        assert!(region.db().rows.is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn a_settle_that_is_not_queued_keeps_the_snapshot_for_the_next_start() {
        let mut region = Region::new().await;
        let duel = started(&region).await;
        region.until(|db| db.rows.len() == 1).await;
        {
            let mut db = region.db.lock().unwrap();
            db.fail_saves = 3;
            db.fail_appends = vec![1, 2];
        }
        let give_up = GcgGiveUpReq {
            duel_id: duel.duel_id,
            verify_code: duel.verify_code,
            uid: 1,
            ..GcgGiveUpReq::default()
        };

        region.call(&multi::GCG_DUEL_GIVE_UP, &give_up).await;
        tokio::time::sleep(Duration::from_secs(120)).await;

        let (_, stored) = region.stored(duel.duel_id).expect("kept past the linger");
        assert_eq!(stored.pending_settles.len(), 2);
        region.db.lock().unwrap().fail_appends.clear();
        region.restart().await;
        tokio::time::sleep(Duration::from_secs(200)).await;
        region
            .until(|db| db.settles.len() == 2 && db.rows.is_empty())
            .await;
        assert!(
            region
                .db()
                .settles
                .iter()
                .all(|(_, settle)| settle.end_reason == EndReason::GiveUp.wire())
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_settle_is_appended_only_once_its_pending_write_landed() {
        let region = Region::new().await;
        let duel = started(&region).await;
        region.until(|db| db.rows.len() == 1).await;
        region.db.lock().unwrap().hold_saves = true;
        let give_up = GcgGiveUpReq {
            duel_id: duel.duel_id,
            verify_code: duel.verify_code,
            uid: 1,
            ..GcgGiveUpReq::default()
        };

        region.call(&multi::GCG_DUEL_GIVE_UP, &give_up).await;
        tokio::time::sleep(Duration::from_secs(5)).await;

        assert!(region.db().appends.is_empty(), "appended before stored");
        region.gate.add_permits(10);
        region
            .until(|db| db.appends.len() == 2 && db.rows.is_empty())
            .await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_snapshot_whose_failed_writes_landed_is_still_deleted_once_settled() {
        let region = Region::new().await;
        let duel = started(&region).await;
        region.until(|db| db.rows.len() == 1).await;
        region.db.lock().unwrap().lose_replies = 1000;
        let give_up = GcgGiveUpReq {
            duel_id: duel.duel_id,
            verify_code: duel.verify_code,
            uid: 1,
            ..GcgGiveUpReq::default()
        };

        region.call(&multi::GCG_DUEL_GIVE_UP, &give_up).await;

        region
            .until(|db| db.appends.len() == 2 && db.rows.is_empty())
            .await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_first_snapshot_whose_reply_was_lost_counts_as_written() {
        let region = Region::new().await;
        region.db.lock().unwrap().lose_replies = 1;
        let duel = started(&region).await;
        region.until(|db| db.rows.len() == 1).await;

        region.operate(&duel, 1, 1, redraw()).await;

        region
            .until(|db| {
                db.rows
                    .values()
                    .any(|(_, blob)| !RoomBin::decode(&blob[..]).unwrap().ops.is_empty())
            })
            .await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_new_rooms_snapshot_starts_at_a_clock_seeded_version() {
        let region = Region::new().await;
        let before = fresh_version(region.clock.now());

        let duel = started(&region).await;
        region.until(|db| db.rows.len() == 1).await;

        let (version, _) = region.stored(duel.duel_id).unwrap();
        assert!(version > before.0, "{version} is not past {}", before.0);
    }

    #[tokio::test(start_paused = true)]
    async fn a_settle_is_appended_once_its_pending_write_failed_every_try() {
        let region = Region::new().await;
        let duel = started(&region).await;
        region.until(|db| db.rows.len() == 1).await;
        region.db.lock().unwrap().fail_saves = 1000;
        let give_up = GcgGiveUpReq {
            duel_id: duel.duel_id,
            verify_code: duel.verify_code,
            uid: 1,
            ..GcgGiveUpReq::default()
        };

        region.call(&multi::GCG_DUEL_GIVE_UP, &give_up).await;
        region.until(|db| db.appends.len() == 2).await;

        let db = region.db();
        assert!(
            1000 - db.fail_saves >= SETTLE_TRIES,
            "appended before the cap"
        );
        assert!(
            db.settles
                .iter()
                .all(|(_, settle)| settle.end_reason == EndReason::GiveUp.wire())
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_seat_whose_settle_is_not_queued_gets_its_own_result_after_a_restart() {
        let mut region = Region::new().await;
        let duel = started(&region).await;
        region.until(|db| db.rows.len() == 1).await;
        region.db.lock().unwrap().fail_appends = vec![2];
        let give_up = GcgGiveUpReq {
            duel_id: duel.duel_id,
            verify_code: duel.verify_code,
            uid: 1,
            ..GcgGiveUpReq::default()
        };

        region.call(&multi::GCG_DUEL_GIVE_UP, &give_up).await;
        region
            .until(|db| {
                let Some((_, blob)) = db.rows.values().next() else {
                    return false;
                };
                let stored = RoomBin::decode(&blob[..]).unwrap();
                stored.pending_settles.iter().map(|bin| bin.uid).eq([2])
            })
            .await;
        region.db.lock().unwrap().fail_appends.clear();
        region.restart().await;

        region
            .until(|db| db.settles.len() == 2 && db.rows.is_empty())
            .await;
        let (uid, settle) = region.db().settles[1].clone();
        assert_eq!(uid, 2);
        assert!(settle.is_win);
        assert_eq!(settle.end_reason, EndReason::GiveUp.wire());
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
        assert_eq!(pack_seqs(&after), [3]);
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
            .call(&multi::GCG_DUEL_BACK, &back(2, duel.verify_code ^ 1))
            .await;
        assert_eq!(Retcode(stale.retcode), Retcode::GCG_BACK_DUEL_NO_GAME);
        let rebound = region
            .call(&multi::GCG_DUEL_BACK, &back(2, duel.verify_code))
            .await;
        assert_eq!(rebound.retcode, 0);
        let ask = GcgAskDuelReq {
            duel_id: duel.duel_id,
            verify_code: duel.verify_code,
            uid: 2,
            ..GcgAskDuelReq::default()
        };
        let asked = region.call(&multi::GCG_DUEL_ASK, &ask).await;
        let Some(Ok(Packet::GCGAskDuelRsp(snapshot))) = asked.duel.map(|duel| duel.to_packet())
        else {
            panic!("the ask should carry the board");
        };
        assert_eq!(snapshot.duel.unwrap().server_seq, 3);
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
        // The seed reads the wall clock, which a loaded run can carry past a second boundary.
        let before = fresh_version(region.clock.now()).0;
        let duel = started(&region).await;
        region.operate(&duel, 1, 1, redraw()).await;
        region.operate(&duel, 2, 1, redraw()).await;
        for _ in 0..3 {
            next_push(&mut pushes, 2).await;
        }

        region.gate.add_permits(10);
        region.until(|db| db.saves == 2).await;
        let after = fresh_version(region.clock.now()).0;
        tokio::time::sleep(Duration::from_secs(5)).await;

        assert_eq!(region.db().saves, 2);
        let (version, stored) = region.stored(duel.duel_id).unwrap();
        assert!(
            (before + 2..=after + 2).contains(&version),
            "{version} is not two writes past a seed in {before}..={after}"
        );
        assert_eq!((stored.ops.len(), stored.server_seq), (2, vec![3, 3]));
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
    async fn a_halted_room_appends_its_settles_at_once() {
        let region = Region::new().await;
        let stale = (BlobKind::GcgRoom as u32, 0, 1);
        region
            .db
            .lock()
            .unwrap()
            .rows
            .insert(stale, (50, Vec::new()));
        let duel = started(&region).await;
        assert_eq!(duel.duel_id, 1);
        region.until(|db| db.saves == 1).await;
        let give_up = GcgGiveUpReq {
            duel_id: duel.duel_id,
            verify_code: duel.verify_code,
            uid: 1,
            ..GcgGiveUpReq::default()
        };

        region.call(&multi::GCG_DUEL_GIVE_UP, &give_up).await;

        region.until(|db| db.appends.len() == 2).await;
        assert_eq!(region.db().saves, 1);
    }

    #[tokio::test(start_paused = true)]
    async fn operation_with_a_wrong_verify_code_is_ignored() {
        let region = Region::new().await;
        let mut pushes = region.pushes().await;
        let duel = started(&region).await;
        next_push(&mut pushes, 1).await;
        let forged = CreateGcgDuelRsp { verify_code: duel.verify_code ^ 1, ..duel.clone() };

        region.operate(&forged, 1, 7, redraw()).await;
        region.operate(&duel, 1, 8, redraw()).await;

        let push = next_push(&mut pushes, 1).await;
        assert_eq!(push.answer.map(|answer| answer.op_seq), Some(8));
    }
}
