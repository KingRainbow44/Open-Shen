//! The store's copy in the region's state bucket, one owned partition at a time.

use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

use bytes::Bytes;
use futures_util::{FutureExt, StreamExt};
use open_shen_protobuf::Message;
use open_shen_transport::kv::{BATCH_WRITES, Kv, KvEntry, KvError, Revision, StateKv, Tenure};
use open_shen_transport::multi::{Partition, PartitionMap};
use open_shen_transport::proto::{
    LeaseBin, NodeHoldBin, NodeHomeBin, NodeMetaBin, NodePlayerBin, NodePlayerState,
    NodePreviousBin, NodeServerBin,
};
use open_shen_transport::{
    Identity, Incarnation, Load, Region, Scope, ServerId, ServerState, ServiceKind,
};
use open_shen_types::Uid;
use tokio::time::Instant;
use tracing::{debug, warn};

use crate::store::epoch::{EpochClock, HomeEpoch, LoginEpoch};
use crate::store::homes::HomeEntry;
use crate::store::online::{PendingLogin, PlayerEntry, PlayerState};
use crate::store::registry::{ServerRecord, ServerRegistry};
use crate::store::{Mode, NodeStore, StoreChange, StoreConfig};

const META: &str = "meta";
const SERVERS: &str = "server.";
const PLAYERS: &str = "online.";
const HOMES: &str = "home.";
const HOLDS: &str = "hold.";

/// Tries per write before the partition is read back.
const FLUSH_ATTEMPTS: u32 = 3;
const RETRY_PAUSE: Duration = Duration::from_millis(200);
/// Partitions writing alone at once after a fenced batch.
const WRITE_FAN_OUT: usize = 8;
/// All of them, after the grouped tries; a partition past its lease deadline answers nothing.
const FALLBACK_BUDGET: Duration = Duration::from_secs(2);

/// The lease a node from before uid partitions holds while it serves every uid.
const LEGACY_LEASE: &str = "lease.node.0";
/// Starts `LEGACY_LEASE`'s owner while partition 0's owner holds it; an old node's is numeric.
const GUARD_OWNER: &str = "uid-";

/// Epochs reserved past a re-announced one, so the floor isn't rewritten on every login.
const FLOOR_BLOCK: u64 = 1 << 20;

/// A change number, a key and its value, `None` deleting the key.
pub(crate) type Write = (u64, String, Option<Bytes>);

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
    #[error(
        "the bucket was written for {partitions} partitions in {buckets} buckets; set the same \
         [node] partitions and buckets on every node, or stop them all and empty the buckets"
    )]
    Layout { partitions: u32, buckets: u32 },
    #[error(
        "a node from before uid partitions holds {LEGACY_LEASE} and serves every uid; stop every \
         old node before starting this one"
    )]
    LegacyNode,
    #[error("partition 0's owner has not stored the partition and bucket counts in meta yet")]
    NoLayout,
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

/// `p<k>.`, which starts every key of partition k, so a takeover scans only its own.
fn partition_prefix(partition: Partition) -> String {
    format!("p{}.", partition.0)
}

fn server_key(kind: ServiceKind, id: ServerId) -> String {
    format!("{SERVERS}{}.{}", kind as u8, id.get())
}

/// The kind and id a `server.<kind>.<id>` key names.
fn server_of(key: &str) -> Option<(ServiceKind, ServerId)> {
    let (kind, id) = key.strip_prefix(SERVERS)?.split_once('.')?;
    let kind = ServiceKind::from_u8(kind.parse().ok()?)?;

    Some((kind, ServerId::new(id.parse().ok()?)?))
}

/// A store holding the region's server records, each heard a third of a ttl ago, and no partition.
///
/// `incarnation` is what servers are told the node is if partition 0 finds no `meta`.
pub(crate) async fn open_store(
    kv: &StateKv,
    region: &Region,
    incarnation: Incarnation,
    config: StoreConfig,
    now: Instant,
) -> Result<NodeStore, KvError> {
    let servers = kv.scan(SERVERS).await?;
    let mut store = NodeStore::new(region.clone(), incarnation, config, now, 1);
    store.mode = Mode::Serving;
    let heard = heard_before(now, config.server_ttl);
    let records = servers
        .iter()
        .filter_map(|entry| server_record(entry, &store.region, heard));
    store.servers = ServerRegistry::restored(records);

    Ok(store)
}

/// One server's stored record, for a copy that missed its registration.
pub(crate) async fn stored_server(
    kv: &StateKv,
    region: &Region,
    kind: ServiceKind,
    id: ServerId,
    now: Instant,
) -> Result<Option<ServerRecord>, KvError> {
    let entry = kv.get(&server_key(kind, id)).await?;

    Ok(entry.and_then(|entry| server_record(&entry, region, now)))
}

async fn read_meta(kv: &StateKv, key: &str) -> Result<Option<NodeMetaBin>, LoadError> {
    let Some(entry) = kv.get(key).await? else {
        return Ok(None);
    };
    let meta = NodeMetaBin::decode(&entry.value);

    meta.map(Some)
        .map_err(|error| LoadError::CorruptMeta(error.to_string()))
}

/// Refuses a bucket laid out for other counts, and a region an older node still serves.
///
/// That node, from before uid partitions, holds `LEGACY_LEASE`.
pub(crate) async fn check_layout(
    kv: &StateKv,
    leases: Option<&Kv>,
    map: PartitionMap,
    buckets: u16,
) -> Result<(), LoadError> {
    if let Some(leases) = leases
        && let Some(lease) = leases.get(LEGACY_LEASE).await?
        && !is_guard(&lease.value)
    {
        return Err(LoadError::LegacyNode);
    }

    match read_meta(kv, META).await? {
        Some(meta) if meta.partitions != 0 => check_meta(&meta, map, buckets),
        _ => Ok(()),
    }
}

