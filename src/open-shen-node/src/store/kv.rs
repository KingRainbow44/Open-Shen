//! The store's copy in the region's state bucket, written through after every change.

use std::time::Duration;

use bytes::Bytes;
use futures_util::{StreamExt, TryStreamExt, stream};
use open_shen_protobuf::Message;
use open_shen_transport::kv::{KvEntry, KvError, Revision, StateKv, Tenure};
use open_shen_transport::proto::{
    NodeHoldBin, NodeHomeBin, NodeMetaBin, NodePlayerBin, NodePlayerState, NodePreviousBin,
    NodeServerBin,
};
use open_shen_transport::{
    Identity, Incarnation, Load, Region, Scope, ServerId, ServerState, ServiceKind,
};
use open_shen_types::Uid;
use tokio::time::Instant;
use tracing::warn;

use crate::store::epoch::{EpochClock, HomeEpoch, LoginEpoch};
use crate::store::homes::HomeEntry;
use crate::store::online::{PendingLogin, PlayerEntry, PlayerState};
use crate::store::registry::{ServerRecord, ServerRegistry};
use crate::store::tracked::Tracked;
use crate::store::{Mode, NodeStore, StoreConfig};

const META: &str = "meta";
const SERVERS: &str = "server.";
const PLAYERS: &str = "online.";
const HOMES: &str = "home.";
const HOLDS: &str = "hold.";

/// Writes in flight at once, so a game going down doesn't drop its players one round trip each.
const FLUSH_FAN_OUT: usize = 32;

/// Epochs reserved past a re-announced one, so the floor isn't rewritten on every login.
const FLOOR_BLOCK: u64 = 1 << 20;

/// What a store opened on an empty bucket starts from.
pub(crate) struct Seed {
    pub region: Region,
    pub incarnation: Incarnation,
    pub config: StoreConfig,
    /// Kept for the bucket's life, so new epochs stay above the wall-clock ones games hold.
    pub epoch_base: u64,
}

/// The state bucket, and this owner's right to write to it.
pub(crate) struct NodeKv {
    kv: StateKv,
    tenure: Tenure,
    meta: NodeMetaBin,
}

impl NodeKv {
    /// Reads the store back, or opens an empty one recovering when the bucket holds none.
    pub(crate) async fn load(
        kv: StateKv,
        tenure: Tenure,
        seed: Seed,
        now: Instant,
    ) -> Result<(NodeStore, Self), KvError> {
        let stored = kv.get(META).await?;
        let stored = stored.and_then(|entry| decoded::<NodeMetaBin>(&entry));
        let restored = stored.is_some();
        let mut meta = stored.unwrap_or_else(|| NodeMetaBin {
            epoch_base: seed.epoch_base,
            ..NodeMetaBin::default()
        });
        let incarnation = Incarnation::new(meta.incarnation).unwrap_or(seed.incarnation);
        meta.incarnation = incarnation.get();

        // Written first, so its revision tops every write a former owner made.
        let state = Self { kv, tenure, meta };
        let written = state.write_meta().await?;
        let first = state.revision_floor(written).max(state.meta.epoch_floor);
        let mut store = NodeStore::new(seed.region, incarnation, seed.config, now, first);
        if restored {
            state.restore(&mut store, now).await?;
        }

        Ok((store, state))
    }

    /// Writes every entry changed since the last flush.
    ///
    /// Fails with `Fenced` once another owner took over, and may leave the bucket half written.
    pub(crate) async fn flush(
        &mut self,
        store: &mut NodeStore,
        now: Instant,
    ) -> Result<(), KvError> {
        let writes = changed_entries(store, now);
        if writes.is_empty() {
            return Ok(());
        }

        let (kv, tenure) = (&self.kv, &self.tenure);
        let newest = stream::iter(writes)
            .map(|(key, value)| async move {
                match value {
                    Some(value) => kv.put(&key, value, tenure).await,
                    None => kv.delete(&key, None, tenure).await,
                }
            })
            .buffer_unordered(FLUSH_FAN_OUT)
            .try_fold(None, |newest, revision| async move {
                Ok(newest.max(Some(revision)))
            })
            .await?
            .expect("a flush with writes has a newest revision");

        let floor = self.revision_floor(newest);
        store.epochs.raise(floor);
        // A re-announced epoch can run the clock past the revisions, so it needs its own floor.
        let next = store.epochs.peek();
        if next > floor && next > self.meta.epoch_floor {
            self.meta.epoch_floor = next.saturating_add(FLOOR_BLOCK);
            self.write_meta().await?;
        }

        Ok(())
    }

