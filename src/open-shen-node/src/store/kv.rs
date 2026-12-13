//! The store's copy in the region's state bucket, written after each batch of changes.

use std::collections::HashMap;
use std::time::Duration;

use bytes::Bytes;
use open_shen_protobuf::Message;
use open_shen_transport::kv::{BATCH_WRITES, KvEntry, KvError, Revision, StateKv, Tenure};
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

/// Tries per flush before the store is read back; the last try's error ends the term.
const FLUSH_ATTEMPTS: u32 = 3;
const RETRY_PAUSE: Duration = Duration::from_millis(200);

/// Epochs reserved past a re-announced one, so the floor isn't rewritten on every login.
const FLOOR_BLOCK: u64 = 1 << 20;

/// A failed flush: changes numbered up to `saved_upto` are in the bucket, later ones may not be.
#[derive(Debug)]
pub(crate) struct Unsaved {
    pub saved_upto: u64,
    pub error: KvError,
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum LoadError {
    #[error(transparent)]
    Kv(#[from] KvError),
    #[error("meta is unreadable ({0}); serving would restart the epochs, so fix or delete it")]
    CorruptMeta(String),
}

/// Whether a write that failed on try `attempt` gets another, after a pause; never once `Fenced`.
async fn try_again(error: &KvError, attempt: u32) -> bool {
    if matches!(error, KvError::Fenced) || attempt >= FLUSH_ATTEMPTS {
        return false;
    }

    warn!("node state not saved on try {attempt}, trying again: {error}");
    tokio::time::sleep(RETRY_PAUSE * attempt).await;
    true
}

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
    /// Each stored key's value, so a write that would store the same bytes is skipped.
    stored: HashMap<String, Bytes>,
}

impl NodeKv {
    /// Reads the store back, or opens an empty one recovering when the bucket holds none.
    pub(crate) async fn load(
        kv: StateKv,
        tenure: Tenure,
        seed: Seed,
        now: Instant,
        wall_ms: u64,
    ) -> Result<(NodeStore, Self), LoadError> {
        let stored = match kv.get(META).await? {
            Some(entry) => Some(
                NodeMetaBin::decode(&entry.value)
                    .map_err(|error| LoadError::CorruptMeta(error.to_string()))?,
            ),
            None => None,
        };
        let restored = stored.is_some();
        let mut meta = stored.unwrap_or_else(|| NodeMetaBin {
            epoch_base: seed.epoch_base,
            ..NodeMetaBin::default()
        });
        let incarnation = Incarnation::new(meta.incarnation).unwrap_or(seed.incarnation);
        meta.incarnation = incarnation.get();

        // Written first, so its revision tops every write a former owner made.
        let mut state = Self { kv, tenure, meta, stored: HashMap::new() };
        let written = state.write_meta().await?;
        let first = state.revision_floor(written).max(state.meta.epoch_floor);
        let mut store = NodeStore::new(seed.region, incarnation, seed.config, now, first);
        if restored {
            state.restore(&mut store, now, wall_ms).await?;
        }

        Ok((store, state))
    }

