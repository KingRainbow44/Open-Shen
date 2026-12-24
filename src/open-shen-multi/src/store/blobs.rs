use open_shen_data::DataVersion;
use open_shen_protobuf::{DecodeError, Message};
use open_shen_transport::catalogue::dbgate;
use open_shen_transport::multi::PartitionMap;
use open_shen_transport::proto::{
    DeleteMultiBlobReq, LoadMultiBlobsReq, MultiBlob, SaveMultiBlobReq, SaveMultiBlobRsp,
    SaveResult,
};
use open_shen_transport::{Broker, BrokerError, Context, Rpc};
use open_shen_types::Retcode;
use open_shen_types::UnixMillis;
use tracing::debug;

use crate::lease::{FenceError, Owned};
use crate::metrics;
use crate::service::MultiService;

/// Refused before sending. A mailbox at the 1000-mail cap is about 300 KiB.
const MAX_BLOB: usize = 1024 * 1024;

/// How often one save goes out while no answer comes back.
pub(crate) const SAVE_TRIES: u32 = 3;

/// The `kind` column of `multi_blob`.
///
/// Stored, so a value never changes meaning.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u16)]
pub enum BlobKind {
    Mailbox = 1,      // owner uid
    GlobalMail = 2,   // owner 0, key the global mail id
    Social = 3,       // owner uid
    Brief = 4,        // owner uid
    Chat = 5,         // owner the lower uid, key the higher
    Calendar = 6,     // owner 0
    ActivityData = 7, // owner the activity id, key the schedule id
    Blueprint = 8,    // owner 0, key the share code's number
    GcgRoom = 9,      // owner the partition, key the duel id
}

impl BlobKind {
    const fn service(self) -> MultiService {
        match self {
            Self::Mailbox | Self::GlobalMail => MultiService::Mail,
            Self::Social | Self::Brief | Self::Chat => MultiService::Social,
            Self::Calendar | Self::ActivityData => MultiService::Activity,
            Self::Blueprint => MultiService::Blueprint,
            Self::GcgRoom => MultiService::Gcg,
        }
    }
}

/// 2026-01-01, where `fresh_version` counts from.
const VERSION_EPOCH_MS: u64 = 1_767_225_600_000;

/// Eight versions a second from 2026, so a `u32` lasts until 2043.
const VERSIONS_PER_SECOND: u64 = 8;

/// The `Versioned::version` a record created again starts from, past an old owner's versions.
pub(crate) fn fresh_version(now: UnixMillis) -> DataVersion {
    let seconds = now.0.saturating_sub(VERSION_EPOCH_MS) / 1000;
    let version = seconds.saturating_mul(VERSIONS_PER_SECOND);

    DataVersion(u32::try_from(version).unwrap_or(u32::MAX - 1))
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Versioned<T> {
    pub value: T,
    /// 0: never stored.
    pub version: DataVersion,
}

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("broker: {0}")]
    Broker(#[from] BrokerError),
    #[error("{kind:?}/{owner}/{key} is stale; stored version {stored}")]
    Stale {
        kind: BlobKind,
        owner: u32,
        key: u32,
        stored: u32,
    },
    #[error("{kind:?}/{owner}/{key} is {size} bytes, over 1 MiB")]
    TooLarge {
        kind: BlobKind,
        owner: u32,
        key: u32,
        size: usize,
    },
    #[error("decode {kind:?}/{owner}/{key}: {source}")]
    Decode {
        kind: BlobKind,
        owner: u32,
        key: u32,
        source: DecodeError,
    },
    #[error("{kind:?}/{owner}/{key} is at the last data version")]
    VersionExhausted {
        kind: BlobKind,
        owner: u32,
        key: u32,
    },
    #[error("{kind:?}/{owner}/{key} not written: {source}")]
    Fence {
        kind: BlobKind,
        owner: u32,
        key: u32,
        source: FenceError,
    },
    #[error("{kind:?}/{owner}/{key}: dbgate answered retcode {retcode}, save result {result}")]
    Refused {
        kind: BlobKind,
        owner: u32,
        key: u32,
        retcode: i32,
        result: i32,
    },
}