    async fn write_meta(&self) -> Result<Revision, KvError> {
        let meta = encode(&self.meta);
        self.kv.put(META, meta, &self.tenure).await
    }

    /// Above every epoch handed out before `revision` was written.
    fn revision_floor(&self, revision: Revision) -> u64 {
        self.meta
            .epoch_base
            .saturating_add(revision.get())
            .saturating_add(1)
    }

    async fn restore(&self, store: &mut NodeStore, now: Instant) -> Result<(), KvError> {
        let servers = self.kv.scan(SERVERS).await?;
        let servers = servers
            .iter()
            .filter_map(|entry| server_record(entry, &store.region, now));
        store.servers = ServerRegistry::restored(servers);

        let players = self.kv.scan(PLAYERS).await?;
        store.players = Tracked::restored(players.iter().filter_map(|entry| {
            let uid = uid_of(entry, PLAYERS)?;
            Some((uid, player_entry(decoded(entry)?, now)?))
        }));

        let homes = self.kv.scan(HOMES).await?;
        store.homes = Tracked::restored(homes.iter().filter_map(|entry| {
            let uid = uid_of(entry, HOMES)?;
            Some((uid, home_entry(decoded(entry)?)?))
        }));

        let holds = self.kv.scan(HOLDS).await?;
        store.holds = Tracked::restored(holds.iter().filter_map(|entry| {
            let uid = uid_of(entry, HOLDS)?;
            let hold: NodeHoldBin = decoded(entry)?;
            Some((uid, now + Duration::from_millis(hold.left_ms)))
        }));

        let newest = newest_epoch(store);
        let first = store.epochs.peek().max(newest.saturating_add(1));
        store.epochs = EpochClock::new(first);
        store.mode = Mode::Serving;

        Ok(())
    }
}

/// The key and value of every entry changed since the last call; `None` deletes the key.
fn changed_entries(store: &mut NodeStore, now: Instant) -> Vec<(String, Option<Bytes>)> {
    let mut writes = Vec::new();
    for (kind, id) in store.servers.take_changed() {
        let record = store.servers.get(kind, id);
        let key = format!("{SERVERS}{}.{}", kind as u8, id.get());
        writes.push((key, record.map(|record| encode(&server_bin(record)))));
    }

    for uid in store.players.take_changed() {
        let entry = store.players.get(&uid);
        let value = entry.map(|entry| encode(&player_bin(entry, now)));
        writes.push((format!("{PLAYERS}{}", uid.0), value));
    }

    for uid in store.homes.take_changed() {
        let home = store.homes.get(&uid).map(|home| NodeHomeBin {
            game: home.game.get(),
            epoch: home.epoch.get(),
            ..NodeHomeBin::default()
        });
        writes.push((format!("{HOMES}{}", uid.0), home.as_ref().map(encode)));
    }

    for uid in store.holds.take_changed() {
        let hold = store.holds.get(&uid).map(|until| NodeHoldBin {
            left_ms: millis_left(*until, now),
            ..NodeHoldBin::default()
        });
        writes.push((format!("{HOLDS}{}", uid.0), hold.as_ref().map(encode)));
    }

    writes
}

fn newest_epoch(store: &NodeStore) -> u64 {
    let players = store.players.values().flat_map(|entry| {
        let previous = entry.pending.as_ref().and_then(|p| p.previous.as_deref());
        [Some(entry), previous].into_iter().flatten()
    });
    let logins = players.map(|entry| entry.epoch.get());
    let homes = store.homes.values().map(|home| home.epoch.get());

    logins.chain(homes).max().unwrap_or(0)
}

fn encode(message: &impl Message) -> Bytes {
    Bytes::from(message.encode_to_vec())
}

/// Skips an entry nobody can read, rather than leave the region without a node.
fn decoded<M: Message>(entry: &KvEntry) -> Option<M> {
    match M::decode(&entry.value) {
        Ok(message) => Some(message),
        Err(error) => {
            warn!("node state {} skipped: {error}", entry.key);
            None
        }
    }
}

fn uid_of(entry: &KvEntry, prefix: &str) -> Option<Uid> {
    let uid = entry.key.strip_prefix(prefix)?.parse().ok();
    if uid.is_none() {
        warn!("node state {} skipped: not a uid", entry.key);
    }

    uid.map(Uid)
}

