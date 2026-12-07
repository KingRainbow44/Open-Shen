//! One function per dbgate operation over a `Store`, with no broker types.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use open_shen_data::{
    BlobKind, BlockWrite, DataError, DataVersion, DeadOfflineOpRow, GachaRecordRow, HomeWrite,
    OfflineOpRequestId, OfflineOpRow, OfflineOpSeq, PlayerRecord, PlayerSummary, PlayerWrite,
    SaveOutcome, SealedBlob, Store, UidRow,
};
use open_shen_types::{AccountId, BlockId, Retcode, Uid, UnixMillis};
use tracing::{error, warn};

use crate::paging;
pub use crate::paging::BlockPage;

const MAX_LIST_LIMIT: u32 = 100;
const MAX_GACHA_PAGE: u32 = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveResult {
    Written,
    Stale {
        stored: DataVersion,
    },
    /// A newer save of the same row was queued behind this one, so this one was skipped.
    Superseded,
    /// The blob failed verification. Nothing was written.
    Rejected,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UidOutcome {
    Ready {
        uid: Uid,
        created: bool,
        finished_res_collections: Vec<u32>,
    },
    Banned {
        uid: Uid,
        until: UnixMillis,
        reason: String,
    },
    Deleted,
}

impl UidOutcome {
    pub fn retcode(&self) -> Retcode {
        match self {
            Self::Ready { .. } => Retcode::SUCC,
            Self::Banned { .. } => Retcode::BLACK_UID,
            // No 7.2 retcode for a deleted player is known.
            Self::Deleted => Retcode::ACCOUNT_NOT_EXIST,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadedPlayer {
    pub record: Option<PlayerRecord>,
    pub blocks: BlockPage,
    /// `None` for a uid with no `player_uid` row.
    pub created_at: Option<UnixMillis>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewOfflineOp {
    pub uid: Uid,
    pub request_id: Option<OfflineOpRequestId>,
    pub kind: u32,
    pub payload: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppendOutcome {
    Appended(OfflineOpSeq),
    /// The request id was already queued. This is its original seq.
    Duplicate(OfflineOpSeq),
    QueueFull,
    NoSuchPlayer,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trim {
    pub uid: Uid,
    pub upto: OfflineOpSeq,
    /// Each at most `upto`, parked with its reason before the range is deleted.
    pub dead: Vec<(OfflineOpSeq, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FindBy {
    Uid(Uid),
    Account(AccountId),
    Nickname(String),
}

/// What an admin find reports.
///
/// A nickname match fills only uid, nickname and level.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FoundPlayer {
    pub uid: Uid,
    pub nickname: String,
    pub level: u32,
    pub data_version: DataVersion,
    pub updated_at: UnixMillis,
    pub sealed_bytes: usize,
}

/// The record an import begins and commits with.
///
/// `block_ids` names every block it keeps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportRequest {
    pub uid: Uid,
    pub expected: DataVersion,
    pub summary: PlayerSummary,
    pub blob: SealedBlob,
    pub block_ids: Vec<BlockId>,
}

/// One page of an import's blocks, each written one version above the stored one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportBlocks {
    pub uid: Uid,
    pub expected: DataVersion,
    pub blocks: Vec<(BlockId, SealedBlob)>,
    /// Verify every blob and write nothing, so a bad page is refused before any page is written.
    pub check_only: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error(transparent)]
    Data(#[from] DataError),
    #[error("block {} moved during import, rerun", .0.0)]
    BlockMoved(BlockId),
}

/// Resolves the account's uid, allocating one for a new account.
///
/// An active region ban answers `Banned`, a deleted player `Deleted`.
/// The store settles allocation races.
pub async fn player_uid(
    store: &Store,
    account: AccountId,
    first: Uid,
    now: UnixMillis,
) -> Result<UidOutcome, DataError> {
    let Some(row) = store.uid_for_account(account).await? else {
        let uid = store.allocate_uid(account, first, now).await?;
        return Ok(UidOutcome::Ready {
            uid,
            created: true,
            finished_res_collections: Vec::new(),
        });
    };

    if let Some(until) = row.banned_until.filter(|until| *until > now) {
        let reason = row.ban_reason.unwrap_or_default();
        return Ok(UidOutcome::Banned { uid: row.uid, until, reason });
    }

    if row.deleted_at.is_some() {
        return Ok(UidOutcome::Deleted);
    }

    Ok(UidOutcome::Ready {
        uid: row.uid,
        created: false,
        finished_res_collections: finished_res_collections(store, row.uid).await?,
    })
}

/// A corrupt column reads as none.
async fn finished_res_collections(store: &Store, uid: Uid) -> Result<Vec<u32>, DataError> {
    match store.player_finished_res_collections(uid).await {
        Err(error @ DataError::Corrupt { .. }) => {
            warn!("answering no finished res collections for uid {uid}: {error}");
            Ok(Vec::new())
        }
        read => read,
    }
}

pub async fn load_player(store: &Store, uid: Uid, page: u32) -> Result<LoadedPlayer, DataError> {
    Ok(LoadedPlayer {
        record: store.load_player(uid).await?,
        blocks: load_blocks(store, uid, BlockId(0), page).await?,
        created_at: store.uid_created_at(uid).await?,
    })
}

pub async fn load_blocks(
    store: &Store,
    uid: Uid,
    after: BlockId,
    page: u32,
) -> Result<BlockPage, DataError> {
    let blocks = store.load_blocks_after(uid, after, page).await?;
    Ok(paging::page(blocks, page))
}

pub async fn save_player(
    store: &Store,
    write: PlayerWrite,
    now: UnixMillis,
) -> Result<SaveResult, DataError> {
    let (write, valid) = verify(write, |write| (&write.blob, BlobKind::Player, write.uid)).await;
    if !valid {
        return Ok(SaveResult::Rejected);
    }

    Ok(store.save_player(&write, now).await?.into())
}

/// Verifies every block and writes the good ones, even when another is rejected.
pub async fn save_blocks(
    store: &Store,
    uid: Uid,
    writes: Vec<BlockWrite>,
    now: UnixMillis,
) -> Result<Vec<(BlockId, SaveResult)>, DataError> {
    let checked = tokio::task::spawn_blocking(move || {
        writes
            .into_iter()
            .map(|write| {
                let valid = verified(&write.blob, BlobKind::Block, uid);
                (write, valid)
            })
            .collect::<Vec<_>>()
    })
    .await
    .unwrap_or_else(|panicked| std::panic::resume_unwind(panicked.into_panic()));

    let mut order = Vec::with_capacity(checked.len());
    let mut good = Vec::with_capacity(checked.len());
    for (write, valid) in checked {
        order.push((write.block_id, valid));
        if valid {
            good.push(write);
        }
    }

    // The store answers the good blocks in the order it was given them.
    let mut written = store.save_blocks(uid, &good, now).await?.into_iter();
    let mut results = Vec::with_capacity(order.len());
    for (block_id, valid) in order {
        let result = match valid.then(|| written.next()).flatten() {
            Some((_, outcome)) => outcome.into(),
            None => SaveResult::Rejected,
        };
        results.push((block_id, result));
    }

    Ok(results)
}

pub async fn save_home(
    store: &Store,
    write: HomeWrite,
    now: UnixMillis,
) -> Result<SaveResult, DataError> {
    let (write, valid) = verify(write, |write| (&write.blob, BlobKind::Home, write.uid)).await;
    if !valid {
        return Ok(SaveResult::Rejected);
    }

    Ok(store.save_home(&write, now).await?.into())
}

pub async fn append(
    store: &Store,
    op: NewOfflineOp,
    now: UnixMillis,
) -> Result<AppendOutcome, DataError> {
    if !store.player_uid_exists(op.uid).await? {
        return Ok(AppendOutcome::NoSuchPlayer);
    }
    let appended = store
        .append_offline_op(op.uid, op.request_id, op.kind, &op.payload, now)
        .await;

    match appended {
        Ok((seq, true)) => Ok(AppendOutcome::Appended(seq)),
        Ok((seq, false)) => Ok(AppendOutcome::Duplicate(seq)),
        Err(DataError::OfflineQueueFull(_)) => Ok(AppendOutcome::QueueFull),
        Err(error) => Err(error),
    }
}

/// Lists a player's offline ops after `after`.
///
/// `limit` is clamped to 1..=100.
/// The flag is set when exactly `limit` came back.
pub async fn list_offline_ops(
    store: &Store,
    uid: Uid,
    after: OfflineOpSeq,
    limit: u32,
) -> Result<(Vec<OfflineOpRow>, bool), DataError> {
    let limit = limit.clamp(1, MAX_LIST_LIMIT);
    let ops = store.offline_ops_after(uid, after, limit).await?;
    let more = ops.len() == limit as usize;

    Ok((ops, more))
}

/// Returns (removed, parked).
pub async fn trim(store: &Store, trim: &Trim, now: UnixMillis) -> Result<(u64, u64), DataError> {
    let dead: Vec<(OfflineOpSeq, &str)> = trim
        .dead
        .iter()
        .map(|(seq, reason)| (*seq, reason.as_str()))
        .collect();
    store
        .trim_offline_ops(trim.uid, trim.upto, &dead, now)
        .await
}

/// Pages the dead-letter list, every uid's when `uid` is `None`.
///
/// `limit` is clamped to 1..=100.
pub async fn dead_offline_ops(
    store: &Store,
    uid: Option<Uid>,
    after: (Uid, OfflineOpSeq),
    limit: u32,
) -> Result<Vec<DeadOfflineOpRow>, DataError> {
    let limit = limit.clamp(1, MAX_LIST_LIMIT);
    store.dead_offline_ops(uid, after, limit).await
}

/// Finds players without reading any blob into the result.
///
/// `sealed_bytes` is the blob's length.
pub async fn find(store: &Store, by: FindBy, limit: u32) -> Result<Vec<FoundPlayer>, DataError> {
    let uid = match by {
        FindBy::Uid(uid) => uid,
        FindBy::Account(account) => match store.uid_for_account(account).await? {
            Some(row) => row.uid,
            None => return Ok(Vec::new()),
        },
        FindBy::Nickname(nickname) => {
            let found = store.find_players_by_nickname(&nickname, limit).await?;
            let players = found.into_iter().map(|(uid, summary)| FoundPlayer {
                uid,
                nickname: summary.nickname,
                level: summary.level,
                ..FoundPlayer::default()
            });
            return Ok(players.collect());
        }
    };

    let Some(record) = store.load_player(uid).await? else {
        return Ok(Vec::new());
    };

    Ok(vec![FoundPlayer {
        uid,
        nickname: record.summary.nickname,
        level: record.summary.level,
        data_version: record.data_version,
        updated_at: record.updated_at,
        sealed_bytes: record.blob.as_bytes().len(),
    }])
}

/// Checks the version and the record blob, and writes nothing.
///
/// `Written` means the import may go on.
pub async fn begin_import(store: &Store, request: &ImportRequest) -> Result<SaveResult, DataError> {
    if let Some(stale) = stale_import(store, request.uid, request.expected).await? {
        return Ok(stale);
    }

    let record = (request.blob.clone(), request.uid);
    let (_, valid) = verify(record, |(blob, uid)| (blob, BlobKind::Player, *uid)).await;

    Ok(if valid {
        SaveResult::Written
    } else {
        SaveResult::Rejected
    })
}

/// Writes one page of an import's blocks.
///
/// A stale version or any bad blob writes none of the page.
/// A block written since is `BlockMoved`.
pub async fn import_blocks(
    store: &Store,
    page: ImportBlocks,
    now: UnixMillis,
) -> Result<SaveResult, ImportError> {
    let uid = page.uid;
    if let Some(stale) = stale_import(store, uid, page.expected).await? {
        return Ok(stale);
    }

    let (blocks, valid) = verify_page(uid, page.blocks).await;
    if !valid {
        return Ok(SaveResult::Rejected);
    }

    if page.check_only {
        return Ok(SaveResult::Written);
    }

    let versions: HashMap<BlockId, DataVersion> =
        store.block_versions(uid).await?.into_iter().collect();
    let writes: Vec<BlockWrite> = blocks
        .into_iter()
        .map(|(block_id, blob)| BlockWrite {
            block_id,
            data_version: next_version(versions.get(&block_id).copied()),
            blob,
        })
        .collect();

    let saved = store.save_blocks(uid, &writes, now).await?;
    if let Some(&(block_id, _)) = saved
        .iter()
        .find(|&&(_, outcome)| outcome != SaveOutcome::Written)
    {
        return Err(ImportError::BlockMoved(block_id));
    }

    Ok(SaveResult::Written)
}

/// Deletes the stored blocks `block_ids` lacks, then writes the row last at `expected + 1`.
pub async fn commit_import(
    store: &Store,
    request: ImportRequest,
    now: UnixMillis,
) -> Result<SaveResult, DataError> {
    let uid = request.uid;
    if let Some(stale) = stale_import(store, uid, request.expected).await? {
        return Ok(stale);
    }

    let record = (request.blob, uid);
    let ((blob, _), valid) = verify(record, |(blob, uid)| (blob, BlobKind::Player, *uid)).await;
    if !valid {
        return Ok(SaveResult::Rejected);
    }

    let kept: HashSet<BlockId> = request.block_ids.into_iter().collect();
    let old: Vec<BlockId> = store
        .block_versions(uid)
        .await?
        .into_iter()
        .map(|(block_id, _)| block_id)
        .filter(|block_id| !kept.contains(block_id))
        .collect();
    store.delete_blocks(uid, &old).await?;

    let write = PlayerWrite {
        uid,
        data_version: DataVersion(request.expected.0.saturating_add(1)),
        summary: request.summary,
        blob,
        finished_res_collections: finished_res_collections(store, uid).await?,
    };

    Ok(store.save_player(&write, now).await?.into())
}

/// `Stale` with the stored version when the row moved off `expected`, no row counting as 0.
async fn stale_import(
    store: &Store,
    uid: Uid,
    expected: DataVersion,
) -> Result<Option<SaveResult>, DataError> {
    let stored = store
        .load_player(uid)
        .await?
        .map_or(DataVersion(0), |record| record.data_version);
    Ok((stored != expected).then_some(SaveResult::Stale { stored }))
}

/// One above the stored version, 1 when new.
fn next_version(stored: Option<DataVersion>) -> DataVersion {
    DataVersion(stored.map_or(1, |stored| stored.0.saturating_add(1)))
}

async fn verify_page(
    uid: Uid,
    blocks: Vec<(BlockId, SealedBlob)>,
) -> (Vec<(BlockId, SealedBlob)>, bool) {
    tokio::task::spawn_blocking(move || {
        let valid = blocks
            .iter()
            .all(|(_, blob)| verified(blob, BlobKind::Block, uid));
        (blocks, valid)
    })
    .await
    .unwrap_or_else(|panicked| std::panic::resume_unwind(panicked.into_panic()))
}

pub async fn ban(
    store: &Store,
    uid: Uid,
    until: UnixMillis,
    reason: &str,
) -> Result<Option<UidRow>, DataError> {
    store.set_uid_ban(uid, Some(until), reason).await?;
    store.uid_row(uid).await
}

pub async fn unban(store: &Store, uid: Uid) -> Result<Option<UidRow>, DataError> {
    store.set_uid_ban(uid, None, "").await?;
    store.uid_row(uid).await
}

/// Marks the player deleted, with the grace before the purge.
///
/// A repeat delete keeps the first grace, and a purged player stays purged.
pub async fn delete_player(
    store: &Store,
    uid: Uid,
    now: UnixMillis,
    grace: Duration,
) -> Result<Option<UidRow>, DataError> {
    store
        .mark_player_deleted(uid, now, now.saturating_add(grace))
        .await?;
    store.uid_row(uid).await
}

/// Undoes a delete that is still within its grace.
///
/// `None` refuses: no row, or deleted past its grace, which the purge may already be removing.
pub async fn reactivate_player(
    store: &Store,
    uid: Uid,
    now: UnixMillis,
) -> Result<Option<UidRow>, DataError> {
    let Some(row) = store.uid_row(uid).await? else {
        return Ok(None);
    };

    if row.deleted_at.is_none() {
        return Ok(Some(row));
    }

    let in_grace = row.purge_after.is_some_and(|purge_after| now < purge_after);
    if !in_grace {
        return Ok(None);
    }

    if store.reactivate_player(uid).await? {
        return store.uid_row(uid).await;
    }

    // Missed: a purge committed since the grace check, or another reactivate got there first.
    let row = store.uid_row(uid).await?;

    Ok(row.filter(|row| row.deleted_at.is_none()))
}

/// Lists gacha records newest first from `since`.
///
/// `size` is clamped to 1..=20, and page `page` starts at 0.
pub async fn gacha_records(
    store: &Store,
    uid: Uid,
    gacha_types: &[u32],
    page: u32,
    size: u32,
    since: UnixMillis,
) -> Result<(Vec<GachaRecordRow>, bool), DataError> {
    let size = size.clamp(1, MAX_GACHA_PAGE);
    let offset = page.saturating_mul(size);
    let mut records = store
        .gacha_records(uid, gacha_types, since, offset, size + 1)
        .await?;
    let more = records.len() > size as usize;
    records.truncate(size as usize);

    Ok((records, more))
}

impl From<SaveOutcome> for SaveResult {
    fn from(outcome: SaveOutcome) -> Self {
        match outcome {
            SaveOutcome::Written => Self::Written,
            SaveOutcome::Stale { stored } => Self::Stale { stored },
        }
    }
}

/// Off the runtime threads: a 1 MB decompress must not stall a lane's worker.
async fn verify<W: Send + 'static>(
    write: W,
    blob: fn(&W) -> (&SealedBlob, BlobKind, Uid),
) -> (W, bool) {
    tokio::task::spawn_blocking(move || {
        let (sealed, kind, uid) = blob(&write);
        let valid = verified(sealed, kind, uid);
        (write, valid)
    })
    .await
    .unwrap_or_else(|panicked| std::panic::resume_unwind(panicked.into_panic()))
}

fn verified(blob: &SealedBlob, kind: BlobKind, uid: Uid) -> bool {
    match blob.verify(kind) {
        Ok(()) => true,
        Err(error) => {
            error!("rejected a {kind:?} save for uid {uid}: {error}");
            false
        }
    }
}