/// Typed client for `R.dbgate.multi.*`.
///
/// Multi never opens a database itself.
#[derive(Clone)]
pub struct BlobStore {
    broker: Broker,
    owned: Owned,
}

impl BlobStore {
    /// Writes only records of partitions `owned` holds.
    pub(crate) fn new(broker: Broker, owned: Owned) -> Self {
        Self { broker, owned }
    }

    /// An absent record is the default value at version 0.
    pub async fn load<M: Message>(
        &self,
        kind: BlobKind,
        owner: u32,
        key: u32,
    ) -> Result<Versioned<M>, StoreError> {
        let blobs = self.fetch(kind, owner, vec![key]).await?;
        match blobs.into_iter().find(|blob| blob.key == key) {
            Some(blob) => decode(kind, blob),
            None => Ok(Versioned { value: M::default(), version: DataVersion(0) }),
        }
    }

    /// Every record of the owner, ascending by key.
    pub async fn load_all<M: Message>(
        &self,
        kind: BlobKind,
        owner: u32,
    ) -> Result<Vec<(u32, Versioned<M>)>, StoreError> {
        let blobs = self.fetch(kind, owner, Vec::new()).await?;
        let mut records = Vec::with_capacity(blobs.len());
        for blob in blobs {
            let key = blob.key;
            records.push((key, decode(kind, blob)?));
        }

        records.sort_by_key(|&(key, _)| key);
        Ok(records)
    }

    /// Writes `version + 1` and bumps `versioned.version` only once dbgate wrote it.
    ///
    /// dbgate stores it only over `version` itself, so a stalled former owner's save is `Stale`.
    /// Sent again after a timeout: dbgate counts the same bytes at the same version as written.
    pub async fn save<M: Message>(
        &self,
        kind: BlobKind,
        owner: u32,
        key: u32,
        versioned: &mut Versioned<M>,
    ) -> Result<(), StoreError> {
        let mut left = SAVE_TRIES;
        loop {
            let saved = self
                .write(&dbgate::MULTI_SAVE, true, kind, owner, key, versioned)
                .await;
            left -= 1;
            match saved {
                Err(StoreError::Broker(error @ BrokerError::Timeout { .. })) if left > 0 => {
                    debug!("save of {kind:?}/{owner}/{key} sent again: {error}");
                }
                saved => return saved,
            }
        }
    }

    /// Like `save`, but a key another writer holds is `Stale` and keeps their record.
    pub async fn create<M: Message>(
        &self,
        kind: BlobKind,
        owner: u32,
        key: u32,
        versioned: &mut Versioned<M>,
    ) -> Result<(), StoreError> {
        self.write(&dbgate::MULTI_CREATE, false, kind, owner, key, versioned)
            .await
    }

    async fn write<M: Message>(
        &self,
        rpc: &Rpc<SaveMultiBlobReq, SaveMultiBlobRsp>,
        counts_stale: bool,
        kind: BlobKind,
        owner: u32,
        key: u32,
        versioned: &mut Versioned<M>,
    ) -> Result<(), StoreError> {
        let size = versioned.value.encoded_len();
        if size > MAX_BLOB {
            return Err(StoreError::TooLarge { kind, owner, key, size });
        }

        let Some(next) = versioned.version.0.checked_add(1).map(DataVersion) else {
            return Err(StoreError::VersionExhausted { kind, owner, key });
        };
        self.fence(kind, owner, key)?;

        let blob = MultiBlob {
            kind: u32::from(kind as u16),
            owner,
            key,
            data_version: next.0,
            blob: versioned.value.encode_to_vec(),
            ..MultiBlob::default()
        };
        let request = SaveMultiBlobReq { blob: Some(blob), ..SaveMultiBlobReq::default() };
        let route = self.broker.route(rpc);
        let reply = self
            .broker
            .request(&route, &request, &Context::default())
            .await?;

        saved(kind, owner, key, reply, counts_stale)?;

        versioned.version = next;
        Ok(())
    }