fn millis_left(until: Instant, now: Instant) -> u64 {
    let left = until.saturating_duration_since(now).as_millis();

    u64::try_from(left).unwrap_or(u64::MAX)
}

fn server_bin(record: &ServerRecord) -> NodeServerBin {
    NodeServerBin {
        incarnation: record.identity.incarnation.get(),
        endpoints: record.endpoints.clone(),
        commands: record.commands.clone(),
        status: record.state.status(),
        load: record.load.current,
        max_load: record.load.max,
        ..NodeServerBin::default()
    }
}

/// A server read back as just heard from, so one that died with the old owner expires a ttl on.
fn server_record(entry: &KvEntry, region: &Region, now: Instant) -> Option<ServerRecord> {
    let parsed = entry
        .key
        .strip_prefix(SERVERS)
        .and_then(|rest| rest.split_once('.'))
        .and_then(|(kind, id)| {
            let kind = ServiceKind::from_u8(kind.parse().ok()?)?;
            Some((kind, ServerId::new(id.parse().ok()?)?))
        });
    let Some((kind, id)) = parsed else {
        warn!("node state {} skipped: not a server", entry.key);
        return None;
    };

    let server: NodeServerBin = decoded(entry)?;
    let scope = match kind.is_global() {
        true => Scope::Global,
        false => Scope::Region(region.clone()),
    };
    let incarnation = Incarnation::new(server.incarnation)?;

    Some(ServerRecord {
        identity: Identity { scope, kind, id, incarnation },
        endpoints: server.endpoints,
        commands: server.commands,
        load: Load { current: server.load, max: server.max_load },
        optimistic: 0,
        state: ServerState::from_status(server.status),
        last_seen: now,
        forgiven: Duration::ZERO,
    })
}

fn player_bin(entry: &PlayerEntry, now: Instant) -> NodePlayerBin {
    let (gate, session) = entry
        .gate
        .map_or((0, 0), |(gate, session)| (gate.get(), session));
    let pending = entry.pending.as_ref();

    NodePlayerBin {
        state: state_bin(entry.state),
        epoch: entry.epoch.get(),
        game: entry.game.get(),
        gate,
        session,
        nickname: entry.nickname.clone(),
        pending: pending.is_some(),
        pending_left_ms: pending.map_or(0, |pending| millis_left(pending.deadline, now)),
        previous: pending
            .and_then(|pending| pending.previous.as_deref())
            .map(previous_bin),
        ..NodePlayerBin::default()
    }
}

/// A pending login's deadline restarts from `now` with what was left of it.
fn player_entry(bin: NodePlayerBin, now: Instant) -> Option<PlayerEntry> {
    let previous = bin.previous.and_then(previous_entry).map(Box::new);
    let pending = bin.pending.then(|| PendingLogin {
        deadline: now + Duration::from_millis(bin.pending_left_ms),
        previous,
    });

    Some(PlayerEntry {
        state: player_state(bin.state)?,
        epoch: LoginEpoch::new(bin.epoch)?,
        game: ServerId::new(bin.game)?,
        gate: ServerId::new(bin.gate).map(|gate| (gate, bin.session)),
        pending,
        nickname: bin.nickname,
    })
}

fn previous_bin(entry: &PlayerEntry) -> NodePreviousBin {
    let (gate, session) = entry
        .gate
        .map_or((0, 0), |(gate, session)| (gate.get(), session));

    NodePreviousBin {
        state: state_bin(entry.state),
        epoch: entry.epoch.get(),
        game: entry.game.get(),
        gate,
        session,
        nickname: entry.nickname.clone(),
        ..NodePreviousBin::default()
    }
}

fn previous_entry(bin: NodePreviousBin) -> Option<PlayerEntry> {
    Some(PlayerEntry {
        state: player_state(bin.state)?,
        epoch: LoginEpoch::new(bin.epoch)?,
        game: ServerId::new(bin.game)?,
        gate: ServerId::new(bin.gate).map(|gate| (gate, bin.session)),
        pending: None,
        nickname: bin.nickname,
    })
}

fn home_entry(bin: NodeHomeBin) -> Option<HomeEntry> {
    Some(HomeEntry {
        game: ServerId::new(bin.game)?,
        epoch: HomeEpoch::new(bin.epoch)?,
    })
}