    /// Writes every entry changed since the last flush, oldest change first, one batch at a time.
    ///
    /// A failed batch names the newest change still saved before it; the store is read back then.
    pub(crate) async fn flush(
        &mut self,
        store: &mut NodeStore,
        now: Instant,
        wall_ms: u64,
    ) -> Result<(), Unsaved> {
        let mut writes = changed_entries(store, now, wall_ms);
        writes.retain(|(_, key, value)| self.stored.get(key) != value.as_ref());

        let mut newest = None;
        for batch in writes.chunks(BATCH_WRITES) {
            let saved_upto = batch[0].0 - 1;
            let batch: Vec<_> = batch
                .iter()
                .map(|(_, key, value)| (key.clone(), value.clone()))
                .collect();
            let mut attempt = 1;
            let written = loop {
                let error = match self.kv.write_all(&batch, &self.tenure).await {
                    Ok(written) => break written,
                    Err(error) => error,
                };
                if !try_again(&error, attempt).await {
                    return Err(Unsaved { saved_upto, error });
                }
                attempt += 1;
            };

            newest = newest.max(written);
            for (key, value) in batch {
                match value {
                    Some(value) => self.stored.insert(key, value),
                    None => self.stored.remove(&key),
                };
            }
        }
        let Some(newest) = newest else {
            return Ok(());
        };

        let floor = self.revision_floor(newest);
        store.epochs.raise(floor);
        // A re-announced epoch can run the clock past the revisions, so it needs its own floor.
        let next = store.epochs.peek();
        if next > floor && next > self.meta.epoch_floor {
            self.meta.epoch_floor = next.saturating_add(FLOOR_BLOCK);
            let mut attempt = 1;
            while let Err(error) = self.write_meta().await {
                // Nothing goes out: a reply could carry an epoch above what the bucket bounds.
                if !try_again(&error, attempt).await {
                    return Err(Unsaved { saved_upto: 0, error });
                }
                attempt += 1;
            }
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

    async fn restore(
        &mut self,
        store: &mut NodeStore,
        now: Instant,
        wall_ms: u64,
    ) -> Result<(), KvError> {
        let clock = (now, wall_ms);
        let servers = self.scan(SERVERS).await?;
        let servers = servers
            .iter()
            .filter_map(|entry| server_record(entry, &store.region, now));
        store.servers = ServerRegistry::restored(servers);

        let players = self.scan(PLAYERS).await?;
        store.players = Tracked::restored(players.iter().filter_map(|entry| {
            let uid = uid_of(entry, PLAYERS)?;
            Some((uid, player_entry(decoded(entry)?, clock)?))
        }));

        let homes = self.scan(HOMES).await?;
        store.homes = Tracked::restored(homes.iter().filter_map(|entry| {
            let uid = uid_of(entry, HOMES)?;
            Some((uid, home_entry(decoded(entry)?)?))
        }));

        let holds = self.scan(HOLDS).await?;
        store.holds = Tracked::restored(holds.iter().filter_map(|entry| {
            let uid = uid_of(entry, HOLDS)?;
            let hold: NodeHoldBin = decoded(entry)?;
            Some((uid, instant_at(hold.until_ms, clock)))
        }));

        let newest = newest_epoch(store);
        let first = store.epochs.peek().max(newest.saturating_add(1));
        store.epochs = EpochClock::new(first);
        store.mode = Mode::Serving;

        Ok(())
    }

    /// Remembers what each scanned key holds, so the first flush skips what is already there.
    async fn scan(&mut self, prefix: &str) -> Result<Vec<KvEntry>, KvError> {
        let entries = self.kv.scan(prefix).await?;
        for entry in &entries {
            self.stored.insert(entry.key.clone(), entry.value.clone());
        }

        Ok(entries)
    }
}

/// Every entry changed since the last call, by its first change; `None` deletes the key.
fn changed_entries(
    store: &mut NodeStore,
    now: Instant,
    wall_ms: u64,
) -> Vec<(u64, String, Option<Bytes>)> {
    let clock = (now, wall_ms);
    let mut writes = Vec::new();
    for ((kind, id), change) in store.servers.take_changed() {
        let record = store.servers.get(kind, id);
        let key = format!("{SERVERS}{}.{}", kind as u8, id.get());
        writes.push((
            change,
            key,
            record.map(|record| encode(&server_bin(record))),
        ));
    }

    for (uid, change) in store.players.take_changed() {
        let entry = store.players.get(&uid);
        let value = entry.map(|entry| encode(&player_bin(entry, clock)));
        writes.push((change, format!("{PLAYERS}{}", uid.0), value));
    }

    for (uid, change) in store.homes.take_changed() {
        let home = store.homes.get(&uid).map(|home| NodeHomeBin {
            game: home.game.get(),
            epoch: home.epoch.get(),
            ..NodeHomeBin::default()
        });
        writes.push((
            change,
            format!("{HOMES}{}", uid.0),
            home.as_ref().map(encode),
        ));
    }

    for (uid, change) in store.holds.take_changed() {
        let hold = store.holds.get(&uid).map(|until| NodeHoldBin {
            until_ms: wall_at(*until, clock),
            ..NodeHoldBin::default()
        });
        writes.push((
            change,
            format!("{HOLDS}{}", uid.0),
            hold.as_ref().map(encode),
        ));
    }

    writes.sort_unstable_by_key(|(change, _, _)| *change);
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

/// `now` and the wall clock in unix ms, read together.
type Clock = (Instant, u64);

fn wall_at(at: Instant, (now, wall_ms): Clock) -> u64 {
    let millis = |duration: Duration| u64::try_from(duration.as_millis()).unwrap_or(u64::MAX);
    match at.checked_duration_since(now) {
        Some(ahead) => wall_ms.saturating_add(millis(ahead)),
        None => wall_ms.saturating_sub(millis(now - at)),
    }
}

fn instant_at(wall: u64, (now, wall_ms): Clock) -> Instant {
    match wall.checked_sub(wall_ms) {
        Some(ahead) => now + Duration::from_millis(ahead),
        None => {
            let ago = Duration::from_millis(wall_ms - wall);
            now.checked_sub(ago).unwrap_or(now)
        }
    }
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

/// A server read back counts as just heard: its heartbeats got no answer while no node served.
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

fn player_bin(entry: &PlayerEntry, clock: Clock) -> NodePlayerBin {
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
        pending_until_ms: pending.map_or(0, |pending| wall_at(pending.deadline, clock)),
        previous: pending
            .and_then(|pending| pending.previous.as_deref())
            .map(previous_bin),
        ..NodePlayerBin::default()
    }
}

fn player_entry(bin: NodePlayerBin, clock: Clock) -> Option<PlayerEntry> {
    let previous = bin.previous.and_then(previous_entry).map(Box::new);
    let pending = bin.pending.then(|| PendingLogin {
        deadline: instant_at(bin.pending_until_ms, clock),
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

    const WALL: u64 = 1_700_000_000_000;

    async fn load(kv: &StateKv, now: Instant) -> (NodeStore, NodeKv) {
        load_at(kv, now, WALL).await
    }

    async fn load_at(kv: &StateKv, now: Instant, wall_ms: u64) -> (NodeStore, NodeKv) {
        NodeKv::load(kv.clone(), Tenure::LOCAL, seed(), now, wall_ms)
            .await
            .unwrap()
    }

    /// The bucket's newest revision, read by writing a probe key.
    async fn newest(kv: &StateKv) -> u64 {
        let probe = kv.put("probe", Bytes::new(), &Tenure::LOCAL).await;

        probe.unwrap().get()
    }

    #[tokio::test(start_paused = true)]
    async fn an_empty_bucket_opens_a_recovering_store_under_the_seed_incarnation() {
        let kv = bucket(&InProcessBus::new()).await;
        let now = Instant::now();
        let seed = seed();
        let incarnation = seed.incarnation;

        let loaded = NodeKv::load(kv, Tenure::LOCAL, seed, now, WALL).await;
        let (store, _) = loaded.unwrap();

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
        state.flush(&mut store, start, WALL).await.unwrap();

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
        state.flush(&mut store, now, WALL).await.unwrap();
        let offline = StatusUpdate { uid: Uid(7), state: ReportedState::Offline, epoch };
        store.player_status(game, &[offline]);
        state.flush(&mut store, now, WALL).await.unwrap();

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
        state.flush(&mut store, now, WALL).await.unwrap();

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
        state.flush(&mut store, now, WALL).await.unwrap();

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
        let loaded = NodeKv::load(kv.clone(), tenure, seed(), now, WALL).await;
        let (mut store, mut state) = loaded.unwrap();
        leases.release(first).await.unwrap();
        let mut second = leases.acquire("lease.node.0", "b").await.unwrap().unwrap();
        let newer = kv.take_over(&leases, &mut second).await.unwrap();
        let (_, _) = NodeKv::load(kv.clone(), newer, seed(), now, WALL)
            .await
            .unwrap();

        add_game(&mut store, 1, now);
        let late = state.flush(&mut store, now, WALL).await;

        assert!(
            matches!(late, Err(Unsaved { error: KvError::Fenced, .. })),
            "{late:?}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_flush_writes_nothing_for_changes_that_left_every_value_as_it_was() {
        let kv = bucket(&InProcessBus::new()).await;
        let now = Instant::now();
        let (mut store, mut state) = load(&kv, now).await;
        store.mode = Mode::Serving;
        add_game(&mut store, 1, now);
        let (game, epoch) = log_in(&mut store, 7, now);
        store.set_nickname(game, Uid(7), "Amber");
        state.flush(&mut store, now, WALL).await.unwrap();
        let before = newest(&kv).await;

        let stale = LoginEpoch::new(epoch.get() + 1).unwrap();
        let refused = store.login_commit(game, Uid(7), stale);
        let update = StatusUpdate {
            uid: Uid(7),
            state: ReportedState::Online,
            epoch: stale,
        };
        store.player_status(game, &[update]);
        store.set_nickname(game, Uid(7), "Amber");
        let again = store.login_commit(game, Uid(7), epoch);
        state.flush(&mut store, now, WALL).await.unwrap();

        assert!(refused.is_err());
        assert_eq!(again, Ok(()));
        assert_eq!(newest(&kv).await, before + 1);
    }

    /// Its last heartbeat to the old owner can be most of a ttl old by the time a standby serves.
    #[tokio::test(start_paused = true)]
    async fn a_server_read_back_gets_a_full_ttl_from_the_takeover() {
        let kv = bucket(&InProcessBus::new()).await;
        let start = Instant::now();
        let (mut store, mut state) = load(&kv, start).await;
        store.mode = Mode::Serving;
        add_game(&mut store, 1, start);
        state.flush(&mut store, start, WALL).await.unwrap();

        let later = start + Duration::from_secs(60);
        let (mut again, _) = load_at(&kv, later, WALL + 60_000).await;

        assert!(again.expire(later + SERVER_TTL).is_empty());
        let down = again.expire(later + SERVER_TTL + Duration::from_secs(1));
        assert_eq!(down.len(), 1, "{down:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_heartbeat_with_no_status_change_writes_nothing() {
        let kv = bucket(&InProcessBus::new()).await;
        let start = Instant::now();
        let (mut store, mut state) = load(&kv, start).await;
        store.mode = Mode::Serving;
        let game = add_game(&mut store, 1, start);
        state.flush(&mut store, start, WALL).await.unwrap();
        let before = newest(&kv).await;

        let late = start + Duration::from_secs(10);
        store.heartbeat(&sender(&game), Load::default(), ServerState::Live, late);
        state.flush(&mut store, late, WALL + 10_000).await.unwrap();

        assert_eq!(newest(&kv).await, before + 1);
    }

    #[tokio::test(start_paused = true)]
    async fn pending_logins_and_holds_keep_their_wall_clock_deadlines_across_a_reload() {
        let kv = bucket(&InProcessBus::new()).await;
        let start = Instant::now();
        let (mut store, mut state) = load(&kv, start).await;
        store.mode = Mode::Serving;
        add_game(&mut store, 1, start);
        store
            .login_begin(GATE, 4, Uid(8), LoginIntent::Fresh, start)
            .unwrap();
        store.hold(Uid(9), Duration::from_secs(30), start).unwrap();
        state.flush(&mut store, start, WALL).await.unwrap();

        let later = start + Duration::from_secs(1);
        let (mut again, _) = load_at(&kv, later, WALL + 20_000).await;

        let pending = again.locate(Uid(8)).unwrap().pending.as_ref().unwrap();
        assert_eq!(pending.deadline, later + Duration::from_secs(40));
        let at = |secs| later + Duration::from_secs(secs);
        let held = again.login_begin(GATE, 5, Uid(9), LoginIntent::Fresh, at(9));
        assert_eq!(held, Err(LoginRefusal::Held));
        let free = again.login_begin(GATE, 5, Uid(9), LoginIntent::Fresh, at(11));
        assert!(free.is_ok(), "{free:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_bucket_whose_meta_is_unreadable_refuses_to_load() {
        let kv = bucket(&InProcessBus::new()).await;
        let garbage = Bytes::from_static(&[0xff, 0xff, 0xff]);
        kv.put(META, garbage, &Tenure::LOCAL).await.unwrap();

        let loaded = NodeKv::load(kv, Tenure::LOCAL, seed(), Instant::now(), WALL).await;

        assert!(matches!(loaded, Err(LoadError::CorruptMeta(_))));
    }

    #[tokio::test(start_paused = true)]
    async fn a_failed_write_is_tried_again_before_the_flush_gives_up() {
        let timed_out = KvError::TimedOut(Duration::from_secs(5));
        let mut tries = Vec::new();
        for attempt in 1..=FLUSH_ATTEMPTS {
            tries.push(try_again(&timed_out, attempt).await);
        }

        assert_eq!(tries, [true, true, false]);
        assert!(!try_again(&KvError::Fenced, 1).await);
    }

    /// Written in this order, a failed batch never leaves a message saved after a later one.
    #[tokio::test(start_paused = true)]
    async fn changes_are_written_in_the_order_they_were_first_made() {
        let now = Instant::now();
        let mut store = serving(now);
        let game = add_game(&mut store, 1, now);
        log_in(&mut store, 7, now);
        store.hold(Uid(9), Duration::from_secs(30), now).unwrap();
        log_in(&mut store, 5, now);
        let draining = ServerState::Draining;
        store.heartbeat(&sender(&game), Load::default(), draining, now);

        let writes = changed_entries(&mut store, now, WALL);

        let keys: Vec<&str> = writes.iter().map(|(_, key, _)| key.as_str()).collect();
        assert_eq!(keys, ["server.5.1", "online.7", "hold.9", "online.5"]);
        assert!(writes.windows(2).all(|pair| pair[0].0 < pair[1].0));
    }
}