    /// False, and the record left alone, unless it's still at `version`.
    pub async fn delete(
        &self,
        kind: BlobKind,
        owner: u32,
        key: u32,
        version: DataVersion,
    ) -> Result<bool, StoreError> {
        self.fence(kind, owner, key)?;
        let request = DeleteMultiBlobReq {
            kind: u32::from(kind as u16),
            owner,
            key,
            data_version: version.0,
            ..DeleteMultiBlobReq::default()
        };
        let route = self.broker.route(&dbgate::MULTI_DELETE);
        let reply = self
            .broker
            .request(&route, &request, &Context::default())
            .await?;
        if Retcode(reply.retcode) != Retcode::SUCC {
            return Err(refused(kind, owner, key, reply.retcode));
        }

        Ok(reply.deleted)
    }

    /// Refuses a write once the record's partition moved to another multi.
    fn fence(&self, kind: BlobKind, owner: u32, key: u32) -> Result<(), StoreError> {
        let service = kind.service();
        // Replicated records live on partition 0 whatever their owner field holds.
        let partition = if service.is_replicated() {
            PartitionMap::REGION
        } else {
            self.owned.map().of_key(owner)
        };
        let checked = self.owned.check(service, partition);

        checked.map_err(|source| StoreError::Fence { kind, owner, key, source })
    }

    /// `keys` empty asks for every key of the owner.
    async fn fetch(
        &self,
        kind: BlobKind,
        owner: u32,
        keys: Vec<u32>,
    ) -> Result<Vec<MultiBlob>, StoreError> {
        let request = LoadMultiBlobsReq {
            kind: u32::from(kind as u16),
            owner,
            keys,
            ..LoadMultiBlobsReq::default()
        };
        let route = self.broker.route(&dbgate::MULTI_LOAD);
        let reply = self
            .broker
            .request(&route, &request, &Context::default())
            .await?;
        if Retcode(reply.retcode) != Retcode::SUCC {
            let key = request.keys.first().copied().unwrap_or_default();
            return Err(refused(kind, owner, key, reply.retcode));
        }

        Ok(reply.blobs)
    }
}

fn decode<M: Message>(kind: BlobKind, blob: MultiBlob) -> Result<Versioned<M>, StoreError> {
    let value = M::decode(&blob.blob).map_err(|source| StoreError::Decode {
        kind,
        owner: blob.owner,
        key: blob.key,
        source,
    })?;

    Ok(Versioned { value, version: DataVersion(blob.data_version) })
}

/// Reads dbgate's answer to a save: written, stale or refused.
fn saved(
    kind: BlobKind,
    owner: u32,
    key: u32,
    reply: SaveMultiBlobRsp,
    counts_stale: bool,
) -> Result<(), StoreError> {
    match (Retcode(reply.retcode), reply.result) {
        (Retcode::SUCC, SaveResult::WRITTEN) => Ok(()),
        (Retcode::SUCC, SaveResult::STALE) => {
            // A create finding its key taken is a redraw, not a lost race.
            if counts_stale {
                metrics::stale_save(kind.service());
            }
            Err(StoreError::Stale {
                kind,
                owner,
                key,
                stored: reply.stored_data_version,
            })
        }
        (retcode, result) => Err(StoreError::Refused {
            kind,
            owner,
            key,
            retcode: retcode.0,
            result: result.0,
        }),
    }
}

