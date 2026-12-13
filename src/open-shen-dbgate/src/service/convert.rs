use std::collections::HashSet;
use std::num::NonZeroU64;

use open_shen_data::{
    BAN_PERMANENT, BlockRecord, BlockWrite, DataVersion, DeadOfflineOpRow, GachaRecordRow,
    GachaRecordWrite, HomeWrite, MultiBlobKey, MultiBlobRecord, OfflineOpRequestId, OfflineOpRow,
    OfflineOpSeq, PlayerSummary, PlayerWrite, PluginKvExpect, PluginKvRefused, PluginKvRow,
    SealedBlob, UidRow, check_plugin_kv,
};
use open_shen_transport::proto::{
    self, AppendGachaRecordsReq, AppendOfflineOpReq, BlockData, DeadOfflineOp, DeleteMultiBlobReq,
    FindPlayerReq, GachaRecordData, GetPlayerUidRsp, ImportBlocksReq, ImportPlayerReq,
    LoadPlayerRsp, MultiBlob, OfflineOpData, ParkOfflineOpReq, PlayerRowSummary, PluginKvEntry,
    PluginKvOp, PluginKvReq, SaveBlocksReq, SaveHomeReq, SaveMultiBlobReq, SavePlayerReq,
    TrimOfflineOpsReq, UidStandingRsp, find_player_req,
};
use open_shen_types::{AccountId, BlockId, ItemId, Retcode, Uid, UnixMillis};

use crate::config::MAX_BLOCK_PAGE;
use crate::ops::{
    FindBy, FoundPlayer, ImportBlocks, ImportRequest, LoadedPlayer, NewOfflineOp, SaveResult, Trim,
    UidOutcome,
};