fn state_bin(state: PlayerState) -> NodePlayerState {
    match state {
        PlayerState::Pending => NodePlayerState::PENDING,
        PlayerState::Online => NodePlayerState::ONLINE,
        PlayerState::SaveWait => NodePlayerState::SAVE_WAIT,
    }
}

fn player_state(state: NodePlayerState) -> Option<PlayerState> {
    match state {
        NodePlayerState::PENDING => Some(PlayerState::Pending),
        NodePlayerState::ONLINE => Some(PlayerState::Online),
        NodePlayerState::SAVE_WAIT => Some(PlayerState::SaveWait),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use open_shen_transport::kv::Kv;
    use open_shen_transport::{
        Broker, Identity, InProcessBus, Load, Scope, ServerState, ServiceKind,
    };
    use open_shen_types::Uid;

    use super::*;
    use crate::store::Mode;
    use crate::store::epoch::LoginEpoch;
    use crate::store::homes::HomeClaim;
    use crate::store::online::{
        LoginIntent, LoginRefusal, PlayerState, ReportedState, StatusUpdate,
    };
    use crate::store::testing::*;
    use crate::store::{AnnouncedPlayer, ReannounceOutcome};

    const BASE: u64 = 1_000_000;

    fn broker(bus: &InProcessBus) -> Broker {
        let scope = Scope::Region(region());
        let identity = Identity::new(scope, ServiceKind::Node, sid(1)).unwrap();
        let config = toml::from_str("kind = \"in_process\"").unwrap();

        Broker::in_process(bus, identity, &config)
    }

    async fn bucket(bus: &InProcessBus) -> StateKv {
        StateKv::open(&broker(bus), "dev_node").await.unwrap()
    }

    fn seed() -> Seed {
        Seed {
            region: region(),
            incarnation: Incarnation::random(),
            config: config(),
            epoch_base: BASE,
        }
    }

    async fn load(kv: &StateKv, now: Instant) -> (NodeStore, NodeKv) {
        NodeKv::load(kv.clone(), Tenure::LOCAL, seed(), now)
            .await
            .unwrap()
    }

    #[tokio::test(start_paused = true)]
    async fn an_empty_bucket_opens_a_recovering_store_under_the_seed_incarnation() {
        let kv = bucket(&InProcessBus::new()).await;
        let now = Instant::now();
        let seed = seed();
        let incarnation = seed.incarnation;

        let (store, _) = NodeKv::load(kv, Tenure::LOCAL, seed, now).await.unwrap();

        assert!(matches!(store.mode(), Mode::Recovering { .. }));
        assert_eq!(store.incarnation(), incarnation);
        assert_eq!(store.players.len(), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn a_reloaded_store_keeps_every_server_player_home_and_hold() {
        let kv = bucket(&InProcessBus::new()).await;
        let start = Instant::now();
        let (mut store, mut state) = load(&kv, start).await;
        store.mode = Mode::Serving;
        let game = add_game(&mut store, 1, start);
        let (_, online) = log_in(&mut store, 7, start);
        let pending = store
            .login_begin(GATE, 4, Uid(8), LoginIntent::Fresh, start)
            .unwrap();
        let HomeClaim::Granted(home) = store.home_claim(sid(1), Uid(7)) else {
            panic!("the first claim is granted");
        };
        store.hold(Uid(9), Duration::from_secs(30), start).unwrap();
        let draining = (Load { current: 3, max: 10 }, ServerState::Draining);
        store.heartbeat(&sender(&game), draining.0, draining.1, start);
        state.flush(&mut store, start).await.unwrap();

        let later = start + Duration::from_secs(10);
        let (mut again, _) = load(&kv, later).await;

        assert_eq!(again.mode(), Mode::Serving);
        assert_eq!(again.incarnation(), store.incarnation());
        let record = again.servers.get(ServiceKind::Game, sid(1)).unwrap();
        assert_eq!(record.identity.incarnation, game.incarnation);
        assert_eq!(record.state, ServerState::Draining);
        let entry = again.locate(Uid(7)).unwrap();
        let seen = (entry.state, entry.game, entry.epoch, entry.gate);
        assert_eq!(seen, (PlayerState::Online, sid(1), online, Some((GATE, 7))));
        let entry = again.locate(Uid(8)).unwrap();
        assert_eq!(
            (entry.state, entry.epoch),
            (PlayerState::Pending, pending.epoch)
        );
        let deadline = entry.pending.as_ref().unwrap().deadline;
        assert_eq!(deadline, later + PENDING_TTL);
        assert_eq!(again.homes.get(&Uid(7)).map(|home| home.epoch), Some(home));
        let held = again.login_begin(GATE, 5, Uid(9), LoginIntent::Fresh, later);
        assert_eq!(held, Err(LoginRefusal::Held));
    }

    #[tokio::test(start_paused = true)]
    async fn a_dropped_entry_stays_dropped_after_a_reload() {
        let kv = bucket(&InProcessBus::new()).await;
        let now = Instant::now();
        let (mut store, mut state) = load(&kv, now).await;
        store.mode = Mode::Serving;
        add_game(&mut store, 1, now);
        let (game, epoch) = log_in(&mut store, 7, now);
        state.flush(&mut store, now).await.unwrap();
        let offline = StatusUpdate { uid: Uid(7), state: ReportedState::Offline, epoch };
        store.player_status(game, &[offline]);
        state.flush(&mut store, now).await.unwrap();

        let (again, _) = load(&kv, now).await;

        assert!(again.locate(Uid(7)).is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn epochs_after_a_reload_stay_above_every_epoch_issued_before_it() {
        let kv = bucket(&InProcessBus::new()).await;
        let now = Instant::now();
        let (mut store, mut state) = load(&kv, now).await;
        store.mode = Mode::Serving;
        add_game(&mut store, 1, now);
        let (game, first) = log_in(&mut store, 7, now);
        let HomeClaim::Granted(home) = store.home_claim(sid(1), Uid(8)) else {
            panic!("the first claim is granted");
        };
        store.home_release(sid(1), Uid(8), home);
        let offline = StatusUpdate {
            uid: Uid(7),
            state: ReportedState::Offline,
            epoch: first,
        };
        store.player_status(game, &[offline]);
        state.flush(&mut store, now).await.unwrap();

        let (mut again, _) = load(&kv, now).await;
        let (_, second) = log_in(&mut again, 7, now);

        assert!(first.get() > BASE);
        assert!(second > first, "{second:?} after {first:?}");
        assert!(second.get() > home.get());
    }

    #[tokio::test(start_paused = true)]
    async fn an_epoch_re_announced_past_the_revisions_still_bounds_the_next_owner() {
        let kv = bucket(&InProcessBus::new()).await;
        let now = Instant::now();
        let (mut store, mut state) = load(&kv, now).await;
        let game = add_game(&mut store, 1, now);
        let ahead = LoginEpoch::new(BASE + 1_000_000).unwrap();
        let player = AnnouncedPlayer {
            uid: Uid(7),
            state: ReportedState::Online,
            epoch: ahead,
            gate: None,
        };
        let outcome = store.reannounce(&sender(&game), &[player], &[]);
        store.mode = Mode::Serving;
        let (_, issued) = log_in(&mut store, 8, now);
        let offline = |uid, epoch| StatusUpdate {
            uid: Uid(uid),
            state: ReportedState::Offline,
            epoch,
        };
        store.player_status(sid(1), &[offline(7, ahead), offline(8, issued)]);
        state.flush(&mut store, now).await.unwrap();

        let (mut again, _) = load(&kv, now).await;
        let (_, next) = log_in(&mut again, 8, now);

        assert_eq!(outcome, ReannounceOutcome::default());
        assert!(issued > ahead);
        assert!(next > issued, "{next:?} after {issued:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_store_whose_lease_moved_to_another_owner_cannot_flush() {
        let bus = InProcessBus::new();
        let kv = bucket(&bus).await;
        let leases = Kv::open(
            &broker(&bus),
            "dev_node_leases",
            Some(Duration::from_secs(6)),
        )
        .await
        .unwrap();
        let now = Instant::now();
        let mut first = leases.acquire("lease.node.0", "a").await.unwrap().unwrap();
        let tenure = kv.take_over(&leases, &mut first).await.unwrap();
        let (mut store, mut state) = NodeKv::load(kv.clone(), tenure, seed(), now).await.unwrap();
        leases.release(first).await.unwrap();
        let mut second = leases.acquire("lease.node.0", "b").await.unwrap().unwrap();
        let newer = kv.take_over(&leases, &mut second).await.unwrap();
        let (_, _) = NodeKv::load(kv.clone(), newer, seed(), now).await.unwrap();

        add_game(&mut store, 1, now);
        let late = state.flush(&mut store, now).await;

        assert!(matches!(late, Err(KvError::Fenced)), "{late:?}");
    }
}