/// Keeps `LEGACY_LEASE` taken for `owner` until aborted, so a late old node stands by.
pub(crate) async fn guard_legacy_lease(leases: Kv, owner: String, every: Duration) {
    let guard = LeaseBin {
        owner: format!("{GUARD_OWNER}{owner}"),
        ..LeaseBin::default()
    };
    let value = encode(&guard);
    loop {
        if let Err(error) = keep_legacy_lease(&leases, value.clone()).await {
            debug!("{LEGACY_LEASE} not kept: {error}");
        }
        tokio::time::sleep(every).await;
    }
}

/// Takes `LEGACY_LEASE`, or refreshes it while any partition 0 owner's guard holds it.
///
/// Read each time, so a guard from before a reload, or a renew that timed out but landed, is kept.
async fn keep_legacy_lease(leases: &Kv, value: Bytes) -> Result<(), KvError> {
    let held = leases.get(LEGACY_LEASE).await?;
    match held {
        None => leases.create(LEGACY_LEASE, value).await.map(drop),
        Some(lease) if is_guard(&lease.value) => {
            let refreshed = leases.update(LEGACY_LEASE, value, lease.revision);
            refreshed.await.map(drop)
        }
        // An old node's, which the layout check stops this node for.
        Some(_) => Ok(()),
    }
}

fn is_guard(lease: &[u8]) -> bool {
    LeaseBin::decode(lease).is_ok_and(|lease| lease.owner.starts_with(GUARD_OWNER))
}

/// Ok once `meta` names `map`'s counts, `NoLayout` while it is missing or from before partitions.
pub(crate) async fn stored_layout(
    region: &StateKv,
    map: PartitionMap,
    buckets: u16,
) -> Result<(), LoadError> {
    match read_meta(region, META).await? {
        Some(meta) if meta.partitions != 0 => check_meta(&meta, map, buckets),
        _ => Err(LoadError::NoLayout),
    }
}

/// `meta` from before partitions names no count, so it is taken over, never refused.
fn check_meta(meta: &NodeMetaBin, map: PartitionMap, buckets: u16) -> Result<(), LoadError> {
    let stored_buckets = meta.buckets.max(1);
    if meta.partitions == u32::from(map.count()) && stored_buckets == u32::from(buckets) {
        return Ok(());
    }

    Err(LoadError::Layout {
        partitions: meta.partitions,
        buckets: stored_buckets,
    })
}

/// One owned partition's keys in its state bucket, and this owner's right to write them.
pub(crate) struct NodeKv {
    kv: StateKv,
    prefix: String,
    tenure: Tenure,
    meta: NodeMetaBin,
    /// Every key of the partition as read at load or last written, so a no-op write is skipped.
    stored: HashMap<String, Bytes>,
}

/// A partition read off the main loop, put in the store once it is served.
pub(crate) struct Loaded {
    pub(crate) state: NodeKv,
    pub(crate) players: Vec<(Uid, PlayerEntry)>,
    pub(crate) homes: Vec<(Uid, HomeEntry)>,
    pub(crate) holds: Vec<(Uid, Instant)>,
    /// Above every epoch the partition's former owners issued.
    pub(crate) first_epoch: u64,
    /// False when the partition held nothing, so its uids have to be re-announced.
    pub(crate) restored: bool,
    pub(crate) region: Option<RegionTaken>,
}

/// What partition 0's owner takes besides its uids.
pub(crate) struct RegionTaken {
    pub(crate) incarnation: Incarnation,
    /// Was `incarnation` stored just now, so every game re-announces on `node.started`?
    pub(crate) new_incarnation: bool,
    /// Each stored server record, as the last owner wrote it.
    pub(crate) servers: Vec<KvEntry>,
    pub(crate) read_at: Instant,
}

/// What reading one partition needs, so it can run off the main loop.
#[derive(Clone)]
pub(crate) struct LoadPlan {
    pub(crate) kv: StateKv,
    /// Partition 0's bucket, which holds `meta`.
    pub(crate) region: StateKv,
    pub(crate) map: PartitionMap,
    pub(crate) buckets: u16,
    pub(crate) partition: Partition,
    pub(crate) tenure: Tenure,
    /// The incarnation partition 0 stores when it finds no `meta`.
    pub(crate) incarnation: Incarnation,
}

impl NodeKv {
    /// Reads the partition's entries, or nothing for one that holds none.
    ///
    /// Partition 0 also takes `meta` and lists the stored server records; the others wait for it.
    pub(crate) async fn load(
        plan: LoadPlan,
        epoch_base: u64,
        (now, wall_ms): Clock,
    ) -> Result<Loaded, LoadError> {
        let LoadPlan {
            kv,
            region,
            map,
            buckets,
            partition,
            tenure,
            incarnation,
        } = plan;
        // Never served under counts the region didn't agree on: partition 0's owner writes them.
        if partition != PartitionMap::REGION {
            stored_layout(&region, map, buckets).await?;
        }
        let prefix = partition_prefix(partition);
        let stored = read_meta(&kv, &format!("{prefix}{META}")).await?;
        let restored = stored.is_some();
        let meta = stored.unwrap_or_else(|| NodeMetaBin { epoch_base, ..NodeMetaBin::default() });

        // Written first, so its revision tops every write a former owner made.
        let state = Self { kv, prefix, tenure, meta, stored: HashMap::new() };
        let written = state.write_meta().await?;
        let mut loaded = Loaded {
            first_epoch: state.revision_floor(written).max(state.meta.epoch_floor),
            players: Vec::new(),
            homes: Vec::new(),
            holds: Vec::new(),
            restored,
            region: None,
            state,
        };
        if restored {
            loaded.restore(map, partition, (now, wall_ms)).await?;
        } else {
            // Keys left behind without a meta are known, so a delete of one is never skipped.
            let prefix = loaded.state.prefix.clone();
            loaded.state.scan(&prefix).await?;
        }
        if partition == PartitionMap::REGION {
            let region = loaded
                .state
                .take_region(map, buckets, incarnation, now)
                .await?;
            loaded.region = Some(region);
        }

        Ok(loaded)
    }