fn refused(kind: BlobKind, owner: u32, key: u32, retcode: i32) -> StoreError {
    StoreError::Refused {
        kind,
        owner,
        key,
        retcode,
        result: SaveResult::NONE.0,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::{Arc, Mutex};

    use open_shen_transport::multi::Partition;
    use open_shen_transport::proto::{DeleteMultiBlobRsp, LoadMultiBlobsRsp, SaveMultiBlobRsp};
    use open_shen_transport::{
        BrokerConfig, Delivery, Identity, InProcessBus, QueueGroup, Region, Scope, ServerId,
        ServiceKind,
    };
    use tokio::task::JoinSet;

    use super::*;

    type Rows = Arc<Mutex<BTreeMap<(u32, u32, u32), (u32, Vec<u8>)>>>;

    fn broker(bus: &InProcessBus, kind: ServiceKind) -> Broker {
        let scope = Scope::Region(Region::new("dev").unwrap());
        let identity = Identity::new(scope, kind, ServerId::new(1).unwrap()).unwrap();
        let config: BrokerConfig = toml::from_str("kind = \"in_process\"").unwrap();
        Broker::in_process(bus, identity, &config)
    }

    fn group() -> Delivery {
        Delivery::Queue(QueueGroup::service(ServiceKind::Dbgate))
    }

    /// Serves `R.dbgate.multi.*` from `rows`, writing only one past the stored version.
    async fn fake_dbgate(bus: &InProcessBus, rows: Rows, tasks: &mut JoinSet<()>) {
        let dbgate = broker(bus, ServiceKind::Dbgate);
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

        let loaded = Arc::clone(&rows);
        tasks.spawn(async move {
            while let Some(request) = load.next().await {
                let asked = &request.message;
                let blobs = loaded
                    .lock()
                    .unwrap()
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

        let saved = Arc::clone(&rows);
        tasks.spawn(async move {
            while let Some(request) = save.next().await {
                let blob = request.message.blob.clone().unwrap_or_default();
                let reply = save_row(&saved, blob);
                request.reply(&reply).await.unwrap();
            }
        });

        tasks.spawn(async move {
            while let Some(request) = delete.next().await {
                let asked = &request.message;
                let row = (asked.kind, asked.owner, asked.key);
                let deleted = {
                    let mut rows = rows.lock().unwrap();
                    let at_version = rows
                        .get(&row)
                        .is_some_and(|(stored, _)| *stored == asked.data_version);
                    at_version && rows.remove(&row).is_some()
                };
                let reply = DeleteMultiBlobRsp { deleted, ..DeleteMultiBlobRsp::default() };
                request.reply(&reply).await.unwrap();
            }
        });
    }

    fn save_row(rows: &Rows, blob: MultiBlob) -> SaveMultiBlobRsp {
        let mut rows = rows.lock().unwrap();
        let row = rows.entry((blob.kind, blob.owner, blob.key)).or_default();
        if row.0 + 1 != blob.data_version {
            return SaveMultiBlobRsp {
                result: SaveResult::STALE,
                stored_data_version: row.0,
                ..SaveMultiBlobRsp::default()
            };
        }

        *row = (blob.data_version, blob.blob);
        SaveMultiBlobRsp {
            result: SaveResult::WRITTEN,
            ..SaveMultiBlobRsp::default()
        }
    }

    fn text(bytes: &[u8]) -> MultiBlob {
        MultiBlob { blob: bytes.to_vec(), ..MultiBlob::default() }
    }

    async fn store_with_dbgate() -> (BlobStore, Rows, JoinSet<()>) {
        let bus = InProcessBus::new();
        let (rows, mut tasks) = (Rows::default(), JoinSet::new());
        fake_dbgate(&bus, Arc::clone(&rows), &mut tasks).await;
        let store = BlobStore::new(broker(&bus, ServiceKind::Multi), Owned::every(two()));
        (store, rows, tasks)
    }

    fn two() -> PartitionMap {
        PartitionMap::new(std::num::NonZeroU16::new(2).unwrap())
    }

    #[tokio::test(start_paused = true)]
    async fn a_write_to_a_partition_this_multi_doesnt_hold_never_reaches_dbgate() {
        let (store, rows, _tasks) = store_with_dbgate().await;
        let owned = Owned::holding(two(), &[(MultiService::Mail, Partition(1))]);
        let store = BlobStore::new(store.broker, owned);
        let mut mailbox = Versioned { value: text(b"mail"), version: DataVersion(0) };

        store
            .save(BlobKind::Mailbox, 7, 0, &mut mailbox)
            .await
            .unwrap();
        let refused = [
            store.save(BlobKind::Mailbox, 8, 0, &mut mailbox).await,
            store.save(BlobKind::Social, 7, 0, &mut mailbox).await,
            store.save(BlobKind::Calendar, 0, 0, &mut mailbox).await,
            store
                .delete(BlobKind::Mailbox, 8, 0, DataVersion(1))
                .await
                .map(|_| ()),
        ];

        for refused in refused {
            assert!(
                matches!(
                    refused,
                    Err(StoreError::Fence { source: FenceError::NotHeld, .. })
                ),
                "{refused:?}"
            );
        }
        let stored: Vec<_> = rows.lock().unwrap().keys().copied().collect();
        assert_eq!(stored, [(1, 7, 0)]);
    }

    #[tokio::test(start_paused = true)]
    async fn an_absent_record_loads_as_the_default_at_version_zero() {
        let (store, _rows, _tasks) = store_with_dbgate().await;
        let loaded: Versioned<MultiBlob> = store.load(BlobKind::Mailbox, 7, 0).await.unwrap();
        assert_eq!(loaded, Versioned::default());
    }

    #[tokio::test(start_paused = true)]
    async fn a_save_writes_the_next_version_and_loads_back() {
        let (store, rows, _tasks) = store_with_dbgate().await;
        let mut versioned = Versioned { value: text(b"first"), version: DataVersion(0) };
        store
            .save(BlobKind::Social, 7, 0, &mut versioned)
            .await
            .unwrap();
        versioned.value = text(b"second");
        store
            .save(BlobKind::Social, 7, 0, &mut versioned)
            .await
            .unwrap();
        assert_eq!(versioned.version, DataVersion(2));
        assert_eq!(rows.lock().unwrap()[&(3, 7, 0)].0, 2);

        let loaded: Versioned<MultiBlob> = store.load(BlobKind::Social, 7, 0).await.unwrap();
        assert_eq!(loaded, versioned);
    }

    #[tokio::test(start_paused = true)]
    async fn a_save_behind_the_stored_version_is_stale_and_keeps_the_cached_version() {
        let (store, rows, _tasks) = store_with_dbgate().await;
        rows.lock().unwrap().insert((1, 7, 0), (5, Vec::new()));
        let mut versioned = Versioned { value: text(b"behind"), version: DataVersion(3) };
        let saved = store.save(BlobKind::Mailbox, 7, 0, &mut versioned).await;
        assert!(
            matches!(
                saved,
                Err(StoreError::Stale { kind: BlobKind::Mailbox, stored: 5, .. })
            ),
            "{saved:?}"
        );
        assert_eq!(versioned.version, DataVersion(3));
    }

    #[tokio::test(start_paused = true)]
    async fn of_two_owners_saving_from_one_loaded_version_only_the_first_lands() {
        let (stalled, rows, _tasks) = store_with_dbgate().await;
        let taker = stalled.clone();
        rows.lock()
            .unwrap()
            .insert((1, 7, 0), (4, text(b"loaded").encode_to_vec()));
        let mut old: Versioned<MultiBlob> = stalled.load(BlobKind::Mailbox, 7, 0).await.unwrap();
        let mut new: Versioned<MultiBlob> = taker.load(BlobKind::Mailbox, 7, 0).await.unwrap();

        new.value = text(b"new owner");
        taker.save(BlobKind::Mailbox, 7, 0, &mut new).await.unwrap();
        old.value = text(b"stalled owner");
        let late = stalled.save(BlobKind::Mailbox, 7, 0, &mut old).await;

        assert!(
            matches!(late, Err(StoreError::Stale { stored: 5, .. })),
            "{late:?}"
        );
        assert_eq!(old.version, DataVersion(4));
        let stored: Versioned<MultiBlob> = taker.load(BlobKind::Mailbox, 7, 0).await.unwrap();
        assert_eq!(stored, new);
    }

    #[tokio::test(start_paused = true)]
    async fn a_delete_at_an_older_version_keeps_the_record() {
        let (store, rows, _tasks) = store_with_dbgate().await;
        rows.lock()
            .unwrap()
            .insert((9, 1, 3), (2, text(b"room").encode_to_vec()));

        store
            .delete(BlobKind::GcgRoom, 1, 3, DataVersion(1))
            .await
            .unwrap();

        let kept: Versioned<MultiBlob> = store.load(BlobKind::GcgRoom, 1, 3).await.unwrap();
        assert_eq!(kept.version, DataVersion(2));
    }

    #[tokio::test(start_paused = true)]
    async fn a_blob_over_one_mebibyte_is_refused_before_sending() {
        let bus = InProcessBus::new();
        let store = BlobStore::new(broker(&bus, ServiceKind::Multi), Owned::every(two()));
        let mut versioned = Versioned {
            value: text(&vec![0; MAX_BLOB]),
            version: DataVersion(0),
        };
        let saved = store.save(BlobKind::Blueprint, 0, 9, &mut versioned).await;
        assert!(
            matches!(saved, Err(StoreError::TooLarge { size, .. }) if size > MAX_BLOB),
            "{saved:?}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_save_at_the_last_version_is_refused_before_sending() {
        let bus = InProcessBus::new();
        let store = BlobStore::new(broker(&bus, ServiceKind::Multi), Owned::every(two()));
        let mut versioned = Versioned {
            value: text(b"full"),
            version: DataVersion(u32::MAX),
        };
        let saved = store.save(BlobKind::Mailbox, 7, 0, &mut versioned).await;
        assert!(
            matches!(
                saved,
                Err(StoreError::VersionExhausted { kind: BlobKind::Mailbox, owner: 7, key: 0 })
            ),
            "{saved:?}"
        );
        assert_eq!(versioned.version, DataVersion(u32::MAX));
    }

    #[tokio::test(start_paused = true)]
    async fn load_all_returns_every_key_of_the_owner_in_key_order() {
        let (store, rows, _tasks) = store_with_dbgate().await;
        for (owner, key) in [(0, 9), (0, 2), (1, 5)] {
            let blob = text(&[u8::try_from(key).unwrap()]).encode_to_vec();
            rows.lock().unwrap().insert((2, owner, key), (1, blob));
        }
        let all: Vec<(u32, Versioned<MultiBlob>)> =
            store.load_all(BlobKind::GlobalMail, 0).await.unwrap();
        let keys: Vec<(u32, Vec<u8>)> = all
            .into_iter()
            .map(|(key, versioned)| (key, versioned.value.blob))
            .collect();
        assert_eq!(keys, [(2, vec![2]), (9, vec![9])]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_deleted_record_loads_as_the_default_again() {
        let (store, rows, _tasks) = store_with_dbgate().await;
        rows.lock()
            .unwrap()
            .insert((4, 7, 0), (2, text(b"x").encode_to_vec()));
        store
            .delete(BlobKind::Brief, 7, 0, DataVersion(2))
            .await
            .unwrap();
        let loaded: Versioned<MultiBlob> = store.load(BlobKind::Brief, 7, 0).await.unwrap();
        assert_eq!(loaded, Versioned::default());
    }

    #[tokio::test(start_paused = true)]
    async fn an_undecodable_record_fails_with_decode() {
        let (store, rows, _tasks) = store_with_dbgate().await;
        rows.lock().unwrap().insert((6, 0, 0), (1, vec![0xff]));
        let loaded = store.load::<MultiBlob>(BlobKind::Calendar, 0, 0).await;
        assert!(
            matches!(
                loaded,
                Err(StoreError::Decode { kind: BlobKind::Calendar, .. })
            ),
            "{loaded:?}"
        );
    }
}