/// Largest offline op payload, checked by the senders too.
const MAX_OFFLINE_OP_PAYLOAD: usize = 64 * 1024;
const MAX_NICKNAME: usize = 64;
const MAX_REASON: usize = 1024;
const DEFAULT_FIND_LIMIT: u32 = 20;
const MAX_FIND_LIMIT: u32 = 100;
/// Every 3.4 `GachaType` at once. The history page asks for two.
const MAX_GACHA_TYPES: usize = 8;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub(crate) enum InvalidRequest {
    #[error("uid 0")]
    ZeroUid,
    #[error("account id 0")]
    ZeroAccount,
    #[error("data_version 0 on a save")]
    ZeroVersion,
    #[error("multi delete without a data_version, so the multi is older than this dbgate")]
    UnversionedDelete,
    #[error("offline op payload of {0} bytes is over 65536")]
    PayloadTooLarge(usize),
    #[error("{count} blocks in one save, over {max}")]
    TooManyBlocks { count: usize, max: usize },
    #[error("block {0} listed twice")]
    DuplicateBlock(u32),
    #[error("block id 0, the paging cursor's start")]
    ZeroBlock,
    #[error("nickname of {0} bytes is over 64")]
    NicknameTooLong(usize),
    #[error("dead seq {seq} is above upto_seq {upto}")]
    DeadAboveUpto { seq: u64, upto: u64 },
    #[error("park reason of {0} bytes is over 1024")]
    ReasonTooLong(usize),
    #[error("park without a replay request id")]
    ZeroReplayRequest,
    #[error("find without a uid, account id or nickname")]
    NoFindKey,
    #[error("import expects data_version {}, which has no next version", u32::MAX)]
    VersionExhausted,
    #[error("multi blob kind {0} is over 65535")]
    BlobKindTooLarge(u32),
    #[error("multi blob save without a blob")]
    NoMultiBlob,
    #[error("{0} gacha types in one list, not 1 to 8")]
    GachaTypes(usize),
    #[error(transparent)]
    PluginKv(#[from] PluginKvRefused),
    #[error("plugin key-value put without a value")]
    NoPluginValue,
    #[error("unknown plugin key-value op {0}")]
    UnknownPluginKvOp(i32),
}

/// A plugin key-value request that passed validation.
pub(crate) struct PluginKvCall {
    pub(crate) plugin: String,
    pub(crate) key: String,
    pub(crate) kind: PluginKvKind,
}

pub(crate) enum PluginKvKind {
    Get,
    List,
    /// A put, delete or cas; a `None` value removes the row.
    Write {
        expected: PluginKvExpect,
        value: Option<Vec<u8>>,
    },
}

pub(crate) fn uid(raw: u32) -> Result<Uid, InvalidRequest> {
    if raw == 0 {
        return Err(InvalidRequest::ZeroUid);
    }
    Ok(Uid(raw))
}

pub(crate) fn account(raw: u32) -> Result<AccountId, InvalidRequest> {
    if raw == 0 {
        return Err(InvalidRequest::ZeroAccount);
    }
    Ok(AccountId(raw))
}

fn version(raw: u32) -> Result<DataVersion, InvalidRequest> {
    if raw == 0 {
        return Err(InvalidRequest::ZeroVersion);
    }
    Ok(DataVersion(raw))
}

fn summary(nickname: String, level: u32) -> Result<PlayerSummary, InvalidRequest> {
    if nickname.len() > MAX_NICKNAME {
        return Err(InvalidRequest::NicknameTooLong(nickname.len()));
    }
    Ok(PlayerSummary { nickname, level })
}

fn reason(text: &str) -> Result<(), InvalidRequest> {
    if text.len() > MAX_REASON {
        return Err(InvalidRequest::ReasonTooLong(text.len()));
    }
    Ok(())
}

pub(crate) fn player_write(req: SavePlayerReq) -> Result<PlayerWrite, InvalidRequest> {
    Ok(PlayerWrite {
        uid: uid(req.uid)?,
        data_version: version(req.data_version)?,
        summary: summary(req.nickname, req.level)?,
        blob: SealedBlob::from_stored(req.blob),
        finished_res_collections: req.finish_collection_id_list,
    })
}

pub(crate) fn block_writes(
    req: SaveBlocksReq,
    max: usize,
) -> Result<(Uid, Vec<BlockWrite>), InvalidRequest> {
    let owner = uid(req.uid)?;
    if req.blocks.len() > max {
        let count = req.blocks.len();
        return Err(InvalidRequest::TooManyBlocks { count, max });
    }

    unique_block_ids(req.blocks.iter().map(|block| block.block_id))?;

    let mut writes = Vec::with_capacity(req.blocks.len());
    for block in req.blocks {
        writes.push(BlockWrite {
            block_id: BlockId(block.block_id),
            data_version: version(block.data_version)?,
            blob: SealedBlob::from_stored(block.blob),
        });
    }

    Ok((owner, writes))
}

fn unique_block_ids(ids: impl Iterator<Item = u32>) -> Result<(), InvalidRequest> {
    let mut seen = HashSet::new();
    for id in ids {
        if id == 0 {
            return Err(InvalidRequest::ZeroBlock);
        }
        if !seen.insert(id) {
            return Err(InvalidRequest::DuplicateBlock(id));
        }
    }
    Ok(())
}

pub(crate) fn home_write(req: SaveHomeReq) -> Result<HomeWrite, InvalidRequest> {
    Ok(HomeWrite {
        uid: uid(req.owner_uid)?,
        data_version: version(req.data_version)?,
        blob: SealedBlob::from_stored(req.blob),
    })
}

pub(crate) fn new_offline_op(req: AppendOfflineOpReq) -> Result<NewOfflineOp, InvalidRequest> {
    if req.payload.len() > MAX_OFFLINE_OP_PAYLOAD {
        return Err(InvalidRequest::PayloadTooLarge(req.payload.len()));
    }
    Ok(NewOfflineOp {
        uid: uid(req.uid)?,
        request_id: NonZeroU64::new(req.request_id).map(OfflineOpRequestId),
        kind: req.kind,
        payload: req.payload,
    })
}

pub(crate) fn trim(req: TrimOfflineOpsReq) -> Result<Trim, InvalidRequest> {
    let owner = uid(req.uid)?;
    let mut dead = Vec::with_capacity(req.dead.len());
    for letter in req.dead {
        if letter.seq > req.upto_seq {
            return Err(InvalidRequest::DeadAboveUpto { seq: letter.seq, upto: req.upto_seq });
        }
        reason(&letter.reason)?;
        dead.push((OfflineOpSeq(letter.seq), letter.reason));
    }

    Ok(Trim { uid: owner, upto: OfflineOpSeq(req.upto_seq), dead })
}

pub(crate) fn dead_op(
    req: ParkOfflineOpReq,
    parked_at: UnixMillis,
) -> Result<DeadOfflineOpRow, InvalidRequest> {
    reason(&req.reason)?;
    let replay_request =
        NonZeroU64::new(req.replay_request).ok_or(InvalidRequest::ZeroReplayRequest)?;

    Ok(DeadOfflineOpRow {
        uid: uid(req.uid)?,
        op: OfflineOpRow {
            seq: OfflineOpSeq(req.seq),
            kind: req.kind,
            payload: req.payload,
            created_at: UnixMillis(req.created_at),
        },
        reason: req.reason,
        replay_request,
        parked_at,
    })
}

pub(crate) fn find_by(req: FindPlayerReq) -> Result<(FindBy, u32), InvalidRequest> {
    let by = match req.by.ok_or(InvalidRequest::NoFindKey)? {
        find_player_req::By::Uid(raw) => FindBy::Uid(uid(raw)?),
        find_player_req::By::AccountId(raw) => FindBy::Account(account(raw)?),
        find_player_req::By::Nickname(nickname) => FindBy::Nickname(nickname),
    };
    let limit = match req.limit {
        0 => DEFAULT_FIND_LIMIT,
        limit => limit.min(MAX_FIND_LIMIT),
    };

    Ok((by, limit))
}

/// Validates a begin or commit request.
///
/// `block_ids` has no cap, since a player may hold more blocks than one save carries.
pub(crate) fn import(req: ImportPlayerReq) -> Result<ImportRequest, InvalidRequest> {
    if req.expected_data_version == u32::MAX {
        return Err(InvalidRequest::VersionExhausted);
    }
    unique_block_ids(req.block_ids.iter().copied())?;

    Ok(ImportRequest {
        uid: uid(req.uid)?,
        expected: DataVersion(req.expected_data_version),
        summary: summary(req.nickname, req.level)?,
        blob: SealedBlob::from_stored(req.blob),
        block_ids: req.block_ids.into_iter().map(BlockId).collect(),
    })
}

/// Validates one page of an import's blocks, ignoring versions.
///
/// At most `MAX_BLOCK_PAGE` blocks, so the page fits under the broker cap.
pub(crate) fn import_blocks(req: ImportBlocksReq) -> Result<ImportBlocks, InvalidRequest> {
    if req.expected_data_version == u32::MAX {
        return Err(InvalidRequest::VersionExhausted);
    }

    if req.blocks.len() > MAX_BLOCK_PAGE as usize {
        let count = req.blocks.len();
        let max = MAX_BLOCK_PAGE as usize;
        return Err(InvalidRequest::TooManyBlocks { count, max });
    }

    unique_block_ids(req.blocks.iter().map(|block| block.block_id))?;

    let blocks = req.blocks.into_iter().map(|block| {
        let blob = SealedBlob::from_stored(block.blob);
        (BlockId(block.block_id), blob)
    });

    Ok(ImportBlocks {
        uid: uid(req.uid)?,
        expected: DataVersion(req.expected_data_version),
        blocks: blocks.collect(),
        check_only: req.check_only,
    })
}

pub(crate) fn multi_blob_key(
    kind: u32,
    owner: u32,
    key: u32,
) -> Result<MultiBlobKey, InvalidRequest> {
    let kind = u16::try_from(kind).map_err(|_| InvalidRequest::BlobKindTooLarge(kind))?;
    Ok(MultiBlobKey { kind, owner, key })
}

pub(crate) fn multi_blob_delete(
    req: &DeleteMultiBlobReq,
) -> Result<(MultiBlobKey, DataVersion), InvalidRequest> {
    if req.data_version == 0 {
        return Err(InvalidRequest::UnversionedDelete);
    }

    let key = multi_blob_key(req.kind, req.owner, req.key)?;
    Ok((key, DataVersion(req.data_version)))
}

pub(crate) fn multi_blob_record(req: SaveMultiBlobReq) -> Result<MultiBlobRecord, InvalidRequest> {
    let blob = req.blob.ok_or(InvalidRequest::NoMultiBlob)?;
    Ok(MultiBlobRecord {
        key: multi_blob_key(blob.kind, blob.owner, blob.key)?,
        data_version: version(blob.data_version)?,
        blob: blob.blob,
    })
}

pub(crate) fn plugin_kv_call(req: PluginKvReq) -> Result<PluginKvCall, InvalidRequest> {
    check_plugin_kv(&req.plugin, &req.key, req.value.as_deref())?;

    let kind = match req.op {
        PluginKvOp::GET => PluginKvKind::Get,
        PluginKvOp::LIST => PluginKvKind::List,
        PluginKvOp::PUT if req.value.is_none() => return Err(InvalidRequest::NoPluginValue),
        PluginKvOp::PUT => PluginKvKind::Write { expected: PluginKvExpect::Any, value: req.value },
        PluginKvOp::DELETE => PluginKvKind::Write { expected: PluginKvExpect::Any, value: None },
        PluginKvOp::CAS => {
            let expected = req
                .expected
                .map_or(PluginKvExpect::Absent, PluginKvExpect::At);
            PluginKvKind::Write { expected, value: req.value }
        }
        PluginKvOp(unknown) => return Err(InvalidRequest::UnknownPluginKvOp(unknown)),
    };

    Ok(PluginKvCall { plugin: req.plugin, key: req.key, kind })
}

pub(crate) fn plugin_kv_entry(row: PluginKvRow) -> PluginKvEntry {
    PluginKvEntry {
        key: row.key,
        value: row.value,
        version: row.version,
        ..PluginKvEntry::default()
    }
}

/// `until_ms` 0 is a permanent ban.
pub(crate) fn ban_until(until_ms: u64) -> UnixMillis {
    match until_ms {
        0 => BAN_PERMANENT,
        until => UnixMillis(until),
    }
}

pub(crate) fn gacha_types(types: Vec<u32>) -> Result<Vec<u32>, InvalidRequest> {
    if types.is_empty() || types.len() > MAX_GACHA_TYPES {
        return Err(InvalidRequest::GachaTypes(types.len()));
    }
    Ok(types)
}

pub(crate) fn gacha_writes(
    req: AppendGachaRecordsReq,
) -> Result<(Uid, Vec<GachaRecordWrite>), InvalidRequest> {
    let owner = uid(req.uid)?;
    let writes = req
        .item_ids
        .into_iter()
        .map(|item| GachaRecordWrite {
            gacha_type: req.gacha_type,
            schedule_id: req.schedule_id,
            item_id: ItemId(item),
            at: UnixMillis(req.at_ms),
        })
        .collect();

    Ok((owner, writes))
}

pub(crate) fn block_data(block: BlockRecord) -> BlockData {
    BlockData {
        block_id: block.block_id.0,
        data_version: block.data_version.0,
        blob: block.blob.as_bytes().to_vec(),
        ..BlockData::default()
    }
}

pub(crate) fn multi_blob(record: MultiBlobRecord) -> MultiBlob {
    MultiBlob {
        kind: u32::from(record.key.kind),
        owner: record.key.owner,
        key: record.key.key,
        data_version: record.data_version.0,
        blob: record.blob,
        ..MultiBlob::default()
    }
}

pub(crate) fn save_result(result: SaveResult) -> (proto::SaveResult, u32) {
    match result {
        SaveResult::Written => (proto::SaveResult::WRITTEN, 0),
        SaveResult::Stale { stored } => (proto::SaveResult::STALE, stored.0),
        SaveResult::Superseded => (proto::SaveResult::SUPERSEDED, 0),
        SaveResult::Rejected => (proto::SaveResult::REJECTED, 0),
    }
}

/// Builds the uid lookup reply.
///
/// A ban keeps its uid, end and reason for the gate's `BLACK_UID`.
pub(crate) fn uid_rsp(outcome: UidOutcome) -> GetPlayerUidRsp {
    let retcode = outcome.retcode().0;
    match outcome {
        UidOutcome::Ready { uid, created, finished_res_collections } => GetPlayerUidRsp {
            retcode,
            uid: uid.0,
            created,
            finish_collection_id_list: finished_res_collections,
            ..GetPlayerUidRsp::default()
        },
        UidOutcome::Banned { uid, until, reason } => GetPlayerUidRsp {
            retcode,
            uid: uid.0,
            banned_until_ms: banned_until_ms(until),
            ban_reason: reason,
            ..GetPlayerUidRsp::default()
        },
        UidOutcome::Deleted => GetPlayerUidRsp { retcode, ..GetPlayerUidRsp::default() },
    }
}

fn banned_until_ms(until: UnixMillis) -> u64 {
    match until {
        BAN_PERMANENT => u64::MAX,
        until => until.0,
    }
}

/// Builds the standing reply, `ACCOUNT_NOT_EXIST` for no row or a refused reactivate.
///
/// A permanent ban reads as `u64::MAX`.
pub(crate) fn standing(row: Option<UidRow>) -> UidStandingRsp {
    let Some(row) = row else {
        return UidStandingRsp {
            retcode: Retcode::ACCOUNT_NOT_EXIST.0,
            ..UidStandingRsp::default()
        };
    };

    UidStandingRsp {
        retcode: Retcode::SUCC.0,
        banned_until_ms: row.banned_until.map_or(0, banned_until_ms),
        deleted_at_ms: row.deleted_at.map_or(0, |at| at.0),
        purge_after_ms: row.purge_after.map_or(0, |at| at.0),
        ..UidStandingRsp::default()
    }
}

pub(crate) fn offline_op_data(op: OfflineOpRow) -> OfflineOpData {
    OfflineOpData {
        seq: op.seq.0,
        kind: op.kind,
        payload: op.payload,
        created_at_ms: op.created_at.0,
        ..OfflineOpData::default()
    }
}

pub(crate) fn dead_offline_op(dead: DeadOfflineOpRow) -> DeadOfflineOp {
    DeadOfflineOp {
        uid: dead.uid.0,
        seq: dead.op.seq.0,
        kind: dead.op.kind,
        payload: dead.op.payload,
        reason: dead.reason,
        replay_request: dead.replay_request.get(),
        created_at: dead.op.created_at.0,
        parked_at: dead.parked_at.0,
        ..DeadOfflineOp::default()
    }
}

pub(crate) fn found_player(found: FoundPlayer) -> PlayerRowSummary {
    PlayerRowSummary {
        uid: found.uid.0,
        nickname: found.nickname,
        level: found.level,
        data_version: found.data_version.0,
        updated_at_ms: found.updated_at.0,
        sealed_bytes: u32::try_from(found.sealed_bytes).unwrap_or(u32::MAX),
        ..PlayerRowSummary::default()
    }
}

pub(crate) fn gacha_record(record: GachaRecordRow) -> GachaRecordData {
    GachaRecordData {
        gacha_type: record.gacha_type,
        seq: record.seq,
        schedule_id: record.schedule_id,
        item_id: record.item_id.0,
        at_ms: record.at.0,
        ..GachaRecordData::default()
    }
}

pub(crate) fn loaded_player(loaded: LoadedPlayer) -> LoadPlayerRsp {
    let mut reply = LoadPlayerRsp {
        retcode: Retcode::SUCC.0,
        blocks: loaded.blocks.blocks.into_iter().map(block_data).collect(),
        next_block_id: loaded.blocks.next.map_or(0, |next| next.0),
        created_at_ms: loaded.created_at.map_or(0, |at| at.0),
        ..LoadPlayerRsp::default()
    };

    if let Some(record) = loaded.record {
        reply.exists = true;
        reply.data_version = record.data_version.0;
        reply.nickname = record.summary.nickname;
        reply.level = record.summary.level;
        reply.blob = record.blob.as_bytes().to_vec();
        reply.updated_at_ms = record.updated_at.0;
    }

    reply
}

#[cfg(test)]
mod tests {
    use open_shen_transport::proto::DeadLetter;

    use super::*;
    use crate::config::DbgateConfig;

    fn save(data_version: u32) -> SavePlayerReq {
        SavePlayerReq {
            uid: 7,
            data_version,
            nickname: "Traveler".into(),
            level: 1,
            ..SavePlayerReq::default()
        }
    }

    fn trim_with(dead: &[(u64, &str)]) -> TrimOfflineOpsReq {
        TrimOfflineOpsReq {
            uid: 7,
            upto_seq: 5,
            dead: dead
                .iter()
                .map(|&(seq, reason)| DeadLetter {
                    seq,
                    reason: reason.into(),
                    ..DeadLetter::default()
                })
                .collect(),
            ..TrimOfflineOpsReq::default()
        }
    }

    #[test]
    fn a_save_carries_its_finished_res_collections_onto_the_row() {
        let finished = SavePlayerReq {
            finish_collection_id_list: vec![1001, 1002],
            ..save(1)
        };
        let write = player_write(finished).unwrap();
        assert_eq!(write.finished_res_collections, [1001, 1002]);
    }

    #[test]
    fn a_save_with_data_version_zero_is_invalid() {
        assert_eq!(player_write(save(0)), Err(InvalidRequest::ZeroVersion));
        assert_eq!(player_write(save(1)).unwrap().data_version, DataVersion(1));
        let home = SaveHomeReq { owner_uid: 7, ..SaveHomeReq::default() };
        assert_eq!(home_write(home), Err(InvalidRequest::ZeroVersion));
    }

    #[test]
    fn gacha_types_must_number_one_to_eight() {
        assert_eq!(gacha_types(Vec::new()), Err(InvalidRequest::GachaTypes(0)));
        assert_eq!(
            gacha_types(vec![301; 9]),
            Err(InvalidRequest::GachaTypes(9))
        );
        assert_eq!(gacha_types(vec![301, 400]), Ok(vec![301, 400]));
    }

    #[test]
    fn a_save_for_uid_zero_is_invalid() {
        let save = SavePlayerReq { uid: 0, ..save(1) };
        assert_eq!(player_write(save), Err(InvalidRequest::ZeroUid));
    }

    #[test]
    fn a_nickname_over_64_bytes_is_invalid() {
        let long = SavePlayerReq { nickname: "x".repeat(65), ..save(1) };
        assert_eq!(player_write(long), Err(InvalidRequest::NicknameTooLong(65)));
    }

    #[test]
    fn an_offline_op_payload_over_64_kib_is_invalid() {
        let op = |size: usize| AppendOfflineOpReq {
            uid: 7,
            payload: vec![0; size],
            ..AppendOfflineOpReq::default()
        };
        assert_eq!(
            new_offline_op(op(65537)).unwrap_err(),
            InvalidRequest::PayloadTooLarge(65537)
        );
        let fits = new_offline_op(op(65536)).unwrap();
        assert_eq!((fits.payload.len(), fits.request_id), (65536, None));
    }

    #[test]
    fn a_nonzero_request_id_becomes_the_dedup_key() {
        let op = AppendOfflineOpReq {
            uid: 7,
            request_id: u64::MAX,
            ..AppendOfflineOpReq::default()
        };
        let request = new_offline_op(op).unwrap().request_id.unwrap();
        assert_eq!(request.0.get(), u64::MAX);
    }

    fn multi_save(kind: u32, data_version: u32) -> SaveMultiBlobReq {
        let blob = MultiBlob {
            kind,
            owner: 7,
            key: 3,
            data_version,
            blob: b"mail".to_vec(),
            ..MultiBlob::default()
        };
        SaveMultiBlobReq { blob: Some(blob), ..SaveMultiBlobReq::default() }
    }

    #[test]
    fn a_multi_blob_kind_over_u16_is_invalid() {
        let over = u32::from(u16::MAX) + 1;
        assert_eq!(
            multi_blob_key(over, 7, 3),
            Err(InvalidRequest::BlobKindTooLarge(over))
        );
        assert_eq!(
            multi_blob_record(multi_save(over, 1)),
            Err(InvalidRequest::BlobKindTooLarge(over))
        );

        let largest = multi_blob_key(u32::from(u16::MAX), 7, 3).unwrap();
        assert_eq!((largest.kind, largest.owner, largest.key), (u16::MAX, 7, 3));
    }

    #[test]
    fn a_multi_save_without_a_blob_is_invalid() {
        let empty = SaveMultiBlobReq::default();
        assert_eq!(multi_blob_record(empty), Err(InvalidRequest::NoMultiBlob));
    }

    #[test]
    fn a_multi_save_with_data_version_zero_is_invalid() {
        assert_eq!(
            multi_blob_record(multi_save(1, 0)),
            Err(InvalidRequest::ZeroVersion)
        );
    }

    #[test]
    fn a_multi_delete_without_a_version_is_refused_as_from_an_older_multi() {
        let delete = |data_version| DeleteMultiBlobReq {
            kind: 9,
            owner: 1,
            key: 3,
            data_version,
            ..DeleteMultiBlobReq::default()
        };

        assert_eq!(
            multi_blob_delete(&delete(0)),
            Err(InvalidRequest::UnversionedDelete)
        );
        let key = MultiBlobKey { kind: 9, owner: 1, key: 3 };
        assert_eq!(multi_blob_delete(&delete(4)), Ok((key, DataVersion(4))));
    }

    #[test]
    fn a_multi_blob_round_trips_between_the_wire_and_the_row() {
        let wire = multi_save(9, 4).blob.unwrap();
        let record = multi_blob_record(multi_save(9, 4)).unwrap();
        assert_eq!(record.data_version, DataVersion(4));
        assert_eq!(multi_blob(record), wire);
    }

    #[test]
    fn a_block_listed_twice_in_one_save_is_invalid() {
        let block = |block_id| BlockData { block_id, data_version: 1, ..BlockData::default() };
        let req = SaveBlocksReq {
            uid: 7,
            blocks: vec![block(3), block(4), block(3)],
            ..SaveBlocksReq::default()
        };
        let max = DbgateConfig::default().max_blocks_per_save;
        assert_eq!(
            block_writes(req, max),
            Err(InvalidRequest::DuplicateBlock(3))
        );
    }

    #[test]
    fn a_save_over_the_block_limit_is_invalid() {
        let blocks = |count: usize| SaveBlocksReq {
            uid: 7,
            blocks: (1..)
                .take(count)
                .map(|block_id| BlockData { block_id, data_version: 1, ..BlockData::default() })
                .collect(),
            ..SaveBlocksReq::default()
        };
        let max = DbgateConfig::default().max_blocks_per_save;

        let over = InvalidRequest::TooManyBlocks { count: max + 1, max };
        assert_eq!(block_writes(blocks(max + 1), max), Err(over));
        assert_eq!(block_writes(blocks(max), max).unwrap().1.len(), max);

        let lowered = InvalidRequest::TooManyBlocks { count: 3, max: 2 };
        assert_eq!(block_writes(blocks(3), 2), Err(lowered));
        assert_eq!(block_writes(blocks(2), 2).unwrap().1.len(), 2);
    }

    #[test]
    fn a_block_id_of_zero_is_invalid_since_no_page_can_return_it() {
        let req = SaveBlocksReq {
            uid: 7,
            blocks: vec![BlockData { data_version: 1, ..BlockData::default() }],
            ..SaveBlocksReq::default()
        };
        let max = DbgateConfig::default().max_blocks_per_save;
        assert_eq!(block_writes(req, max), Err(InvalidRequest::ZeroBlock));
    }

    #[test]
    fn an_import_expecting_the_last_data_version_is_invalid() {
        let import_at = |expected_data_version| ImportPlayerReq {
            uid: 7,
            expected_data_version,
            ..ImportPlayerReq::default()
        };
        let page_at = |expected_data_version| ImportBlocksReq {
            uid: 7,
            expected_data_version,
            ..ImportBlocksReq::default()
        };

        let exhausted = InvalidRequest::VersionExhausted;
        assert_eq!(import(import_at(u32::MAX)).unwrap_err(), exhausted);
        assert_eq!(import_blocks(page_at(u32::MAX)).unwrap_err(), exhausted);
        let below = import(import_at(u32::MAX - 1)).unwrap();
        assert_eq!(below.expected, DataVersion(u32::MAX - 1));
        let below = import_blocks(page_at(u32::MAX - 1)).unwrap();
        assert_eq!(below.expected, DataVersion(u32::MAX - 1));
    }

    #[test]
    fn an_import_page_holds_its_blocks_to_the_save_rules_and_the_page_cap() {
        let page_of = |block_ids: &[u32]| ImportBlocksReq {
            uid: 7,
            blocks: block_ids
                .iter()
                .map(|&block_id| BlockData { block_id, blob: vec![1], ..BlockData::default() })
                .collect(),
            ..ImportBlocksReq::default()
        };
        let full: Vec<u32> = (1..=MAX_BLOCK_PAGE).collect();
        let over: Vec<u32> = (1..=MAX_BLOCK_PAGE + 1).collect();

        let duplicate = import_blocks(page_of(&[3, 4, 3])).unwrap_err();
        let zero = import_blocks(page_of(&[0])).unwrap_err();
        let too_many = import_blocks(page_of(&over)).unwrap_err();
        let good = import_blocks(page_of(&full)).unwrap();

        assert_eq!(duplicate, InvalidRequest::DuplicateBlock(3));
        assert_eq!(zero, InvalidRequest::ZeroBlock);
        let max = MAX_BLOCK_PAGE as usize;
        assert_eq!(
            too_many,
            InvalidRequest::TooManyBlocks { count: max + 1, max }
        );
        assert_eq!(good.blocks.len(), max);
    }

    #[test]
    fn an_import_commit_keeps_more_blocks_than_one_save_may_carry() {
        let commit_of = |block_ids: Vec<u32>| ImportPlayerReq {
            uid: 7,
            block_ids,
            ..ImportPlayerReq::default()
        };
        let many = DbgateConfig::default().max_blocks_per_save + 500;
        let ids: Vec<u32> = (1..).take(many).collect();

        let kept = import(commit_of(ids)).unwrap();
        let duplicate = import(commit_of(vec![3, 4, 3])).unwrap_err();
        let zero = import(commit_of(vec![0])).unwrap_err();

        assert_eq!(kept.block_ids.len(), many);
        assert_eq!(duplicate, InvalidRequest::DuplicateBlock(3));
        assert_eq!(zero, InvalidRequest::ZeroBlock);
    }

    #[test]
    fn a_dead_seq_above_upto_is_invalid() {
        assert_eq!(
            trim(trim_with(&[(6, "late")])).unwrap_err(),
            InvalidRequest::DeadAboveUpto { seq: 6, upto: 5 }
        );
        let parked = trim(trim_with(&[(5, "kept")])).unwrap();
        assert_eq!(parked.dead, [(OfflineOpSeq(5), "kept".to_owned())]);
    }

    #[test]
    fn a_dead_reason_over_1024_bytes_is_invalid() {
        let long = "x".repeat(1025);
        assert_eq!(
            trim(trim_with(&[(1, &long)])).unwrap_err(),
            InvalidRequest::ReasonTooLong(1025)
        );
        let park = ParkOfflineOpReq {
            uid: 7,
            reason: long,
            replay_request: 1,
            ..ParkOfflineOpReq::default()
        };
        assert_eq!(
            dead_op(park, UnixMillis(1)).unwrap_err(),
            InvalidRequest::ReasonTooLong(1025)
        );
    }

    #[test]
    fn a_park_without_a_replay_request_is_invalid() {
        let park = ParkOfflineOpReq { uid: 7, seq: 3, ..ParkOfflineOpReq::default() };
        assert_eq!(
            dead_op(park, UnixMillis(1)).unwrap_err(),
            InvalidRequest::ZeroReplayRequest
        );
    }

    #[test]
    fn a_find_limit_of_zero_means_twenty_and_is_capped_at_one_hundred() {
        let by_name = |limit| FindPlayerReq {
            by: Some(find_player_req::By::Nickname("Paimon".into())),
            limit,
            ..FindPlayerReq::default()
        };
        assert_eq!(find_by(by_name(0)).unwrap().1, 20);
        assert_eq!(find_by(by_name(500)).unwrap().1, 100);
        assert_eq!(
            find_by(FindPlayerReq::default()).unwrap_err(),
            InvalidRequest::NoFindKey
        );
    }

    #[test]
    fn a_ban_until_zero_is_permanent_and_reads_back_as_u64_max() {
        assert_eq!(ban_until(0), BAN_PERMANENT);
        assert_eq!(ban_until(5000), UnixMillis(5000));
        let row = UidRow {
            uid: Uid(7),
            account_id: AccountId(1),
            banned_until: Some(BAN_PERMANENT),
            ban_reason: Some("cheating".into()),
            deleted_at: None,
            purge_after: None,
        };
        let reply = standing(Some(row));
        assert_eq!(reply.retcode, Retcode::SUCC.0);
        assert_eq!(reply.banned_until_ms, u64::MAX);
        assert_eq!(standing(None).retcode, Retcode::ACCOUNT_NOT_EXIST.0);
    }

    #[test]
    fn a_uid_ban_answers_black_uid_with_its_uid_end_and_reason() {
        let banned = |until| UidOutcome::Banned { uid: Uid(7), until, reason: "spam".into() };
        let timed = uid_rsp(banned(UnixMillis(5000)));
        assert_eq!((timed.retcode, timed.uid), (Retcode::BLACK_UID.0, 7));
        assert_eq!(
            (timed.banned_until_ms, timed.ban_reason.as_str()),
            (5000, "spam")
        );
        assert_eq!(uid_rsp(banned(BAN_PERMANENT)).banned_until_ms, u64::MAX);
        let ready = uid_rsp(UidOutcome::Ready {
            uid: Uid(7),
            created: true,
            finished_res_collections: vec![1001],
        });
        assert_eq!((ready.retcode, ready.uid, ready.created), (0, 7, true));
        assert_eq!(ready.finish_collection_id_list, [1001]);
        assert_eq!((ready.banned_until_ms, ready.ban_reason.as_str()), (0, ""));
        let deleted = uid_rsp(UidOutcome::Deleted);
        assert_eq!(deleted.retcode, Retcode::ACCOUNT_NOT_EXIST.0);
        assert_eq!((deleted.uid, deleted.banned_until_ms), (0, 0));
    }
}