    /// Writes this partition's changes oldest first, batch by batch, to the newest revision.
    ///
    /// A failed batch names the newest change still saved before it.
    pub(crate) async fn write(
        &mut self,
        mut writes: Vec<Write>,
    ) -> Result<Option<Revision>, Unsaved> {
        writes.retain(|(_, key, value)| self.stored.get(key) != value.as_ref());

        let mut newest = None;
        for batch in writes.chunks(BATCH_WRITES) {
            let saved_upto = batch[0].0.saturating_sub(1);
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
            self.remember(batch);
        }

        Ok(newest)
    }

    /// Keeps what each written key now holds.
    fn remember(&mut self, written: Vec<(String, Option<Bytes>)>) {
        for (key, value) in written {
            match value {
                Some(value) => self.stored.insert(key, value),
                None => self.stored.remove(&key),
            };
        }
    }

    /// Raises the clock past `newest`, and this partition's floor past the clock when it led.
    pub(crate) async fn keep_floor(
        &mut self,
        store: &mut NodeStore,
        newest: Revision,
    ) -> Result<(), Unsaved> {
        let floor = self.revision_floor(newest);
        store.epochs.raise(floor);
        // A re-announced epoch or another partition's base can run the clock past this floor.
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

    pub(crate) fn tenure(&self) -> &Tenure {
        &self.tenure
    }

    async fn write_meta(&self) -> Result<Revision, KvError> {
        let key = format!("{}{META}", self.prefix);
        self.kv.put(&key, encode(&self.meta), &self.tenure).await
    }

    /// Above every epoch handed out before `revision` was written.
    fn revision_floor(&self, revision: Revision) -> u64 {
        self.meta
            .epoch_base
            .saturating_add(revision.get())
            .saturating_add(1)
    }

    /// Takes `meta`, or stores one with `incarnation`, then lists the stored server records.
    ///
    /// A `meta` written for another layout is refused.
    async fn take_region(
        &mut self,
        map: PartitionMap,
        buckets: u16,
        incarnation: Incarnation,
        now: Instant,
    ) -> Result<RegionTaken, LoadError> {
        let stored = read_meta(&self.kv, META).await?;
        let kept = match stored {
            Some(meta) if meta.partitions != 0 => {
                check_meta(&meta, map, buckets)?;
                Incarnation::new(meta.incarnation)
            }
            _ => None,
        };
        let new_incarnation = kept.is_none();
        let incarnation = match kept {
            Some(incarnation) => incarnation,
            None => {
                // New to every game, so each re-announces.
                let meta = NodeMetaBin {
                    incarnation: incarnation.get(),
                    partitions: u32::from(map.count()),
                    buckets: u32::from(buckets),
                    ..NodeMetaBin::default()
                };
                self.kv.put(META, encode(&meta), &self.tenure).await?;
                incarnation
            }
        };

        let servers = self.scan(SERVERS).await?;

        Ok(RegionTaken {
            incarnation,
            new_incarnation,
            servers,
            read_at: now,
        })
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

impl Loaded {
    /// Reads the partition's own players, homes and holds.
    ///
    /// A key under another partition's uid, from another partition count, is skipped.
    async fn restore(
        &mut self,
        map: PartitionMap,
        partition: Partition,
        clock: Clock,
    ) -> Result<(), KvError> {
        let prefix = self.state.prefix.clone();
        let mut newest = 0;
        for entry in self.state.scan(&prefix).await? {
            let rest = &entry.key[prefix.len()..];
            let ours = |uid: Option<Uid>| uid.filter(|uid| map.of_uid(*uid) == partition);
            if let Some(uid) = rest.strip_prefix(PLAYERS) {
                let player = decoded(&entry).and_then(|bin| player_entry(bin, clock));
                if let (Some(uid), Some(player)) = (ours(uid_of(&entry, uid)), player) {
                    newest = newest.max(player_epoch(&player));
                    self.players.push((uid, player));
                }
            } else if let Some(uid) = rest.strip_prefix(HOMES) {
                let home = decoded(&entry).and_then(home_entry);
                if let (Some(uid), Some(home)) = (ours(uid_of(&entry, uid)), home) {
                    newest = newest.max(home.epoch.get());
                    self.homes.push((uid, home));
                }
            } else if let Some(uid) = rest.strip_prefix(HOLDS) {
                let until =
                    decoded::<NodeHoldBin>(&entry).map(|hold| instant_at(hold.until_ms, clock));
                if let (Some(uid), Some(until)) = (ours(uid_of(&entry, uid)), until) {
                    self.holds.push((uid, until));
                }
            }
        }

        self.first_epoch = self.first_epoch.max(newest.saturating_add(1));
        Ok(())
    }

    /// Puts what was read in `store`, partition 0 taking the registry over too.
    ///
    /// The registry changes its last owner never stored come back, to publish.
    pub(crate) fn apply(self, store: &mut NodeStore) -> (NodeKv, Vec<StoreChange>) {
        for (uid, player) in self.players {
            store.players.insert_stored(uid, player);
        }
        for (uid, home) in self.homes {
            store.homes.insert_stored(uid, home);
        }
        for (uid, until) in self.holds {
            store.holds.insert_stored(uid, until);
        }
        // A new clock, so a re-announced epoch may lead this partition's floor too.
        store.epochs = EpochClock::new(store.epochs.peek().max(self.first_epoch));

        let mut changes = Vec::new();
        if let Some(region) = self.region {
            store.incarnation = region.incarnation;
            let heard = heard_before(region.read_at, store.config.server_ttl);
            let read = |entry| server_record(entry, &store.region, heard);
            let stored = region.servers.iter().filter_map(read).collect();
            changes = store.take_registry(stored);
        }

        (self.state, changes)
    }
}

/// Writes every owned partition's changes oldest first, all state buckets at once.
///
/// Each bucket writes one atomic batch per `BATCH_WRITES` keys, a fence check per partition.
pub(crate) async fn write_owned(
    owned: Vec<(Partition, &mut NodeKv)>,
    mut writes: BTreeMap<Partition, Vec<Write>>,
    buckets: u16,
) -> Vec<(Partition, Result<Option<Revision>, Unsaved>)> {
    let mut by_bucket: BTreeMap<u16, Bucketed<'_>> = BTreeMap::new();
    for (partition, state) in owned {
        let bucket = by_bucket.entry(partition.0 % buckets).or_default();
        let partition_writes = writes.remove(&partition).unwrap_or_default();
        bucket.writes.insert(partition, partition_writes);
        bucket.states.insert(partition, state);
    }

    // Boxed, or proving the node's loop `Send` trips rustc over these borrows.
    let written = by_bucket
        .into_values()
        .map(|bucket| write_bucket(bucket).boxed());
    let written = futures_util::future::join_all(written).await;

    written.into_iter().flatten().collect()
}

/// One state bucket's partitions and their writes.
#[derive(Default)]
struct Bucketed<'a> {
    states: BTreeMap<Partition, &'a mut NodeKv>,
    writes: BTreeMap<Partition, Vec<Write>>,
}

/// Writes one bucket's partitions, alone after a fenced batch, all failed after any other.
///
/// Any other failure is tried again first, as `NodeKv::write` does.
/// The partitions writing alone go a few at once, all within `FALLBACK_BUDGET`.
async fn write_bucket(bucket: Bucketed<'_>) -> Vec<(Partition, Result<Option<Revision>, Unsaved>)> {
    let Bucketed { mut states, writes } = bucket;
    let mut pending: Vec<(Partition, Write)> = Vec::new();
    for (partition, batch) in writes {
        let state = &states[&partition];
        let changed = batch
            .into_iter()
            .filter(|(_, key, value)| state.stored.get(key) != value.as_ref());
        pending.extend(changed.map(|write| (partition, write)));
    }
    pending.sort_by_key(|(_, (change, _, _))| *change);

    let mut newest: BTreeMap<Partition, Revision> = BTreeMap::new();
    let mut written = 0;
    let mut failed = None;
    for chunk in pending.chunks(BATCH_WRITES) {
        let mut groups: BTreeMap<Partition, Vec<(String, Option<Bytes>)>> = BTreeMap::new();
        for (partition, (_, key, value)) in chunk {
            let group = groups.entry(*partition).or_default();
            group.push((key.clone(), value.clone()));
        }
        let fenced: Vec<_> = groups
            .iter()
            .map(|(partition, group)| (states[partition].tenure(), group.as_slice()))
            .collect();
        let kv = states[&chunk[0].0].kv.clone();
        let mut attempt = 1;
        let revision = loop {
            let error = match kv.write_grouped(&fenced).await {
                Ok(revision) => break Ok(revision),
                Err(error) => error,
            };
            // A conflict may be one partition's, so each tries alone rather than all again.
            if matches!(error, KvError::Conflict) || !try_again(&error, attempt).await {
                break Err(error);
            }
            attempt += 1;
        };
        let revision = match revision {
            Ok(revision) => revision,
            Err(error) => {
                failed = Some(error);
                break;
            }
        };

        for (partition, group) in groups {
            let state = states
                .get_mut(&partition)
                .expect("grouped from owned partitions");
            state.remember(group);
            if let Some(revision) = revision {
                let entry = newest.entry(partition).or_insert(revision);
                *entry = (*entry).max(revision);
            }
        }
        written += chunk.len();
    }

    let mut left: BTreeMap<Partition, Vec<Write>> = BTreeMap::new();
    for (partition, write) in pending.into_iter().skip(written) {
        left.entry(partition).or_default().push(write);
    }
    let mut results: BTreeMap<Partition, Result<Option<Revision>, Unsaved>> = states
        .keys()
        .filter(|partition| !left.contains_key(partition))
        .map(|partition| (*partition, Ok(newest.get(partition).copied())))
        .collect();

    match failed {
        None => {}
        Some(error @ (KvError::Fenced | KvError::Conflict)) => {
            debug!("one batch for every partition was fenced, each writes alone: {error}");
            let alone = write_alone(&mut states, left, &newest).await;
            results.extend(alone);
        }
        Some(error) => {
            warn!("node state not saved, JetStream failed the batch: {error}");
            for (partition, writes) in left {
                let saved_upto = writes[0].0.saturating_sub(1);
                let error = outage(&error);
                results.insert(partition, Err(Unsaved { saved_upto, error }));
            }
        }
    }

    results.into_iter().collect()
}

/// Each partition's `left` writes on their own, `WRITE_FAN_OUT` at once, cut off at the budget.
async fn write_alone(
    states: &mut BTreeMap<Partition, &mut NodeKv>,
    mut left: BTreeMap<Partition, Vec<Write>>,
    newest: &BTreeMap<Partition, Revision>,
) -> Vec<(Partition, Result<Option<Revision>, Unsaved>)> {
    let firsts: BTreeMap<Partition, u64> = left
        .iter()
        .map(|(partition, writes)| (*partition, writes[0].0.saturating_sub(1)))
        .collect();
    let mut writes = Vec::new();
    for (&partition, state) in states.iter_mut() {
        let Some(alone) = left.remove(&partition) else {
            continue;
        };
        let earlier = newest.get(&partition).copied();
        let state: &mut NodeKv = state;
        let written = async move {
            let written = state.write(alone).await;
            (partition, written.map(|alone| alone.max(earlier)))
        };
        writes.push(written.boxed());
    }

    let mut done = Vec::new();
    let mut written = futures_util::stream::iter(writes).buffer_unordered(WRITE_FAN_OUT);
    let deadline = Instant::now() + FALLBACK_BUDGET;
    while let Ok(Some(result)) = tokio::time::timeout_at(deadline, written.next()).await {
        done.push(result);
    }
    for (partition, saved_upto) in firsts {
        if !done.iter().any(|(written, _)| *written == partition) {
            let error = KvError::TimedOut(FALLBACK_BUDGET);
            done.push((partition, Err(Unsaved { saved_upto, error })));
        }
    }

    done
}

/// The same failure for another partition, only a timeout keeping its own variant.
fn outage(error: &KvError) -> KvError {
    match error {
        KvError::TimedOut(after) => KvError::TimedOut(*after),
        error => KvError::Nats(error.to_string().into()),
    }
}

/// Every entry changed since the last call, under the partition storing it, oldest change first.
///
/// Server records go under `PartitionMap::REGION`, whose owner alone writes them.
pub(crate) fn changes(
    store: &mut NodeStore,
    map: PartitionMap,
    now: Instant,
    wall_ms: u64,
) -> BTreeMap<Partition, Vec<Write>> {
    let clock = (now, wall_ms);
    let mut writes: BTreeMap<Partition, Vec<Write>> = BTreeMap::new();
    let key =
        |prefix: &str, uid: Uid| format!("{}{prefix}{}", partition_prefix(map.of_uid(uid)), uid.0);

    let region = writes.entry(PartitionMap::REGION).or_default();
    for ((kind, id), change) in store.servers.take_changed() {
        let record = store.servers.get(kind, id);
        let value = record.map(|record| encode(&server_bin(record)));
        region.push((change, server_key(kind, id), value));
    }

    let mut push = |uid: Uid, write: Write| writes.entry(map.of_uid(uid)).or_default().push(write);
    for (uid, change) in store.players.take_changed() {
        let entry = store.players.get(&uid);
        let value = entry.map(|entry| encode(&player_bin(entry, clock)));
        push(uid, (change, key(PLAYERS, uid), value));
    }

    for (uid, change) in store.homes.take_changed() {
        let home = store.homes.get(&uid).map(|home| NodeHomeBin {
            game: home.game.get(),
            epoch: home.epoch.get(),
            ..NodeHomeBin::default()
        });
        push(uid, (change, key(HOMES, uid), home.as_ref().map(encode)));
    }

    for (uid, change) in store.holds.take_changed() {
        let hold = store.holds.get(&uid).map(|until| NodeHoldBin {
            until_ms: wall_at(*until, clock),
            ..NodeHoldBin::default()
        });
        push(uid, (change, key(HOLDS, uid), hold.as_ref().map(encode)));
    }

    for partition in writes.values_mut() {
        partition.sort_unstable_by_key(|(change, _, _)| *change);
    }
    writes.retain(|_, partition| !partition.is_empty());

    writes
}

/// The newest epoch an entry holds, the login a pending one replaces included.
fn player_epoch(entry: &PlayerEntry) -> u64 {
    let previous = entry.pending.as_ref().and_then(|p| p.previous.as_deref());

    previous
        .map_or(0, |previous| previous.epoch.get())
        .max(entry.epoch.get())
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

fn uid_of(entry: &KvEntry, uid: &str) -> Option<Uid> {
    let uid = uid.parse().ok();
    if uid.is_none() {
        warn!("node state {} skipped: not a uid", entry.key);
    }

    uid.map(Uid)
}

/// `now` and the wall clock in unix ms, read together.
pub(crate) type Clock = (Instant, u64);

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

/// When a server read back counts as last heard, `read_at` less a third of `ttl`.
///
/// Its heartbeats went unanswered while no node served, and a couple more keep a live one.
/// One that left meanwhile goes down two thirds of a ttl on, not a whole one.
fn heard_before(read_at: Instant, ttl: Duration) -> Instant {
    read_at.checked_sub(ttl / 3).unwrap_or(read_at)
}

/// The record `entry` stores, last heard at `heard`.
fn server_record(entry: &KvEntry, region: &Region, heard: Instant) -> Option<ServerRecord> {
    let Some((kind, id)) = server_of(&entry.key) else {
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
        last_seen: heard,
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

    const ONE: PartitionMap = PartitionMap::ALL_IN_ONE;
    const WALL: u64 = 1_700_000_000_000;

    fn two() -> PartitionMap {
        PartitionMap::new(std::num::NonZeroU16::new(2).unwrap())
    }

    async fn load(kv: &StateKv, now: Instant) -> (NodeStore, NodeKv) {
        load_at(kv, now, WALL).await
    }

    async fn load_at(kv: &StateKv, now: Instant, wall_ms: u64) -> (NodeStore, NodeKv) {
        let mut store = open_store(kv, &region(), Incarnation::random(), config(), now)
            .await
            .unwrap();
        let state = take(kv, ONE, 0, &mut store, (now, wall_ms)).await;

        (store, state)
    }

    async fn take(
        kv: &StateKv,
        map: PartitionMap,
        partition: u16,
        store: &mut NodeStore,
        clock: Clock,
    ) -> NodeKv {
        take_with(kv, map, partition, Tenure::LOCAL, BASE, store, clock)
            .await
            .unwrap()
    }

    /// What the service does with a won partition: read it, then put it in the store.
    async fn take_with(
        kv: &StateKv,
        map: PartitionMap,
        partition: u16,
        tenure: Tenure,
        base: u64,
        store: &mut NodeStore,
        clock: Clock,
    ) -> Result<NodeKv, LoadError> {
        let loaded = NodeKv::load(plan(kv, map, partition, tenure, store), base, clock).await?;

        Ok(loaded.apply(store).0)
    }

    fn plan(
        kv: &StateKv,
        map: PartitionMap,
        partition: u16,
        tenure: Tenure,
        store: &NodeStore,
    ) -> LoadPlan {
        LoadPlan {
            kv: kv.clone(),
            region: kv.clone(),
            map,
            buckets: 1,
            partition: Partition(partition),
            tenure,
            incarnation: store.incarnation(),
        }
    }

    /// What the service does after a batch, for the partitions in `owned`.
    async fn flush_in(
        store: &mut NodeStore,
        map: PartitionMap,
        owned: &mut [(u16, &mut NodeKv)],
        now: Instant,
    ) -> Result<(), Unsaved> {
        let writes = changes(store, map, now, WALL);
        let states: Vec<_> = owned
            .iter_mut()
            .map(|(partition, state)| (Partition(*partition), &mut **state))
            .collect();
        let written = write_owned(states, writes, 1).await;
        for ((_, state), (_, result)) in owned.iter_mut().zip(written) {
            if let Some(newest) = result? {
                state.keep_floor(store, newest).await?;
            }
        }

        Ok(())
    }

    async fn flush(store: &mut NodeStore, state: &mut NodeKv, now: Instant) -> Result<(), Unsaved> {
        flush_in(store, ONE, &mut [(0, state)], now).await
    }

    /// The bucket's newest revision, read by writing a probe key.
    async fn newest(kv: &StateKv) -> u64 {
        let probe = kv.put("probe", Bytes::new(), &Tenure::LOCAL).await;

        probe.unwrap().get()
    }

    #[tokio::test(start_paused = true)]
    async fn an_empty_bucket_opens_unrestored_under_a_new_stored_incarnation() {
        let kv = bucket(&InProcessBus::new()).await;
        let now = Instant::now();
        let mut store = open_store(&kv, &region(), Incarnation::random(), config(), now)
            .await
            .unwrap();

        let plan = plan(&kv, ONE, 0, Tenure::LOCAL, &store);
        let loaded = NodeKv::load(plan, BASE, (now, WALL)).await.unwrap();

        assert!(!loaded.restored);
        assert!(loaded.players.is_empty());
        let region = loaded.region.as_ref().unwrap();
        assert_eq!(region.incarnation, store.incarnation());
        loaded.apply(&mut store);
        let meta = kv.get(META).await.unwrap().unwrap();
        let meta = NodeMetaBin::decode(&meta.value).unwrap();
        assert_eq!(meta.incarnation, store.incarnation().get());
        assert_eq!((meta.partitions, meta.buckets), (1, 1));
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
        flush(&mut store, &mut state, start).await.unwrap();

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
        flush(&mut store, &mut state, now).await.unwrap();
        let offline = StatusUpdate { uid: Uid(7), state: ReportedState::Offline, epoch };
        store.player_status(game, &[offline]);
        flush(&mut store, &mut state, now).await.unwrap();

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
        flush(&mut store, &mut state, now).await.unwrap();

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
        flush(&mut store, &mut state, now).await.unwrap();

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
        let mut store = open_store(&kv, &region(), Incarnation::random(), config(), now)
            .await
            .unwrap();
        let loaded = take_with(&kv, ONE, 0, tenure, BASE, &mut store, (now, WALL));
        let mut state = loaded.await.unwrap();
        leases.release(first).await.unwrap();
        let mut second = leases.acquire("lease.node.0", "b").await.unwrap().unwrap();
        let newer = kv.take_over(&leases, &mut second).await.unwrap();
        let mut other = open_store(&kv, &region(), Incarnation::random(), config(), now)
            .await
            .unwrap();
        let loaded = take_with(&kv, ONE, 0, newer, BASE, &mut other, (now, WALL));
        loaded.await.unwrap();

        add_game(&mut store, 1, now);
        let late = flush(&mut store, &mut state, now).await;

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
        flush(&mut store, &mut state, now).await.unwrap();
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
        flush(&mut store, &mut state, now).await.unwrap();

        assert!(refused.is_err());
        assert_eq!(again, Ok(()));
        assert_eq!(newest(&kv).await, before + 1);
    }

    /// Its last heartbeat to the old owner can be most of a ttl old by the time a standby serves.
    #[tokio::test(start_paused = true)]
    async fn a_server_read_back_goes_down_two_thirds_of_a_ttl_after_the_takeover() {
        let kv = bucket(&InProcessBus::new()).await;
        let start = Instant::now();
        let (mut store, mut state) = load(&kv, start).await;
        store.mode = Mode::Serving;
        add_game(&mut store, 1, start);
        flush(&mut store, &mut state, start).await.unwrap();

        let later = start + Duration::from_secs(60);
        let (mut again, _) = load_at(&kv, later, WALL + 60_000).await;

        let unheard = later + SERVER_TTL * 2 / 3;
        assert!(again.expire(unheard).is_empty());
        let down = again.expire(unheard + Duration::from_secs(1));
        assert_eq!(down.len(), 1, "{down:?}");
    }

    /// Partition 0's next owner adopts a record it never heard, which may have left meanwhile.
    #[tokio::test(start_paused = true)]
    async fn a_server_adopted_at_a_takeover_goes_down_two_thirds_of_a_ttl_on() {
        let kv = bucket(&InProcessBus::new()).await;
        let start = Instant::now();
        let mut next = open_store(&kv, &region(), Incarnation::random(), config(), start)
            .await
            .unwrap();
        let (mut store, mut state) = load(&kv, start).await;
        store.mode = Mode::Serving;
        add_game(&mut store, 1, start);
        flush(&mut store, &mut state, start).await.unwrap();

        let later = start + Duration::from_secs(60);
        take(&kv, ONE, 0, &mut next, (later, WALL + 60_000)).await;

        let unheard = later + SERVER_TTL * 2 / 3;
        assert_eq!(next.list(None).len(), 1);
        assert!(next.expire(unheard).is_empty());
        let down = next.expire(unheard + Duration::from_secs(1));
        assert_eq!(down.len(), 1, "{down:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_heartbeat_with_no_status_change_writes_nothing() {
        let kv = bucket(&InProcessBus::new()).await;
        let start = Instant::now();
        let (mut store, mut state) = load(&kv, start).await;
        store.mode = Mode::Serving;
        let game = add_game(&mut store, 1, start);
        flush(&mut store, &mut state, start).await.unwrap();
        let before = newest(&kv).await;

        let late = start + Duration::from_secs(10);
        store.heartbeat(&sender(&game), Load::default(), ServerState::Live, late);
        flush(&mut store, &mut state, late).await.unwrap();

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
        flush(&mut store, &mut state, start).await.unwrap();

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
        kv.put("p0.meta", garbage, &Tenure::LOCAL).await.unwrap();
        let now = Instant::now();
        let mut store = open_store(&kv, &region(), Incarnation::random(), config(), now)
            .await
            .unwrap();

        let loaded = take_with(&kv, ONE, 0, Tenure::LOCAL, BASE, &mut store, (now, WALL));

        assert!(matches!(loaded.await, Err(LoadError::CorruptMeta(_))));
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

        let writes = changes(&mut store, ONE, now, WALL);

        let writes = &writes[&Partition(0)];
        let keys: Vec<&str> = writes.iter().map(|(_, key, _)| key.as_str()).collect();
        assert_eq!(
            keys,
            ["server.5.1", "p0.online.7", "p0.hold.9", "p0.online.5"]
        );
        assert!(writes.windows(2).all(|pair| pair[0].0 < pair[1].0));
    }

    #[tokio::test(start_paused = true)]
    async fn a_partition_reads_back_only_its_own_players_homes_and_holds() {
        let kv = bucket(&InProcessBus::new()).await;
        let now = Instant::now();
        let mut store = open_store(&kv, &region(), Incarnation::random(), config(), now)
            .await
            .unwrap();
        let mut zero = take(&kv, two(), 0, &mut store, (now, WALL)).await;
        let mut one = take(&kv, two(), 1, &mut store, (now, WALL)).await;
        store.mode = Mode::Serving;
        add_game(&mut store, 1, now);
        for uid in [2, 3] {
            log_in(&mut store, uid, now);
            store.home_claim(sid(1), Uid(uid));
            store
                .hold(Uid(uid + 10), Duration::from_secs(30), now)
                .unwrap();
        }
        let owned = &mut [(0, &mut zero), (1, &mut one)];
        flush_in(&mut store, two(), owned, now).await.unwrap();

        let mut other = open_store(&kv, &region(), Incarnation::random(), config(), now)
            .await
            .unwrap();
        take(&kv, two(), 1, &mut other, (now, WALL)).await;

        let players: Vec<Uid> = other.players.iter().map(|(uid, _)| *uid).collect();
        let homes: Vec<Uid> = other.homes.iter().map(|(uid, _)| *uid).collect();
        let holds: Vec<Uid> = other.holds.iter().map(|(uid, _)| *uid).collect();
        assert_eq!(
            (players, homes, holds),
            (vec![Uid(3)], vec![Uid(3)], vec![Uid(13)])
        );
        assert!(other.servers.get(ServiceKind::Game, sid(1)).is_some());
        assert_eq!(other.mode(), Mode::Serving);
    }

    /// Another partition's later base runs the shared clock ahead of this partition's revisions.
    #[tokio::test(start_paused = true)]
    async fn a_moved_partition_issues_epochs_above_every_one_its_former_owner_issued() {
        let kv = bucket(&InProcessBus::new()).await;
        let now = Instant::now();
        let mut store = open_store(&kv, &region(), Incarnation::random(), config(), now)
            .await
            .unwrap();
        // Partition 1 goes first, so the layout is stored as partition 0's owner would.
        let meta = NodeMetaBin {
            partitions: 2,
            buckets: 1,
            ..NodeMetaBin::default()
        };
        kv.put(META, encode(&meta), &Tenure::LOCAL).await.unwrap();
        let mut one = take(&kv, two(), 1, &mut store, (now, WALL)).await;
        let later = take_with(
            &kv,
            two(),
            0,
            Tenure::LOCAL,
            BASE * 1000,
            &mut store,
            (now, WALL),
        );
        let mut zero = later.await.unwrap();
        store.mode = Mode::Serving;
        add_game(&mut store, 1, now);
        let (_, issued) = log_in(&mut store, 3, now);
        let owned = &mut [(0, &mut zero), (1, &mut one)];
        flush_in(&mut store, two(), owned, now).await.unwrap();

        let mut other = open_store(&kv, &region(), Incarnation::random(), config(), now)
            .await
            .unwrap();
        take(&kv, two(), 1, &mut other, (now, WALL)).await;
        other.mode = Mode::Serving;
        let (_, next) = log_in(&mut other, 5, now);

        assert!(issued.get() > BASE * 1000);
        assert!(next > issued, "{next:?} after {issued:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_partition_other_than_0_loads_only_under_the_layout_partition_0_stored() {
        let kv = bucket(&InProcessBus::new()).await;
        let now = Instant::now();
        let store = open_store(&kv, &region(), Incarnation::random(), config(), now)
            .await
            .unwrap();
        let load = |map| NodeKv::load(plan(&kv, map, 1, Tenure::LOCAL, &store), BASE, (now, WALL));

        let unlaid = load(two()).await;
        let meta = NodeMetaBin {
            partitions: 4,
            buckets: 1,
            ..NodeMetaBin::default()
        };
        kv.put(META, encode(&meta), &Tenure::LOCAL).await.unwrap();
        let other = load(two()).await;

        assert!(matches!(unlaid, Err(LoadError::NoLayout)));
        assert!(matches!(
            other,
            Err(LoadError::Layout { partitions: 4, .. })
        ));
        assert_eq!(kv.get("p1.meta").await.unwrap(), None);
    }

    #[tokio::test(start_paused = true)]
    async fn a_key_left_in_a_partition_opened_empty_is_deleted_with_its_entry() {
        let kv = bucket(&InProcessBus::new()).await;
        let now = Instant::now();
        let mut store = open_store(&kv, &region(), Incarnation::random(), config(), now)
            .await
            .unwrap();
        let mut zero = take(&kv, two(), 0, &mut store, (now, WALL)).await;
        let left = Bytes::from_static(b"left");
        kv.put("p1.online.5", left, &Tenure::LOCAL).await.unwrap();
        let mut one = take(&kv, two(), 1, &mut store, (now, WALL)).await;
        let writes = BTreeMap::from([(Partition(1), vec![(1, "p1.online.5".to_owned(), None)])]);

        let owned = vec![(Partition(0), &mut zero), (Partition(1), &mut one)];
        let written = write_owned(owned, writes, 1).await;

        assert!(written.iter().all(|(_, result)| result.is_ok()));
        assert_eq!(kv.get("p1.online.5").await.unwrap(), None);
    }

    /// Partition 0 was lost and won back, so the lease is a guard's this one never created.
    #[tokio::test(start_paused = true)]
    async fn a_guard_keeps_the_old_nodes_lease_another_guard_left_behind() {
        let bus = InProcessBus::new();
        let ttl = Duration::from_secs(6);
        let leases = Kv::open(&broker(&bus), "dev_node_leases", Some(ttl))
            .await
            .unwrap();
        let left = leases.acquire(LEGACY_LEASE, "uid-1-1").await.unwrap();
        tokio::time::sleep(Duration::from_secs(1)).await;
        let guard = tokio::spawn(guard_legacy_lease(leases.clone(), "1-2".into(), ttl / 3));

        // Past the left lease's ttl, between two of the guard's ticks.
        tokio::time::sleep(ttl - Duration::from_millis(500)).await;
        let old = leases.acquire(LEGACY_LEASE, "9-1").await.unwrap();
        let held = leases.get(LEGACY_LEASE).await.unwrap().unwrap();

        assert!(left.is_some());
        assert!(old.is_none());
        assert_eq!(LeaseBin::decode(&held.value).unwrap().owner, "uid-1-2");
        guard.abort();
    }

    fn write(change: u64, key: &str) -> Write {
        (change, key.to_owned(), Some(Bytes::from_static(b"x")))
    }

    /// A JetStream outage fails every partition together after the retries, with no write alone.
    #[tokio::test(start_paused = true)]
    async fn a_grouped_batch_failing_on_anything_but_a_fence_fails_every_partition_once_retried() {
        let kv = bucket(&InProcessBus::new()).await;
        let now = Instant::now();
        let mut store = open_store(&kv, &region(), Incarnation::random(), config(), now)
            .await
            .unwrap();
        let mut zero = take(&kv, two(), 0, &mut store, (now, WALL)).await;
        let mut one = take(&kv, two(), 1, &mut store, (now, WALL)).await;
        let writes = BTreeMap::from([
            (Partition(0), vec![write(1, "p0.online.2")]),
            (Partition(1), vec![write(2, "p1.online..3")]),
        ]);

        let started = Instant::now();
        let owned = vec![(Partition(0), &mut zero), (Partition(1), &mut one)];
        let written = write_owned(owned, writes, 1).await;

        assert_eq!(started.elapsed(), RETRY_PAUSE * 3);
        assert!(
            written.iter().all(|(_, result)| result.is_err()),
            "{written:?}"
        );
        assert_eq!(kv.get("p0.online.2").await.unwrap(), None);
    }

    #[tokio::test(start_paused = true)]
    async fn a_grouped_batch_that_fails_once_is_tried_again_for_every_partition() {
        let kv = bucket(&InProcessBus::new()).await;
        let now = Instant::now();
        let mut store = open_store(&kv, &region(), Incarnation::random(), config(), now)
            .await
            .unwrap();
        let mut zero = take(&kv, two(), 0, &mut store, (now, WALL)).await;
        let mut one = take(&kv, two(), 1, &mut store, (now, WALL)).await;
        let writes = BTreeMap::from([
            (Partition(0), vec![write(1, "p0.online.2")]),
            (Partition(1), vec![write(2, "p1.online.3")]),
        ]);

        kv.fail_writes(1);
        let owned = vec![(Partition(0), &mut zero), (Partition(1), &mut one)];
        let written = write_owned(owned, writes, 1).await;

        assert!(
            written.iter().all(|(_, result)| result.is_ok()),
            "{written:?}"
        );
        assert!(kv.get("p1.online.3").await.unwrap().is_some());
    }

    /// After a fenced batch the partitions write alone side by side, not one after another.
    #[tokio::test(start_paused = true)]
    async fn after_a_fenced_batch_each_partition_writes_alone_at_once() {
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
        let mut store = open_store(&kv, &region(), Incarnation::random(), config(), now)
            .await
            .unwrap();
        let mut states = Vec::new();
        for partition in 0..2 {
            let key = format!("lease.node.{partition}");
            let mut lease = leases.acquire(&key, "a").await.unwrap().unwrap();
            let tenure = kv.take_over(&leases, &mut lease).await.unwrap();
            let clock = (now, WALL);
            let state = take_with(&kv, two(), partition, tenure, BASE, &mut store, clock);
            states.push((state.await.unwrap(), lease));
        }
        let (mut one, lease) = states.pop().unwrap();
        let (mut zero, _) = states.pop().unwrap();
        leases.release(lease).await.unwrap();
        let mut taken = leases.acquire("lease.node.1", "b").await.unwrap().unwrap();
        kv.take_over(&leases, &mut taken).await.unwrap();
        kv.set_delay(Duration::from_secs(1));
        let writes = BTreeMap::from([
            (Partition(0), vec![write(1, "p0.online.2")]),
            (Partition(1), vec![write(2, "p1.online.3")]),
        ]);

        let started = Instant::now();
        let owned = vec![(Partition(0), &mut zero), (Partition(1), &mut one)];
        let written = write_owned(owned, writes, 1).await;

        let elapsed = started.elapsed();
        assert!(elapsed <= Duration::from_secs(2), "{elapsed:?}");
        let [(_, zero), (_, one)] = <[_; 2]>::try_from(written).unwrap();
        assert!(zero.is_ok(), "{zero:?}");
        assert!(
            matches!(one, Err(Unsaved { error: KvError::Fenced, .. })),
            "{one:?}"
        );
    }
}
